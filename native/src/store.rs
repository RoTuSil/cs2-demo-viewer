//! Reads pictures, models and stickers in the background and hands them to the graphics card a few at a time.
use crate::anim::Bone;
use crate::files::{self, GameFiles, Texture};
use crate::gfx::{self, Picture};
use crate::kv3;
use crate::convert::looks;
use anyhow::{Context, Result};
use memmap2::Mmap;
use serde::Deserialize;
use serde_json::Value;
use std::cell::{Cell, OnceCell, RefCell};
use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::rc::{Rc, Weak};
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};
use std::sync::mpsc::{Receiver, Sender, channel, SyncSender, sync_channel};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

const LOOKS: u32 = looks::FORMAT; // version of the converted single models
const SHARP: f32 = 4.0;

// ---- descriptions --------------------------------------------------------------------------

#[derive(Deserialize, Clone, Debug)]
#[serde(untagged)]
pub enum Ref { Number(i64), Name { name: String, #[serde(default)] srgb: bool } }
#[derive(Deserialize, Clone, Debug)]
pub struct Mat { pub name: String, #[serde(default)] pub tex: HashMap<String, Option<Ref>>, pub tint: [f32; 3], pub roughness: Option<f32>, pub cut: Option<f32>, #[serde(default)] pub two: Value, pub glow: Option<[f32; 3]>, pub clear: Option<f32>, pub liquid: Option<[f32; 3]>, pub bottle: Option<[f32; 6]> }
#[derive(Deserialize, Clone, Debug)]
pub struct MeshInfo { #[serde(default)] pub name: String, #[serde(default)] pub uv2: Value, pub v: [usize; 3], pub i: [usize; 3], pub mat: Mat }
#[derive(Deserialize, Clone, Debug, Default)]
pub struct Attach { #[serde(default)] pub stickers: BTreeMap<String, Vec<[f32; 4]>>, #[serde(default)] pub counter: BTreeMap<String, [f32; 16]>, #[serde(default)] pub charm: Option<[f32; 16]> }
#[derive(Deserialize, Clone, Debug)]
pub struct ModelInfo { #[serde(default)] pub format: u32, #[serde(default)] pub version: String, pub hold: Option<String>, pub clips: Option<String>, pub root: Option<[f32; 16]>, pub bones: Vec<Bone>, #[serde(default)] pub meshes: Vec<MeshInfo>, #[serde(default)] pub view: Vec<MeshInfo>, pub attach: Option<Attach> }

#[derive(Deserialize, Clone, Debug, Default)]
#[serde(default)]
pub struct Paint { pub p: HashMap<String, Value>, pub t: HashMap<String, Value> }
#[derive(Deserialize, Clone, Debug, Default)]
#[serde(default)]
pub struct Kit { pub name: String, pub label: crate::lang::Name, /// From 1, the most common, to 7.
    pub rare: i32, /// Between which wear it exists.
    pub wear: Option<[f32; 2]>, pub legacy: i32, pub shader: String, pub p: HashMap<String, Value>, pub t: HashMap<String, Value>, pub range: HashMap<String, Vec<[f32; 2]>>, pub own: Option<Paint> }
/// A gun, a knife or a pair of gloves with the paints that exist for it.
#[derive(Deserialize, Clone, Debug, Default)]
pub struct Type { pub def: i32, pub name: String, pub label: crate::lang::Name, pub group: String, pub kits: Vec<i32> }
#[derive(Deserialize, Clone, Debug, Default)]
pub struct Agent { pub def: i32, pub label: crate::lang::Name, pub image: String, pub team: u8 }
#[derive(Deserialize, Default)]
pub struct Index { #[serde(default)] pub types: Vec<Type>, #[serde(default)] pub agents: Vec<Agent>, pub kits: HashMap<i32, Kit>, pub inputs: HashMap<String, Paint>, models: HashMap<String, String>, charms: HashMap<String, String>, stickers: HashMap<String, String> }

#[derive(Clone, Debug, Default)]
pub struct Sticker { pub color: String, pub scratches: Option<String>, pub holo: bool, pub metal: bool, pub bias: [f32; 2], pub scrape: f32, pub tint: [f32; 3] }

/// The game's files and everything that was converted from them, for all threads to read.
pub struct Assets { pub home: PathBuf, pub files: GameFiles, pub version: String, pub index: Index, hashes: OnceLock<HashMap<u64, String>>, agents: OnceLock<Vec<String>> }

impl Assets {
    pub fn open(home: &Path) -> Result<Assets> {
        let game = files::find_game()?;
        let index = serde_json::from_slice(&std::fs::read(home.join("cache/skins/index.json")).context(tr!("There is no list of skins", "스킨 목록이 없습니다"))?)?;
        Ok(Assets { home: home.into(), version: files::game_version(&game), files: GameFiles::open(&game, &[])?, index, hashes: OnceLock::new(), agents: OnceLock::new() })
    }

    /// Model path for a resource hash from a CS2 demo, or for an item number ("def-507").
    pub fn path(&self, key: &str) -> Option<String> {
        if let Some(n) = key.strip_prefix("def-") { return self.index.models.get(n).cloned(); }
        if let Some(name) = key.strip_prefix("agent-") {
            // CS:GO names agents by file. Most still exist; for the others the nearest relative stands in.
            let all = self.agents.get_or_init(|| self.files.names().filter(|n| (n.starts_with("agents/models/ctm_") || n.starts_with("agents/models/tm_")) && n.ends_with(".vmdl_c")).map(|n| n[..n.len() - 2].into()).collect());
            let family = name.split("_var").next().unwrap_or(name);
            let find = |n: &str| all.iter().find(|f| f.ends_with(&format!("/{n}.vmdl"))).cloned();
            return find(name).or_else(|| find(family)).or_else(|| all.iter().find(|f| f.contains(&format!("/{family}/"))).cloned());
        }
        if let Some(n) = key.strip_prefix("shell-") { let f = format!("weapons/models/shared/shells/{}/{n}_casing.vmdl", if ["mag7", "nova", "xm1014"].iter().any(|k| n.contains(k)) { "shotgun" } else { n }); return self.files.has(&format!("{f}_c")).then_some(f); }
        if let Some(n) = key.strip_prefix("charm-") { return self.index.charms.get(n).cloned(); }
        if key.starts_with("counter") { return Some(format!("weapons/models/shared/stattrak/stattrak_module{}.vmdl", if key == "counter" { "" } else { "_knife" })); }
        let all = self.hashes.get_or_init(|| self.files.names().filter(|n| n.ends_with(".vmdl_c") && ["agents/", "characters/", "weapons/"].iter().any(|p| n.starts_with(p))).map(|n| (files::resource_hash(&n[..n.len() - 2]), n[..n.len() - 2].to_string())).collect());
        let file = all.get(&key.parse().ok()?)?;
        // Agents moved to another folder and got new meshes. Demos from before that name the old place.
        let moved = file.strip_prefix("characters/models/").map(|f| format!("agents/models/{f}")).filter(|m| self.files.has(&format!("{m}_c")));
        Some(moved.unwrap_or_else(|| file.clone()))
    }

    fn look_dir(&self, model: &str) -> PathBuf { self.home.join("cache/looks").join(model.trim_end_matches(".vmdl").replace('/', "~")) }
    fn look(&self, model: &str) -> Option<(ModelInfo, Vec<u8>)> {
        let d = self.look_dir(model);
        let j: ModelInfo = serde_json::from_slice(&std::fs::read(d.join("model.json")).ok()?).ok()?;
        if j.format != LOOKS || j.version != self.version { return None; }
        Some((j, std::fs::read(d.join("model.bin")).ok()?))
    }

    fn sticker(&self, id: i32) -> Option<Sticker> {
        let b = self.files.read(&format!("stickers/{}.vmat_c", self.index.stickers.get(&id.to_string())?))?;
        let m = kv3::parse(files::block(&b, b"DATA")?).ok()?;
        let of = |list: &str, k: &str| m[list].list().iter().find(|x| x["m_name"].text() == k).cloned().unwrap_or_default();
        let tex = |k: &str| Some(of("m_textureParams", k)["m_pValue"].text().rsplit('/').next()?.trim_end_matches(".vtex").to_string()).filter(|s| !s.is_empty());
        let (int, vector) = (|k: &str| of("m_intParams", k)["m_nValue"].f() != 0.0, |k: &str| of("m_vectorParams", k)["m_value"].floats());
        let (bias, tint) = (vector("g_vWearBiasSticker0"), vector("g_vColorTintSticker0"));
        Some(Sticker { color: tex("g_tSticker0")?, scratches: tex("g_tStickerScratches"), holo: int("g_bHolographicSticker0"), metal: int("g_bMetallicSticker0") || int("g_bFoilUsingGlitterMaskSticker0"), bias: if bias.len() > 1 { [bias[0], bias[1]] } else { [1.0; 2] }, scrape: of("m_floatParams", "g_fWearScratchesSticker0")["m_flValue"].number().unwrap_or(1.0) as f32, tint: if tint.len() > 2 { [tint[0], tint[1], tint[2]] } else { [1.0; 3] } })
    }

    fn texture(&self, name: &str, max: usize) -> Option<Raw> {
        let b = self.files.read(self.files.locate(name)?)?;
        let t = Texture::read(&b).ok()?;
        let mut top = 0;
        while top + 1 < t.mips && t.width.max(t.height) >> top > max { top += 1; }
        let mips = (top..t.mips).map(|i| Some(((t.width >> i).max(1) as i32, (t.height >> i).max(1) as i32, t.mip(i).ok()?.into_owned()))).collect::<Option<_>>()?;
        Some(Raw { format: t.format, cube: t.cube, mips })
    }
}

pub struct Raw { pub format: &'static str, pub cube: bool, pub mips: Vec<(i32, i32, Vec<u8>)> }

// ---- what is on its way --------------------------------------------------------------------

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum State { #[default] Waiting, Ready, Missing }

/// A picture on the graphics card, or the place where it will be.
#[derive(Default)]
pub struct Slot { pub id: Cell<u32>, pub format: Cell<&'static str>, pub state: Cell<State>, pub bytes: Cell<usize> }
pub type Tex = Rc<Slot>;
impl Slot { pub fn or(&self, blank: u32) -> u32 { if self.id.get() != 0 { self.id.get() } else { blank } } pub fn settled(&self) -> bool { self.state.get() != State::Waiting } pub fn ready(&self) -> bool { self.state.get() == State::Ready } }
impl Drop for Slot { fn drop(&mut self) { if self.id.get() != 0 { gfx::drop_textures(&[self.id.get()]); } } }

pub struct Model { pub key: String, pub info: ModelInfo, pub meshes: Vec<Rc<Geometry>>, pub view: Vec<Rc<Geometry>> }
pub struct Later<T> { pub value: OnceCell<T>, pub state: Cell<State> }
impl<T> Default for Later<T> { fn default() -> Self { Later { value: OnceCell::new(), state: Cell::default() } } }

/// 36 bytes: place, direction, side, picture coordinates, then either four bones with weights or a second set of coordinates.
#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct Vertex([u32; 9]);
impl Vertex {
    pub fn place(&self) -> glam::Vec3 { glam::Vec3::from_array(std::array::from_fn(|k| f32::from_bits(self.0[k]))) }
    pub fn put(&mut self, p: glam::Vec3) { for k in 0..3 { self.0[k] = p[k].to_bits(); } }
    pub fn bones(&self) -> [u8; 4] { self.0[7].to_le_bytes() }
    pub fn weights(&self) -> [u8; 4] { self.0[8].to_le_bytes() }
    /// Lets another bone take over what hangs on this one, except for a share.
    pub fn hand_over(&mut self, from: usize, to: usize, but: f32) {
        let (mut j, mut w) = (self.bones(), self.weights()); let Some(k) = (0..4).find(|k| w[*k] > 0 && j[*k] as usize == from) else { return }; let give = (w[k] as f32 * (1.0 - but)).round() as u8; if give == 0 { return; }
        let Some(o) = (0..4).find(|o| w[*o] > 0 && j[*o] as usize == to).or((give == w[k]).then_some(k)).or((0..4).find(|o| w[*o] == 0)) else { return };
        if o == k { j[k] = to as u8; } else { w[k] -= give; w[o] += give; j[o] = to as u8; } self.0[7] = u32::from_le_bytes(j); self.0[8] = u32::from_le_bytes(w);
    }
}

/// Vertices and triangles of one mesh.
pub struct Geometry { pub vertices: u32, pub indices: u32, pub count: i32, pub info: MeshInfo, /// Kept for bodies and their gloves, which are fitted to each other (`cuffs.rs`).
    pub raw: Option<(Vec<Vertex>, Vec<u32>)> }
impl Drop for Geometry { fn drop(&mut self) { unsafe { gl::DeleteBuffers(2, [self.vertices, self.indices].as_ptr()); } } }

fn unpack(m: &MeshInfo, bin: &[u8]) -> Result<(Vec<Vertex>, Vec<u32>)> {
    let ([vo, vl, n], [io, il, k]) = (m.v, m.i);
    let v = meshopt::decode_vertex_buffer::<Vertex>(bin.get(vo..vo + vl).context("model cut short")?, n)?;
    let i = meshopt::decode_index_buffer::<u32>(bin.get(io..io + il).context("model cut short")?, k)?;
    Ok((v, i))
}
fn upload(m: &MeshInfo, (v, i): (Vec<Vertex>, Vec<u32>)) -> Rc<Geometry> {
    let raw = |p: *const u8, n: usize| unsafe { std::slice::from_raw_parts(p, n) };
    Rc::new(Geometry { vertices: gfx::buffer(raw(v.as_ptr() as *const u8, v.len() * 36)), indices: gfx::buffer(raw(i.as_ptr() as *const u8, i.len() * 4)), count: i.len() as i32, info: m.clone(), raw: ["thirdperson_", "worldmodel"].iter().any(|n| m.name.starts_with(n)).then_some((v, i)) })
}
/// The same mesh with other corners.
pub fn altered(g: &Geometry, v: Vec<Vertex>) -> Rc<Geometry> { let i = g.raw.as_ref().map(|r| r.1.clone()).unwrap_or_default(); let mut o = upload(&g.info, (v, i)); if let Some(o) = Rc::get_mut(&mut o) { o.raw = None; } o }

/// The skeleton and all meshes in a folder of `cache/looks`, with their names and materials.
pub fn raw(folder: &Path) -> Result<(Vec<Bone>, Vec<(String, String, Vec<Vertex>, Vec<u32>)>)> {
    let i: ModelInfo = serde_json::from_slice(&std::fs::read(folder.join("model.json"))?)?; let bin = std::fs::read(folder.join("model.bin"))?;
    Ok((i.bones, i.meshes.iter().map(|m| unpack(m, &bin).map(|(v, i)| (m.name.clone(), m.mat.name.clone(), v, i))).collect::<Result<_>>()?))
}

/// For checks: the corners of a mesh of a weapon with their bones and picture coordinates.
pub fn corners(home: &Path, eq: &str, of: &str) -> Result<()> {
    let all: Value = serde_json::from_slice(&std::fs::read(home.join("cache/models/models.json"))?)?; let bin = std::fs::read(home.join("cache/models/models.bin"))?;
    for m in all["weapons"][eq]["meshes"].as_array().into_iter().flatten() { let m: MeshInfo = serde_json::from_value(m.clone())?; if !m.mat.name.contains(of) { continue; } let (v, _) = unpack(&m, &bin)?; for x in &v { let f = |i: usize| f32::from_bits(x.0[i]); println!("{:.5} {:.5} {:.5} uv {:.4} {:.4} raw {:08x} {:08x} {:08x} {:08x}", f(0), f(1), f(2), f(5), f(6), x.0[3], x.0[4], x.0[7], x.0[8]); } }
    Ok(())
}

/// For `--shapes <folder>`: the triangles of every gun as plain numbers, a file for each of its bodies.
pub fn shapes(home: &Path, to: &Path) -> Result<()> {
    let all: Value = serde_json::from_slice(&std::fs::read(home.join("cache/models/models.json"))?)?; let bin = std::fs::read(home.join("cache/models/models.bin"))?; std::fs::create_dir_all(to)?;
    for (eq, w) in all["weapons"].as_object().into_iter().flatten().filter(|(k, _)| k.parse::<i32>().is_ok_and(|k| k < 402)) {
        let mut out: HashMap<String, Vec<u8>> = HashMap::new();
        for m in w["meshes"].as_array().into_iter().flatten() { let m: MeshInfo = serde_json::from_value(m.clone())?; let (v, i) = unpack(&m, &bin)?; let b = out.entry(m.name.clone()).or_default(); for k in i { for c in 0..3 { b.extend(f32::from_bits(v[k as usize].0[c]).to_le_bytes()); } } }
        for (n, b) in out { std::fs::write(to.join(format!("{eq}_{n}.bin")), b)?; }
    } Ok(())
}

/// For `--wrists <turn> <folder in cache/looks>...`: how thick arm and gloves are around the right wrist, in centimetres, from 14 cm before it to 4 cm behind it, while the hand is turned by so many degrees.
pub fn wrists(home: &Path, turn: f32, names: &[String]) -> Result<()> {
    for n in names { let d = home.join("cache/looks").join(n); let all: Value = serde_json::from_slice(&std::fs::read(d.join("model.json"))?)?; let bin = std::fs::read(d.join("model.bin"))?; let bones: Vec<crate::anim::Bone> = serde_json::from_value(all["bones"].clone())?;
        let still: Vec<glam::Mat4> = { let g = crate::anim::rest(&bones); bones.iter().zip(g).map(|(b, g)| b.inv.map_or(g, |m| glam::Mat4::from_cols_array(&m).inverse())).collect() }; let find = |n: &str| bones.iter().position(|b| b.name.eq_ignore_ascii_case(n)); let (Some(low), Some(hand)) = (find("arm_lower_R"), find("hand_R")) else { println!("{n}: no arm"); continue };
        let (a, b) = (still[low].w_axis.truncate(), still[hand].w_axis.truncate()); let along = (b - a).normalize(); println!("{n}: forearm {:.1} cm", a.distance(b) * 100.0);
        let round = |deg: f32| glam::Mat4::from_translation(b) * glam::Mat4::from_axis_angle(along, deg.to_radians()) * glam::Mat4::from_translation(-b); let moves: Vec<glam::Mat4> = (0..bones.len()).map(|i| { let mut j = i; loop { if j == hand || bones[j].name.eq_ignore_ascii_case("arm_lower_R_TWIST1") { return round(turn); } if bones[j].name.eq_ignore_ascii_case("arm_lower_R_TWIST") { return round(turn * 0.5); } let p = bones[j].parent; if p < 0 { return glam::Mat4::IDENTITY; } j = p as usize; } }).collect();
        for m in all["meshes"].as_array().into_iter().flatten().chain(all["view"].as_array().into_iter().flatten()) { let m: MeshInfo = serde_json::from_value(m.clone())?; let (v, _) = unpack(&m, &bin)?; let mut rows = vec![vec![]; 18]; let side = along.cross(glam::Vec3::Y).normalize_or(glam::Vec3::X); let up = side.cross(along);
            for x in &v { let p = glam::Vec3::from_array(std::array::from_fn(|k| f32::from_bits(x.0[k]))); let (j, w) = (x.0[7].to_le_bytes(), x.0[8].to_le_bytes()); if j.iter().zip(&w).map(|(j, w)| if bones[*j as usize].name.to_lowercase().ends_with("_l") || bones[*j as usize].name.contains("_L_") { 0 } else { *w as u32 }).sum::<u32>() < 128 { continue; } let q: glam::Vec3 = (0..4).map(|k| moves[j[k] as usize].transform_point3(p) * w[k] as f32 / 255.0).sum(); let d = q - b; let t = d.dot(along) * 100.0; let r = d - along * d.dot(along); if (-14.0..4.0).contains(&t) && r.length() < 0.09 { rows[(t + 14.0) as usize].push((r.dot(side) * 100.0, r.dot(up) * 100.0)); } }
            if rows.iter().map(Vec::len).sum::<usize>() < 30 { continue; } let wide = |l: &Vec<(f32, f32)>| if l.len() < 4 { "   -  ".into() } else { let e = |f: &dyn Fn(&(f32, f32)) -> f32| { let (a, b) = l.iter().map(f).fold((9e9f32, -9e9f32), |s, x| (s.0.min(x), s.1.max(x))); b - a }; let all: Vec<f32> = (0..12).map(|k| { let (s, c) = (k as f32 * 0.2618).sin_cos(); e(&|p| p.0 * c + p.1 * s) }).collect(); format!("{:.1}/{:.1}", all.iter().fold(99.0f32, |a, b| a.min(*b)), all.iter().fold(0.0f32, |a, b| a.max(*b))) };
            if std::env::var_os("WEIGHTS").is_some() { let mut by: Vec<std::collections::BTreeMap<String, f32>> = vec![Default::default(); 17]; let mut n = [0f32; 17]; for x in &v { let p = glam::Vec3::from_array(std::array::from_fn(|k| f32::from_bits(x.0[k]))); let t = (p - b).dot(along) * 100.0; if !(-30.0..4.0).contains(&t) || (p - b - along * t / 100.0).length() > 0.09 { continue; } let r = ((t + 30.0) / 2.0) as usize; n[r] += 1.0; let (j, w) = (x.0[7].to_le_bytes(), x.0[8].to_le_bytes()); for k in 0..4 { if w[k] > 0 { *by[r].entry(bones[j[k] as usize].name.clone()).or_default() += w[k] as f32 / 255.0; } } } for r in 0..17 { println!("    {} {:3} cm: {}", m.mat.name, r as i32 * 2 - 30, by[r].iter().filter(|x| x.1 / n[r] > 0.03).map(|x| format!("{} {:.2}", x.0, x.1 / n[r])).collect::<Vec<_>>().join(", ")); } }
            println!("  {:<28}{:<26}{}", m.name, m.mat.name, rows.chunks(2).map(|r| wide(&r.concat())).collect::<Vec<_>>().join(" ")); }
    } Ok(())
}

/// For `--lenses`: every connected piece of glass in the guns that have a scope, and whatever else is round in their newer bodies.
pub fn lenses(home: &Path) -> Result<()> {
    let all: Value = serde_json::from_slice(&std::fs::read(home.join("cache/models/models.json"))?)?; let bin = std::fs::read(home.join("cache/models/models.bin"))?;
    for eq in ["306", "307", "308", "309", "310", "311"] { for m in all["weapons"][eq]["meshes"].as_array().into_iter().flatten() {
        let m: MeshInfo = serde_json::from_value(m.clone())?; let glass = m.mat.name.starts_with("shared_scope"); if !glass && m.name != "body_hd" { continue; } let (v, i) = unpack(&m, &bin)?;
        let p = |i: u32| glam::Vec3::from_array(std::array::from_fn(|k| f32::from_bits(v[i as usize].0[k])));
        // From behind, along the scope: how far into the gun one sees at every distance from its axis, in millimetres.
        if let Some((x, y)) = match eq { "306" => Some((0.0, 0.1781)), "309" => Some((0.0, 0.2917)), "310" => Some((0.0, 0.3892)), "311" => Some((0.0, 0.2292)), "307" => Some((-0.0019, 0.1538)), _ => Some((-0.0011, 0.1615)) }.filter(|_| !glass) {
            let see = |r: f32| i.chunks(3).filter_map(|t| { let (a, b, c) = (p(t[0]), p(t[1]), p(t[2])); let q = glam::vec2(x + r * 0.8, y + r * 0.6); let e = |a: glam::Vec3, b: glam::Vec3| (b.x - a.x) * (q.y - a.y) - (b.y - a.y) * (q.x - a.x); let (w0, w1, w2) = (e(b, c), e(c, a), e(a, b)); let n = w0 + w1 + w2; (n.abs() > 1e-12 && w0 * n >= 0.0 && w1 * n >= 0.0 && w2 * n >= 0.0).then(|| (a.z * w0 + b.z * w1 + c.z * w2) / n) }).filter(|z| *z > if eq == "306" || eq == "309" { 0.0 } else if eq == "308" { -0.05 } else { 0.07 }).fold(9.0f32, f32::min);
            println!("{eq} from behind: {}", (0..18).map(|k| format!("{:.1}: {:.1}", k as f32 * 1.6 + 0.3, see((k as f32 * 1.6 + 0.3) / 1000.0) * 1000.0)).collect::<Vec<_>>().join(", "));
        }
        let mut of: Vec<usize> = (0..v.len()).collect(); fn top(of: &mut [usize], mut a: usize) -> usize { while of[a] != a { of[a] = of[of[a]]; a = of[a]; } a }
        let mut same: HashMap<[u32; 3], usize> = HashMap::new(); for a in 0..v.len() { let k = [v[a].0[0], v[a].0[1], v[a].0[2]]; let b = *same.entry(k).or_insert(a); let (x, y) = (top(&mut of, a), top(&mut of, b)); of[x] = y; }
        for t in i.chunks(3) { for k in [1, 2] { let (x, y) = (top(&mut of, t[0] as usize), top(&mut of, t[k] as usize)); of[x] = y; } }
        let mut parts: HashMap<usize, Vec<glam::Vec3>> = HashMap::new(); for a in 0..v.len() { let t = top(&mut of, a); parts.entry(t).or_default().push(glam::Vec3::from_array(std::array::from_fn(|k| f32::from_bits(v[a].0[k])))); }
        let mut l: Vec<_> = parts.into_values().collect(); l.sort_by(|a, b| a[0].x.total_cmp(&b[0].x));
        for p in l { let (lo, hi) = p.iter().fold((glam::Vec3::MAX, glam::Vec3::MIN), |(a, b), v| (a.min(*v), b.max(*v))); let d = hi - lo; if !glass && ((d.x - d.y).abs() > 0.06 * d.x || d.x < 0.02 || d.x > 0.08) { continue; } println!("{eq} {} {}: {} corners, middle {:.4?}, size {:.4?}", m.name, m.mat.name, p.len(), ((lo + hi) * 0.5).to_array(), (hi - lo).to_array()); }
    } } Ok(())
}

type Meshes = Vec<(Vec<Vertex>, Vec<u32>)>;
enum Done { Texture(u64, bool, Option<Raw>), Model(String, Option<(ModelInfo, Meshes)>), Sticker(i32, Option<Sticker>), Converted }
impl Done { fn size(&self) -> usize { if let Done::Texture(_, _, Some(r)) = self { r.mips.iter().map(|m| m.2.len()).sum() } else { 0 } } }
type Job = Box<dyn FnOnce(&Assets) -> Done + Send>;
/// So many bytes of pictures may wait for the graphics card before the readers do.
const PILE: usize = 128 << 20;

pub struct Store {
    pub assets: Arc<Assets>, jobs: Sender<Job>, done: Receiver<Done>, /// Bytes of pictures that have been read and that nobody has taken yet.
    waiting: Arc<AtomicUsize>, tell: SyncSender<Done>, next: Cell<u64>, pub open: Cell<usize>, pub asked: Cell<usize>,
    slots: RefCell<HashMap<u64, Tex>>, named: RefCell<HashMap<(String, bool, usize), Weak<Slot>>>, models: RefCell<HashMap<String, Rc<Later<Rc<Model>>>>>, files: RefCell<HashMap<String, Vec<String>>>, stickers: RefCell<HashMap<i32, Rc<Later<Sticker>>>>, missing: RefCell<Vec<String>>, since: Cell<Option<Instant>>, busy: Cell<bool>,
}

impl Store {
    pub fn new(assets: Arc<Assets>) -> Store {
        let ((jobs, take), (tell, done)) = (channel::<Job>(), sync_channel(24)); // readers wait when nobody takes what they bring
        let (take, waiting) = (Arc::new(Mutex::new(take)), Arc::new(AtomicUsize::new(0)));
        let many = std::thread::available_parallelism().map_or(4, |n| n.get() / 2).clamp(2, 8);
        for _ in 0..many {
            let (take, tell, assets, waiting) = (take.clone(), tell.clone(), assets.clone(), waiting.clone());
            std::thread::spawn(move || loop {
                let job = take.lock().unwrap().recv(); let Ok(job) = job else { return };
                // The finest pictures of guns take 20 megabytes and more, so it is their size that counts and not their number. Where memory is short, whoever makes room gets a moment.
                while waiting.load(Relaxed) > PILE { std::thread::sleep(Duration::from_millis(1)); }
                let since = Instant::now(); while crate::short::tight() && since.elapsed() < Duration::from_secs(2) { std::thread::sleep(Duration::from_millis(20)); }
                let d = job(&assets); waiting.fetch_add(d.size(), Relaxed); if tell.send(d).is_err() { return; }
            });
        }
        Store { assets, jobs, done, waiting, tell, next: Cell::new(0), open: Cell::new(0), asked: Cell::new(0), slots: Default::default(), named: Default::default(), models: Default::default(), files: Default::default(), stickers: Default::default(), missing: Default::default(), since: Cell::new(None), busy: Cell::new(false) }
    }

    fn ask(&self, job: Job) { self.open.set(self.open.get() + 1); self.asked.set(self.asked.get() + 1); let _ = self.jobs.send(job); }

    /// A picture of the game by name. The same one is only kept once, and goes when nobody uses it any more.
    pub fn texture(&self, name: &str, srgb: bool, max: usize) -> Tex {
        let key = (name.to_string(), srgb, max);
        if let Some(t) = self.named.borrow().get(&key).and_then(Weak::upgrade) { return t; }
        let name = name.to_string();
        let t = self.raw(srgb, move |a| a.texture(&name, max));
        self.named.borrow_mut().insert(key, Rc::downgrade(&t));
        t
    }

    /// A picture from anywhere, read by `get` in the background.
    pub fn raw(&self, srgb: bool, get: impl FnOnce(&Assets) -> Option<Raw> + Send + 'static) -> Tex {
        let (t, id) = (Tex::default(), self.next.get());
        self.next.set(id + 1); self.slots.borrow_mut().insert(id, t.clone());
        self.ask(Box::new(move |a| Done::Texture(id, srgb, get(a))));
        t
    }

    /// Part of a pack of textures, as the converters write them.
    pub fn packed(&self, pack: &Arc<Mmap>, t: &Value) -> Tex {
        let (pack, t) = (pack.clone(), t.clone());
        self.raw(t["srgb"].as_bool().unwrap_or(false), move |_| {
            let n = |v: &Value| v.as_u64().unwrap_or(0) as usize;
            let at = n(&t["offset"]);
            let format = ["bc1", "bc3", "bc4", "bc5", "bc6h", "bc7", "rgba8", "bgra8", "r8", "rgba16f"].into_iter().find(|f| t["format"] == *f)?;
            Some(Raw { format, cube: t["cube"].as_bool().unwrap_or(false), mips: t["mips"].as_array()?.iter().map(|m| Some((n(&m["w"]) as i32, n(&m["h"]) as i32, pack.get(at + n(&m["at"])..at + n(&m["at"]) + n(&m["n"]))?.to_vec()))).collect::<Option<_>>()? })
        })
    }

    /// A model outside the shared pack, by resource hash or item number. Nothing until it has arrived.
    pub fn model(&self, key: &str) -> Option<Rc<Model>> {
        if let Some(m) = self.models.borrow().get(key) { return m.value.get().cloned(); }
        let slot = Rc::new(Later::default());
        self.models.borrow_mut().insert(key.into(), slot.clone());
        let Some(file) = self.assets.path(key) else { slot.state.set(State::Missing); return None };
        let mut files = self.files.borrow_mut();
        let known = files.entry(file.clone()).or_default();
        // Two keys can name the same model.
        if let Some(m) = known.iter().find_map(|k| self.models.borrow().get(k).and_then(|s| s.value.get().cloned())) { let _ = slot.value.set(m); slot.state.set(State::Ready); return slot.value.get().cloned(); }
        known.push(key.into());
        if known.len() == 1 { drop(files); self.read(file); }
        None
    }

    fn read(&self, file: String) {
        self.ask(Box::new(move |a| { let m = a.look(&file).and_then(|(info, bin)| { let l = info.meshes.iter().map(|m| unpack(m, &bin)).collect::<Result<Meshes>>().ok()?; Some((info, l)) }); Done::Model(file, m) }));
    }

    pub fn sticker(&self, id: i32) -> Rc<Later<Sticker>> {
        if let Some(s) = self.stickers.borrow().get(&id) { return s.clone(); }
        let s = Rc::new(Later::default());
        self.stickers.borrow_mut().insert(id, s.clone());
        self.ask(Box::new(move |a| Done::Sticker(id, a.sticker(id))));
        s
    }

    /// Meshes of the shared pack, which is on this computer already.
    pub fn geometry(&self, m: &MeshInfo, bin: &[u8]) -> Result<Rc<Geometry>> { Ok(upload(m, unpack(m, bin)?)) }

    /// Takes in what has arrived, for as long as there is time. Returns whether anything did.
    pub fn pump(&self, until: Option<Instant>) -> bool {
        let mut any = false;
        while until.is_none_or(|u| Instant::now() < u) {
            let Ok(d) = self.done.try_recv() else { break };
            any = true; self.waiting.fetch_sub(d.size(), Relaxed);
            self.open.set(self.open.get() - 1);
            match d {
                Done::Texture(id, srgb, raw) => {
                    let Some(t) = self.slots.borrow_mut().remove(&id) else { continue };
                    let made = raw.filter(|_| Rc::strong_count(&t) > 1).and_then(|r| { let n = r.mips.iter().map(|m| m.2.len()).sum(); gfx::upload(&Picture { format: r.format, srgb, cube: r.cube, mips: r.mips.iter().map(|m| (m.0, m.1, m.2.as_slice())).collect() }, SHARP).map(|i| (i, r.format, n)) });
                    if let Some((i, f, n)) = made { t.id.set(i); t.format.set(f); t.bytes.set(n); }
                    t.state.set(if made.is_some() { State::Ready } else { State::Missing });
                }
                Done::Model(file, m) => {
                    let first = !self.missing.borrow().contains(&format!("!{file}"));
                    if m.is_none() && first { self.missing.borrow_mut().push(file); self.since.set(Some(Instant::now())); continue; } // it has to be converted first
                    let keys = self.files.borrow().get(&file).cloned().unwrap_or_default();
                    let made = m.map(|(info, l)| { let meshes = info.meshes.iter().zip(l).map(|(m, x)| upload(m, x)).collect(); Rc::new(Model { key: file, info, meshes, view: vec![] }) });
                    for k in keys { if let Some(s) = self.models.borrow().get(&k) { s.state.set(if made.is_some() { State::Ready } else { State::Missing }); if let Some(m) = &made { let _ = s.value.set(m.clone()); } } }
                }
                Done::Sticker(id, s) => if let Some(l) = self.stickers.borrow().get(&id) { l.state.set(if s.is_some() { State::Ready } else { State::Missing }); if let Some(s) = s { let _ = l.value.set(s); } },
                Done::Converted => { self.busy.set(false); let list: Vec<String> = self.missing.borrow().iter().filter_map(|m| m.strip_prefix('!').map(Into::into)).collect(); for f in list { if self.files.borrow().get(&f).is_some_and(|k| k.iter().any(|k| self.models.borrow().get(k).is_some_and(|s| s.state.get() == State::Waiting))) { self.read(f); } } }
            }
        }
        // Models nobody has seen before are converted together, which is much faster than one by one.
        if !self.busy.get() && self.since.get().is_some_and(|s| s.elapsed() > Duration::from_millis(150)) {
            self.since.set(None);
            let mut l = self.missing.borrow_mut();
            let new: Vec<String> = l.iter().filter(|m| !m.starts_with('!')).cloned().collect();
            for m in l.iter_mut() { if !m.starts_with('!') { m.insert(0, '!'); } }
            if !new.is_empty() {
                let (assets, tell) = (self.assets.clone(), self.tell.clone());
                self.busy.set(true); self.open.set(self.open.get() + 1);
                std::thread::spawn(move || {
                    use rayon::prelude::*;
                    new.par_iter().for_each(|f| if let Err(e) = looks::look(&assets.files, &assets.version, f).and_then(|l| looks::write(&assets.look_dir(f), &l)) { eprintln!("{f}: {e:#}"); });
                    let _ = tell.send(Done::Converted);
                });
            }
        }
        any
    }

    /// Whether everything asked for so far is there.
    pub fn idle(&self) -> bool { self.open.get() == 0 && self.since.get().is_none() }
    /// Forgets models that belong to no demo any more. Whoever still uses one keeps it.
    pub fn forget(&self) { if self.idle() { self.models.borrow_mut().clear(); self.files.borrow_mut().clear(); self.missing.borrow_mut().clear(); self.stickers.borrow_mut().clear(); self.named.borrow_mut().retain(|_, w| w.strong_count() > 0); } }
}
