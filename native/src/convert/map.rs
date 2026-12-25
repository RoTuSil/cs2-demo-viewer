//! Turns one map of the installed game into a few files the viewer can stream.
use crate::convert::ents::{Entity, entities};
use crate::convert::matl::{Material, describe, linear};
use crate::convert::model::{Mesh, Model, matrix};
use crate::convert::objects::{self, Objects};
use crate::convert::pack::Pack;
use crate::files::{GameFiles, block};
use crate::kv3::{self, Kv};
use crate::world::UNIT;
use anyhow::{Context, Result, ensure};
use glam::{Mat3, Mat4, Quat, Vec3, Vec4, vec3};
use rayon::prelude::*;
use serde_json::{Map, Value, json};
use std::collections::HashMap;
use std::io::Write;
use std::path::Path;
use std::sync::Arc;

pub const FORMAT: u32 = 13;
const CELL: f32 = 20.0; const REACH: f32 = 200.0; // metres: how large the pieces are that get drawn or left out, and the farthest anything strewn on the ground is drawn
const LEVELS: [f32; 2] = [0.015, 0.05]; // metres a simplified level may deviate from the original; the viewer picks levels by distance
const PART: usize = 1 << 18;

/// One mesh of a model at one place in the map. `only` picks a single draw call of it.
pub struct Item { pub name: String, pub mesh: Arc<Mesh>, pub model: Arc<Model>, pub only: Option<usize>, pub place: Mat4, pub skin: String, pub tint: Vec3, pub fade: Option<Fade>, /// The number of the thing it belongs to, if it can break or move, and what is left of it.
    pub object: u32, pub clip: Option<(Arc<Vec<Vec4>>, f32)> }
/// Into metres with Y up.
pub const SWAP: Mat4 = Mat4::from_cols(Vec4::new(0.0, 0.0, UNIT, 0.0), Vec4::new(UNIT, 0.0, 0.0, 0.0), Vec4::new(0.0, UNIT, 0.0, 0.0), Vec4::W);
/// How far away something strewn on the ground can still be seen (metres), and its colour.
#[derive(Clone, Copy)]
pub struct Fade { pub gone: f32, pub full: f32, pub tint: [f32; 3] }

/// Reads models once, however often they stand in the map.
pub struct Models<'a> { files: &'a GameFiles, known: HashMap<String, Option<Arc<Model>>> }
impl<'a> Models<'a> {
    pub fn new(files: &'a GameFiles) -> Models<'a> { Models { files, known: HashMap::new() } }
    pub fn get(&mut self, name: &str) -> Option<Arc<Model>> { let name = &name.replace('\\', "/"); self.known.entry(name.to_string()).or_insert_with(|| Model::read(self.files, name, false).map_err(|e| eprintln!("{name}: {e:#}")).ok().map(Arc::new)).clone() }
}

/// A colour of an object. Nothing but zeros, its strength included, means that it has none; without a strength it is black.
fn hue(c: &[f32], full: f32) -> Vec3 { if c.len() < 3 || c.len() > 3 && c.iter().all(|x| *x == 0.0) { Vec3::ONE } else { vec3(c[0], c[1], c[2]) / full } }

fn stem(f: &str) -> &str { f.rsplit('/').next().unwrap_or(f).trim_end_matches(".vmdl") }

pub fn world(files: &GameFiles, name: &str) -> Result<(Kv, Vec<Kv>, Vec<Entity>)> {
    let read = |f: &str| -> Result<Kv> { let b = files.read(f).with_context(|| format!("no {f}"))?; kv3::parse(block(&b, b"DATA").context("no DATA")?) };
    let w = read(&format!("maps/{name}/world.vwrld_c"))?;
    let nodes = w["m_worldNodes"].list().iter().map(|n| read(&format!("{}.vwnod_c", n["m_worldNodePrefix"].text().replace('\\', "/")))).collect::<Result<_>>()?;
    let mut ents = vec![];
    for l in w["m_entityLumps"].list() { ents.extend(entities(files, l.text())?); }
    Ok((w, nodes, ents))
}

/// Everything that stands in the map: its own walls first, then what its author placed.
pub fn items(models: &mut Models, nodes: &[Kv], ents: &[Entity], mut objects: Option<&mut Objects>) -> Vec<Item> {
    let mut out = vec![];
    for n in nodes {
        for o in n["m_sceneObjects"].list() {
            let Some(m) = Some(o["m_renderableModel"].text()).filter(|m| !m.is_empty()).and_then(|m| models.get(m)) else { continue };
            let (c, place) = (o["m_vTintColor"].floats(), matrix(&o["m_vTransform"].list().iter().flat_map(Kv::floats).collect::<Vec<_>>()));
            for x in &m.meshes { out.push(Item { name: format!("{}.{}", stem(&m.name), x.name), mesh: x.clone(), model: m.clone(), only: None, place, skin: o["m_skin"].text().into(), tint: hue(&c, 1.0), fade: None, object: 0, clip: None }); }
        }
        for a in n["m_aggregateSceneObjects"].list() {
            let Some(m) = models.get(a["m_renderableModel"].text()) else { continue };
            let (places, mut next) = (a["m_fragmentTransforms"].list(), 0);
            for (i, f) in a["m_aggregateMeshes"].list().iter().enumerate() {
                let place = if f["m_bHasTransform"].f() != 0.0 { next += 1; places.get(next - 1).map_or(Mat4::IDENTITY, |p| matrix(&p.floats())) } else { Mat4::IDENTITY };
                let lod = f["m_nLODGroupMask"].i();
                if lod != 0 && lod & 1 == 0 { continue; } // a coarser stand-in for when it is far away
                let c = f["m_vTintColor"].floats();
                for x in &m.meshes { out.push(Item { name: format!("{}_fragment{}", stem(&m.name), i + 1), mesh: x.clone(), model: m.clone(), only: Some(f["m_nDrawCallIndex"].i() as usize), place, skin: String::new(), tint: hue(&c, 255.0), fade: None, object: 0, clip: None }); }
            }
        }
    }
    for e in ents {
        let m = e.get("model").text();
        if !m.ends_with(".vmdl") { continue; }
        let Some(m) = models.get(m) else { continue }; let place = e.place() * m.rest();
        // What the game keeps track of stays apart. Without that, what only shows in some modes is left out.
        let (off, tint) = (e.yes("startdisabled"), e.vec("rendercolor").filter(|c| c.len() > 2).map_or(Vec3::ONE, |c| Vec3::new(c[0], c[1], c[2]) / 255.0)); let kept = objects::CLASSES.contains(&e.class()) && (e.class() != "func_brush" || off || !e.text("targetname").is_empty());
        let object = match &mut objects { Some(o) if kept => { let (p, a) = (e.v3("origin", Vec3::ZERO), e.v3("angles", Vec3::ZERO)); let mut more = json!({ "class": e.class(), "hash": format!("{:x}", crate::files::resource_hash(&m.name)), "at": p.to_array(), "ang": a.to_array() }); if off { more["off"] = json!(1); } if let Some(s) = objects::noises(e.class(), &|k| e.text(k).to_string()) { more["noise"] = s; } if e.class() == "func_breakable" { more["pane"] = json!(1); } o.add(models, &m, e.class(), &e.text("skin"), tint, place, None, true, more) } _ if off => continue, _ => 0 };
        for x in &m.meshes { out.push(Item { name: format!("{}.{} <{}>", stem(&m.name), x.name, e.class()), mesh: x.clone(), model: m.clone(), only: None, place, skin: e.text("skin"), tint, fade: None, object, clip: None }); }
    }
    out
}

/// Turn packed into 32 bits: 11 bits of x, 10 of y, 10 of z and the sign of w.
fn unpack_turn(q: u32) -> Quat {
    let (x, y, z) = ((q & 0x7ff) as f32 * (2.0 / 2047.0) - 1.0, (q >> 11 & 0x3ff) as f32 * (2.0 / 1023.0) - 1.0, (q >> 21 & 0x3ff) as f32 * (2.0 / 1023.0) - 1.0);
    let w = (1.0 - (x * x + y * y + z * z).min(0.999999)).sqrt();
    Quat::from_xyzw(x, y, z, if q >> 31 != 0 { -w } else { w }).normalize()
}
fn scatter(v: u32) -> f32 { let mut h = v.wrapping_add(374761393); h = 668265263u32.wrapping_mul(h.rotate_left(17)); h = 2246822519u32.wrapping_mul(h ^ h >> 15); h = 3266489917u32.wrapping_mul(h ^ h >> 13); ((h ^ h >> 16) as f64 / 4294967296.0) as f32 }

/// Tufts of grass, leaves and litter strewn over the ground, each kind with a model of its own and thousands of places.
fn strewn(models: &mut Models, nodes: &[Kv]) -> Vec<Item> {
    let mut out = vec![];
    for o in nodes.iter().flat_map(|n| n["m_clutterSceneObjects"].list()) {
        let (places, name) = (o["m_instancePositions"].list(), o["m_renderableModel"].text());
        if places.is_empty() { continue; }
        let Some(m) = models.get(name) else { continue };
        let (mut lo, mut hi) = (Vec3::MAX, Vec3::MIN);
        for x in &m.meshes { for d in &x.draws { if let Some((v, f)) = d.buffers.iter().find_map(|b| { let v = x.vertices.get(*b)?; Some((v, v.field("POSITION", 0)?)) }) { if let Ok((p, _)) = v.floats(f, &(0..v.count)) { for p in p { let p = vec3(p[0], p[1], p[2]) * UNIT; lo = lo.min(p); hi = hi.max(p); } } } } }
        let radius = (hi - lo).length() / 2.0;
        let mut order = HashMap::new();
        for t in o["m_tiles"].list() { let (a, b) = (t["m_nFirstInstance"].i(), t["m_nLastInstance"].i()); for i in a..b { order.insert(i, ((i - a) as u32, (b - a) as u32)); } }
        let (end, begin) = (o["m_flEndCullSize"].f(), o["m_flBeginCullSize"].f());
        for (i, p) in places.iter().enumerate() {
            // They fade where they would cover less than a certain share of the picture, some a little sooner than others.
            let (s, (k, n)) = (o["m_instanceScales"][i].number().unwrap_or(1.0) as f32, order.get(&(i as i64)).copied().unwrap_or((0, 1)));
            let (sooner, size, p) = (0.5 * end * scatter(k) * (k as f32 / n as f32), radius * s * 0.75, p.floats());
            let c = o["m_instanceTintSrgb"][i].floats();
            let fade = Fade { gone: size / (end + sooner), full: size / (begin.max(end) + sooner), tint: if c.len() > 2 { [c[0] / 255.0, c[1] / 255.0, c[2] / 255.0] } else { [1.0; 3] } };
            let place = Mat4::from_scale_rotation_translation(Vec3::splat(s), unpack_turn(o["m_InstanceOrientations32"][i].i() as u32), vec3(p[0], p[1], p[2]));
            for x in &m.meshes { out.push(Item { name: String::new(), mesh: x.clone(), model: m.clone(), only: None, place, skin: String::new(), tint: Vec3::ONE, fade: Some(fade), object: 0, clip: None }); }
        }
    }
    out
}

// ---- geometry ------------------------------------------------------------------------------

/// Position, direction, side, two picture coordinates, light map, paint, layers, second picture coordinates, tint: 48 bytes.
type Vertex = [u32; 12];
fn u8_(x: f32) -> u32 { (x.clamp(0.0, 1.0) * 255.0).round() as u32 }
fn u16_(x: f32) -> u32 { (x.clamp(0.0, 1.0) * 65535.0).round() as u32 }
fn i8s(v: Vec3, w: i32) -> u32 { let f = |x: f32| (x * 127.0).round() as i32 as u32 & 0xff; f(v.x) | f(v.y) << 8 | f(v.z) << 16 | (w as u32 & 0xff) << 24 }

/// Everything of one material in one cell of the map.
struct Batch { mat: usize, v: Vec<Vertex>, i: Vec<u32>, object: u32 }
/// A draw call of an object, and the material it gets.
struct Job<'a> { item: &'a Item, draw: usize, mat: usize, hue: [u32; 3], lit: bool, light: [f32; 2], plant: bool }

/// The triangles of one draw call, sorted into cells.
fn cut(j: &Job) -> Result<Vec<(usize, Vec<Vertex>, Vec<u32>)>> {
    let (item, mesh) = (j.item, &j.item.mesh); let d = &mesh.draws[j.draw];
    let (index, span) = mesh.corners(d)?;
    if index.is_empty() { return Ok(vec![]); }
    let find = |n: &str, k: usize| mesh.find(d, n, k);
    let get = |n: &str, k: usize| find(n, k).map(|(v, f)| v.floats(f, &span)).transpose();
    let pos = get("POSITION", 0)?.context("no positions")?.0;
    let (nv, nf) = find("NORMAL", 0).context("no normals")?;
    let (nor, tan) = nv.frames(nf, d.squeezed, &span)?;
    let tan = match tan { Some(t) => Some(t), None => get("TANGENT", 0)?.map(|t| t.0.into_iter().map(glam::Vec4::from_array).collect()) };
    let (uv, second) = (get("TEXCOORD", 0)?, get("TEXCOORD", 1)?);
    let light = if j.lit { get("TEXCOORD", 3)? } else { None };
    let (paint, lay) = colours(mesh, d, j.plant);
    let (paint, lay) = (paint.map(|(v, f)| v.floats(f, &span)).transpose()?, lay.map(|(v, f)| v.floats(f, &span)).transpose()?);
    // Into metres with Y up.
    let swap = Mat4::from_cols(vec3(0.0, 0.0, UNIT).extend(0.0), vec3(UNIT, 0.0, 0.0).extend(0.0), vec3(0.0, UNIT, 0.0).extend(0.0), glam::Vec4::W);
    let m = swap * item.place; let turn = Mat3::from_mat4(m);
    let flip = item.place.determinant() < 0.0;
    let base = |i: u32| i + d.base as u32 - span.start as u32;
    ensure!(pos.len() == span.len() && nor.len() == span.len(), "vertices cut short");
    let mut tri: Vec<(u32, u32)> = index.chunks_exact(3).enumerate().map(|(t, c)| { let p = pos[base(c[0]) as usize]; let w = m.transform_point3(vec3(p[0], p[1], p[2])); let c = |x: f32| ((x / CELL).floor() as i32 + 1024).clamp(0, 2047) as u32; (if item.object > 0 { 1 << 30 | item.object } else { c(w.x) * 2048 + c(w.z) }, t as u32) }).collect();
    tri.sort_unstable();
    let (mut out, mut slot, mut from) = (vec![], HashMap::<u32, u32>::new(), 0);
    while from < tri.len() {
        let cell = tri[from].0; let to = from + tri[from..].partition_point(|t| t.0 == cell);
        slot.clear();
        let (mut v, mut i) = (Vec::<Vertex>::new(), Vec::with_capacity((to - from) * 3));
        for &(_, t) in &tri[from..to] {
            for k in if flip { [0, 2, 1] } else { [0, 1, 2] } {
                let s = base(index[t as usize * 3 + k]);
                i.push(*slot.entry(s).or_insert_with(|| {
                    let s = s as usize; let mut o = [0u32; 12];
                    let p = m.transform_point3(vec3(pos[s][0], pos[s][1], pos[s][2]));
                    o[0] = p.x.to_bits(); o[1] = p.y.to_bits(); o[2] = p.z.to_bits();
                    let sign = if tan.as_ref().map_or(1.0, |t| t[s].w) * if flip { -1.0 } else { 1.0 } < 0.0 { -127 } else { 127 };
                    o[3] = i8s((turn * nor[s]).normalize_or_zero(), sign); o[4] = tan.as_ref().map_or(127, |t| i8s((turn * t[s].truncate()).normalize_or_zero(), 0));
                    if let Some(u) = &uv { o[5] = u.0[s][0].to_bits(); o[6] = u.0[s][1].to_bits(); }
                    if let Some(f) = &item.fade { o[7] = u16_(f.gone / REACH) | u16_(f.full / REACH) << 16; }
                    if let Some(l) = &light { o[7] = u16_(l.0[s][0] * j.light[0]) | u16_(l.0[s][1] * j.light[1]) << 16; }
                    let four = |c: &[f32; 4], n: usize, d: u32| (0..4).fold(0, |a, i| a | if i < n { u8_(c[i]) } else { d } << (8 * i));
                    o[8] = if let Some(f) = item.fade.filter(|f| f.tint.iter().any(|x| *x < 1.0)) { four(&[f.tint[0], f.tint[1], f.tint[2], 1.0], 4, 255) } else { paint.as_ref().map_or(u32::MAX, |(c, n)| four(&c[s], *n, 255)) };
                    o[9] = lay.as_ref().map_or(0, |(c, n)| four(&c[s], *n, 0));
                    if let Some(u) = &second { o[10] = half::f16::from_f32(u.0[s][0]).to_bits() as u32 | (half::f16::from_f32(u.0[s][1]).to_bits() as u32) << 16; }
                    o[11] = j.hue[0] | j.hue[1] << 8 | j.hue[2] << 16 | 255 << 24;
                    v.push(o); v.len() as u32 - 1
                }));
            }
        }
        if let Some((c, thick)) = &item.clip { (v, i) = objects::clip(v, i, c, if j.plant { 0.0 } else { *thick }); if i.is_empty() { from = to; continue; } }
        out.push((cell as usize, v, i)); from = to;
    }
    Ok(out)
}

type Place<'a> = (&'a crate::convert::model::Vertices, &'a crate::convert::model::Field);
/// Where a mesh keeps the paint of its author, and where the shares of its layers (or how much the wind moves it).
fn colours<'a>(mesh: &'a Mesh, d: &crate::convert::model::Draw, plant: bool) -> (Option<Place<'a>>, Option<Place<'a>>) {
    let find = |n: &str, k: usize| mesh.find(d, n, k);
    let (colour, blend) = (find("COLOR", 0), find("TEXCOORD", 4));
    let plain = colour.is_some_and(|c| c.1.tells == "Color" || c.1.tells.is_empty() && plant);
    (colour.filter(|_| !plain), blend.or(colour.filter(|_| plain)))
}

/// Tools of the map's author that nobody is meant to see.
pub fn hidden(m: &str) -> bool { m.starts_with("materials/tools/") && !m.contains("black") || ["retakes_", "toolsclip", "toolsnodraw", "toolsskybox", "toolstrigger", "toolsinvisible", "toolsblocklight", "toolsblock"].iter().any(|t| m.contains(t)) }

struct Made { mats: Vec<Map<String, Value>>, tex: Vec<Vec<(&'static str, String, &'static str)>>, surfaces: Vec<Option<String>>, batches: Vec<Batch>, skipped: usize }

/// Gathers all faces by material and cell.
fn geometry(files: &GameFiles, items: &[Item], light: [f32; 2]) -> Result<Made> {
    let (mut known, mut told) = (HashMap::<String, Option<Material>>::new(), HashMap::<(String, [u32; 3]), (usize, [u32; 3])>::new());
    let (mut plans, mut index, mut out) = (Vec::<(crate::convert::matl::Plan, String, Option<String>)>::new(), HashMap::<String, usize>::new(), Made { mats: vec![], tex: vec![], surfaces: vec![], batches: vec![], skipped: 0 });
    let mut jobs = vec![];
    for item in items {
        for (k, d) in item.mesh.draws.iter().enumerate().filter(|(k, _)| item.only.is_none_or(|o| o == *k)) {
            let name = item.model.material(&item.skin, &d.material);
            if hidden(name) || d.count == 0 { out.skipped += 1; continue; }
            let c: [f64; 3] = std::array::from_fn(|i| linear(item.tint[i] as f64) * d.tint[i] as f64);
            let key = (name.to_string(), c.map(|x| (x as f32).to_bits()));
            // Props share materials but each has a tint of its own. Kept with the vertices, it leaves a fraction of the materials to be drawn one by one.
            let (plan, hue) = if let Some(p) = told.get(&key) { *p } else {
                let Some(m) = known.entry(key.0.clone()).or_insert_with(|| Material::read(files, name)) else { out.skipped += 1; continue };
                let mut p = describe(m, c);
                let has = p.d.contains_key("env"); let from = if has { "model" } else { "tint" };
                let v: Vec<f64> = p.d[from].as_array().map(|a| a.iter().map(|x| x.as_f64().unwrap_or(1.0)).collect()).unwrap_or_default();
                p.d.insert("tint".into(), json!([1, 1, 1])); if has { p.d.insert("model".into(), json!([1, 1, 1, v[3]])); }
                let mut bare = p.d.clone(); bare.insert("name".into(), json!(""));
                let text = format!("{}{:?}", Value::Object(bare), p.tex);
                plans.push((p, text, m.surface()));
                let r = (plans.len() - 1, [0, 1, 2].map(|i| u8_((v[i].max(0.0) as f32).sqrt()))); told.insert(key, r); r
            };
            let mesh = &item.mesh;
            let find = |n: &str, k: usize| mesh.find(d, n, k);
            // Places in the light map outside of it mean there is none.
            let lit = item.fade.is_none() && find("TEXCOORD", 3).is_some_and(|(v, f)| f.format == 35 || mesh.corners(d).and_then(|(_, r)| v.floats(f, &r)).is_ok_and(|(l, _)| l.iter().all(|u| u[0] >= -1e-3 && u[1] >= -1e-3 && u[0] <= 1.001 && u[1] <= 1.001)));
            let plant = p_shader(&plans[plan].0).contains("foliage");
            let (paint, _) = colours(mesh, d, plant);
            let tinted = item.fade.is_some_and(|f| f.tint.iter().any(|x| *x < 1.0));
            let painted = paint.is_some() || tinted;
            let (p, text, surface) = &plans[plan];
            let mk = format!("{}{}{}{text}", if item.fade.is_some() { "strewn " } else { "" }, if lit { "L" } else { "" }, if painted { "c" } else { "" });
            let mat = *index.entry(mk).or_insert_with(|| {
                let mut x = p.d.clone();
                x.insert("lit".into(), json!(lit as i32));
                let m = known[&d_name(item, d)].as_ref().unwrap();
                if painted && x["shader"] != "csgo_foliage" && (x.contains_key("env") || find("TEXCOORD", 4).is_none() || m.on("F_PAINT_VERTEX_COLORS") || m.on("F_VERTEX_COLOR")) { x.insert("paint".into(), json!(1)); }
                if item.fade.is_some() { x.insert("strewn".into(), json!(0)); if tinted { x.insert("paint".into(), json!(1)); } }
                out.mats.push(x); out.tex.push(p.tex.clone()); out.surfaces.push(surface.clone()); out.mats.len() - 1
            });
            if let Some(f) = item.fade { let x = &mut out.mats[mat]["strewn"]; let g = (f.gone as f64 * 10.0).round() / 10.0; if g > x.as_f64().unwrap_or(0.0) { *x = json!(g); } }
            jobs.push(Job { item, draw: k, mat, hue, lit, light, plant });
        }
    }
    let pieces: Vec<Vec<(usize, Vec<Vertex>, Vec<u32>)>> = jobs.par_iter().map(|j| cut(j).unwrap_or_else(|e| { eprintln!("{}: {e:#}", j.item.name); vec![] })).collect();
    let mut place = HashMap::<(usize, usize), usize>::new();
    let mut groups: Vec<(usize, Vec<(Vec<Vertex>, Vec<u32>)>, u32)> = vec![];
    for (j, l) in jobs.iter().zip(pieces) { for (cell, v, i) in l { let g = *place.entry((j.mat, cell)).or_insert_with(|| { groups.push((j.mat, vec![], j.item.object)); groups.len() - 1 }); groups[g].1.push((v, i)); } }
    groups.sort_by_key(|g| g.0);
    out.batches = groups.into_par_iter().map(|(mat, l, object)| { let mut b = Batch { object, mat, v: Vec::with_capacity(l.iter().map(|x| x.0.len()).sum()), i: Vec::with_capacity(l.iter().map(|x| x.1.len()).sum()) }; for (v, i) in l { let n = b.v.len() as u32; b.v.extend(v); b.i.extend(i.into_iter().map(|x| x + n)); } b }).collect();
    Ok(out)
}
fn p_shader(p: &crate::convert::matl::Plan) -> &str { p.d["shader"].as_str().unwrap_or("") }
fn d_name(item: &Item, d: &crate::convert::model::Draw) -> String { item.model.material(&item.skin, &d.material).to_string() }

/// A batch with its triangles in a good order, its simplified levels and its box.
struct Ready { object: u32, mat: usize, v: Vec<Vertex>, levels: Vec<Vec<u32>>, lo: Vec3, hi: Vec3, drawn: usize }
fn prepare(b: Batch, simple: bool) -> Ready {
    let (n, mut i, object) = (b.v.len(), vec![0u32; b.i.len()], b.object);
    let mut remap = vec![0u32; n];
    let unique = unsafe { meshopt::ffi::meshopt_optimizeVertexCache(i.as_mut_ptr(), b.i.as_ptr(), i.len(), n); meshopt::ffi::meshopt_optimizeVertexFetchRemap(remap.as_mut_ptr(), i.as_ptr(), i.len(), n) };
    for x in &mut i { *x = remap[*x as usize]; }
    let (mut v, mut lo, mut hi) = (vec![[0u32; 12]; unique], Vec3::MAX, Vec3::MIN);
    for (x, r) in b.v.iter().zip(&remap) { if *r != u32::MAX { v[*r as usize] = *x; let p = Vec3::from_array([0, 1, 2].map(|k| f32::from_bits(x[k]))); lo = lo.min(p); hi = hi.max(p); } }
    let drawn = i.len();
    let mut levels = vec![i];
    if drawn > 384 && simple {
        // What a simplified level must keep besides the shape: texture and lightmap coordinates, and the direction.
        let look: Vec<[f32; 7]> = v.iter().map(|x| { let n = |k: u32| (x[3] >> (8 * k)) as u8 as i8 as f32 / 127.0; [f32::from_bits(x[5]), f32::from_bits(x[6]), (x[7] & 0xffff) as f32 / 65535.0, (x[7] >> 16) as f32 / 65535.0, n(0), n(1), n(2)] }).collect();
        for error in LEVELS {
            let last = levels.last().unwrap();
            let mut less = vec![0u32; last.len()]; let weights = [1.5f32, 1.5, 60.0, 60.0, 0.06, 0.06, 0.06];
            const ABSOLUTE: u32 = 1 << 2; const PRUNE: u32 = 1 << 3;
            let k = unsafe { meshopt::ffi::meshopt_simplifyWithAttributes(less.as_mut_ptr(), last.as_ptr(), last.len(), v.as_ptr() as *const f32, unique, 48, look.as_ptr() as *const f32, 28, weights.as_ptr(), 7, std::ptr::null(), 0, error, ABSOLUTE | PRUNE, std::ptr::null_mut()) };
            if k as f32 > last.len() as f32 * 0.8 { break; } // not worth another level
            less.truncate(k); levels.push(less);
        }
    }
    Ready { object, mat: b.mat, v, levels, lo, hi, drawn }
}

pub struct Report { pub info: Value, pub surfaces: Vec<Option<String>> }

/// Finds the packages of a map: the map itself first, then the assets some community maps bring along.
pub fn packages(game: &Path, name: &str) -> Vec<std::path::PathBuf> { [game.join("csgo/maps").join(format!("{name}.vpk")), game.join("csgo_community_addons").join(name).join(format!("{name}_dir.vpk"))].into_iter().filter(|f| f.is_file()).collect() }

/// Everything about the geometry of a map or of a part of one, once it has been written to its file.
pub struct Laid { pub table: Vec<Value>, pub ranges: Vec<Value>, /// To which thing each of them belongs.
    pub own: Vec<u32>, pub vertices: usize, pub indices: usize, pub lo: Vec3, pub hi: Vec3, pub drawn: usize, pub mats: Vec<Map<String, Value>>, pub tex: Vec<Vec<(&'static str, String, &'static str)>>, pub surfaces: Vec<Option<String>> }
fn lay(made: Made, out: &Path) -> Result<Laid> {
    let simple: Vec<bool> = made.mats.iter().map(|m| matches!(m["blend"].as_str(), Some("opaque" | "mask")) && !m.contains_key("strewn")).collect();
    let ready: Vec<Ready> = made.batches.into_par_iter().map(|b| { let s = simple[b.mat]; prepare(b, s) }).collect();

    // One vertex and one index buffer for the whole map: the viewer never has to switch buffers.
    let mut parts: Vec<Vec<&Ready>> = vec![vec![]]; let mut n = 0;
    for r in &ready { if n + r.v.len() > PART && n > 0 { parts.push(vec![]); n = 0; } parts.last_mut().unwrap().push(r); n += r.v.len(); }
    let packed: Vec<(Vec<u8>, usize, Vec<u8>, usize, Vec<Vec<usize>>)> = parts.par_iter().map(|p| {
        let (mut v, mut i, mut first, mut spans) = (Vec::<Vertex>::new(), Vec::<u32>::new(), vec![], vec![vec![]; p.len()]);
        for r in p { first.push(v.len() as u32); v.extend(&r.v); }
        // Their vertices, then the triangles of every level of detail, one level after the other; numbered within the part, which packs far better.
        for level in 0..=LEVELS.len() { for (k, r) in p.iter().enumerate() { if let Some(l) = r.levels.get(level) { spans[k].extend([i.len(), l.len()]); i.extend(l.iter().map(|x| x + first[k])); } } }
        Ok((meshopt::encode_vertex_buffer(&v)?, v.len(), meshopt::encode_index_buffer(&i, v.len())?, i.len(), spans))
    }).collect::<Result<_>>()?;
    let mut f = std::io::BufWriter::new(std::fs::File::create(out.join("geometry.bin"))?);
    let (mut pos, mut vbase, mut ibase, mut table, mut ranges, mut own) = (0usize, 0usize, 0usize, vec![], vec![], vec![]);
    for (p, (ev, nv, ei, ni, spans)) in parts.iter().zip(&packed) {
        f.write_all(ev)?; f.write_all(ei)?;
        table.push(json!({ "v": [pos, ev.len(), nv], "i": [pos + ev.len(), ei.len(), ni] }));
        let two = |x: f32| (x as f64 * 100.0).round() / 100.0;
        own.extend(p.iter().map(|r| r.object));
        for (r, s) in p.iter().zip(spans) { let mut o = vec![json!(r.mat), json!(ibase + s[0]), json!(s[1])]; o.extend([r.lo.x, r.lo.y, r.lo.z, r.hi.x, r.hi.y, r.hi.z].iter().map(|x| json!(two(*x)))); for l in s[2..].chunks(2) { o.extend([json!(ibase + l[0]), json!(l[1])]); } ranges.push(Value::Array(o)); }
        pos += ev.len() + ei.len(); vbase += nv; ibase += ni;
    }
    f.flush()?;
    let (lo, hi) = ready.iter().filter(|r| r.object == 0).fold((Vec3::MAX, Vec3::MIN), |(a, b), r| (a.min(r.lo), b.max(r.hi)));
    let drawn: usize = ready.iter().map(|r| r.drawn).sum();
    drop(parts); drop(ready); drop(packed);
    Ok(Laid { table, ranges, own, vertices: vbase, indices: ibase, lo, hi, drawn, mats: made.mats, tex: made.tex, surfaces: made.surfaces })
}
/// Orders the pictures of all materials and notes their numbers.
pub fn pictures(pack: &mut Pack, mut mats: Vec<Map<String, Value>>, named: &[Vec<(&'static str, String, &'static str)>], most: usize) -> Vec<Map<String, Value>> {
    for (m, t) in mats.iter_mut().zip(named) {
        let mut x = Map::new();
        for (k, file, slot) in t { let id = pack.add(file, slot, None, if ["Color", "Normal", "Height"].iter().any(|w| slot.contains(w)) { most } else { most / 2 }); if id >= 0 { x.insert(k.to_string(), json!(id)); } }
        m.insert("tex".into(), Value::Object(x));
    }
    mats
}
/// Packs things into the files of a part of a map.
pub fn bundle(files: &GameFiles, items: &[Item], out: &Path) -> Result<Laid> { std::fs::create_dir_all(out)?; lay(geometry(files, items, [1.0; 2])?, out) }

/// Converts one map, or the small far-away world around one, into `out`.
pub fn convert(files: &GameFiles, version: &str, name: &str, out: &Path, inner: bool, tell: &dyn Fn(&str)) -> Result<Report> {
    std::fs::create_dir_all(out)?;
    if !inner { tell(tr!("Reading the map from the game's files", "게임 파일에서 맵을 읽는 중")); }
    let (w, nodes, ents) = world(files, name)?;
    // The light map is larger than what is used of it.
    let light = { let v = w["m_worldLightingInfo"]["m_vLightmapUvScale"].floats(); if v.len() > 1 { [v[0], v[1]] } else { [1.0; 2] } };
    let mut models = Models::new(files);
    let mut objects = Objects::default(); let mut all = items(&mut models, &nodes, &ents, Some(&mut objects)); all.extend(objects.pieces());
    all.extend(strewn(&mut models, &nodes));
    drop((models, nodes));
    if !inner { tell(tr!("Putting the geometry together", "지오메트리를 묶는 중")); }
    let made = geometry(files, &all, light)?;
    drop(all);
    if !inner { tell(&trf!("Geometry: {} batches, {} materials, {} tool faces left out", "지오메트리: 묶음 {}개, 재질 {}개, 도구용 면 {}개 제외", made.batches.len(), made.mats.len(), made.skipped)); }
    let laid = lay(made, out)?; let things = objects.finish(&laid, out)?;
    let Laid { table, ranges, vertices: vbase, indices: ibase, lo, hi, drawn, mats, tex: named, surfaces, .. } = laid;

    if !inner { tell(tr!("Collecting the textures", "원본 텍스처를 모으는 중")); }
    let mut pack = Pack::new(files); let mats = pictures(&mut pack, mats, &named, 2048);
    let mut light = |n: &str| pack.add(&format!("maps/{name}/lightmaps/{n}.vtex"), "", None, 8192);
    let lm = json!({ "color": light("irradiance"), "dir": light("directional_irradiance"), "shadow": light("direct_light_shadows") });
    let one = |c: &str| ents.iter().find(|e| e.class() == c);
    let skies: Vec<&Entity> = ents.iter().filter(|e| e.class() == "env_sky").collect();
    let sky = skies.iter().find(|e| !e.yes("StartDisabled")).or(skies.first());
    let (mut sky_tex, mut bias) = (-1, 0.0);
    if let Some(m) = sky.and_then(|s| Material::read(files, s.text("skyname").trim_end_matches("_c"))) {
        bias = m.float("g_flBrightnessExposureBias").unwrap_or(0.0);
        let mut l: Vec<&str> = m.first(&["g_tSkyTexture", "g_tSkyCubemap"]).into_iter().collect(); let mut more: Vec<&str> = m.all_textures().map(String::as_str).collect(); more.sort(); l.extend(more);
        for t in l { let id = pack.add(t, "", Some(false), 2048); if id >= 0 && pack.is_cube(id) { sky_tex = id; break; } }
    }
    let read = |f: String| files.read(&f).map(|b| String::from_utf8_lossy(&b).to_string()).unwrap_or_default();
    let plan = read(format!("resource/overviews/{name}.txt"));
    let num = |k: &str, from: &str| { let i = from.find(&format!("\"{k}\""))?; from[i + k.len() + 2..].split('"').nth(1)?.trim().parse::<f64>().ok() };
    let radar = (!plan.is_empty()).then(|| {
        let (upper, lower) = (format!("panorama/images/overheadmaps/{name}_radar_psd.vtex"), format!("panorama/images/overheadmaps/{name}_lower_radar_psd.vtex"));
        json!({ "tex": pack.add(&upper, "", Some(true), 2048), "lower": if files.has(&format!("{lower}_c")) { pack.add(&lower, "", Some(true), 2048) } else { -1 }, "x": num("pos_x", &plan), "y": num("pos_y", &plan), "scale": num("scale", &plan), "split": plan.find("\"lower\"").and_then(|i| num("AltitudeMax", &plan[i..])) })
    });
    let (list, bytes) = pack.write(&out.join("textures.bin"))?;
    let v3 = |e: &Entity, k: &str| { let v = e.vec(k).unwrap_or_default(); if v.len() > 2 { json!([v[0], v[1], v[2]]) } else { json!([0, 0, 0]) } };
    let far = if inner { None } else { ents.iter().find(|e| e.class() == "skybox_reference" && { let t = e.text("targetMapName").to_lowercase(); t.contains("sky") || t.contains("backdrop") }).and_then(|r| { tell(tr!("Converting the distant backdrop", "먼 배경을 변환하는 중")); backdrop(files, version, r, out).map_err(|e| tell(&trf!("Going on without the distant backdrop: {e:#}", "먼 배경 없이 계속합니다: {e:#}"))).ok() }) };
    let sun = one("light_environment").map(|s| json!({ "angles": v3(s, "angles"), "color": v3(s, "color"), "brightness": s.num("brightness").unwrap_or(1.0), "sky": v3(s, "skycolor"), "skyIntensity": s.num("skyintensity").unwrap_or(1.0), "ambient": v3(s, "skyambientbounce") }));
    let places: Vec<Value> = ents.iter().filter(|e| e.class() == "func_bomb_target").map(|e| json!({ "site": Some(e.text("bomb_site_designation")).filter(|s| !s.is_empty()), "pos": v3(e, "origin") })).collect();
    let info = json!({
        "name": name, "stride": 48, "vertices": vbase, "indices": ibase, "parts": table, "ranges": ranges, "materials": mats, "textures": list, "textureBytes": bytes, "lightmap": lm, "bounds": [lo.x, lo.y, lo.z, hi.x, hi.y, hi.z],
        "sun": sun, "sky": { "tex": sky_tex, "bias": bias, "far": !skies.iter().any(|e| !e.yes("StartDisabled")) }, "far": far, "radar": radar, "places": places, "missing": [], "objects": things,
    });
    write_info(&out.join("map.json"), FORMAT, "version", version, &info)?;
    if !inner { tell(&trf!("{:.2}M vertices, {:.2}M triangles, {} textures, {:.0} MB", "정점 {:.2}M, 삼각형 {:.2}M, 텍스처 {}개 {:.0}MB", vbase as f64 / 1e6, drawn as f64 / 3e6, info["textures"].as_array().map_or(0, Vec::len), bytes as f64 / 1e6)); }
    Ok(Report { info, surfaces })
}

/// Descriptions begin with their format and version, so that a glance tells whether they are still good. They are written last and in one go.
pub fn write_info(file: &Path, format: u32, what: &str, version: &str, info: &Value) -> Result<()> {
    let text = info.to_string();
    let part = file.with_extension(format!("{}.part", std::process::id()));
    std::fs::write(&part, format!("{{\"format\":{format},\"{what}\":\"{version}\"{}{}", if text.len() > 2 { "," } else { "" }, &text[1..]))?;
    std::fs::rename(&part, file)?;
    Ok(())
}

fn backdrop(files: &GameFiles, version: &str, r: &Entity, out: &Path) -> Result<Value> {
    let inner = r.text("targetMapName"); let inner = inner.trim_start_matches("maps/").trim_end_matches(".vmap");
    let list = packages(&files.game, inner);
    ensure!(!list.is_empty(), "{inner}");
    let own = GameFiles::open(&files.game, &list.into_iter().chain(packages(&files.game, out.file_name().and_then(|n| n.to_str()).unwrap_or(""))).collect::<Vec<_>>())?;
    convert(&own, version, inner, &out.join("sky"), true, &|_| {})?;
    let (_, _, ents) = world(&own, inner)?;
    let cam = ents.iter().find(|e| e.class() == "sky_camera").context("no camera")?;
    let v = |e: &Entity| { let p = e.v3("origin", Vec3::ZERO); [p.x, p.y, p.z] };
    Ok(json!({ "origin": v(cam), "scale": cam.num("scale").filter(|s| *s != 0.0).unwrap_or(16.0), "at": v(r) }))
}

/// For checks: what stands in a map, one line each.
/// For checks: every entity of a map with all that is written about it.
pub fn list_entities(files: &GameFiles, name: &str) -> Result<()> { for e in world(files, name)?.2 { println!("{}", e.all().join("\t")); } Ok(()) }

/// For checks: things whose bones put them elsewhere than their corners say, and whether all bones agree.
pub fn lies(files: &GameFiles, name: &str) -> Result<()> {
    let (_, nodes, ents) = world(files, name)?; let mut models = Models::new(files); let mut seen = std::collections::BTreeMap::<String, (usize, usize)>::new();
    for i in items(&mut models, &nodes, &ents, None) { let e = seen.entry(i.model.name.clone()).or_default(); if i.name.contains('<') { e.1 += 1; } else { e.0 += 1; } }
    let far = |a: &Mat4, b: &Mat4| a.to_cols_array().iter().zip(b.to_cols_array()).enumerate().map(|(i, (x, y))| (x - y).abs() * if i > 11 { 0.05 } else { 1.0 }).fold(0.0f32, f32::max);
    for (n, (fixed, placed)) in seen { let Some(m) = models.get(&n) else { continue }; let l = m.puts(); if l.is_empty() || l.iter().all(|p| far(&p.1, &Mat4::IDENTITY) < 0.01) { continue; }
        let (_, q, t) = l[0].1.to_scale_rotation_translation(); println!("{name}\t{n}\t{fixed} fixed {placed} placed\t{} bones {}\tturned {:?} by {:.0} moved {:.1}", l.len(), if l.iter().all(|p| far(&p.1, &l[0].1) < 0.01) { "agree" } else { "DIFFER" }, q.to_axis_angle().0.to_array().map(|x| (x * 100.0).round() / 100.0), q.to_axis_angle().1.to_degrees(), t); }
    Ok(())
}
pub fn list(files: &GameFiles, name: &str) -> Result<()> {
    let (_, nodes, ents) = world(files, name)?;
    let l = items(&mut Models::new(files), &nodes, &ents, None);
    let mut out = String::new();
    for i in &l {
        for (k, d) in i.mesh.draws.iter().enumerate().filter(|(k, _)| i.only.is_none_or(|o| o == *k)) {
            let f: Vec<String> = d.buffers.iter().filter_map(|b| i.mesh.vertices.get(*b)).flat_map(|v| &v.fields).map(|f| format!("{}{}:{}:{}", f.name, f.index, f.format, f.tells)).collect();
            let t = i.place.w_axis;
            out += &format!("{}\t{}\t{}\t{}\t{:?}\t{:.1},{:.1},{:.1}\t{k}\t{}\t{:?}\t{}\n", i.name, d.material, d.count, d.vertices, i.tint.to_array(), t.x, t.y, t.z, f.join(" "), d.tint.to_array(), i.skin);
        }
    }
    print!("{out}");
    Ok(())
}
