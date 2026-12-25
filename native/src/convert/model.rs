//! Compiled models: their meshes as vertices and triangles, and what they are drawn with.
use crate::files::{GameFiles, blocks};
use crate::kv3::{self, Kv};
use anyhow::{Context, Result, bail, ensure};
use glam::{Mat4, Vec2, Vec3, Vec4, vec3};
use std::borrow::Cow;
use std::ops::Range;
use std::sync::Arc;

/// One kind of number every vertex of a buffer has: its name, its own number, and how and where it is stored.
#[derive(Clone, Debug)]
pub struct Field { pub name: String, pub index: usize, pub tells: String, pub format: u32, pub offset: usize }
pub struct Vertices { pub count: usize, pub stride: usize, pub fields: Vec<Field>, pub data: Vec<u8> }
pub struct Draw { pub material: String, pub first: usize, pub count: usize, pub base: usize, pub vertices: usize, pub buffers: Vec<usize>, pub index: usize, pub squeezed: bool, pub tint: Vec3 }
pub struct Mesh { pub name: String, pub number: usize, pub vertices: Vec<Vertices>, pub indices: Vec<Vec<u32>>, pub draws: Vec<Draw>, pub info: Kv }

fn put(b: &Kv, raw: &[u8], corners: bool) -> Result<Vec<u8>> {
    let (n, size) = (b["m_nElementCount"].i() as usize, b["m_nElementSizeInBytes"].i() as usize);
    let raw: Cow<[u8]> = if b["m_bCompressedZSTD"].f() != 0.0 { Cow::Owned(zstd::stream::decode_all(raw)?) } else { Cow::Borrowed(raw) };
    if b["m_bMeshoptCompressed"].f() == 0.0 { return Ok(raw.get(..n * size).context("buffer cut short")?.to_vec()); }
    let mut out = vec![0u8; n * size];
    let r = unsafe {
        if !corners { meshopt::ffi::meshopt_decodeVertexBuffer(out.as_mut_ptr() as *mut _, n, size, raw.as_ptr(), raw.len()) }
        else if b["m_bMeshoptIndexSequence"].f() != 0.0 { meshopt::ffi::meshopt_decodeIndexSequence(out.as_mut_ptr() as *mut _, n, size, raw.as_ptr(), raw.len()) }
        else { meshopt::ffi::meshopt_decodeIndexBuffer(out.as_mut_ptr() as *mut _, n, size, raw.as_ptr(), raw.len()) }
    };
    ensure!(r == 0, "a buffer could not be unpacked: {r}");
    Ok(out)
}
fn wide(b: &[u8], size: usize) -> Vec<u32> { if size == 2 { b.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]]) as u32).collect() } else { b.chunks_exact(4).map(|c| u32::from_le_bytes(c.try_into().unwrap())).collect() } }

/// Buffers the older way: one block that describes and holds them all.
fn older(b: &[u8]) -> Result<(Vec<Vertices>, Vec<Vec<u32>>)> {
    let u = |i: usize| b.get(i..i + 4).map(|c| u32::from_le_bytes(c.try_into().unwrap()) as usize).context("buffer table cut short");
    let (mut vs, mut is) = (vec![], vec![]);
    for (table, count, vertex) in [(u(0)?, u(4)?, true), (8 + u(8)?, u(12)?, false)] {
        for k in 0..count {
            let at = table + k * 24;
            let (n, size, fields_at, fields_n, data_at, len) = (u(at)?, u(at + 4)?, at + 8 + u(at + 8)?, u(at + 12)?, at + 16 + u(at + 16)?, u(at + 20)?);
            // The highest bits of the size say how the buffer is packed.
            let (zst, size) = (size & 0x800_0000 != 0, size & 0x3ff_ffff);
            ensure!(n < 1 << 28 && size <= 256, "a buffer of {n} times {size} bytes");
            let raw = b.get(data_at..data_at + len).context("buffer cut short")?;
            let raw: Cow<[u8]> = if zst { Cow::Owned(zstd::stream::decode_all(raw)?) } else { Cow::Borrowed(raw) };
            let data = if raw.len() == n * size { raw.to_vec() } else {
                let mut out = vec![0u8; n * size];
                let r = unsafe { if vertex { meshopt::ffi::meshopt_decodeVertexBuffer(out.as_mut_ptr() as *mut _, n, size, raw.as_ptr(), raw.len()) } else { meshopt::ffi::meshopt_decodeIndexBuffer(out.as_mut_ptr() as *mut _, n, size, raw.as_ptr(), raw.len()) } };
                ensure!(r == 0, "a buffer could not be unpacked: {r}"); out
            };
            if vertex {
                let fields = (0..fields_n).map(|f| { let a = fields_at + f * 56; let name = &b[a..a + 32]; Ok(Field { name: String::from_utf8_lossy(&name[..name.iter().position(|c| *c == 0).unwrap_or(32)]).to_uppercase(), index: u(a + 32)?, format: u(a + 36)? as u32, offset: u(a + 40)?, tells: String::new() }) }).collect::<Result<_>>()?;
                vs.push(Vertices { count: n, stride: size, fields, data });
            } else { is.push(wide(&data, size)); }
        }
    }
    Ok((vs, is))
}

fn draws(info: &Kv) -> Vec<Draw> {
    info["m_sceneObjects"].list().iter().flat_map(|o| o["m_drawCalls"].list()).filter(|d| matches!(d["m_nPrimitiveType"].text(), "RENDER_PRIM_TRIANGLES" | "") || d["m_nPrimitiveType"].i() == 5).map(|d| {
        let c = d["m_vTintColor"].floats();
        Draw { material: d["m_material"].text().into(), first: d["m_nStartIndex"].i() as usize, count: d["m_nIndexCount"].i() as usize, base: d["m_nBaseVertex"].i() as usize, vertices: d["m_nVertexCount"].i() as usize, index: d["m_indexBuffer"]["m_hBuffer"].i() as usize,
            buffers: d["m_vertexBuffers"].list().iter().map(|b| b["m_hBuffer"].i() as usize).collect(), squeezed: d["m_bUseCompressedNormalTangent"].f() != 0.0 || d["m_nFlags"].text().contains("COMPRESSED_NORMAL"), tint: if c.len() > 2 { vec3(c[0], c[1], c[2]) } else { Vec3::ONE } }
    }).collect()
}

/// A model with the meshes of its finest level.
pub struct Model { pub name: String, pub data: Kv, pub meshes: Vec<Arc<Mesh>>, /// How its bones stand when it does nothing: the first picture of its first movement, for models that bring some along.
    pub stands: Vec<Mat4>, /// What a skin puts in the place of the usual materials.
    pub skins: Vec<(String, Vec<String>)> }

impl Mesh {
    /// The triangles of one draw call and the stretch of vertices they use.
    pub fn corners(&self, d: &Draw) -> Result<(&[u32], Range<usize>)> {
        let l = self.indices.get(d.index).and_then(|i| i.get(d.first..d.first + d.count)).context("indices cut short")?;
        let (a, b) = l.iter().fold((u32::MAX, 0), |(a, b), i| (a.min(*i), b.max(*i)));
        Ok((l, if l.is_empty() { 0..0 } else { a as usize + d.base..b as usize + d.base + 1 }))
    }
    pub fn find(&self, d: &Draw, name: &str, index: usize) -> Option<(&Vertices, &Field)> { d.buffers.iter().find_map(|b| { let v = self.vertices.get(*b)?; Some((v, v.field(name, index)?)) }) }
}

impl Model {
    /// Only the finest level is read. `all` takes every group of meshes; otherwise only those that are seen at first.
    pub fn read(files: &GameFiles, name: &str, all: bool) -> Result<Model> {
        let file = files.read(&format!("{name}_c")).with_context(|| format!("no model {name}"))?;
        let b: &[u8] = &file; let bl = blocks(b);
        let find = |n: &[u8; 4]| bl.iter().find(|x| &x.0 == n).map(|x| &b[x.1..x.1 + x.2]);
        let data = kv3::parse(find(b"DATA").context("no DATA")?).with_context(|| name.to_string())?;
        let (lods, groups, usual) = (data["m_refLODGroupMasks"].list(), data["m_refMeshGroupMasks"].list(), data["m_nDefaultMeshGroupMask"].i() as u64);
        let wanted = |i: usize| lods.get(i).is_none_or(|m| m.i() & 1 != 0) && (all || groups.get(i).is_none_or(|m| m.i() as u64 & usual != 0));
        let mut meshes = vec![];
        if let Some(c) = find(b"CTRL").map(kv3::parse).transpose()? {
            for m in c["embedded_meshes"].list() {
                let number = m["m_nMeshIndex"].number().or(m["mesh_index"].number()).unwrap_or(0.0) as usize;
                if !wanted(number) { continue; }
                let name = m["m_Name"].text().to_string(); let name = if name.is_empty() { m["name"].text().into() } else { name };
                let block = |k: &Kv| -> Result<&[u8]> { let x = bl.get(k.i() as usize).context("no such block")?; Ok(&b[x.1..x.1 + x.2]) };
                let info = kv3::parse(block(if m["m_nDataBlock"].some() { &m["m_nDataBlock"] } else { &m["data_block"] })?)?;
                let old = m["m_nVBIBBlock"].number().or(m["vbib_block"].number()).filter(|n| *n >= 0.0);
                let (vertices, indices) = if let Some(o) = old { older(block(&Kv::Int(o as i64))?)? } else {
                    let v = m["m_vertexBuffers"].list().iter().map(|x| Ok(Vertices { count: x["m_nElementCount"].i() as usize, stride: x["m_nElementSizeInBytes"].i() as usize, data: put(x, block(&x["m_nBlockIndex"])?, false)?,
                        fields: x["m_inputLayoutFields"].list().iter().map(|f| Field { name: f["m_pSemanticName"].text().to_uppercase(), index: f["m_nSemanticIndex"].i() as usize, tells: f["m_szShaderSemantic"].text().into(), format: f["m_Format"].i() as u32, offset: f["m_nOffset"].i() as usize }).collect() })).collect::<Result<_>>()?;
                    (v, m["m_indexBuffers"].list().iter().map(|x| Ok(wide(&put(x, block(&x["m_nBlockIndex"])?, true)?, x["m_nElementSizeInBytes"].i() as usize))).collect::<Result<_>>()?)
                };
                meshes.push(Arc::new(Mesh { name, number, draws: draws(&info), info, vertices, indices }));
            }
        }
        for (i, r) in data["m_refMeshes"].list().iter().enumerate().filter(|(i, r)| !r.text().is_empty() && wanted(*i)) {
            let Some(f) = files.read(&format!("{}_c", r.text())) else { continue };
            let bl = blocks(&f); let part = |n: &[u8; 4]| bl.iter().find(|x| &x.0 == n).map(|x| &f[x.1..x.1 + x.2]);
            let info = kv3::parse(part(b"DATA").context("mesh without DATA")?)?;
            let (vertices, indices) = older(part(b"VBIB").context("mesh without buffers")?)?;
            meshes.push(Arc::new(Mesh { name: r.text().rsplit('/').next().unwrap_or("").trim_end_matches(".vmesh").into(), number: i, draws: draws(&info), info, vertices, indices }));
        }
        let skins = data["m_materialGroups"].list().iter().map(|g| (g["m_name"].text().to_string(), g["m_materials"].list().iter().map(|m| m.text().to_string()).collect())).collect();
        let stands = find(b"ANIM").zip(find(b"AGRP")).and_then(|(a, g)| stands(&kv3::parse(a).ok()?, &kv3::parse(g).ok()?, &data["m_modelSkeleton"])).unwrap_or_default();
        Ok(Model { name: name.into(), meshes, skins, data, stands })
    }

    /// The material a skin uses in place of another.
    pub fn material<'a>(&'a self, skin: &str, usual: &'a str) -> &'a str {
        let (Some(first), Some(s)) = (self.skins.first(), self.skins.iter().find(|s| s.0 == skin)) else { return usual };
        first.1.iter().position(|m| m == usual).and_then(|i| s.1.get(i)).map_or(usual, |s| s)
    }
}

fn half(b: &[u8]) -> f32 { half::f16::from_le_bytes([b[0], b[1]]).to_f32() }
impl Vertices {
    fn some(&self, r: &Range<usize>) -> std::slice::ChunksExact<'_, u8> { self.data[(r.start * self.stride).min(self.data.len())..(r.end * self.stride).min(self.data.len())].chunks_exact(self.stride) }
    /// Numbers of one field for some of the vertices, four each, and how many of the four are real.
    pub fn floats(&self, f: &Field, r: &Range<usize>) -> Result<(Vec<[f32; 4]>, usize)> {
        let s = |b: &[u8], i: usize| i16::from_le_bytes([b[i * 2], b[i * 2 + 1]]); let u = |b: &[u8], i: usize| u16::from_le_bytes([b[i * 2], b[i * 2 + 1]]); let g = |b: &[u8], i: usize| f32::from_le_bytes(b[i * 4..i * 4 + 4].try_into().unwrap());
        let (n, size): (usize, usize) = match f.format { 2 => (4, 16), 6 => (3, 12), 16 => (2, 8), 41 => (1, 4), 10 | 11 | 12 | 13 | 14 => (4, 8), 34 | 35 | 36 | 37 | 38 => (2, 4), 28 | 29 | 30 | 31 | 32 => (4, 4), x => bail!("vertex format {x} of {} {}", f.name, f.index) };
        ensure!(f.offset + size <= self.stride, "a field outside of its vertex");
        Ok((self.some(r).map(|v| {
            let b = &v[f.offset..f.offset + size]; let mut o = [0.0f32; 4];
            for (i, x) in o.iter_mut().enumerate().take(n) { *x = match f.format { 2 | 6 | 16 | 41 => g(b, i), 10 | 34 => half(&b[i * 2..]), 11 | 35 => u(b, i) as f32 / 65535.0, 12 | 36 => u(b, i) as f32, 13 | 37 => (s(b, i) as f32 / 32767.0).max(-1.0), 14 | 38 => s(b, i) as f32, 28 | 29 => b[i] as f32 / 255.0, 30 => b[i] as f32, 31 => (b[i] as i8 as f32 / 127.0).max(-1.0), _ => b[i] as i8 as f32 }; }
            o
        }).collect(), n))
    }
    pub fn field(&self, name: &str, index: usize) -> Option<&Field> { self.fields.iter().find(|f| f.name == name && f.index == index) }
    /// Direction and side of every vertex: 32 bits hold both.
    pub fn frames(&self, f: &Field, squeezed: bool, r: &Range<usize>) -> Result<(Vec<Vec3>, Option<Vec<Vec4>>)> {
        if f.format == 42 { return Ok(self.some(r).map(|v| frame(u32::from_le_bytes(v[f.offset..f.offset + 4].try_into().unwrap()))).unzip::<Vec3, Vec4, Vec<_>, Vec<_>>()).map(|(n, t)| (n, Some(t))); }
        if squeezed && matches!(f.format, 28 | 30) { return Ok(self.some(r).map(|v| older_frame(&v[f.offset..f.offset + 4])).unzip::<Vec3, Vec4, Vec<_>, Vec<_>>()).map(|(n, t)| (n, Some(t))); }
        Ok((self.floats(f, r)?.0.into_iter().map(|v| vec3(v[0], v[1], v[2])).collect(), None))
    }
}

/// An octahedron unfolded into a square holds the direction, an angle around it the side.
fn frame(p: u32) -> (Vec3, Vec4) {
    let (sign, turn, x, y) = (p & 1, (p >> 1 & 0x7ff) as f32 / 2047.0 * std::f32::consts::TAU, (p >> 12 & 0x3ff) as f32 / 1023.0 * 2.0 - 1.0, (p >> 22) as f32 / 1023.0 * 2.0 - 1.0);
    let z = 1.0 - x.abs() - y.abs(); let over = (-z).clamp(0.0, 1.0);
    let n = vec3(x + if x >= 0.0 { -over } else { over }, y + if y >= 0.0 { -over } else { over }, z).normalize();
    let s = if n.z >= 0.0 { 1.0 } else { -1.0 }; let r = 1.0 / (s + n.z);
    let t = vec3(1.0 - s * n.x * n.x * r, -s * n.x * n.y * r, -s * n.x);
    let (sin, cos) = turn.sin_cos();
    (n, (t * cos + n.cross(t) * sin).extend(if sign == 0 { -1.0 } else { 1.0 }))
}
/// The same in four bytes, as older models have it.
fn older_frame(b: &[u8]) -> (Vec3, Vec4) {
    let open = |x: u8, y: u8| {
        let fold = |v: f32| { let neg = (v < 0.0) as i32 as f32; (v * (1.0 - 2.0 * neg) - neg, neg) };
        let ((x, zs), (y, ts)) = (fold(x as f32 - 128.0), fold(y as f32 - 128.0));
        let ((x, xs), (y, ys)) = (fold(x - 64.0), fold(y - 64.0));
        let v = Vec2::new(x / 63.0, y / 63.0); let n = vec3(v.x, v.y, 1.0 - v.x - v.y).normalize();
        (vec3(n.x * (1.0 - 2.0 * xs), n.y * (1.0 - 2.0 * ys), n.z * (1.0 - 2.0 * zs)), 1.0 - 2.0 * ts)
    };
    let ((n, _), (t, s)) = (open(b[0], b[1]), open(b[2], b[3]));
    (n, t.extend(s))
}

/// Rows of three times four numbers, as the game writes places.
/// Three numbers of 16 bits: the smaller parts of a turn, and which one was left out.
fn small_turn(b: &[u8]) -> glam::Quat {
    let c = std::f32::consts::FRAC_1_SQRT_2 / 16384.0; let part = |i: usize| { let n = b[i] as i32 + ((b[i + 1] as i32 & 63) << 8); if b[i + 1] & 64 == 0 { (n - 16384) as f32 * c } else { n as f32 * c } };
    let (x, y, z) = (part(0), part(2), part(4)); let w = (1.0 - x * x - y * y - z * z).max(0.0).sqrt() * if b[5] & 128 != 0 { -1.0 } else { 1.0 };
    match (b[1] & 128 != 0, b[3] & 128 != 0) { (true, true) => glam::Quat::from_xyzw(y, z, w, x), (true, false) => glam::Quat::from_xyzw(z, w, x, y), (false, true) => glam::Quat::from_xyzw(w, x, y, z), _ => glam::Quat::from_xyzw(x, y, z, w) }
}
/// The first picture of the first movement, bone by bone, each within its parent.
fn stands(anim: &Kv, group: &Kv, skeleton: &Kv) -> Option<Vec<Mat4>> {
    let names = skeleton["m_boneName"].list(); let mut at: Vec<(glam::Quat, glam::Vec3)> = (0..names.len()).map(|i| Some((glam::Quat::from_slice(skeleton["m_boneRotParent"][i].floats().get(..4)?), glam::Vec3::from_slice(skeleton["m_bonePosParent"][i].floats().get(..3)?)))).collect::<Option<_>>()?;
    let first = &anim["m_animArray"][0]; if !first.some() || first["m_flags"]["m_bDelta"].f() != 0.0 { return None; } let block = &first["m_pData"]["m_frameblockArray"][0]; if block["m_nStartFrame"].i() != 0 { return None; }
    for s in block["m_segmentIndexArray"].list() {
        let s = &anim["m_segmentArray"][s.i() as usize]; let c = s["m_container"].blob(); if c.len() < 8 { continue; } let u = |i: usize| u16::from_le_bytes([c[i], c[i + 1]]) as usize;
        let (kind, n) = (anim["m_decoderArray"][u(0)]["m_szName"].text(), u(4)); let channel = &group["m_decodeKey"]["m_dataChannelArray"][s["m_nLocalChannel"].i() as usize]; let what = channel["m_szVariableName"].text(); if what != "Position" && what != "Angle" { continue; }
        let wide = match kind { "CCompressedStaticVector3" | "CCompressedAnimVector3" | "CCompressedStaticQuaternion" | "CCompressedAnimQuaternion" => 6, "CCompressedStaticFullVector3" | "CCompressedFullVector3" => 12, "CCompressedFullQuaternion" => 16, _ => return None }; let from = 8 + n * 2; if c.len() < from + n * wide { return None; }
        for i in 0..n {
            let Some(k) = channel["m_nElementIndexArray"].list().iter().position(|e| e.i() as usize == u(8 + i * 2)) else { continue }; let bone = channel["m_szElementNameArray"][k].text(); let Some(j) = names.iter().position(|x| x.text().eq_ignore_ascii_case(bone)) else { continue };
            let d = &c[from + i * wide..from + (i + 1) * wide]; let f = |k: usize| f32::from_le_bytes(d[k * 4..k * 4 + 4].try_into().unwrap()); let h = |k: usize| half::f16::from_le_bytes([d[k * 2], d[k * 2 + 1]]).to_f32();
            match (what, wide) { ("Position", 6) => at[j].1 = glam::vec3(h(0), h(1), h(2)), ("Position", _) => at[j].1 = glam::vec3(f(0), f(1), f(2)), (_, 6) => at[j].0 = small_turn(d), _ => at[j].0 = glam::Quat::from_xyzw(f(0), f(1), f(2), f(3)) }
        }
    }
    Some(at.into_iter().map(|(q, t)| Mat4::from_rotation_translation(q.normalize(), t)).collect())
}
impl Model {
    /// How the whole thing is turned by the way its bones stand: some doors lie flat or stand open in their corners alone. What flies through the map from its first picture on stays where it is.
    pub fn rest(&self) -> Mat4 { if self.stands.is_empty() { return Mat4::IDENTITY; } self.puts().first().map(|p| p.1).filter(|m| m.w_axis.truncate().length() < 100.0).unwrap_or(Mat4::IDENTITY) }
    /// Where the bones put what hangs on them, when nothing moves: for each bone that a mesh was fitted to, from the places its corners are written down at to where they belong.
    pub fn puts(&self) -> Vec<(String, Mat4)> {
        let s = &self.data["m_modelSkeleton"]; let names = s["m_boneName"].list(); let mut all: Vec<Mat4> = vec![];
        for i in 0..names.len() { let (p, t, r) = (s["m_nParent"][i].i(), s["m_bonePosParent"][i].floats(), s["m_boneRotParent"][i].floats()); if t.len() < 3 || r.len() < 4 { return vec![]; } let own = self.stands.get(i).copied().unwrap_or_else(|| Mat4::from_rotation_translation(glam::Quat::from_slice(&r).normalize(), glam::Vec3::from_slice(&t))); let m = usize::try_from(p).ok().and_then(|p| all.get(p)).map_or(own, |p| *p * own); all.push(m); }
        let mut out = vec![];
        for mesh in &self.meshes {
            // A mesh that says nothing of bones is written down as it stands.
            if mesh.vertices.iter().all(|v| v.field("BLENDINDICES", 0).is_none()) { continue; }
            for b in mesh.info["m_skeleton"]["m_bones"].list() { let n = b["m_boneName"].text(); if let Some(i) = names.iter().position(|x| x.text().eq_ignore_ascii_case(n)) { out.push((n.to_string(), all[i] * matrix(&b["m_invBindPose"].floats()))); } }
        }
        out
    }
}
pub fn matrix(v: &[f32]) -> Mat4 { if v.len() < 12 { return Mat4::IDENTITY; } Mat4::from_cols_array(&[v[0], v[4], v[8], 0.0, v[1], v[5], v[9], 0.0, v[2], v[6], v[10], 0.0, v[3], v[7], v[11], 1.0]) }
