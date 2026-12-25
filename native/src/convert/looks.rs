//! Converts single models (agents, knives, gloves, weapons): bones, meshes that follow them, and where things hang on them.
use crate::anim::Bone;
use crate::convert::matl::{Material, linear, tidy};
use crate::convert::model::{Draw, Mesh, Model};
use crate::convert::text;
use crate::files::GameFiles;
use crate::kv3::Kv;
use crate::world::UNIT;
use anyhow::{Context, Result};
use glam::{Mat4, Quat, Vec3, Vec4, vec3};
use serde_json::{Map, Value, json};
use std::collections::HashMap;
use std::path::Path;

/// From the game's axes to those of the viewer: x to z, y to x, z to y.
pub const TURN: Quat = Quat::from_xyzw(-0.5, -0.5, -0.5, 0.5);

/// Meshes and movements, one after the other in one file.
#[derive(Default)]
pub struct Bin { pub data: Vec<u8> }
impl Bin { pub fn add(&mut self, b: &[u8]) -> [usize; 2] { let at = self.data.len(); self.data.extend_from_slice(b); while self.data.len() & 3 != 0 { self.data.push(0); } [at, b.len()] } }

/// Where a picture goes: by name for single models, by number in a pack for the shared ones.
pub type Pictures<'a> = &'a mut dyn FnMut(&str, &'static str) -> Option<Value>;

/// Bones of a model under one that carries its name, parents first; the game's own turned into the viewer's axes.
pub fn skeleton(m: &Model) -> Vec<Bone> {
    let s = &m.data["m_modelSkeleton"]; let names = s["m_boneName"].list();
    if names.is_empty() { return vec![]; }
    let mut out = vec![Bone { name: m.name.rsplit('/').next().unwrap_or("").trim_end_matches(".vmdl").into(), parent: -1, r: [0.0, 0.0, 0.0, 1.0], t: [0.0; 3], inv: None }];
    for (i, n) in names.iter().enumerate() {
        let (p, t, r) = (s["m_nParent"][i].i(), s["m_bonePosParent"][i].floats(), s["m_boneRotParent"][i].floats());
        let (mut q, mut t) = (Quat::from_slice(&r), Vec3::from_slice(&t) * UNIT);
        if p < 0 { q = TURN * q; t = TURN * t; }
        out.push(Bone { name: n.text().into(), parent: p as i32 + 1, r: q.to_array(), t: t.to_array(), inv: None });
    }
    sorted(out).0
}
/// Puts every bone before those that hang on it, one branch after the other; also tells where each of them was.
pub fn sorted(b: Vec<Bone>) -> (Vec<Bone>, Vec<usize>) {
    let order = order(&b); let mut to = vec![0; b.len()];
    for (n, i) in order.iter().enumerate() { to[*i] = n; }
    (order.iter().map(|i| { let mut x = b[*i].clone(); if x.parent >= 0 { x.parent = to[x.parent as usize] as i32; } x }).collect(), order)
}
fn order(b: &[Bone]) -> Vec<usize> {
    let mut kids = vec![vec![]; b.len()]; for (i, x) in b.iter().enumerate() { if x.parent >= 0 { kids[x.parent as usize].push(i); } }
    let (mut out, mut todo) = (vec![], vec![0]);
    while let Some(i) = todo.pop() { out.push(i); todo.extend(kids[i].iter().rev()); }
    out
}

/// Which bone of the skeleton every bone of a mesh is.
fn table(m: &Model, mesh: &Mesh, bones: &[Bone]) -> Vec<usize> {
    let names = m.data["m_modelSkeleton"]["m_boneName"].list();
    let (t, s) = (m.data["m_remappingTable"].list(), m.data["m_remappingTableStarts"].list());
    let from = s.get(mesh.number).map_or(0, |x| x.i() as usize); let to = s.get(mesh.number + 1).map_or(t.len(), |x| x.i() as usize);
    t.get(from..to.min(t.len())).unwrap_or(&[]).iter().map(|x| names.get(x.i() as usize).and_then(|n| bones.iter().position(|b| b.name == n.text())).unwrap_or(0)).collect()
}

/// Where the bones were when the mesh was fitted to them.
pub fn bind(m: &Model, bones: &mut [Bone]) {
    let home = Mat4::from_quat(TURN).inverse() * Mat4::from_scale(Vec3::splat(1.0 / UNIT));
    for mesh in &m.meshes {
        if mesh.vertices.iter().all(|v| v.field("BLENDINDICES", 0).is_none()) { continue; }
        for b in mesh.info["m_skeleton"]["m_bones"].list() {
            let Some(to) = bones.iter_mut().find(|x| x.name.eq_ignore_ascii_case(b["m_boneName"].text())) else { continue };
            to.inv = Some((Mat4::from_scale(Vec3::splat(UNIT)) * crate::convert::model::matrix(&b["m_invBindPose"].floats()) * home).to_cols_array());
        }
    }
}

fn material(m: &Material, tint: [f64; 3], put: Pictures) -> Value {
    let mut tex = Map::new();
    for (k, names, slot) in [("color", &["g_tColor", "g_tColor1", "g_tColorA"][..], "g_tColor"), ("normal", &["g_tNormal", "g_tNormal1", "g_tNormalA"], "g_tNormal"), ("ao", &["g_tAmbientOcclusion"], "g_tAmbientOcclusion"), ("metal", &["g_tMetalness", "g_tLiquidMask"], "g_tMetalness"), ("rough", &["g_tRoughness"], "g_tRoughness")] { if let Some(v) = m.first(names).and_then(|f| put(f, slot)) { tex.insert(k.into(), v); } }
    let own = m.vector("g_vColorTint").cloned().unwrap_or_else(|| vec![1.0; 3]);
    let mut d = json!({ "name": m.name, "shader": m.shader, "tex": tex, "tint": ([0, 1, 2].map(|k: usize| tidy(tint[k] * linear(own[k])))) });
    if m.on("F_ALPHA_TEST") || m.int("F_BLEND_MODE") == Some(2.0) { d["cut"] = json!(m.float("g_flAlphaTestReference").unwrap_or(0.5)); }
    if m.on("F_TRANSLUCENT") || m.shader.contains("glass") || m.shader.contains("effects") { d["blend"] = json!("blend"); }
    // A flame adds its light to what is behind it; glass and visors let part of it through.
    let v = |k: &str| m.vector(k).cloned().unwrap_or_else(|| vec![1.0; 3]);
    if m.on("F_ADDITIVE_BLEND") { let k = m.float("g_flSelfIllumScale").unwrap_or(1.0) * 2f64.powf(m.float("g_flSelfIllumBrightness").unwrap_or(0.0)) * m.float("g_flOpacityScale").unwrap_or(1.0); d["glow"] = json!(v("g_vSelfIllumTint")[..3].iter().map(|x| tidy(linear(*x) * k)).collect::<Vec<_>>()); }
    else if m.on("F_TRANSLUCENT") && m.shader == "csgo_character" { d["clear"] = json!(m.float("g_flOpacityScale").unwrap_or(1.0)); }
    if m.shader == "csgo_simple_liquid" { let k = m.float("g_flLiquidBrightness").unwrap_or(1.0); d["liquid"] = json!(v("g_vLiquidColor")[..3].iter().map(|x| tidy(linear(*x) * k)).collect::<Vec<_>>()); }
    if m.on("F_RENDER_BACKFACES") { d["two"] = json!(1); }
    if let (Some(r), None) = (m.vector("TextureRoughness"), m.texture("g_tRoughness")) { d["roughness"] = json!(r[0]); }
    d
}

/// Vertices of 36 bytes: place, direction, side, picture coordinates, then four bones with weights, or the coordinates stickers are laid out in.
fn vertices(mesh: &Mesh, d: &Draw, bones: &[usize], stickers: bool) -> Result<(Vec<[u32; 9]>, Vec<u32>, bool)> {
    let (index, span) = mesh.corners(d)?;
    let get = |n: &str, k: usize| mesh.find(d, n, k).map(|(v, f)| v.floats(f, &span)).transpose();
    let pos = get("POSITION", 0)?.context("no positions")?.0; let (nv, nf) = mesh.find(d, "NORMAL", 0).context("no normals")?;
    let (nor, tan) = nv.frames(nf, d.squeezed, &span)?;
    let tan = match tan { Some(t) => Some(t), None => get("TANGENT", 0)?.map(|t| t.0.into_iter().map(Vec4::from_array).collect()) };
    let (uv, second, jo, we) = (get("TEXCOORD", 0)?, if stickers { get("TEXCOORD", 1)? } else { None }, get("BLENDINDICES", 0)?, get("BLENDWEIGHT", 0)?.or(get("BLENDWEIGHTS", 0)?));
    let base = d.base as u32 - 0; let mut slot = HashMap::<u32, u32>::new(); let mut order = vec![];
    let ix: Vec<u32> = index.iter().map(|i| *slot.entry(*i).or_insert_with(|| { order.push((*i + base) as usize - span.start); order.len() as u32 - 1 })).collect();
    let small = |v: Vec3| (0..3).fold(0u32, |a, i| a | ((v[i] * 127.0).round() as i32 as u32 & 0xff) << (8 * i));
    let bone = |s: usize, k: usize| jo.as_ref().map_or(0, |j| bones.get(j.0[s][k] as usize).copied().unwrap_or(0)) as u32;
    let v: Vec<[u32; 9]> = order.iter().map(|&s| {
        let p = TURN * (vec3(pos[s][0], pos[s][1], pos[s][2]) * UNIT); let mut o = [0u32; 9];
        o[0] = p.x.to_bits(); o[1] = p.y.to_bits(); o[2] = p.z.to_bits();
        let t = tan.as_ref().map(|t: &Vec<Vec4>| t[s]);
        o[3] = small(TURN * nor[s]) | (if t.is_some_and(|t| t.w < 0.0) { -127i32 } else { 127 } as u32 & 0xff) << 24; o[4] = t.map_or(127, |t| small(TURN * t.truncate()));
        // The bone a vertex follows most: weapons are moved part by part.
        // Those that follow a single bone come without weights.
        if jo.is_some() { let mut best = 0; if let Some(w) = &we { for k in 1..4 { if w.0[s][k] > w.0[s][best] { best = k; } } } o[4] |= bone(s, best) << 24; }
        if let Some(u) = &uv { o[5] = u.0[s][0].to_bits(); o[6] = u.0[s][1].to_bits(); }
        if let Some(u) = &second { o[7] = u.0[s][0].to_bits(); o[8] = u.0[s][1].to_bits(); return o; }
        let w = we.as_ref().map_or([1.0, 0.0, 0.0, 0.0], |w| w.0[s]); let sum: f32 = w.iter().sum(); let sum = if sum == 0.0 { 1.0 } else { sum };
        let mut left = 255u32;
        for k in 0..4 { o[7] |= bone(s, k) << (8 * k); let q = if k == 3 { left } else { left.min((w[k] / sum * 255.0).round() as u32) }; o[8] |= q << (8 * k); left -= q; }
        o
    }).collect();
    let mut remap = vec![0u32; v.len()]; let mut i = vec![0u32; ix.len()];
    let unique = unsafe { meshopt::ffi::meshopt_optimizeVertexCache(i.as_mut_ptr(), ix.as_ptr(), ix.len(), v.len()); meshopt::ffi::meshopt_optimizeVertexFetchRemap(remap.as_mut_ptr(), i.as_ptr(), i.len(), v.len()) };
    let mut sorted = vec![[0u32; 9]; unique];
    for (x, r) in v.iter().zip(&remap) { if *r != u32::MAX { sorted[*r as usize] = *x; } }
    for x in &mut i { *x = remap[*x as usize]; }
    Ok((sorted, i, second.is_some()))
}

/// All meshes of a model that `keep` wants, written into `bin`.
pub fn meshes(files: &GameFiles, m: &Model, bones: &[Bone], keep: &dyn Fn(&str, &str) -> bool, stickers: bool, put: Pictures, bin: &mut Bin) -> Result<Vec<Value>> {
    let mut out = vec![];
    for mesh in &m.meshes {
        let bones = table(m, mesh, bones);
        for d in &mesh.draws {
            let name = d.material.rsplit('/').next().unwrap_or("").trim_end_matches(".vmat");
            if d.count == 0 || !keep(&mesh.name, name) { continue; }
            let Some(mat) = Material::read(files, &d.material) else { continue };
            let (v, i, second) = vertices(mesh, d, &bones, stickers)?;
            let (a, b) = (bin.add(&meshopt::encode_vertex_buffer(&v)?), bin.add(&meshopt::encode_index_buffer(&i, v.len())?));
            let mut o = json!({ "name": mesh.name.rsplit('.').next().unwrap_or(""), "v": [a[0], a[1], v.len()], "i": [b[0], b[1], i.len()], "mat": material(&mat, d.tint.to_array().map(|x| x as f64), put) });
            if second { o["uv2"] = json!(1); }
            // The bottle's middle, and which way it is long: the liquid in it stays level.
            if o["mat"].get("liquid").is_some() {
                let (mut lo, mut hi) = (Vec3::MAX, Vec3::MIN); for x in &v { let p = vec3(f32::from_bits(x[0]), f32::from_bits(x[1]), f32::from_bits(x[2])); lo = lo.min(p); hi = hi.max(p); }
                let (c, s) = ((lo + hi) / 2.0, hi - lo); let long = if s.x > s.y && s.x > s.z { Vec3::X } else if s.y > s.z { Vec3::Y } else { Vec3::Z };
                o["mat"]["bottle"] = json!([c.x, c.y, c.z, long.x, long.y, long.z]);
            }
            out.push(o);
        }
    }
    Ok(out)
}

fn round(m: Mat4) -> Value { json!(m.to_cols_array().iter().map(|x| (*x as f64 * 1e6).round() / 1e6).collect::<Vec<_>>()) }

/// Where stickers, kill counters and charms sit on a weapon, as defined inside its model.
pub fn attachments(m: &Model, bones: &[Bone]) -> Value {
    let g = crate::anim::rest(bones); let at = |n: &str| bones.iter().position(|b| b.name == n).map(|i| g[i]);
    let marks = text::kv3(m.data["m_modelInfo"]["m_keyValueText"].text());
    let mut stickers = Map::new();
    for s in marks["StickerMarkup"].list() {
        let (l, i) = (stickers.entry(s["Mesh"].text().to_string()).or_insert_with(|| json!([])), s["Index"].i() as usize); let l = l.as_array_mut().unwrap();
        while l.len() <= i { l.push(Value::Null); }
        let o = s["Offset"].list(); l[i] = json!([o.first().map_or(0.0, |x| x.number().unwrap_or(0.0)), o.get(1).map_or(0.0, |x| x.number().unwrap_or(0.0)), s["Scale"].number().unwrap_or(1.0), s["Rotation"].number().unwrap_or(0.0)]);
    }
    for l in stickers.values_mut() { l.as_array_mut().unwrap().retain(|x| !x.is_null()); }
    let mut counter = Map::new();
    for a in m.meshes.iter().flat_map(|x| x.info["m_attachments"].list()) {
        let v = if a["value"].some() { &a["value"] } else { a }; let name = v["m_name"].text();
        let key = match name { "stattrak" => "body_hd", "stattrak_legacy" => "body_legacy", _ => continue };
        if counter.contains_key(key) { continue; }
        let (Some(b), q, t) = (at(v["m_influenceNames"][0].text()), v["m_vInfluenceRotations"][0].floats(), v["m_vInfluenceOffsets"][0].floats()) else { continue };
        if q.len() > 3 && t.len() > 2 { counter.insert(key.into(), round(b * Mat4::from_rotation_translation(Quat::from_slice(&q), Vec3::from_slice(&t) * UNIT))); }
    }
    let mut o = json!({ "stickers": stickers, "counter": counter });
    let hook = marks["KeychainMarkup"][0]["BoneName"].text();
    if let Some(c) = at(if hook.is_empty() { "weapon_offset" } else { hook }) { o["charm"] = round(c); }
    o
}

/// Where the weapon's own root bone sits in the model, inverted: that bone rides on the player's weapon bone.
pub fn weapon_root(bones: &[Bone]) -> Value { bones.iter().position(|b| b.name.eq_ignore_ascii_case("weapon")).map_or(Value::Null, |i| json!(crate::anim::rest(bones)[i].inverse().to_cols_array())) }
pub fn plain(b: &[Bone], inv: bool) -> Value { b.iter().map(|b| { let mut o = json!({ "name": b.name, "parent": b.parent, "r": b.r, "t": b.t }); if inv { o["inv"] = json!(b.inv); } o }).collect() }

pub const FORMAT: u32 = 4;
/// One model with everything the viewer needs to know of it. Its pictures are not copied: the viewer reads them from the game by name.
pub fn look(files: &GameFiles, version: &str, name: &str) -> Result<(Value, Vec<u8>)> {
    let m = Model::read(files, name, true)?;
    let (mut bones, mut bin) = (skeleton(&m), Bin::default());
    bind(&m, &mut bones);
    let mut put = |f: &str, slot: &'static str| { let n = f.rsplit('/').next()?.trim_end_matches(".vtex"); Some(json!({ "name": n, "srgb": slot.contains("Color") })) };
    let list = meshes(files, &m, &bones, &|n, _| { let n = n.to_lowercase(); !n.contains("physics") && !n.contains("defusekit") }, false, &mut put, &mut bin)?;
    if list.iter().all(|m| m["v"][2] == 0) && list.is_empty() { anyhow::bail!("{name} has nothing to show"); }
    let mut o = json!({ "format": FORMAT, "version": version, "model": name, "stride": 36, "root": weapon_root(&bones), "bones": plain(&bones, true), "meshes": list });
    if name.starts_with("weapons/models/knife/") { o["attach"] = attachments(&m, &bones); }
    Ok((o, bin.data))
}

pub fn write(dir: &Path, (info, bin): &(Value, Vec<u8>)) -> Result<()> {
    std::fs::create_dir_all(dir)?;
    std::fs::write(dir.join("model.bin"), bin)?;
    let part = dir.join(format!("model.{}.part", std::process::id()));
    std::fs::write(&part, info.to_string())?; std::fs::rename(part, dir.join("model.json"))?;
    Ok(())
}
#[allow(unused)] fn kinds(_: &Kv) {}

/// For checks: converts everything that was converted before and tells what comes out differently.
pub fn check(files: &GameFiles, version: &str, home: &Path) -> Result<()> {
    use rayon::prelude::*;
    let dirs: Vec<_> = std::fs::read_dir(home.join("cache/looks"))?.flatten().map(|d| d.path()).filter(|d| d.join("model.json").is_file()).collect();
    let t = std::time::Instant::now();
    let bad: Vec<String> = dirs.par_iter().filter_map(|d| {
        let old: Value = serde_json::from_slice(&std::fs::read(d.join("model.json")).ok()?).ok()?; let was = std::fs::read(d.join("model.bin")).ok()?;
        let name = old["model"].as_str()?;
        let (new, bin) = match look(files, version, name) { Ok(x) => x, Err(e) => return Some(format!("{name}: {e:#}")) };
        fn far(a: &Value, b: &Value) -> bool { match (a, b) { (Value::Number(x), Value::Number(y)) => (x.as_f64().unwrap_or(0.0) - y.as_f64().unwrap_or(0.0)).abs() > 2e-4, (Value::Array(x), Value::Array(y)) => x.len() != y.len() || x.iter().zip(y).any(|(a, b)| far(a, b)), (Value::Object(x), Value::Object(y)) => x.len() != y.len() || x.iter().any(|(k, v)| y.get(k).is_none_or(|w| far(v, w))), _ => a != b } }
        let mut say = vec![];
        for k in ["root", "attach", "bones"] { if far(&old[k], &new[k]) { say.push(if k == "bones" { let (a, b) = (old[k].as_array()?, new[k].as_array()?); let i = a.iter().zip(b).position(|(a, b)| far(a, b)); format!("bones {} {} first {:?}: {} {}", a.len(), b.len(), i, i.map_or(String::new(), |i| a[i].to_string()), i.map_or(String::new(), |i| b[i].to_string())) } else { format!("{k}: {} | {}", old[k], new[k]).chars().take(500).collect() }); } }
        let (a, b) = (old["meshes"].as_array()?, new["meshes"].as_array()?);
        if a.len() != b.len() { say.push(format!("meshes {} {}", a.len(), b.len())); }
        for (x, y) in a.iter().zip(b) {
            if x["name"] != y["name"] || far(&x["mat"], &y["mat"]) { say.push(format!("mesh {} {} | {} {}", x["name"], x["mat"], y["name"], y["mat"]).chars().take(700).collect()); break; }
            let read = |m: &Value, b: &[u8]| -> Option<(Vec<[u32; 9]>, Vec<u32>)> { let g = |k: &str, i: usize| m[k][i].as_u64().unwrap_or(0) as usize; Some((meshopt::decode_vertex_buffer(&b[g("v", 0)..g("v", 0) + g("v", 1)], g("v", 2)).ok()?, meshopt::decode_index_buffer(&b[g("i", 0)..g("i", 0) + g("i", 1)], g("i", 2)).ok()?)) };
            let ((va, ia), (vb, ib)) = (read(x, &was)?, read(y, &bin)?);
            if ia != ib || va.len() != vb.len() { say.push(format!("{}: triangles {} {} vertices {} {}", x["mat"]["name"], ia.len(), ib.len(), va.len(), vb.len())); break; }
            let mut worst = [0f32; 9];
            for (p, q) in va.iter().zip(&vb) { let (mut p, mut q) = (*p, *q);
                // Bones without weight do not matter, nor which of two equally strong ones comes first.
                for v in [&mut p, &mut q] { for b in 0..4 { if v[8] >> (8 * b) & 0xff == 0 { v[7] &= !(0xff << (8 * b)); } } if !name.starts_with("weapons/") { v[4] &= 0xff_ffff; } }
                for k in 0..9 { let d = if matches!(k, 0..=2 | 5 | 6) { (f32::from_bits(p[k]) - f32::from_bits(q[k])).abs() } else { (0..4).map(|b| ((p[k] >> (8 * b)) as u8 as i8 as i32 - (q[k] >> (8 * b)) as u8 as i8 as i32).abs()).max().unwrap_or(0) as f32 }; worst[k] = worst[k].max(d); } }
            if worst[0].max(worst[1]).max(worst[2]) > 1e-4 || worst[5].max(worst[6]) > 1e-4 || worst[3].max(worst[4]) > 1.0 || worst[7].max(worst[8]) > 1.0 { say.push(format!("{}: vertices {worst:?}", x["mat"]["name"])); break; }
        }
        (!say.is_empty()).then(|| format!("{name}: {}", say.join("; ")))
    }).collect();
    println!("{} models in {:.1}s, {} come out differently", dirs.len(), t.elapsed().as_secs_f32(), bad.len());
    for b in bad.iter().filter(|b| !b.contains("keychains")).take(9) { println!("  {b}"); }
    Ok(())
}
