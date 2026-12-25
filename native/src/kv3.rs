//! Valve's KeyValues3 as compiled resources hold it: a compact binary tree, in its versions 1 to 5.
use anyhow::{Context, Result, bail, ensure};
use std::collections::HashMap;

#[derive(Clone, Debug, Default)]
pub enum Kv { #[default] Null, Bool(bool), Int(i64), Uint(u64), Float(f64), Text(String), Blob(Vec<u8>), List(Vec<Kv>), Map(HashMap<String, Kv>) }

static NULL: Kv = Kv::Null;
impl std::ops::Index<&str> for Kv { type Output = Kv; fn index(&self, k: &str) -> &Kv { if let Kv::Map(m) = self { m.get(k).unwrap_or(&NULL) } else { &NULL } } }
impl std::ops::Index<usize> for Kv { type Output = Kv; fn index(&self, i: usize) -> &Kv { if let Kv::List(l) = self { l.get(i).unwrap_or(&NULL) } else { &NULL } } }
impl Kv {
    pub fn list(&self) -> &[Kv] { if let Kv::List(l) = self { l } else { &[] } }
    pub fn text(&self) -> &str { if let Kv::Text(s) = self { s } else { "" } }
    pub fn number(&self) -> Option<f64> { Some(match self { Kv::Bool(b) => *b as i32 as f64, Kv::Int(i) => *i as f64, Kv::Uint(i) => *i as f64, Kv::Float(f) => *f, _ => return None }) }
    pub fn f(&self) -> f32 { self.number().unwrap_or(0.0) as f32 }
    pub fn i(&self) -> i64 { match self { Kv::Uint(u) => *u as i64, _ => self.number().unwrap_or(0.0) as i64 } }
    pub fn floats(&self) -> Vec<f32> { self.list().iter().map(Kv::f).collect() }
    pub fn blob(&self) -> &[u8] { if let Kv::Blob(b) = self { b } else { &[] } }
    pub fn some(&self) -> bool { !matches!(self, Kv::Null) }
}

impl Kv {
    /// For a look from outside; bytes are only counted.
    pub fn json(&self) -> serde_json::Value {
        match self { Kv::Null => serde_json::Value::Null, Kv::Bool(b) => (*b).into(), Kv::Int(i) => (*i).into(), Kv::Uint(i) => (*i).into(), Kv::Float(f) => (*f).into(), Kv::Text(t) => t.clone().into(), Kv::Blob(b) => if b.len() <= 96 { format!("<{}>", b.iter().map(|x| format!("{x:02x}")).collect::<String>()) } else { format!("<{} bytes>", b.len()) }.into(), Kv::List(l) => l.iter().map(Kv::json).collect(), Kv::Map(m) => m.iter().map(|(k, v)| (k.clone(), v.json())).collect::<serde_json::Map<_, _>>().into() }
    }
}

struct Cursor<'a> { b: &'a [u8], at: usize }
impl<'a> Cursor<'a> {
    fn take(&mut self, n: usize) -> Result<&'a [u8]> { let s = self.b.get(self.at..self.at + n).context("KV3 cut short")?; self.at += n; Ok(s) }
    fn u32(&mut self) -> Result<u32> { Ok(u32::from_le_bytes(self.take(4)?.try_into()?)) }
    fn n(&mut self) -> Result<usize> { Ok(self.u32()? as usize) }
    fn u16(&mut self) -> Result<usize> { Ok(u16::from_le_bytes(self.take(2)?.try_into()?) as usize) }
}

/// Values of one buffer, sorted by how many bytes they take.
#[derive(Default)]
struct Pool<'a> { one: &'a [u8], two: &'a [u8], four: &'a [u8], eight: &'a [u8] }
fn cut<'a>(s: &mut &'a [u8], n: usize) -> Result<&'a [u8]> { ensure!(s.len() >= n, "KV3 values ran out"); let (a, b) = s.split_at(n); *s = b; Ok(a) }

struct Reader<'a> { main: Pool<'a>, side: Pool<'a>, aside: bool, types: &'a [u8], strings: Vec<String>, lengths: Option<&'a [u8]>, blobs: Vec<Vec<u8>>, version: u32 }

fn unpack(method: u32, src: &[u8], size: usize) -> Result<Vec<u8>> {
    Ok(match method {
        0 => src.to_vec(),
        1 => { let mut o = vec![0; size]; let n = lz4_flex::block::decompress_into(src, &mut o)?; ensure!(n == size, "KV3 LZ4"); o }
        2 => zstd::bulk::decompress(src, size)?,
        m => bail!("KV3 compression {m}"),
    })
}

pub fn parse(b: &[u8]) -> Result<Kv> {
    let mut c = Cursor { b, at: 0 };
    let magic = c.u32()?;
    ensure!((0x4B563301..=0x4B563305).contains(&magic), "not KV3: {magic:#x}");
    let version = magic & 0xff;
    c.take(16)?;
    let method = c.u32()?;
    if version == 1 {
        let (one, four, eight) = (c.n()?, c.n()?, c.n()?);
        let data = if method == 0 { b[c.at..].to_vec() } else { let size = c.n()?; unpack(method, &b[c.at..], size)? };
        return single(&data, one, 0, four, eight, None, 0, version, vec![], 0);
    }
    let _dictionary = c.u16()?; let frame = c.u16()?;
    let (one, four, eight, types, _objects, _arrays, whole, packed, blocks, blob) = (c.n()?, c.n()?, c.n()?, c.n()?, c.u16()?, c.u16()?, c.n()?, c.n()?, c.n()?, c.n()?);
    let (mut two, mut sizes) = (0, 0);
    if version >= 4 { two = c.n()?; sizes = c.n()?; }
    if version < 5 {
        let size = if method == 2 { whole + if version < 5 { 0 } else { blob } } else { whole };
        let src = if method == 0 { c.take(size)? } else { c.take(packed)? };
        // With Zstandard the binary blobs follow the rest in the same stream.
        let data = if method == 2 { zstd::stream::decode_all(src)? } else { unpack(method, src, size)? };
        let rest = &b[c.at..];
        return single(&data, one, two, four, eight, Some(types), blocks, version, if method == 2 { data.get(size..).unwrap_or(&[]).to_vec() } else { rest.to_vec() }, if method == 2 { 0 } else { pack(method, frame, blob, sizes) });
    }
    let h: Vec<usize> = (0..12).map(|_| c.n()).collect::<Result<_>>()?;
    let (whole1, packed1, whole2, packed2, one2, two2, four2, eight2, objects2) = (h[0], h[1], h[2], h[3], h[4], h[5], h[6], h[7], h[9]);
    let mut part = |whole: usize, packed: usize| -> Result<Vec<u8>> { let s = c.take(if method == 0 { whole } else { packed })?; unpack(method, s, whole) };
    let (a, d) = (part(whole1, packed1)?, part(whole2, packed2)?);
    let (side, _) = pool(&a, 0, one, two, four, eight)?;
    let mut side = side;
    let count = u32::from_le_bytes(cut(&mut side.four, 4)?.try_into()?) as usize;
    let strings = (0..count).map(|_| text(&mut side.one)).collect::<Result<Vec<_>>>()?;
    let (main, mut at) = pool(&d, objects2 * 4, one2, two2, four2, eight2)?;
    let kinds = d.get(at..at + types).context("KV3 types")?; at += types;
    let mut blobs = vec![];
    if blocks > 0 {
        let sizes_at = &d[at..];
        let lens: Vec<usize> = (0..blocks).map(|i| u32::from_le_bytes(sizes_at[i * 4..i * 4 + 4].try_into().unwrap()) as usize).collect();
        let mut frames = Cursor { b: sizes_at, at: blocks * 4 + 4 }; // after the end mark: packed length of every frame
        let rest = &b[c.at..];
        let all: Vec<u8> = match method {
            0 => rest[..blob].to_vec(),
            1 => { let (mut out, mut p) = (Vec::with_capacity(blob), 0); for l in &lens { let mut left = *l; while left > 0 { let (n, take) = (frames.u16()?, left.min(frame)); let from = out.len(); out.resize(from + take, 0); chained(&rest[p..p + n], &mut out, from, take)?; p += n; left -= take; } } out }
            _ => { let mut o = vec![]; std::io::Read::read_to_end(&mut zstd::stream::read::Decoder::new(rest)?.single_frame(), &mut o)?; o }
        };
        let mut p = 0;
        for l in lens { blobs.push(all.get(p..p + l).context("KV3 blob")?.to_vec()); p += l; }
    }
    let mut r = Reader { main, side, aside: false, types: kinds, strings, lengths: Some(&d[..objects2 * 4]), blobs, version };
    r.blobs.reverse();
    let k = r.kind()?; r.value(k)
}

/// One LZ4 block that may point back into the blocks before it.
fn chained(src: &[u8], out: &mut [u8], from: usize, take: usize) -> Result<()> {
    let start = from.saturating_sub(65536);
    let (before, now) = out.split_at_mut(from);
    let n = lz4_flex::block::decompress_into_with_dict(src, &mut now[..take], &before[start..])?;
    ensure!(n == take, "KV3 LZ4 frame");
    Ok(())
}

fn pack(method: u32, frame: usize, blob: usize, sizes: usize) -> usize { (method as usize) << 60 | frame << 40 | (blob & 0xff_ffff_ffff) | (sizes & 0) }

fn pool(b: &[u8], from: usize, one: usize, two: usize, four: usize, eight: usize) -> Result<(Pool<'_>, usize)> {
    let mut at = from;
    let mut part = |n: usize, size: usize| -> Result<&[u8]> { if n > 0 { at = at.next_multiple_of(size); } let s = b.get(at..at + n * size).context("KV3 pool")?; at += n * size; Ok(s) };
    let p = Pool { one: part(one, 1)?, two: part(two, 2)?, four: part(four, 4)?, eight: part(eight, 8)? };
    if eight == 0 && four == 0 && two == 0 { return Ok((p, at)); }
    Ok((p, at))
}

fn text(s: &mut &[u8]) -> Result<String> { let n = s.iter().position(|c| *c == 0).context("KV3 text")?; let t = String::from_utf8_lossy(&s[..n]).into_owned(); *s = &s[n + 1..]; Ok(t) }

#[allow(clippy::too_many_arguments)]
fn single(data: &[u8], one: usize, two: usize, four: usize, eight: usize, types: Option<usize>, blocks: usize, version: u32, rest: Vec<u8>, how: usize) -> Result<Kv> {
    let (mut p, mut at) = pool(data, 0, one, two, four, eight)?;
    if eight == 0 && version < 5 { at = at.next_multiple_of(8).min(data.len()); if data.len() < at { bail!("KV3"); } }
    let count = u32::from_le_bytes(cut(&mut p.four, 4)?.try_into()?) as usize;
    let mut tail = &data[at..];
    let before = tail.len();
    let strings = (0..count).map(|_| text(&mut tail)).collect::<Result<Vec<_>>>()?;
    let kinds = match types { Some(n) => { let used = before - tail.len(); cut(&mut tail, n - used)? }, None => { let n = tail.len() - 4; cut(&mut tail, n)? } };
    let mut blobs = vec![];
    if blocks > 0 {
        let lens: Vec<usize> = (0..blocks).map(|i| u32::from_le_bytes(tail[i * 4..i * 4 + 4].try_into().unwrap()) as usize).collect();
        let (method, frame, blob) = (how >> 60, how >> 40 & 0xfffff, how & 0xff_ffff_ffff);
        let mut frames = Cursor { b: tail, at: blocks * 4 + 4 };
        let all = match method {
            1 => { let (mut out, mut q) = (Vec::with_capacity(blob), 0); for l in &lens { let mut left = *l; while left > 0 { let (n, take) = (frames.u16()?, left.min(frame)); let from = out.len(); out.resize(from + take, 0); chained(&rest[q..q + n], &mut out, from, take)?; q += n; left -= take; } } out }
            _ => rest,
        };
        let mut q = 0;
        for l in lens { blobs.push(all.get(q..q + l).context("KV3 blob")?.to_vec()); q += l; }
        blobs.reverse();
    }
    let mut r = Reader { main: p, side: Pool::default(), aside: false, types: kinds, strings, lengths: None, blobs, version };
    let k = r.kind()?; r.value(k)
}

impl<'a> Reader<'a> {
    fn pool(&mut self) -> &mut Pool<'a> { if self.aside { &mut self.side } else { &mut self.main } }
    fn u32(&mut self) -> Result<u32> { Ok(u32::from_le_bytes(cut(&mut self.pool().four, 4)?.try_into()?)) }
    fn eight(&mut self) -> Result<[u8; 8]> { Ok(cut(&mut self.pool().eight, 8)?.try_into()?) }
    /// What the next value is; flags such as "this names a resource" are not needed.
    fn kind(&mut self) -> Result<u8> {
        let t = cut(&mut self.types, 1)?[0];
        if self.version >= 3 { if t & 0x80 != 0 { cut(&mut self.types, 1)?; } Ok(t & 0x3f) } else { if t & 0x80 != 0 { cut(&mut self.types, 1)?; } Ok(t & 0x7f) }
    }
    fn string(&mut self) -> Result<String> { let i = self.u32()? as i32; Ok(if i < 0 { String::new() } else { self.strings.get(i as usize).cloned().unwrap_or_default() }) }
    fn value(&mut self, kind: u8) -> Result<Kv> {
        Ok(match kind {
            1 => Kv::Null,
            2 => Kv::Bool(cut(&mut self.pool().one, 1)?[0] != 0),
            3 => Kv::Int(i64::from_le_bytes(self.eight()?)), 4 => Kv::Uint(u64::from_le_bytes(self.eight()?)), 5 => Kv::Float(f64::from_le_bytes(self.eight()?)),
            6 => Kv::Text(self.string()?),
            7 => Kv::Blob(if self.version < 2 { let n = self.u32()? as usize; cut(&mut self.main.one, n)?.to_vec() } else { self.blobs.pop().unwrap_or_default() }),
            8 => { let n = self.u32()? as usize; let mut l = Vec::with_capacity(n.min(1 << 20)); for _ in 0..n { let k = self.kind()?; l.push(self.value(k)?); } Kv::List(l) }
            9 => {
                let n = match &mut self.lengths { Some(l) => u32::from_le_bytes(cut(l, 4)?.try_into()?), None => self.u32()? };
                let mut m = HashMap::with_capacity((n as usize).min(1 << 16));
                for _ in 0..n { let name = self.string()?; let k = self.kind()?; let v = self.value(k)?; m.insert(name, v); }
                Kv::Map(m)
            }
            10 | 24 | 25 => {
                let n = if kind == 10 { self.u32()? as usize } else { cut(&mut self.pool().one, 1)?[0] as usize };
                let k = self.kind()?;
                let was = self.aside; if kind == 25 { self.aside = true; }
                let mut l = Vec::with_capacity(n.min(1 << 20));
                for _ in 0..n { l.push(self.value(k)?); }
                self.aside = was;
                Kv::List(l)
            }
            11 => Kv::Int(self.u32()? as i32 as i64), 12 => Kv::Uint(self.u32()? as u64),
            13 => Kv::Bool(true), 14 => Kv::Bool(false), 15 => Kv::Int(0), 16 => Kv::Int(1), 17 => Kv::Float(0.0), 18 => Kv::Float(1.0),
            19 => Kv::Float(f32::from_bits(self.u32()?) as f64),
            20 => Kv::Int(i16::from_le_bytes(cut(&mut self.pool().two, 2)?.try_into()?) as i64), 21 => Kv::Uint(u16::from_le_bytes(cut(&mut self.pool().two, 2)?.try_into()?) as u64),
            22 => Kv::Int(cut(&mut self.pool().one, 1)?[0] as i8 as i64), 23 => Kv::Uint(cut(&mut self.pool().one, 1)?[0] as u64),
            26 => Kv::Int(0), 27 => Kv::Int(1),
            k => bail!("KV3 type {k}"),
        })
    }
}
