//! The installed game's files: packages, compiled textures, and resource blocks.
use anyhow::{Context, Result, bail, ensure};
use memmap2::Mmap;
use std::borrow::Cow;
use std::collections::HashMap;
use std::fs::File;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

fn u16_at(b: &[u8], i: usize) -> usize { u16::from_le_bytes([b[i], b[i + 1]]) as usize }
pub fn u32_at(b: &[u8], i: usize) -> usize { u32::from_le_bytes(b[i..i + 4].try_into().unwrap()) as usize }

/// Where Steam says it is installed.
fn steam() -> Option<String> {
    use std::os::windows::process::CommandExt; static AT: OnceLock<Option<String>> = OnceLock::new();
    AT.get_or_init(|| { let o = std::process::Command::new("reg").args(["query", r"HKCU\Software\Valve\Steam", "/v", "SteamPath"]).creation_flags(0x0800_0000).output().ok()?; String::from_utf8_lossy(&o.stdout).lines().find_map(|l| l.split_once("REG_SZ").map(|x| x.1.trim().to_string())).filter(|p| !p.is_empty()) }).clone()
}
/// The `game` folder of the installed CS2. CS2_PATH overrides the lookup.
pub fn find_game() -> Result<PathBuf> {
    let app = Path::new("steamapps/common/Counter-Strike Global Offensive/game");
    let mut places: Vec<PathBuf> = std::env::var_os("CS2_PATH").map(PathBuf::from).into_iter().collect();
    for steam in std::env::var("STEAM_PATH").ok().into_iter().chain(steam()).chain(["C:/Program Files (x86)/Steam".into(), "C:/Program Files/Steam".into()]) {
        let Ok(text) = std::fs::read_to_string(Path::new(&steam).join("steamapps/libraryfolders.vdf")) else { continue };
        for l in text.lines() { let mut q = l.split('"').skip(1).step_by(2); if q.next() == Some("path") { if let Some(p) = q.next() { places.push(Path::new(&p.replace("\\\\", "\\")).join(app)); } } }
    }
    places.into_iter().find(|d| d.join("csgo/pak01_dir.vpk").is_file()).context(tr!("The CS2 folder was not found. Set CS2_PATH to its \"game\" folder.", "CS2 설치 폴더를 찾지 못했습니다. CS2_PATH에 game 폴더 경로를 지정하세요."))
}

/// Changes whenever Steam updates the game, so converted assets can be redone.
pub fn game_version(game: &Path) -> String {
    std::fs::read_to_string(game.join("csgo/steam.inf")).ok().and_then(|t| t.lines().find_map(|l| l.trim().strip_prefix("ClientVersion=").map(|v| v.trim().to_string()))).unwrap_or_else(|| "0".into())
}

pub struct Entry { archive: u16, offset: u32, length: u32, preload: (u32, u16) }

pub struct Vpk { file: PathBuf, tree: Mmap, data: usize, pub entries: HashMap<String, Entry>, parts: HashMap<u16, OnceLock<Option<Mmap>>> }


impl Vpk {
    pub fn open(file: &Path) -> Result<Vpk> {
        let t = unsafe { Mmap::map(&File::open(file).with_context(|| file.display().to_string())?)? };
        ensure!(t.len() > 28 && u32_at(&t, 0) == 0x55aa1234, "Not a VPK: {}", file.display());
        let head = if u32_at(&t, 4) == 2 { 28 } else { 12 };
        let (mut p, mut entries, mut parts) = (head, HashMap::new(), HashMap::new());
        let text = |p: &mut usize| { let n = t[*p..].iter().position(|c| *c == 0).unwrap_or(0); let s = String::from_utf8_lossy(&t[*p..*p + n]).into_owned(); *p += n + 1; s };
        loop {
            let ext = text(&mut p); if ext.is_empty() { break; }
            loop {
                let dir = text(&mut p); if dir.is_empty() { break; }
                loop {
                    let name = text(&mut p); if name.is_empty() { break; }
                    let (pre, archive) = (u16_at(&t, p + 4) as u16, u16_at(&t, p + 6) as u16);
                    let e = Entry { archive, offset: u32_at(&t, p + 8) as u32, length: u32_at(&t, p + 12) as u32, preload: (p as u32 + 18, pre) };
                    p += 18 + pre as usize;
                    parts.entry(archive).or_insert_with(OnceLock::new);
                    let full = format!("{}{name}{}", if dir == " " { String::new() } else { format!("{dir}/") }, if ext == " " { String::new() } else { format!(".{ext}") });
                    entries.insert(full, e);
                }
            }
        }
        Ok(Vpk { file: file.into(), data: head + u32_at(&t, 8), tree: t, entries, parts })
    }

    pub fn read(&self, name: &str) -> Option<Cow<'_, [u8]>> {
        let e = self.entries.get(name)?;
        let pre = &self.tree[e.preload.0 as usize..][..e.preload.1 as usize];
        let body: &[u8] = if e.length == 0 { &[] } else if e.archive == 0x7fff { self.tree.get(self.data + e.offset as usize..)?.get(..e.length as usize)? } else {
            let part = self.parts[&e.archive].get_or_init(|| { let f = self.file.to_string_lossy().replace("_dir.vpk", &format!("_{:03}.vpk", e.archive)); File::open(f).ok().and_then(|f| unsafe { Mmap::map(&f) }.ok()) }).as_ref()?;
            part.get(e.offset as usize..)?.get(..e.length as usize)?
        };
        Some(if pre.is_empty() { Cow::Borrowed(body) } else { Cow::Owned([pre, body].concat()) })
    }
}

/// Looks a file up in the map package first, then in the shared game packages.
pub struct GameFiles { pub game: PathBuf, pub packs: Vec<Vpk>, textures: OnceLock<HashMap<String, String>> }

impl GameFiles {
    pub fn open(game: &Path, extra: &[PathBuf]) -> Result<GameFiles> {
        let packs = extra.iter().cloned().chain([game.join("csgo/pak01_dir.vpk"), game.join("core/pak01_dir.vpk")]).filter(|f| f.is_file()).map(|f| Vpk::open(&f)).collect::<Result<_>>()?;
        Ok(GameFiles { game: game.into(), packs, textures: OnceLock::new() })
    }
    pub fn has(&self, name: &str) -> bool { self.packs.iter().any(|p| p.entries.contains_key(name)) }
    pub fn read(&self, name: &str) -> Option<Cow<'_, [u8]>> { self.packs.iter().find_map(|p| p.read(name)) }
    pub fn names(&self) -> impl Iterator<Item = &String> { self.packs.iter().flat_map(|p| p.entries.keys()) }
    /// Full path of a texture known only by name. Compiled texture names end in a hash, so they are unique.
    pub fn locate(&self, name: &str) -> Option<&str> {
        self.textures.get_or_init(|| {
            let mut m = HashMap::new();
            for k in self.names() { if let Some(n) = k.strip_suffix(".vtex_c") { m.entry(n.rsplit('/').next().unwrap_or(n).to_string()).or_insert_with(|| k.clone()); } }
            m
        }).get(name).map(|s| s.as_str())
    }
}

/// The parts of a compiled resource by name: DATA, MBUF, VBIB and so on, with their place in the file.
pub fn blocks(b: &[u8]) -> Vec<([u8; 4], usize, usize)> {
    if b.len() < 16 { return vec![]; }
    let at = 8 + u32_at(b, 8);
    (0..u32_at(b, 12)).map(|i| at + i * 12).filter(|&p| p + 12 <= b.len()).map(|p| (b[p..p + 4].try_into().unwrap(), p + 4 + u32_at(b, p + 4), u32_at(b, p + 8))).collect()
}
pub fn block<'a>(b: &'a [u8], name: &[u8; 4]) -> Option<&'a [u8]> { let (_, at, n) = blocks(b).into_iter().find(|x| &x.0 == name)?; b.get(at..at + n) }

/// A compiled texture. Its levels are unpacked one at a time, never re-encoded: the graphics card gets the blocks the game uses.
pub struct Texture<'a> { pub format: &'static str, pub width: usize, pub height: usize, pub depth: usize, pub mips: usize, pub cube: bool, pub average: [f32; 3], block: usize, pixel: usize, layers: usize, packed: Option<Vec<usize>>, places: Vec<usize>, all: &'a [u8] }

impl<'a> Texture<'a> {
    pub fn read(b: &'a [u8]) -> Result<Texture<'a>> {
        let (_, d, _) = blocks(b).into_iter().find(|x| &x.0 == b"DATA").context("texture without a DATA block")?;
        ensure!(b.len() > d + 40, "texture cut short");
        let (cube, width, height, depth, code, mips) = (u16_at(b, d + 2) & 0x10 != 0, u16_at(b, d + 20), u16_at(b, d + 22), u16_at(b, d + 24), b[d + 26], b[d + 27] as usize);
        let (format, block, pixel) = match code { 1 => ("bc1", 8, 0), 2 => ("bc3", 16, 0), 4 => ("rgba8", 0, 4), 10 => ("rgba16f", 0, 8), 19 => ("bc6h", 16, 0), 20 => ("bc7", 16, 0), 21 => ("bc5", 16, 0), 27 => ("bc4", 8, 0), 28 => ("bgra8", 0, 4), 33 => ("r8", 0, 1), c => bail!("texture format {c} is not supported") };
        let (mut packed, mut x) = (None, d + 32 + u32_at(b, d + 32));
        for _ in 0..u32_at(b, d + 36) {
            if u32_at(b, x) == 4 { let body = x + 4 + u32_at(b, x + 4); let list = body + 4 + u32_at(b, body + 4); if u32_at(b, body) != 0 { packed = Some((0..u32_at(b, body + 8)).map(|k| u32_at(b, list + 4 * k)).collect::<Vec<_>>()); } } // compressed sizes
            x += 12;
        }
        let average = [0, 1, 2].map(|k| f32::from_le_bytes(b[d + 4 + 4 * k..d + 8 + 4 * k].try_into().unwrap()));
        let mut t = Texture { format, width, height, depth, mips, cube, average, block, pixel, layers: if cube { 6 } else { 1 } * depth.max(1), packed, places: vec![0; mips], all: b };
        let mut at = u32_at(b, 0);
        for i in (0..mips).rev() { t.places[i] = at; at += t.stored(i); } // smallest first
        Ok(t)
    }
    pub fn size(&self, i: usize) -> usize { let (w, h) = ((self.width >> i).max(1), (self.height >> i).max(1)); self.layers * if self.block > 0 { w.div_ceil(4) * h.div_ceil(4) * self.block } else { w * h * self.pixel } }
    fn stored(&self, i: usize) -> usize { self.packed.as_ref().and_then(|p| p.get(i).copied()).unwrap_or_else(|| self.size(i)) }
    pub fn mip(&self, i: usize) -> Result<Cow<'a, [u8]>> {
        let (raw, stored) = (self.size(i), self.stored(i));
        let src = self.all.get(self.places[i]..self.places[i] + stored).context("texture cut short")?;
        if stored >= raw { return Ok(Cow::Borrowed(&src[..raw])); }
        let mut out = vec![0; raw];
        let n = lz4_flex::block::decompress_into(src, &mut out)?;
        ensure!(n == raw, "LZ4: got {n} of {raw} bytes");
        Ok(Cow::Owned(out))
    }
}

/// MurmurHash64B, which the game uses to name resources in demos.
pub fn resource_hash(name: &str) -> u64 {
    const M: u32 = 0x5bd1e995;
    let (s, mix) = (name.to_lowercase(), |k: u32| { let k = k.wrapping_mul(M); (k ^ (k >> 24)).wrapping_mul(M) });
    let (mut b, mut h1, mut h2) = (s.as_bytes(), 0xedabcdefu32 ^ s.len() as u32, 0u32);
    let word = |b: &[u8]| u32::from_le_bytes(b[..4].try_into().unwrap());
    while b.len() >= 8 { h1 = h1.wrapping_mul(M) ^ mix(word(b)); h2 = h2.wrapping_mul(M) ^ mix(word(&b[4..])); b = &b[8..]; }
    if b.len() >= 4 { h1 = h1.wrapping_mul(M) ^ mix(word(b)); b = &b[4..]; }
    if !b.is_empty() { for (i, c) in b.iter().enumerate() { h2 ^= (*c as u32) << (8 * i); } h2 = h2.wrapping_mul(M); }
    h1 = (h1 ^ (h2 >> 18)).wrapping_mul(M); h2 = (h2 ^ (h1 >> 22)).wrapping_mul(M); h1 = (h1 ^ (h2 >> 17)).wrapping_mul(M); h2 = (h2 ^ (h1 >> 19)).wrapping_mul(M);
    (h1 as u64) << 32 | h2 as u64
}
