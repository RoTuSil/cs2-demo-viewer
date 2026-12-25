//! The map: its materials, its light, and the small far-away world around it.
use crate::gfx::{self, Block, Defines, Picture, Program, Programs, Stream, Target, Wrap};
use crate::probes::Probes;
use crate::steps;
use crate::things::{Shown, Stock};
use anyhow::{Context, Result, anyhow, ensure};
use glam::{Mat4, Vec3, Vec4, camera, vec3};
use memmap2::Mmap;
use rayon::prelude::*;
use serde_json::Value;
use std::collections::HashMap;
use std::fs::File;
use std::path::Path;
use std::rc::Rc;

pub const UNIT: f32 = 0.0254; // the game uses inches with Z up; here it is metres with Y up
const MID: f32 = 28.0;
const FAR: f32 = 80.0; // beyond these distances (metres) the 1.5 cm and 5 cm levels stay below a pixel off
const INDEX: u32 = gl::UNSIGNED_INT;

pub const HANDS: f32 = 54.0;

pub fn to_world(x: f32, y: f32, z: f32) -> Vec3 { vec3(y, z, x) * UNIT }

/// Unit vector a yaw/pitch pair (degrees) looks along.
pub fn look_dir(yaw: f32, pitch: f32) -> Vec3 {
    let ((sy, cy), (sp, cp)) = (yaw.to_radians().sin_cos(), pitch.to_radians().sin_cos());
    vec3(cp * sy, -sp, cp * cy)
}

#[derive(Clone, Copy, Debug)]
pub struct Camera { pub eye: Vec3, pub dir: Vec3, pub fov: f32, pub aspect: f32, pub near: f32, pub far: f32, /// Angle from top to bottom of the lens that hands and weapons are seen through.
    pub hands: f32, /// How far the head leans to the right, in degrees.
    pub roll: f32 }

impl Camera {
    /// The way up in the picture, before what the direction takes away from it.
    pub fn up(&self) -> Vec3 { if self.roll == 0.0 { Vec3::Y } else { glam::Quat::from_axis_angle(self.dir, self.roll.to_radians()) * Vec3::Y } }
    pub fn view(&self) -> Mat4 { camera::rh::view::look_to_mat4(self.eye, self.dir, self.up()) }
    /// The lens hands and weapons are seen through in the first person.
    pub fn hands(&self) -> Mat4 { camera::rh::proj::opengl::perspective(self.hands.to_radians(), self.aspect, 0.01, 10.0) }
    pub fn projection(&self) -> Mat4 { camera::rh::proj::opengl::perspective(self.fov.to_radians(), self.aspect, self.near, self.far) }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Mix { None, Mod2x, Alpha, Add, Glass }

/// A piece of the map of one material, with up to three levels of detail.
struct Range { lo: Vec3, hi: Vec3, levels: [(u32, u32); 3], count: usize, /// The thing it belongs to, if that can break or move.
    object: u32 }
impl Range {
    /// The triangles that are enough at this distance, if there are any. Beyond `reach` (0: no end) there are none.
    fn level(&self, eye: Vec3, near: f32, reach: f32) -> Option<(u32, u32)> {
        let gap = (self.lo - eye).max(eye - self.hi).max(Vec3::ZERO).length();
        if reach > 0.0 && gap > reach { return None; }
        Some(self.levels[if gap > FAR * near && self.count > 2 { 2 } else if gap > MID * near && self.count > 1 { 1 } else { 0 }]).filter(|l| l.1 > 0)
    }
}

struct Batch { name: String, index: usize, order: f32, clear: bool, program: Rc<Program>, block: Block, at: usize, textures: Vec<u32>, ranges: Vec<Range>, reach: f32, two: bool, mix: Mix, lifted: bool, /// Whether its depth can go ahead of its colours: nothing in it is cut out, waves or fades.
    solid: bool, /// The same for what is strewn about, which fades with distance.
    early: bool, sea: bool, mask: Option<(u32, f32)> }

/// What every picture needs to know about the light of the map.
pub struct Light { pub frame: Block, pub sun: Vec3, pub sun_color: [f32; 3], pub sky_up: [f32; 3], pub haze: Vec<f32>, shared: HashMap<&'static str, u32> }

struct Geometry { vao: u32, buffers: [u32; 2] }

pub struct World {
    pub name: String, pub info: Value, geometry: Option<Geometry>, batches: Vec<Batch>, textures: Vec<u32>, made: Vec<u32>, pub short: usize, blurred: Option<Blurred>, /// The large pictures that are there in full size; the last one is the first to be missed.
    sharp: Option<Blurred>, blocks: u32, place: Option<Vec4>, backdrop: Option<Box<World>>, pub light: Option<Light>, pub probes: Probes, pub mood: Value, pub lut: u32, sun_target: u32, sky: Option<Rc<Program>>, blank: Blank, copies: Vec<Target>, pub drawn: usize, skyless: bool,
    /// Burning ground, and shots and explosions, that light what is around them: place and strength.
    pub fires: [Vec4; 4], pub flashes: [Vec4; 3], /// Flashbangs: where they are and how strong.
    pub bangs: [Vec4; crate::bangs::MOST], /// Smoke that keeps the sun off: where the middle of each cloud is, and how much of a shadow it has.
    pub smoked: [f32; 16],
    /// What weather changes in the light, by name; and the map as rain sees it: its depth, the same without comparing, the way there, and where the rain comes from.
    pub over: Vec<(&'static str, Vec<f32>)>, pub open: Option<Open>,
    /// How the sun sees what moves: three ways into its pictures, and whether there is a sun; and one over the size of the picture that is being drawn, if corners are known for it.
    pub fine: bool, /// Whether light, air and camera are those of a real place and not of the game.
    pub real: bool, /// Plants, litter and lamps on top of the map's own things, whether they are to be seen, and the lamps among them: place, direction, colour, reach, and where they hang.
    pub dress: Option<Box<World>>, pub dressed: bool, /// The lamps in the shape of the map.
    pub shines: Vec<crate::stars::Shine>, /// For every lamp of the dress where in it the light is.
    pub bulbs: Vec<crate::stars::Bulb>, /// All lamps of the dress, as they were put down, and those that light the picture that is being drawn.
    /// What can break or move, and how it is to be drawn; for large things also how it was when the sun last looked.
    pub stock: Option<Rc<Stock>>, pub shown: Shown, large: (u64, Option<std::time::Instant>), /// Where the pieces are that belong to such things: material and stretch.
    loose: Vec<(u32, u32)>, pub hung: Vec<[f32; 11]>, pub lamps: Vec<crate::lamps::LampLight>, pub moving: (Vec<f32>, bool), pub shaded: Option<[f32; 2]>,
}
pub struct Open { pub depth: u32, pub raw: u32, pub matrix: Mat4, pub from: Vec3 }

struct Blank { white: u32, black: u32, flat: u32, mid: u32, half: u32, none: u32, cube: u32 }

pub const MAP_VS: &str = include_str!("../shaders/map.vert");
const MAP_FS: &str = include_str!("../shaders/map.frag");
pub const SEA_VS: &str = include_str!("../shaders/sea.vert");
const SEA_FS: &str = include_str!("../shaders/sea.frag");
const DEPTH_FS: &str = include_str!("../shaders/depth.frag");
const SKY_VS: &str = include_str!("../shaders/sky.vert");
const SKY_FS: &str = include_str!("../shaders/sky.frag");

// ---- reading the description of a map ------------------------------------------------------

fn num(v: &Value, k: &str, d: f32) -> f32 { v.get(k).and_then(Value::as_f64).map_or(d, |x| x as f32) }
fn on(v: &Value, k: &str) -> bool { match v.get(k) { Some(Value::Bool(b)) => *b, Some(Value::Number(n)) => n.as_f64() != Some(0.0), Some(Value::Null) | None => false, _ => true } }
pub fn list(v: Option<&Value>) -> Vec<f32> { v.and_then(Value::as_array).map(|a| a.iter().flat_map(|x| if x.is_array() { list(Some(x)) } else { vec![x.as_f64().unwrap_or(0.0) as f32] }).collect()).unwrap_or_default() }
fn or(v: Option<&Value>, d: &[f32]) -> Vec<f32> { let l = list(v); if l.is_empty() { d.to_vec() } else { l } }
fn linear(c: &[f32]) -> Vec3 { let f = |x: f32| { let x = x / 255.0; if x <= 0.04045 { x / 12.92 } else { ((x + 0.055) / 1.055).powf(2.4) } }; vec3(f(c[0]), f(c[1]), f(c[2])) }

const LUMA: [f32; 3] = [0.2125, 0.7154, 0.0721];
fn luma(c: &[f32]) -> f32 { c[0] * LUMA[0] + c[1] * LUMA[1] + c[2] * LUMA[2] }

impl Batch {
    /// Everything about a material that does not change while the map is shown.
    fn fill(&mut self, m: &Value, info: &Value, place: Option<Vec4>) {
        let b = &mut self.block;
        let mut set = |k: &str, v: &[f32]| b.set(k, v);
        set("uTint1", &or(m.get("tint1"), &[1.0; 3])); set("uTint2", &or(m.get("tint2"), &[1.0; 3]));
        set("uUv", &or(m.get("uv"), &[1.0, 1.0, 0.0, 0.0])); set("uScroll", &or(m.get("scroll"), &[0.0; 2]));
        set("uCut", &[num(m, "cut", 0.5)]); set("uSoft", &[num(m, "soft", 0.5)]); set("uMetal", &[num(m, "metalness", 0.0)]); set("uGlow", &or(m.get("glow"), &[0.0, 0.0, 0.0, 1.0])); set("uSway", &[num(m, "sway", 0.0)]);
        set("uShine", &or(m.get("shine"), &[1.0; 2])); set("uOpacity", &[num(m, "opacity", 1.0)]);
        let uv2 = or(m.get("uv2"), &[1.0; 2]); set("uSeam", &[uv2[0], uv2[1], num(m, "tintB", 1.0)]);
        set("uBehind", &list(m.get("behind"))); set("uShining", &list(m.get("shining"))); set("uFilm", &list(m.get("film"))); set("uClear", &or(m.get("clear"), &[0.0, 1.0]));
        if let Some(d) = m.get("detail") { set("uDetailUv", &list(d.get("uv"))); set("uDetail", &[num(d, "amount", 1.0), num(d, "second", 0.0)]); }
        if let Some(d) = m.get("beam") { set("uFace", &list(d.get("face"))); set("uFade", &list(d.get("fade"))); set("uBoost", &[num(d, "boost", 1.0)]); set("uMasks", &list(d.get("masks"))); }
        set("uWater", &list(m.get("water")).iter().map(|x| x * 0.05).collect::<Vec<_>>());
        if let Some(p) = place { set("uPlace", &p.to_array()); }
        if let Some(Value::Object(s)) = m.get("sea") { for (k, v) in s { let mut n = String::from("u"); n.push_str(&k[..1].to_uppercase()); n.push_str(&k[1..]); n.push_str("Sea"); set(&n, &list(Some(v))); } }
        let Some(env) = m.get("env").and_then(Value::as_array) else { return };
        // The layered shader: what happens to the colours of each layer is worked out once, as a matrix.
        let layer = |n: usize| env.get(n).unwrap_or(&env[0]);
        let id = ["color", "color2", "color3"].map(|k| m["tex"].get(k).and_then(Value::as_u64));
        let (mut grade, mut lift, mut paint, mut curves, mut shade, mut height, mut uvs) = (vec![], vec![], vec![], vec![], vec![], vec![], vec![]);
        for n in 0..3 {
            let e = layer(n);
            let [c, s, br]: [f32; 3] = list(e.get("color")).try_into().unwrap_or([1.0; 3]);
            // Contrast turns around the average colour of the picture, then saturation, then brightness.
            for x in 0..3 { for y in 0..3 { grade.push(br * c * (if x == y { s } else { 0.0 } + (1.0 - s) * LUMA[x])); } }
            let a: Vec<f32> = or(id[n].and_then(|i| info["textures"].get(i as usize)).and_then(|t| t.get("average")), &[0.5; 3]).iter().map(|x| x * (1.0 - c)).collect();
            let y = luma(&a);
            lift.extend(a.iter().take(3).map(|x| br * (y + (x - y) * s))); lift.push(num(e, "all", 0.0));
            let t = list(e.get("tint")); let k = luma(&t).max(1e-4).sqrt();
            paint.extend(t.iter().map(|x| x / k)); paint.push(num(e, "paint", 0.0));
            curves.extend(list(e.get("rough"))); curves.extend(list(e.get("mask")));
            shade.extend(list(e.get("ao"))); shade.push(num(e, "bump", 1.0));
            height.extend(list(e.get("height"))); height.push(num(e, "model", 1.0)); height.push(num(e, "metal", 1.0));
            uvs.extend(list(e.get("uv")));
        }
        for (k, v) in [("uGrade", grade), ("uLift", lift), ("uPaint", paint), ("uCurves", curves), ("uShade", shade), ("uHeight", height), ("uUvs", uvs)] { set(k, &v); }
        let up = |f: &dyn Fn(&Value) -> Vec<f32>, none: [f32; 4]| -> Vec<f32> { [1, 2].iter().flat_map(|&n| match env.get(n) { Some(e) => { let v = f(e); if v.len() < 4 { none.to_vec() } else { v } } None => none.to_vec() }).collect() };
        let lay = |i: usize| move |e: &Value| list(e["lay"].get(i));
        set("uLayA", &up(&lay(0), [0.01, 1.0, 0.0, 1.0])); set("uLayB", &up(&lay(1), [0.0, 1.0, 0.0, 1.0])); set("uLayC", &up(&lay(2), [0.0, 1.0, 0.0, 1.0])); set("uFacing", &up(&lay(3), [0.0; 4]));
        set("uBorder", &up(&|e| e.get("border").map(|b| { let mut t = list(b.get("tint")); t.push(1.0); t }).unwrap_or_default(), [1.0, 1.0, 1.0, 0.0]));
        set("uBorderAt", &up(&|e| e.get("border").map(|b| list(b.get("at"))).unwrap_or_default(), [0.0; 4])); set("uBorderBy", &up(&|e| e.get("border").map(|b| list(b.get("by"))).unwrap_or_default(), [0.0, 0.0, 0.0, -1.0]));
        set("uSecond", &[0, 1, 2].map(|n| env.get(n).map_or(0.0, |e| num(e, "second", 0.0))));
        set("uModel", &or(m.get("model"), &[1.0; 4])); set("uFresh", &[num(m, "fresh", 0.0)]); set("uRange", &[num(m, "range", 1.0)]);
        set("uWet", &list(m.get("wet"))); set("uPool", &list(m.get("pool"))); set("uMud", &list(m.get("mud"))); set("uRain", &list(m.get("rain")));
        if let Some(o) = m.get("over") { set("uOverUv", &list(o.get("uv"))); set("uOver", &[num(o, "bright", 1.0), num(o, "dark", 1.0), num(o, "second", 0.0)]); set("uOverBy", &list(o.get("by"))); set("uOverMask", &list(o.get("mask"))); }
    }
}

/// Floors and walls whose picture goes on in every direction, so the line of sight can be followed into it. Things made of one piece have the parts of their picture lying about in any order.
fn deep(name: &str) -> bool {
    let has = |l: &[&str]| l.iter().any(|w| name.contains(w));
    has(&["ground", "floor", "wall", "brick", "plaster", "stone", "tile", "paver", "cladding", "asphalt", "gravel", "soil", "sidewalk", "concrete"])
        && !has(&["trim", "curb", "crate", "door", "prop", "kit", "barrel", "fountain", "sculpture", "column", "pillar", "ceiling", "wood", "metal", "fence", "railing", "window", "deco", "scaffold", "tarp", "sign", "background", "bag", "include", "siding", "vinyl", "unit", "wall_mounted", "panel", "bench", "shop"])
}
fn defines(m: &Value, part: bool) -> Defines {
    let (mut d, tex, blend) = (Defines::new(), &m["tex"], m["blend"].as_str().unwrap_or("opaque"));
    let has = |k: &str| tex.get(k).is_some();
    let layers = m.get("env").and_then(Value::as_array).map_or(0, Vec::len);
    if blend != "opaque" { d.insert(blend.to_uppercase(), 1); }
    if matches!(blend, "opaque" | "mask") { d.insert("OPAQUE".into(), 1); }
    for (k, v) in [
        ("LIT", on(m, "lit")), ("LAYERS", on(m, "layers")), ("BEHIND", on(m, "behind")), ("SHINING", on(m, "shining")), ("AROUND", on(m, "shining") && has("around")), ("TINTMASK", has("tint") && layers == 0 && !on(m, "glass")), ("GLOW", has("glow")), ("PAINT", on(m, "paint")), ("UNLIT", on(m, "unlit")),
        ("ENV", layers > 0), ("ENV2", layers > 1), ("ENV3", layers > 2), ("NORMAL3", layers > 0 && has("normal3")), ("OVER", layers > 0 && on(m, "over")), ("WET", layers > 0 && on(m, "wet")), ("BEAM", on(m, "beam")), ("WATER", on(m, "water")), ("STREWN", m.get("strewn").is_some_and(|x| !x.is_null())), ("FILM", on(m, "film")),
        ("THROUGH", has("through")), ("DETAIL", on(m, "detail")), ("DETAIL_MASK", has("detailMask")), ("DECAL", has("decal")), ("TWO_SIDED", on(m, "two")), ("SWAY", on(m, "sway") && !part), ("FARAWAY", part), ("GLASS", on(m, "glass")), ("METAL_ALPHA", on(m, "metalAlpha")), ("DECAL_OVER", on(m, "decal2")),
    ] { if v { d.insert(k.into(), 1); } }
    if layers > 1 && blend == "opaque" && !part && deep(m["name"].as_str().unwrap_or("")) { d.insert("DEEP".into(), 1); }
    if on(m, "layers") { d.insert("SEAM".into(), num(m, "seam", 2.0) as i32); }
    d
}

const SLOTS: &[(&str, &str)] = &[("color", "tColor"), ("normal", "tNormal"), ("ao", "tAo"), ("metal", "tMetal"), ("tint", "tTint"), ("glow", "tGlow"), ("color2", "tColor2"), ("normal2", "tNormal2"), ("blend", "tBlend"), ("detail", "tDetail"), ("detailMask", "tDetailMask"), ("decal", "tDecal"), ("over", "tOver"), ("color3", "tColor3"), ("normal3", "tNormal3"), ("height3", "tHeight3"), ("through", "tThrough"), ("deep", "tDeep"), ("around", "tAround")];

// ---- loading -------------------------------------------------------------------------------

/// Pictures of a pack by their numbers: those that are on the graphics card in a smaller size for now, or those that could be.
struct Blurred { file: std::sync::Arc<Mmap>, all: std::sync::Arc<Vec<Value>>, left: Vec<usize> }

/// A picture from the pack, without its finest `less` levels.
fn picture(file: &Mmap, t: &Value, less: usize, sharp: f32) -> Option<u32> {
    let at = t["offset"].as_u64().unwrap_or(0) as usize;
    let mips = t["mips"].as_array().into_iter().flatten().skip(less).map(|m| { let g = |k: &str| m[k].as_u64().unwrap_or(0) as usize; (g("w") as i32, g("h") as i32, &file[at + g("at")..at + g("at") + g("n")]) }).collect();
    gfx::upload(&Picture { format: t["format"].as_str().unwrap_or(""), srgb: on(t, "srgb"), cube: on(t, "cube"), mips }, sharp)
}

impl World {
    pub fn load(base: &Path, name: &str, programs: &mut Programs, tell: &mut dyn FnMut(&str, f32)) -> Result<World> {
        let mut known = HashMap::new(); // the map and what lies beyond it show many of the same pictures
        let mut w = World::part(&base.join(name), name, programs, None, false, false, &mut known, tell)?;
        if let Some(far) = w.info.get("far").filter(|f| !f.is_null()).cloned() {
            // Built around its own camera point at a fraction of the size: blown up again, it surrounds the map.
            let (o, at, k) = (list(far.get("origin")), list(far.get("at")), num(&far, "scale", 1.0));
            let place = Vec4::new((at[1] - o[1] * k) * UNIT, (at[2] - o[2] * k) * UNIT, (at[0] - o[0] * k) * UNIT, k);
            match World::part(&base.join(name).join("sky"), name, programs, Some(place), on(&w.info["sky"], "far"), false, &mut known, tell) {
                Ok(b) => {
                    if b.skyless { if let (Some(&t), Some(l)) = (b.info["sky"]["tex"].as_i64().and_then(|i| b.textures.get(i as usize)), w.light.as_mut()) { l.shared.insert("tSky", t); } }
                    w.backdrop = Some(Box::new(b));
                }
                Err(e) => eprintln!("backdrop: {e:#}"),
            }
        }
        w.sun_map(programs)?;
        w.settle();
        Ok(w)
    }

    /// Reads what `convert::dress` has put together for a map. `wear` puts it on.
    pub fn dress(base: &Path, name: &str, programs: &mut Programs) -> Result<World> {
        let mut w = World::part(&crate::library::dress_folder(base, name), name, programs, None, true, true, &mut HashMap::new(), &mut |_, _| {})?;
        w.hung = w.info["lamps"].as_array().into_iter().flatten().filter_map(|l| list(Some(l)).try_into().ok()).collect(); Ok(w)
    }
    pub fn wear(&mut self, mut d: World, programs: &mut Programs) -> Result<()> { d.give(&self.light.as_ref().unwrap().shared); self.dress = Some(Box::new(d)); self.dressed = false; self.show_dress(true, programs) }
    /// Shows it or not. It throws shadows and keeps rain off, so both are looked at anew.
    pub fn show_dress(&mut self, on: bool, programs: &mut Programs) -> Result<()> {
        if self.dress.is_none() || self.dressed == on { return Ok(()); } self.dressed = on;
        let old = self.sun_target; self.sun_map(programs)?; let new = self.sun_target; self.replace(old, new); if let Some(b) = &mut self.backdrop { b.replace(old, new); } if let Some(b) = &mut self.dress { b.replace(old, new); } gfx::discard(&[old], &[]);
        if let Some(o) = &mut self.open { o.from = Vec3::ZERO; } Ok(())
    }

    /// A place without a map, for demos on maps that the game does not have any more.
    pub fn empty(name: &str, programs: &mut Programs) -> Result<World> {
        let blank = Blank { white: gfx::solid([255; 4]), black: gfx::solid([0, 0, 0, 255]), flat: gfx::solid([128, 128, 200, 255]), mid: gfx::solid([128, 128, 255, 255]), half: gfx::solid([188, 188, 188, 255]), none: gfx::solid([0; 4]), cube: 0 };
        let mut w = World { name: name.into(), info: serde_json::json!({ "name": name, "bounds": [-90.0, -20.0, -90.0, 90.0, 40.0, 90.0] }), geometry: None, stock: None, shown: Shown::default(), shines: vec![], bulbs: vec![], large: (0, None), loose: vec![], batches: vec![], textures: vec![], made: vec![], short: 0, blurred: None, sharp: None, blocks: 0, place: None, backdrop: None, light: None, probes: Probes::none(), mood: Value::Null, lut: 0, sun_target: 0, sky: None, blank, copies: vec![], drawn: 0, skyless: false, fires: [Vec4::ZERO; 4], flashes: [Vec4::ZERO; 3], bangs: [Vec4::ZERO; crate::bangs::MOST], smoked: [0.0; 16], over: vec![], open: None, fine: false, real: false, dress: None, dressed: false, hung: vec![], lamps: vec![], moving: (vec![], false), shaded: None };
        w.sky = Some(programs.get(SKY_VS, SKY_FS, &Defines::new())?);
        w.read_light(Path::new("none"))?;
        w.sun_map(programs)?;
        w.settle();
        Ok(w)
    }

    fn part(dir: &Path, name: &str, programs: &mut Programs, place: Option<Vec4>, skyless: bool, bare: bool, known: &mut HashMap<[u64; 2], u32>, tell: &mut dyn FnMut(&str, f32)) -> Result<World> {
        let from = dir.join("map.json");
        let info: Value = steps::away(move || -> Result<Value> { Ok(serde_json::from_slice(&std::fs::read(&from).with_context(|| format!("{}", from.display()))?)?) })?;
        let part = place.is_some() || bare;
        ensure!(info["stride"].as_u64() == Some(48), "the map has to be converted again");
        let blank = Blank { white: gfx::solid([255; 4]), black: gfx::solid([0, 0, 0, 255]), flat: gfx::solid([128, 128, 200, 255]), mid: gfx::solid([128, 128, 255, 255]), half: gfx::solid([188, 188, 188, 255]), none: gfx::solid([0; 4]), cube: 0 };
        let mut w = World { name: name.into(), info, geometry: None, stock: None, shown: Shown::default(), shines: vec![], bulbs: vec![], large: (0, None), loose: vec![], batches: vec![], textures: vec![], made: vec![], short: 0, blurred: None, sharp: None, blocks: 0, place, backdrop: None, light: None, probes: Probes::none(), mood: Value::Null, lut: 0, sun_target: 0, sky: None, blank, copies: vec![], drawn: 0, skyless, fires: [Vec4::ZERO; 4], flashes: [Vec4::ZERO; 3], bangs: [Vec4::ZERO; crate::bangs::MOST], smoked: [0.0; 16], over: vec![], open: None, fine: false, real: false, dress: None, dressed: false, hung: vec![], lamps: vec![], moving: (vec![], false), shaded: None };
        tell(tr!("Reading the map's geometry", "맵 지오메트리를 읽는 중"), 0.0);
        let held = crate::held;
        w.stock = Stock::read(&w.info, dir).filter(|_| place.is_none()).map(Rc::new); if let Some(s) = &w.stock { w.shown = Shown::new(s); }
        held("info"); w.read_geometry(dir)?; held("geometry");
        if !part { w.probes = Probes::load(dir).unwrap_or_else(|e| { eprintln!("light probes: {e:#}"); Probes::none() }); }
        held("probes"); w.read_materials(programs)?; held("materials");
        w.read_textures(dir, known, tell)?; held("textures");
        if !part {
            w.sky = Some(programs.get(SKY_VS, SKY_FS, &Defines::new())?);
            w.read_light(dir)?;
        }
        Ok(w)
    }

    fn read_geometry(&mut self, dir: &Path) -> Result<()> {
        let file = unsafe { Mmap::map(&File::open(dir.join("geometry.bin"))?)? };
        let (nv, ni) = (self.info["vertices"].as_u64().unwrap_or(0) as usize, self.info["indices"].as_u64().unwrap_or(0) as usize);
        let mut b = [0u32; 2];
        let mut vao = 0;
        unsafe {
            gl::CreateBuffers(2, b.as_mut_ptr());
            gl::NamedBufferStorage(b[0], (nv * 48).max(48) as isize, std::ptr::null(), 0); gl::NamedBufferStorage(b[1], (ni * 4).max(4) as isize, std::ptr::null(), 0);
            gl::CreateVertexArrays(1, &mut vao);
            gl::VertexArrayVertexBuffer(vao, 0, b[0], 0, 48); gl::VertexArrayElementBuffer(vao, b[1]);
            for (at, n, kind, norm, offset) in [(0, 3, gl::FLOAT, false, 0), (1, 4, gl::BYTE, true, 12), (2, 4, gl::BYTE, true, 16), (3, 2, gl::FLOAT, false, 20), (4, 2, gl::UNSIGNED_SHORT, true, 28), (5, 4, gl::UNSIGNED_BYTE, true, 32), (6, 4, gl::UNSIGNED_BYTE, true, 36), (7, 2, gl::HALF_FLOAT, false, 40), (8, 4, gl::UNSIGNED_BYTE, true, 44)] {
                gl::EnableVertexArrayAttrib(vao, at); gl::VertexArrayAttribFormat(vao, at, n, kind, norm as u8, offset); gl::VertexArrayAttribBinding(vao, at, 0);
            }
        }
        let (mut vb, mut ib) = (0u32, 0usize);
        let jobs: Vec<([usize; 3], [usize; 3], u32, usize)> = self.info["parts"].as_array().map(|p| p.iter().map(|p| {
            let t = |k: &str| { let l = p[k].as_array().unwrap(); [0, 1, 2].map(|i| l[i].as_u64().unwrap_or(0) as usize) };
            let (v, i) = (t("v"), t("i")); let j = (v, i, vb, ib); vb += v[2] as u32; ib += i[2]; j
        }).collect()).unwrap_or_default();
        // Unpacked on the other processors, a few parts at a time: they are several times as large as in the file. While something plays, with fewer of them.
        type Part = (Result<(Vec<[u32; 12]>, Vec<u32>)>, usize, usize);
        let (tell, got) = std::sync::mpsc::sync_channel::<Part>(6);
        let many = if steps::hurried() { 2 } else { rayon::current_num_threads().max(4) };
        std::thread::spawn(move || for some in jobs.chunks(many) {
            let done: Vec<Part> = some.par_iter().map(|(v, i, vb, ib)| {
                let read = || {
                    let verts = meshopt::decode_vertex_buffer::<[u32; 12]>(&file[v[0]..v[0] + v[1]], v[2]).map_err(|e| anyhow!("vertices: {e:?}"))?;
                    let mut index = meshopt::decode_index_buffer::<u32>(&file[i[0]..i[0] + i[1]], i[2]).map_err(|e| anyhow!("indices: {e:?}"))?;
                    index.iter_mut().for_each(|x| *x += vb);
                    Ok((verts, index))
                };
                (read(), *vb as usize, *ib)
            }).collect();
            for d in done { if tell.send(d).is_err() { return; } }
        });
        // What belongs to lamps is noted on its way to the graphics card.
        let bright: Vec<bool> = self.info["materials"].as_array().into_iter().flatten().map(|m| crate::stars::lamp(m["name"].as_str().unwrap_or(""), &list(m.get("glow")))).collect(); let mut lamps: Vec<[Vec3; 3]> = vec![];
        let lit: Vec<(usize, usize)> = if self.place.is_some() { vec![] } else { self.info["ranges"].as_array().into_iter().flatten().filter(|r| r[0].as_u64().is_some_and(|m| bright.get(m as usize) == Some(&true))).map(|r| (r[1].as_u64().unwrap_or(0) as usize, r[2].as_u64().unwrap_or(0) as usize)).collect() };
        while let Some((r, vb, ib)) = steps::next(&got) {
            let (v, i) = r?;
            for (a, n) in &lit { if *a >= ib && a + n <= ib + i.len() { lamps.extend(i[a - ib..a - ib + n].chunks_exact(3).map(|t| [0, 1, 2].map(|k| { let p = &v[t[k] as usize - vb]; vec3(f32::from_bits(p[0]), f32::from_bits(p[1]), f32::from_bits(p[2])) }))); } }
            // By way of a second buffer: the graphics card alone keeps the result, and no copy stays behind in the computer's own memory.
            for (to, at, all) in [(b[0], vb * 48, bytes(&v)), (b[1], ib * 4, bytes(&i))] {
                for (k, some) in all.chunks(if steps::hurried() { 1 << 20 } else { usize::MAX }).enumerate() {
                    let from = gfx::buffer(some);
                    unsafe { gl::CopyNamedBufferSubData(from, to, 0, (at + (k << 20)) as isize, some.len() as isize); gl::DeleteBuffers(1, &from); }
                    steps::pause();
                }
            }
        }
        self.shines = crate::stars::gather(&lamps); self.bulbs = crate::stars::bulbs(&self.info, &mut self.shines); if std::env::var_os("SHINES").is_some() { println!("{}: {} lamps out of {} triangles", self.name, self.shines.len(), lamps.len()); for s in &self.shines { println!("  shine {:.2?} {:.2?}", ((s.lo + s.hi) * 0.5).to_array(), (s.hi - s.lo).to_array()); } }
        self.geometry = Some(Geometry { vao, buffers: b });
        Ok(())
    }

    fn read_materials(&mut self, programs: &mut Programs) -> Result<()> {
        let mut by: HashMap<usize, Vec<Range>> = HashMap::new(); let own: HashMap<u64, u32> = self.info["objects"]["own"].as_array().into_iter().flatten().map(|o| (o[0].as_u64().unwrap_or(0), o[1].as_u64().unwrap_or(0) as u32)).collect();
        for (i, r) in self.info["ranges"].as_array().into_iter().flatten().enumerate() {
            let v: Vec<f64> = r.as_array().unwrap().iter().map(|x| x.as_f64().unwrap_or(0.0)).collect();
            let f = |i: usize| vec3(v[i] as f32, v[i + 1] as f32, v[i + 2] as f32);
            let mut levels = [(v[1] as u32, v[2] as u32); 3];
            for l in 1..3 { if v.len() > 7 + l * 2 { levels[l] = (v[7 + l * 2] as u32, v[8 + l * 2] as u32); } }
            // The far-away world is stored small; what is in view is judged at the size it is drawn at.
            let (k, at) = self.place.map_or((1.0, Vec3::ZERO), |p| (p.w, p.truncate()));
            by.entry(v[0] as usize).or_default().push(Range { lo: f(3) * k + at, hi: f(6) * k + at, levels, count: 1 + (v.len() - 9) / 2, object: own.get(&(i as u64)).copied().unwrap_or(0) });
        }
        // All shaders are begun before the first is waited for: the driver works on many at the same time.
        for (i, m) in self.info["materials"].as_array().into_iter().flatten().enumerate() { if by.contains_key(&i) { let d = defines(m, self.place.is_some()); if on(m, "sea") { programs.begin(SEA_VS, SEA_FS, &d)?; } else { programs.begin(MAP_VS, MAP_FS, &d)?; } steps::pause(); } }
        for (i, m) in self.info["materials"].as_array().into_iter().flatten().enumerate() {
            let Some(ranges) = by.remove(&i) else { continue };
            let (d, sea, blend) = (defines(m, self.place.is_some()), on(m, "sea"), m["blend"].as_str().unwrap_or("opaque"));
            let program = if sea { programs.get(SEA_VS, SEA_FS, &d) } else { programs.get(MAP_VS, MAP_FS, &d) }.with_context(|| format!("material {}", m["name"]))?;
            let order = match blend { "mask" => 1.0, "mod2x" => 3.0, "blend" => 4.0, "add" => 5.0, _ => 0.0 };
            let mut b = Batch {
                name: m["name"].as_str().unwrap_or("").into(), index: i, order: if sea { 2.0 } else { order + if on(m, "overlay") { 0.5 } else { 0.0 } }, clear: order > 1.0, block: program.block(), program, at: 0, textures: vec![], ranges, reach: num(m, "strewn", 0.0), two: on(m, "two") || on(m, "glass"),
                early: blend == "opaque" && !sea && !on(m, "glass") && !on(m, "overlay") && !on(m, "sway") && m.get("strewn").is_some_and(|x| !x.is_null()),
                mix: match blend { _ if on(m, "glass") => Mix::Glass, "mod2x" => Mix::Mod2x, "add" => Mix::Add, "blend" => Mix::Alpha, _ => Mix::None }, lifted: on(m, "overlay") || blend == "mod2x", solid: blend == "opaque" && !sea && !on(m, "glass") && !on(m, "overlay") && !on(m, "sway") && !on(m, "beam") && num(m, "strewn", 0.0) == 0.0 && !m.get("strewn").is_some_and(|x| !x.is_null()), sea, mask: (blend == "mask").then(|| (m["tex"]["color"].as_u64().unwrap_or(0) as u32, num(m, "cut", 0.5))),
            };
            b.fill(m, &self.info, self.place);
            self.batches.push(b); steps::pause();
        }
        // Same shader after same shader; what one can see through comes last, in its given order.
        self.batches.sort_by(|a, b| a.clear.cmp(&b.clear).then(a.order.total_cmp(&b.order)).then(if a.clear { std::cmp::Ordering::Equal } else { a.program.id.cmp(&b.program.id) }));
        self.loose = self.batches.iter().enumerate().flat_map(|(i, b)| b.ranges.iter().enumerate().filter(|r| r.1.object > 0).map(move |(k, _)| (i as u32, k as u32))).collect();
        let mut all = vec![];
        for b in &mut self.batches { all.resize(all.len().next_multiple_of(256), 0); b.at = all.len(); all.extend(&b.block.bytes); }
        self.blocks = gfx::buffer(&all);
        Ok(())
    }

    fn read_textures(&mut self, dir: &Path, known: &mut HashMap<[u64; 2], u32>, tell: &mut dyn FnMut(&str, f32)) -> Result<()> {
        let file = std::sync::Arc::new(unsafe { Mmap::map(&File::open(dir.join("textures.bin"))?)? });
        let lights: Vec<i64> = ["color", "dir", "shadow"].iter().filter_map(|k| self.info["lightmap"][k].as_i64()).collect();
        let all = std::sync::Arc::new(self.info["textures"].as_array().cloned().unwrap_or_default());
        // The same picture can be there under several names; one copy is enough for all of them.
        let marks: Vec<[u64; 2]> = { let (all, file, lights, slow) = (all.clone(), file.clone(), lights.clone(), steps::hurried()); steps::away(move || {
            let one = |(i, t): (usize, &Value)| { let (at, n) = (t["offset"].as_u64().unwrap_or(0) as usize, t["bytes"].as_u64().unwrap_or(0) as usize); let kind = format!("{}{}{}{}{}", t["format"], t["srgb"], t["cube"], t["mips"], lights.contains(&(i as i64))); mark(&[&mark(&[kind.as_bytes()]).map(u64::to_le_bytes).concat(), &file[at..at + n]]) };
            // This also brings the file into memory, so that nothing waits for the disk later.
            if slow { all.iter().enumerate().map(one).collect() } else { all.par_iter().enumerate().map(one).collect() }
        }) };
        // Where the graphics card has too little room, large pictures come without their finest one or two levels at first: those that only shape the light before colours.
        // Without that Windows moves things back and forth between card and memory, and playback stutters. `sharpen` brings the rest as soon as there is room.
        let mut less = vec![0usize; all.len()];
        let (mut need, mut seen, mut big) = (0, std::collections::HashSet::new(), vec![]);
        {
            for (i, t) in all.iter().enumerate() { if known.contains_key(&marks[i]) || !seen.insert(marks[i]) { continue; } let n = t["bytes"].as_u64().unwrap_or(0); need += n; let m = &t["mips"][0]; if t["mips"].as_array().is_some_and(|m| m.len() > 4) && !on(t, "cube") && !lights.contains(&(i as i64)) && m["w"].as_u64().max(m["h"].as_u64()) >= Some(1024) { big.push((on(t, "srgb"), n, i)); } }
            big.sort_by_key(|b| (b.0, std::cmp::Reverse(b.1)));
        }
        if let Some(room) = gfx::free().map(|r| r.saturating_sub(self.spare())) {
            for (level, saved) in [(1, 12), (2, 3)] { for b in &big { if need <= room { break; } less[b.2] = level; need -= b.1 * saved / 16; } }
            let left: Vec<usize> = big.iter().rev().map(|b| b.2).filter(|i| less[*i] > 0).rev().collect(); // colours are taken from the end, so they are sharp first
            if !left.is_empty() { self.short = left.len(); self.blurred = Some(Blurred { file: file.clone(), all: all.clone(), left }); }
        }
        self.sharp = Some(Blurred { file: file.clone(), all: all.clone(), left: big.iter().rev().map(|b| b.2).filter(|i| less[*i] == 0).collect() });
        let mut late = vec![];
        for (i, t) in all.iter().enumerate() {
            if let Some(id) = known.get(&marks[i]) { self.textures.push(*id); continue; }
            // Another program may take what there was while this goes on. The driver does not take a no well, so it must not come to that.
            if i % 8 == 0 && crate::short::left() < crate::short::LAST { late.extend((i..all.len().min(i + 8)).filter(|i| less[*i] < 2 && big.iter().any(|b| b.2 == *i))); }
            if late.contains(&i) { less[i] = 2; }
            let id = picture(&file, t, less[i], if lights.contains(&(i as i64)) { 0.0 } else { 16.0 });
            if let Some(id) = id { known.insert(marks[i], id); self.made.push(id); }
            self.textures.push(id.unwrap_or(self.blank.white)); steps::pause();
            if i % 16 == 0 { tell(tr!("Loading the full textures", "원본 텍스처를 올리는 중"), i as f32 / all.len() as f32); }
        }
        if !late.is_empty() { let b = self.blurred.get_or_insert_with(|| Blurred { file: file.clone(), all: all.clone(), left: vec![] }); late.retain(|i| !b.left.contains(i)); b.left.extend(&late); self.short = b.left.len(); if let Some(s) = &mut self.sharp { s.left.retain(|i| !late.contains(i)); } }
        Ok(())
    }

    /// Brings one picture that was loaded small to its full size, if there is room for it. Returns whether any are left.
    pub fn sharpen(&mut self, room: u64) -> bool {
        let mut change = None;
        if let Some(b) = &mut self.blurred { if let Some(i) = b.left.pop() {
            let t = &b.all[i];
            if t["bytes"].as_u64().unwrap_or(0) + (350 << 20) > room { b.left.push(i); return true; }
            if let Some(new) = picture(&b.file, t, 0, 16.0) { change = Some((self.textures[i], new)); if let Some(s) = &mut self.sharp { s.left.push(i); } }
        } else { self.blurred = None; } }
        self.short = self.blurred.as_ref().map_or(0, |b| b.left.len());
        if let Some((old, new)) = change { self.swap(old, new); return true; }
        self.short > 0 || self.backdrop.as_mut().is_some_and(|b| b.sharpen(room))
    }
    fn swap(&mut self, old: u32, new: u32) { self.replace(old, new); if let Some(b) = &mut self.backdrop { b.replace(old, new); } self.made.push(new); gfx::drop_textures(&[old]); }
    /// Puts small pictures in the place of large ones until about so many bytes are free again: those that only shape the light first. `sharpen` brings them back. Returns whether there were any.
    pub fn blur(&mut self, save: u64) -> bool {
        let mut saved = 0;
        while saved < save { let Some(s) = &mut self.sharp else { break }; let Some(i) = s.left.pop() else { break };
            let t = &s.all[i]; let Some(new) = picture(&s.file, t, 2, 16.0) else { continue }; saved += t["bytes"].as_u64().unwrap_or(0) * 15 / 16;
            let b = Blurred { file: s.file.clone(), all: s.all.clone(), left: vec![] }; self.blurred.get_or_insert(b).left.push(i); let old = self.textures[i]; self.swap(old, new); }
        self.short = self.blurred.as_ref().map_or(0, |b| b.left.len());
        saved > 0 || self.backdrop.as_mut().is_some_and(|b| b.blur(save))
    }
    /// Takes plants, litter and lamps off the map for good. Returns whether there were any.
    pub fn undress(&mut self, programs: &mut Programs) -> bool { if self.dress.is_none() { return false; } if let Err(e) = self.show_dress(false, programs) { eprintln!("{e:#}"); } self.dress = None; self.dressed = false; true }
    pub fn short_anywhere(&self) -> bool { self.blurred.is_some() || self.backdrop.as_ref().is_some_and(|b| b.blurred.is_some()) }
    fn replace(&mut self, old: u32, new: u32) {
        for t in self.textures.iter_mut().chain(self.batches.iter_mut().flat_map(|b| b.textures.iter_mut())) { if *t == old { *t = new; } }
        self.made.retain(|t| *t != old);
    }

    /// Bytes to leave for players, weapons, shadows and the picture itself. A map that is loaded next to another one finds most of that in place. ROOM in the environment (megabytes) asks for more, to try out what happens on a small card.
    fn spare(&self) -> u64 { (if steps::hurried() { 600 } else { 1400 }) + std::env::var("ROOM").ok().and_then(|v| v.parse::<u64>().ok()).unwrap_or(0) << 20 }

    /// Sun, sky, fog and tone, as the map's author set them.
    fn read_light(&mut self, dir: &Path) -> Result<()> {
        let mut f = self.sky.as_ref().unwrap().frame();
        self.mood = std::fs::read(dir.join("mood.json")).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or(Value::Null);
        if let (Some(n), Ok(d)) = (self.mood["table"].as_u64().filter(|n| *n > 0), std::fs::read(dir.join("mood.bin"))) {
            let n = n as i32;
            if d.len() >= (n * n * n * 4) as usize { self.lut = gfx::volume(gl::RGBA8, gl::RGBA, [n; 3], &d, true); }
        }
        let sun = &self.info["sun"];
        let (mut dir_, mut color, mut up, mut down) = (vec3(0.4, 0.8, 0.4).normalize(), vec3(2.0, 1.8, 1.5), vec3(0.5, 0.55, 0.65), vec3(0.25, 0.22, 0.2));
        if sun.is_object() {
            let a = list(sun.get("angles"));
            dir_ = -look_dir(a[1], a[0]); color = linear(&list(sun.get("color"))) * num(sun, "brightness", 1.0);
            let s = list(sun.get("sky")); let k = num(sun, "skyIntensity", 1.0);
            up = linear(&if s.iter().sum::<f32>() > 60.0 { s } else { vec![165.0, 185.0, 215.0] }) * (if k == 0.0 { 1.0 } else { k }) * 0.75;
            let level = up.max_element(); if level < 0.4 { up *= 0.4 / level; }
            down = (linear(&list(sun.get("ambient"))) * 0.55).lerp(up * vec3(0.62, 0.55, 0.48), 0.6);
        }
        let v = |x: Vec3| x.to_array();
        f.set("uSunDir", &v(dir_)); f.set("uSunColor", &v(color)); f.set("uSkyUp", &v(up)); f.set("uSkyDown", &v(down));
        let sky = &self.mood["sky"];
        let (sin, cos) = num(sky, "turn", 0.0).to_radians().sin_cos();
        f.set("uSkyTurn", &[cos, sin]);
        f.set("uSkyScale", &v(linear(&or(sky.get("tint"), &[255.0; 3])) * num(sky, "scale", 1.0) * 2f32.powf(num(sky, "bias", num(&self.info["sky"], "bias", 0.0)))));
        let span = |a: f32, b: f32| if a == b { 0.0 } else { 1.0 / (b - a) };
        let c = &self.mood["cube"];
        if c.is_object() {
            f.set("uFog", &[num(c, "from", 0.0), span(num(c, "from", 0.0), num(c, "to", 0.0)), num(c, "falloff", 1.0), num(c, "lod", 0.0)]);
            let (h, l) = (num(c, "high", 0.0), num(c, "low", 0.0)); f.set("uFogRise", &[h, span(h, l), if h == l { 0.0 } else { num(c, "rise", 0.0) }, num(c, "most", 1.0)]);
        } else { f.set("uFog", &[0.0, 0.0, 1.0, 0.0]); }
        let mut haze = vec![0.0; 4];
        let g = &self.mood["gradient"];
        if g.is_object() {
            let k = linear(&list(g.get("color"))) * num(g, "strength", 1.0); let (h, l) = (num(g, "high", 0.0), num(g, "low", 0.0));
            f.set("uHaze", &[num(g, "from", 0.0), span(num(g, "from", 0.0), num(g, "to", 0.0)), num(g, "falloff", 1.0), 0.0]); f.set("uHazeRise", &[h, span(h, l), if h == l { 0.0 } else { num(g, "rise", 0.0) }, 0.0]); haze = vec![k.x, k.y, k.z, num(g, "most", 0.0)]; f.set("uHazeColor", &haze);
        }
        f.set("uLit", &[1.0, 1.0, 1.0, 0.0]);
        let p = &self.probes;
        f.set("uProbeSize", &p.size); f.set("uCubes", &p.cube_size); f.set("uWhere", &p.origin);
        // The sky everything falls back to; a plain one until the map's own is known.
        self.blank.cube = { let id = gfx::create(gl::TEXTURE_CUBE_MAP); unsafe { gl::TextureStorage2D(id, 1, gl::RGBA8, 1, 1); for i in 0..6 { gl::TextureSubImage3D(id, 0, 0, 0, i, 1, 1, 1, gl::RGBA, gl::UNSIGNED_BYTE, [0x7fu8, 0x97, 0xad, 255].as_ptr() as *const _); } } gfx::reading(id, true, false, Wrap::Clamp, 0.0); id };
        let sky_tex = self.info["sky"]["tex"].as_i64().filter(|_| !on(&self.info["sky"], "far")).and_then(|i| self.textures.get(i as usize).copied()).unwrap_or(self.blank.cube);
        let shared = HashMap::from([("tProbes", p.light), ("tVolumes", p.table), ("tWhere", p.place), ("tCubes", p.cubes), ("tSky", sky_tex), ("tOpen", open_everywhere())]);
        self.light = Some(Light { frame: f, sun: dir_, sun_color: v(color), sky_up: v(up), haze, shared });
        Ok(())
    }

    /// Draws the map once from the sun. The map never changes, so one large shadow map covers every picture.
    fn sun_map(&mut self, programs: &mut Programs) -> Result<()> {
        let (depth, matrix) = self.seen_from(programs, self.light.as_ref().unwrap().sun, 8192, gl::DEPTH_COMPONENT16)?;
        self.sun_target = depth;
        let l = self.light.as_mut().unwrap();
        l.frame.set("uSunMatrix", &matrix.to_cols_array()); l.shared.insert("tSunDepth", depth);
        Ok(())
    }

    /// Draws the map once more from where the rain comes, so that it stays dry under roofs.
    pub fn open_to(&mut self, programs: &mut Programs, from: Vec3) -> Result<()> {
        if self.open.as_ref().is_some_and(|o| o.from.dot(from) > 0.99995) { return Ok(()); }
        let (depth, matrix) = self.seen_from(programs, from, 4096, gl::DEPTH_COMPONENT24)?;
        let mut raw = 0;
        unsafe { gl::GenTextures(1, &mut raw); gl::TextureView(raw, gl::TEXTURE_2D, depth, gl::DEPTH_COMPONENT24, 0, 1, 0, 1); gfx::reading(raw, false, false, Wrap::Clamp, 0.0); gl::TextureParameteri(raw, gl::TEXTURE_COMPARE_MODE, gl::NONE as i32); }
        World::close(programs, (depth, raw), 4096, &matrix)?;
        let old = self.light.as_mut().unwrap().shared.insert("tOpen", depth).unwrap_or(0);
        self.replace(old, depth); for b in [&mut self.backdrop, &mut self.dress].into_iter().flatten() { b.replace(old, depth); }
        if let Some(o) = self.open.replace(Open { depth, raw, matrix, from }) { gfx::discard(&[o.raw, o.depth], &[]); }
        Ok(())
    }

    /// Roofs of the maps are put together of many pieces, with gaps between them and between the two faces of a wall that nobody sees in the game. Rain would come through: whatever is narrower than half a metre is closed.
    fn close(programs: &mut Programs, (depth, raw): (u32, u32), size: i32, matrix: &Mat4) -> Result<()> {
        let p = programs.get(include_str!("../shaders/post.vert"), include_str!("../shaders/close.frag"), &Defines::new())?; let screen = gfx::Screen::new(); let between = gfx::create(gl::TEXTURE_2D);
        // As many points of the picture as a quarter of a metre has, across and up.
        let r = [0, 1].map(|i| (matrix.row(i).truncate().length() * 0.5 * size as f32 * 0.25).round().clamp(1.0, 24.0));
        unsafe {
            gl::TextureStorage2D(between, 1, gl::DEPTH_COMPONENT24, size, size); gfx::reading(between, false, false, Wrap::Clamp, 0.0);
            let mut fbo = 0; gl::CreateFramebuffers(1, &mut fbo); gl::NamedFramebufferDrawBuffer(fbo, gl::NONE); gl::BindFramebuffer(gl::FRAMEBUFFER, fbo); gl::Viewport(0, 0, size, size);
            gl::Enable(gl::DEPTH_TEST); gl::DepthFunc(gl::ALWAYS); gl::DepthMask(1); gl::Disable(gl::CULL_FACE); gl::Disable(gl::BLEND); gl::Disable(gl::SCISSOR_TEST);
            for (from, to, way) in [(raw, between, [1.0, 0.0, r[0], 1.0]), (between, depth, [0.0, 1.0, r[1], 1.0]), (raw, between, [1.0, 0.0, r[0], -1.0]), (between, depth, [0.0, 1.0, r[1], -1.0])] {
                let mut b = p.block(); b.set("uStep", &way); let ub = gfx::buffer(&b.bytes); gl::NamedFramebufferTexture(fbo, gl::DEPTH_ATTACHMENT, to, 0);
                gl::UseProgram(p.id); gl::BindBufferBase(gl::UNIFORM_BUFFER, 1, ub); gl::BindTextureUnit(p.unit("tFrom").unwrap_or(0) as u32, from); screen.draw(); gl::DeleteBuffers(1, &ub);
            }
            gl::DepthFunc(gl::LEQUAL); gl::DeleteFramebuffers(1, &fbo);
        }
        screen.done(); gfx::discard(&[between], &[]); Ok(())
    }

    /// The depth of the whole map from far away in one direction, and the way from the world into that picture.
    fn seen_from(&self, programs: &mut Programs, sun: Vec3, size: i32, kind: u32) -> Result<(u32, Mat4)> {
        let b = list(self.info.get("bounds"));
        let (lo, hi) = (vec3(b[0], b[1], b[2]), vec3(b[3], b[4], b[5]));
        let (c, r) = ((lo + hi) / 2.0, (hi - lo).length() / 2.0);
        let view = camera::rh::view::look_at_mat4(c + sun * r, c, if sun.y > 0.99 { Vec3::Z } else { Vec3::Y });
        let (mut a, mut z) = (vec3(1e9, 1e9, 0.0), vec3(-1e9, -1e9, 0.0));
        for i in 0..8 { let q = view.transform_point3(vec3(if i & 1 != 0 { lo.x } else { hi.x }, if i & 2 != 0 { lo.y } else { hi.y }, if i & 4 != 0 { lo.z } else { hi.z })); a = a.min(q); z = z.max(q); }
        let projection = camera::rh::proj::opengl::orthographic(a.x, z.x, a.y, z.y, 0.0, 2.0 * r);
        let (depth, mut fbo) = (gfx::create(gl::TEXTURE_2D), 0);
        unsafe {
            gl::TextureStorage2D(depth, 1, kind, size, size); gfx::reading(depth, true, false, Wrap::Clamp, 0.0);
            gl::TextureParameteri(depth, gl::TEXTURE_COMPARE_MODE, gl::COMPARE_REF_TO_TEXTURE as i32); gl::TextureParameteri(depth, gl::TEXTURE_COMPARE_FUNC, gl::LEQUAL as i32);
            gl::CreateFramebuffers(1, &mut fbo); gl::NamedFramebufferTexture(fbo, gl::DEPTH_ATTACHMENT, depth, 0); gl::NamedFramebufferDrawBuffer(fbo, gl::NONE);
        }
        let done = self.paint_depth(programs, fbo, size, projection, view, false); unsafe { gl::DeleteFramebuffers(1, &fbo); } done?;
        Ok((depth, projection * view))
    }

    /// Draws the depth of all that is solid into a square picture. `some`: only what lies in view, for pictures that see little of the map.
    pub fn paint_depth(&self, programs: &mut Programs, fbo: u32, size: i32, projection: Mat4, view: Mat4, some: bool) -> Result<()> {
        let planes = some.then(|| frustum(&(projection * view)));
        unsafe {
            gl::DepthMask(1); gl::Disable(gl::SCISSOR_TEST); // or nothing would be cleared
            gl::ClearNamedFramebufferfv(fbo, gl::DEPTH, 0, &1.0);
            let mut frame = self.light.as_ref().unwrap().frame.clone(); frame.set("projectionMatrix", &projection.to_cols_array()); frame.set("viewMatrix", &view.to_cols_array());
            let fb = gfx::buffer(&frame.bytes);
            let ready = |w: &World| {
                gl::BindFramebuffer(gl::FRAMEBUFFER, fbo); gl::Viewport(0, 0, size, size); gl::DepthMask(1); gl::Enable(gl::DEPTH_TEST); gl::DepthFunc(gl::LEQUAL); gl::Disable(gl::BLEND);
                gl::Disable(gl::CULL_FACE); gl::Enable(gl::POLYGON_OFFSET_FILL); gl::PolygonOffset(1.5, 4.0);
                gl::BindBufferBase(gl::UNIFORM_BUFFER, 0, fb);
                if let Some(g) = &w.geometry { gl::BindVertexArray(g.vao); }
            };
            let plain = [false, true].map(|m| { let d: Defines = m.then(|| ("MASK".to_string(), 1)).into_iter().collect(); programs.get(MAP_VS, DEPTH_FS, &d) });
            let mut much = 0;
            for w in [Some(self), self.dress.as_deref().filter(|_| self.dressed)].into_iter().flatten() {
                // What is small and can be gone at any time throws its shadow another way, see `cast_dress`.
                let list = |b: &Batch, n: &mut Vec<i32>, at: &mut Vec<*const std::ffi::c_void>| for r in b.ranges.iter().filter(|r| r.object == 0 || w.shown.of(r.object) == 1 && (some || w.big(r.object))).filter(|r| planes.as_ref().is_none_or(|p| !outside(p, r))) { n.push(r.levels[0].1 as i32); at.push((r.levels[0].0 as usize * 4) as *const _); };
                let these = || w.batches.iter().filter(|b| b.order < 2.0 && (b.reach == 0.0 || b.reach > 60.0));
                // Whatever has no holes goes in one stroke, some two million corners at a time; the rest needs its pictures.
                let mut jobs: Vec<(Vec<i32>, Vec<*const std::ffi::c_void>, Option<(u32, f32)>)> = vec![(vec![], vec![], None)]; let mut sum = 0;
                for b in these().filter(|b| b.mask.is_none()) { let j = jobs.last_mut().unwrap(); let from = j.0.len(); list(b, &mut j.0, &mut j.1); sum += j.0[from..].iter().sum::<i32>(); if sum > 2_000_000 { sum = 0; jobs.push((vec![], vec![], None)); } }
                for b in these().filter(|b| b.mask.is_some()) { let mut j = (vec![], vec![], b.mask); list(b, &mut j.0, &mut j.1); jobs.push(j); }
                let mut fresh = true; let mut last = 0;
                for (n, at, mask) in jobs.into_iter().filter(|j| !j.0.is_empty()) {
                    if std::mem::take(&mut fresh) { ready(w); last = 0; }
                    let p = plain[mask.is_some() as usize].as_ref().map_err(|e| anyhow!("{e:#}"))?; if last != p.id { gl::UseProgram(p.id); last = p.id; }
                    let mut k = p.block(); k.set("uUv", &[1.0, 1.0, 0.0, 0.0]); k.set("uCut", &[mask.map_or(0.5, |m| m.1)]);
                    let ub = gfx::buffer(&k.bytes); gl::BindBufferBase(gl::UNIFORM_BUFFER, 1, ub);
                    if let Some((t, _)) = mask { gl::BindTextureUnit(p.unit("tColor").unwrap_or(0) as u32, w.textures.get(t as usize).copied().unwrap_or(self.blank.white)); }
                    gl::MultiDrawElements(gl::TRIANGLES, n.as_ptr(), INDEX, at.as_ptr(), n.len() as i32); gl::DeleteBuffers(1, &ub);
                    much += n.iter().sum::<i32>();
                    if much > 2_000_000 && steps::hurried() { much = 0; gl::Disable(gl::POLYGON_OFFSET_FILL); fresh = steps::leave(); }
                }
            }
            gl::Disable(gl::POLYGON_OFFSET_FILL); gl::DeleteBuffers(1, &fb);
        }
        Ok(())
    }

    /// Everything has arrived: from here on each material knows its pictures by number.
    fn settle(&mut self) {
        let shared = self.light.as_ref().unwrap().shared.clone();
        self.give(&shared);
        if let Some(b) = &mut self.backdrop { b.give(&shared); }
    }

    fn give(&mut self, shared: &HashMap<&'static str, u32>) {
        let mats = self.info["materials"].as_array().cloned().unwrap_or_default();
        let lm = |k: &str, t: &Vec<u32>| self.info["lightmap"][k].as_i64().filter(|i| *i >= 0).and_then(|i| t.get(i as usize).copied());
        let light = [("tLight", lm("color", &self.textures)), ("tLightDir", lm("dir", &self.textures)), ("tLightSun", lm("shadow", &self.textures))];
        let k = &self.blank;
        let plain = HashMap::from([("tColor", k.white), ("tNormal", k.flat), ("tAo", k.white), ("tMetal", k.black), ("tTint", k.white), ("tGlow", k.black), ("tColor2", k.white), ("tNormal2", k.flat), ("tBlend", k.mid), ("tDetail", k.mid), ("tDetailMask", k.white), ("tDecal", k.none), ("tOver", k.half), ("tColor3", k.white), ("tNormal3", k.white), ("tHeight3", k.white), ("tThrough", k.black), ("tDeep", k.mid)]);
        for b in &mut self.batches {
            let m = &mats[b.index];
            b.textures = b.program.samplers.iter().map(|s| {
                let own = SLOTS.iter().find(|(_, n)| n == s).and_then(|(k, _)| m["tex"].get(*k)).and_then(Value::as_u64).and_then(|i| self.textures.get(i as usize).copied());
                own.or_else(|| light.iter().find(|(n, _)| n == s).and_then(|(_, t)| if on(m, "lit") { *t } else { None })).or_else(|| shared.get(s.as_str()).copied()).or_else(|| plain.get(s.as_str()).copied()).unwrap_or(if s == "tAround" { shared["tSky"] } else if s == "tLightDir" { k.mid } else if s == "tLightSun" { k.black } else { k.white })
            }).collect();
        }
    }
}

// ---- drawing -------------------------------------------------------------------------------

fn outside(planes: &[Vec4; 6], r: &Range) -> bool {
    planes.iter().any(|p| p.x * if p.x > 0.0 { r.hi.x } else { r.lo.x } + p.y * if p.y > 0.0 { r.hi.y } else { r.lo.y } + p.z * if p.z > 0.0 { r.hi.z } else { r.lo.z } + p.w < 0.0)
}

pub fn frustum(m: &Mat4) -> [Vec4; 6] { let (a, b, c, d) = (m.row(0), m.row(1), m.row(2), m.row(3)); [d + a, d - a, d + b, d - b, d + c, d - c] }

/// What stays the same during one picture, in memory the graphics card can read.
pub struct Drawing<'a> { pub stream: &'a mut Stream, pub camera: Camera, pub time: f32, pub target: &'a Target }

impl Light { pub fn texture(&self, name: &str) -> u32 { self.shared.get(name).copied().unwrap_or(0) } }

impl World {
    fn big(&self, object: u32) -> bool { self.stock.as_ref().is_some_and(|s| s.big(object)) }
    /// Gathers what is in view of a material. What has moved is always drawn in full.
    fn calls(&self, b: &Batch, planes: &[Vec4; 6], eye: Vec3, near: f32, reach: f32, list: &mut Vec<[u32; 5]>) {
        for r in &b.ranges {
            let who = self.shown.of(r.object); if who == 0 || who == 1 && outside(planes, r) { continue; }
            let Some((start, n)) = (if who > 1 { Some(r.levels[0]) } else { r.level(eye, near, reach) }) else { continue };
            self.shown.put(list, who, start, n);
        }
    }
    /// Hands over where the things are that have moved.
    fn moves(&self, stream: &mut Stream) { let l = if self.shown.ways.is_empty() { &[Mat4::IDENTITY][..] } else { &self.shown.ways[..] }; let b: &[u8] = unsafe { std::slice::from_raw_parts(l.as_ptr() as *const u8, l.len() * 64) }; let at = stream.put(b, 256); unsafe { gl::BindBufferRange(gl::SHADER_STORAGE_BUFFER, 3, stream.id, at as isize, b.len() as isize); } }
    /// After things have changed: the sun has to look again if something large is gone or has come to rest somewhere else, though not all the time.
    pub fn look_again(&mut self, programs: &mut Programs) -> Result<()> {
        let Some(s) = &self.stock else { return Ok(()) }; let now = (1..=s.list.len() as u32).filter(|i| s.big(*i)).fold(7u64, |h, i| (h ^ (self.shown.of(i) == 1) as u64).wrapping_mul(0x100_0000_01b3));
        if self.large.0 == 0 { self.large.0 = now; } if self.large.0 == now || self.large.1.is_some_and(|t| t.elapsed().as_millis() < 700) { return Ok(()); }
        self.large = (now, Some(std::time::Instant::now())); let old = self.sun_target; self.sun_map(programs)?; let new = self.sun_target; self.replace(old, new); for b in [&mut self.backdrop, &mut self.dress].into_iter().flatten() { b.replace(old, new); } gfx::discard(&[old], &[]); Ok(())
    }

    /// Lays down the depth of everything solid. It hides what lies behind before any colour is worked out, and corners are found from it.
    pub fn draw_depth(&mut self, d: &mut Drawing, programs: &mut Programs) -> Result<()> {
        self.frame(d, &d.camera.clone());
        let p = programs.get(MAP_VS, DEPTH_FS, &Defines::new())?; let Some(g) = &self.geometry else { return Ok(()) };
        let planes = frustum(&(d.camera.projection() * d.camera.view())); let (eye, near) = (d.camera.eye, 0.75 / (d.camera.fov.to_radians() / 2.0).tan() * if self.fine { 5.0 } else { 1.0 });
        let mut k = p.block(); k.set("uUv", &[1.0, 1.0, 0.0, 0.0]); let at = d.stream.put(&k.bytes, 256); self.moves(d.stream);
        unsafe { gl::UseProgram(p.id); gl::BindBufferRange(gl::UNIFORM_BUFFER, 1, d.stream.id, at as isize, k.bytes.len() as isize); gl::BindVertexArray(g.vao); gl::DepthMask(1); gl::DepthFunc(gl::LEQUAL); gl::Disable(gl::BLEND); gl::ColorMask(0, 0, 0, 0); gl::BindBuffer(gl::DRAW_INDIRECT_BUFFER, d.stream.id); }
        for two in [false, true] {
            let mut commands = Vec::<[u32; 5]>::with_capacity(512);
            for b in self.batches.iter().filter(|b| b.solid && b.two == two) { self.calls(b, &planes, eye, near, 0.0, &mut commands); }
            if commands.is_empty() { continue; }
            let at = d.stream.put(bytes(&commands), 4);
            unsafe { if two { gl::Disable(gl::CULL_FACE); } else { gl::Enable(gl::CULL_FACE); } gl::MultiDrawElementsIndirect(gl::TRIANGLES, INDEX, at as *const _, commands.len() as i32, 20); }
        }
        if let Some(w) = self.dress.as_deref().filter(|_| self.dressed) { w.strewn_depth(d, programs, &planes)?; }
        unsafe { gl::ColorMask(1, 1, 1, 1); }
        Ok(())
    }
    /// The depth of what was strewn over the map, faded out with distance just as its colours are.
    fn strewn_depth(&self, d: &mut Drawing, programs: &mut Programs, planes: &[Vec4; 6]) -> Result<()> {
        let Some(g) = &self.geometry else { return Ok(()) }; let p = programs.get(MAP_VS, DEPTH_FS, &[("STREWN".to_string(), 1)].into_iter().collect())?; let near = 0.75 / (d.camera.fov.to_radians() / 2.0).tan();
        let mut k = p.block(); k.set("uUv", &[1.0, 1.0, 0.0, 0.0]); let at = d.stream.put(&k.bytes, 256); self.moves(d.stream);
        unsafe { gl::UseProgram(p.id); gl::BindBufferRange(gl::UNIFORM_BUFFER, 1, d.stream.id, at as isize, k.bytes.len() as isize); gl::BindVertexArray(g.vao); gl::Disable(gl::CULL_FACE); gl::BindBuffer(gl::DRAW_INDIRECT_BUFFER, d.stream.id); }
        let mut commands = Vec::<[u32; 5]>::with_capacity(256);
        for b in self.batches.iter().filter(|b| b.early) { self.calls(b, planes, d.camera.eye, near, b.reach * near, &mut commands); }
        if !commands.is_empty() { let at = d.stream.put(bytes(&commands), 4); unsafe { gl::MultiDrawElementsIndirect(gl::TRIANGLES, INDEX, at as *const _, commands.len() as i32, 20); } }
        Ok(())
    }
    /// Shadows of plants, laundry and the like on what has its own shadows baked in, and of whatever can break or move: drawn into the pictures that players throw theirs into. `lens`: the way into such a picture.
    /// What a camera set to the light of this place does to colours: sun and sky together come out nearly white.
    pub fn white(&self) -> [f32; 3] {
        let Some(l) = &self.light else { return [1.0; 3] }; let sun = self.over.iter().find(|o| o.0 == "uSunColor").map_or(Vec3::from(l.sun_color), |o| Vec3::from_slice(&o.1[..3])); let c = sun * 0.5 + Vec3::from(l.sky_up) * 0.9; let y = c.dot(Vec3::new(0.2126, 0.7152, 0.0722)).max(1e-3);
        (c / y).max(Vec3::splat(0.4)).powf(-0.45).clamp(Vec3::splat(0.86), Vec3::splat(1.14)).to_array()
    }
    pub fn cast_dress(&self, stream: &mut Stream, programs: &mut Programs, lens: &Mat4, least: f32, whole: bool) -> Result<()> {
        let planes = frustum(lens);
        for (w, dress) in [(Some(self), false), (self.dress.as_deref().filter(|_| self.dressed), true)] {
            let Some(w) = w.filter(|w| dress || whole || w.stock.is_some()) else { continue }; let every = dress || whole; let Some(g) = &w.geometry else { continue }; w.moves(stream);
            unsafe { gl::BindVertexArray(g.vao); gl::Disable(gl::CULL_FACE); gl::BindBuffer(gl::DRAW_INDIRECT_BUFFER, stream.id); }
            for cut in [false, true] {
                let p = programs.get(MAP_VS, DEPTH_FS, &cut.then(|| ("MASK".to_string(), 1)).into_iter().collect())?; unsafe { gl::UseProgram(p.id); }
                let draw = |stream: &mut Stream, l: &[[u32; 5]], mask: Option<(u32, f32)>| { if l.is_empty() { return; }
                    let mut k = p.block(); k.set("uUv", &[1.0, 1.0, 0.0, 0.0]); if let Some((t, c)) = mask { k.set("uCut", &[c]); unsafe { gl::BindTextureUnit(p.unit("tColor").unwrap_or(0) as u32, w.textures.get(t as usize).copied().unwrap_or(self.blank.white)); } }
                    let (a, b) = (stream.put(&k.bytes, 256), stream.put(bytes(l), 4)); unsafe { gl::BindBufferRange(gl::UNIFORM_BUFFER, 1, stream.id, a as isize, k.bytes.len() as isize); gl::MultiDrawElementsIndirect(gl::TRIANGLES, INDEX, b as *const _, l.len() as i32, 20); } };
                let mut all = vec![]; let one = |r: &Range, l: &mut Vec<[u32; 5]>| { let who = w.shown.of(r.object); if who == 0 || who == 1 && (outside(&planes, r) || !every && w.big(r.object)) { return; } let k = if who == 1 && !dress && least > 40.0 { r.levels[1.min(r.levels.len() - 1)] } else { r.levels[0] }; w.shown.put(l, who, k.0, k.1); };
                let fits = |b: &Batch| b.order < 2.0 && b.mask.is_some() == cut && (!dress || b.reach > least);
                if every { for b in w.batches.iter().filter(|b| fits(b)) { let mut l = vec![]; for r in &b.ranges { one(r, &mut l); } if cut { draw(stream, &l, b.mask); } else { all.extend(l); } } }
                // Of the map itself only what can move; the list is sorted by material.
                else { for part in w.loose.chunk_by(|a, b| a.0 == b.0) { let b = &w.batches[part[0].0 as usize]; if !fits(b) { continue; } let mut l = vec![]; for (_, k) in part { one(&b.ranges[*k as usize], &mut l); } if cut { draw(stream, &l, b.mask); } else { all.extend(l); } } }
                draw(stream, &all, None);
            }
        }
        Ok(())
    }

    fn frame(&self, d: &mut Drawing, camera: &Camera) {
        let mut f = self.light.as_ref().unwrap().frame.clone();
        f.set("projectionMatrix", &camera.projection().to_cols_array()); f.set("viewMatrix", &camera.view().to_cols_array()); f.set("cameraPosition", &camera.eye.to_array()); f.set("uTime", &[d.time]); f.set("uPlanes", &[camera.near, camera.far]);
        f.set("uFires", &self.fires.map(|v| v.to_array()).concat()); f.set("uFlash", &self.flashes.map(|v| v.to_array()).concat()); f.set("uSmokeAt", &if camera.far > 5000.0 { [0.0; 16] } else { self.smoked }); f.set("uBang", &if camera.far > 5000.0 { [[0.0; 4]; crate::bangs::MOST] } else { self.bangs.map(|v| v.to_array()) }.concat()); // not for what lies around the map
        f.set("uViewProjection", &camera.hands().to_cols_array());
        if let Some(o) = &self.open { f.set("uOpenMatrix", &o.matrix.to_cols_array()); }
        for (n, v) in &self.over { f.set(n, v); }
        if self.moving.1 { f.set("uMoving", &self.moving.0); } let s = self.shaded.unwrap_or([0.0; 2]); f.set("uFine", &[self.fine as i32 as f32, relief(), self.lamps.len() as f32, self.real as i32 as f32]); for (k, v) in [("uLampAt", self.lamps.iter().flat_map(|l| l.at).collect::<Vec<f32>>()), ("uLampWay", self.lamps.iter().flat_map(|l| l.way).collect()), ("uLampColor", self.lamps.iter().flat_map(|l| l.color).collect()), ("uLampInto", self.lamps.iter().flat_map(|l| l.into).collect())] { f.set(k, &v); } f.set("uCorner", &[s[0], s[1], self.shaded.is_some() as i32 as f32, self.moving.1 as i32 as f32]);
        let at = d.stream.put(&f.bytes, 256);
        unsafe { gl::BindBufferRange(gl::UNIFORM_BUFFER, 0, d.stream.id, at as isize, f.bytes.len() as isize); }
    }

    /// Says once more what holds for the whole picture, after some of it has changed.
    pub fn again(&self, d: &mut Drawing) { self.frame(d, &d.camera.clone()); }

    /// Whatever lies around the map, with a camera that reaches much further.
    pub fn draw_behind(&mut self, d: &mut Drawing) {
        let far = Camera { near: 1.0, far: 60000.0, ..d.camera };
        self.frame(d, &far);
        if let (Some(p), Some(l)) = (&self.sky, &self.light) {
            unsafe {
                gl::UseProgram(p.id); gl::DepthMask(0); gl::Disable(gl::CULL_FACE); gl::Disable(gl::BLEND);
                for (i, s) in p.samplers.iter().enumerate() { gl::BindTextureUnit(i as u32, l.shared.get(s.as_str()).copied().unwrap_or(0)); }
                gl::BindVertexArray(sky_box()); gl::DrawArrays(gl::TRIANGLES, 0, 36);
            }
        }
        if let Some(mut b) = self.backdrop.take() { let mut inner = Drawing { stream: d.stream, camera: far, time: d.time, target: d.target }; b.draw(&mut inner, -1.0, 99.0); self.drawn += b.drawn; b.drawn = 0; self.backdrop = Some(b); }
        self.frame(d, &d.camera.clone());
    }

    /// Draws the materials whose order lies in `from..to`; players come between them.
    pub fn draw(&mut self, d: &mut Drawing, from: f32, to: f32) {
        let planes = frustum(&(d.camera.projection() * d.camera.view()));
        let (eye, near) = (d.camera.eye, 0.75 / (d.camera.fov.to_radians() / 2.0).tan() * self.place.map_or(1.0, |p| p.w) * if self.fine { 5.0 } else { 1.0 }); // zooming in asks for more detail
        let Some(g) = &self.geometry else { return };
        let (mut program, mut state, mut commands) = (0, (None, None, None), Vec::<[u32; 5]>::with_capacity(256));
        self.moves(d.stream);
        unsafe { gl::BindVertexArray(g.vao); gl::Enable(gl::DEPTH_TEST); gl::DepthFunc(gl::LEQUAL); gl::BindBuffer(gl::DRAW_INDIRECT_BUFFER, d.stream.id); }
        for b in self.batches.iter().filter(|b| b.order >= from && b.order < to) {
            commands.clear();
            let reach = b.reach * if self.fine { near / 5.0 } else { near };
            self.calls(b, &planes, eye, near, reach, &mut commands);
            if commands.is_empty() { continue; }
            unsafe {
                if b.sea {
                    // It is drawn over a picture of what lies below.
                    if !self.copies.iter().any(|c| c.w == d.target.w && c.h == d.target.h) { if self.copies.len() > 2 { self.copies.clear(); } let mut c = Target::new(d.target.w, d.target.h, gl::RGBA16F, true, false); c.depth = gfx::create(gl::TEXTURE_2D); gl::TextureStorage2D(c.depth, 1, gl::DEPTH24_STENCIL8, c.w, c.h); gl::NamedFramebufferTexture(c.id, gl::DEPTH_STENCIL_ATTACHMENT, c.depth, 0); gfx::reading(c.depth, false, false, Wrap::Clamp, 0.0); self.copies.push(c); }
                    if state.2 != Some(true) { d.target.resolve(self.copies.iter().find(|c| c.w == d.target.w && c.h == d.target.h).unwrap()); state.2 = Some(true); }
                }
                if b.program.id != program { gl::UseProgram(b.program.id); program = b.program.id; }
                if state.0 != Some(b.two) { if b.two { gl::Disable(gl::CULL_FACE); } else { gl::Enable(gl::CULL_FACE); } state.0 = Some(b.two); }
                if state.1 != Some((b.mix, b.lifted)) {
                    if b.mix == Mix::None { gl::Disable(gl::BLEND); } else { gl::Enable(gl::BLEND); }
                    match b.mix { Mix::Mod2x => gl::BlendFunc(gl::DST_COLOR, gl::SRC_COLOR), Mix::Add => gl::BlendFuncSeparate(gl::SRC_ALPHA, gl::ONE, gl::ONE, gl::ONE), Mix::Glass => gl::BlendFunc(gl::ONE, gl::ONE_MINUS_SRC_ALPHA), Mix::Alpha => gl::BlendFuncSeparate(gl::SRC_ALPHA, gl::ONE_MINUS_SRC_ALPHA, gl::ONE, gl::ONE_MINUS_SRC_ALPHA), Mix::None => {} }
                    gl::DepthMask((b.mix == Mix::None) as u8);
                    if b.lifted { gl::Enable(gl::POLYGON_OFFSET_FILL); gl::PolygonOffset(-1.0, -4.0); } else { gl::Disable(gl::POLYGON_OFFSET_FILL); }
                    state.1 = Some((b.mix, b.lifted));
                }
                gl::BindTextures(0, b.textures.len() as i32, b.textures.as_ptr());
                if b.sea { let c = self.copies.iter().find(|c| c.w == d.target.w && c.h == d.target.h).unwrap(); for (n, t) in [("tScene", c.color), ("tSceneDepth", c.depth)] { if let Some(u) = b.program.unit(n) { gl::BindTextureUnit(u as u32, t); } } }
                gl::BindBufferRange(gl::UNIFORM_BUFFER, 1, self.blocks, b.at as isize, b.block.bytes.len() as isize);
                let at = d.stream.put(std::slice::from_raw_parts(commands.as_ptr() as *const u8, commands.len() * 20), 4);
                gl::MultiDrawElementsIndirect(gl::TRIANGLES, INDEX, at as *const _, commands.len() as i32, 20);
            }
            self.drawn += 1;
        }
        unsafe { gl::DepthMask(1); gl::Disable(gl::POLYGON_OFFSET_FILL); gl::Disable(gl::BLEND); }
        if self.dressed { if let Some(mut w) = self.dress.take() { w.draw(d, from, to); self.drawn += w.drawn; w.drawn = 0; self.dress = Some(w); } }
    }

    /// Boxes around the water of the map; it lies at their upper sides.
    pub fn seas(&self) -> Vec<(Vec3, Vec3)> { let mats = &self.info["materials"]; self.batches.iter().filter(|b| b.sea || on(&mats[b.index], "water")).flat_map(|b| b.ranges.iter().map(|r| (r.lo, r.hi))).filter(|(a, b)| b.y - a.y < 0.6).collect() }
    pub fn materials(&self) -> usize { self.batches.len() + self.backdrop.as_ref().map_or(0, |b| b.batches.len()) }
    pub fn names(&self) -> impl Iterator<Item = &str> { self.batches.iter().map(|b| b.name.as_str()) }
}

/// How deep stones and joints are at the finest quality; RELIEF in the environment changes it, for checks.
fn relief() -> f32 { static R: std::sync::OnceLock<f32> = std::sync::OnceLock::new(); *R.get_or_init(|| std::env::var("RELIEF").ok().and_then(|r| r.parse().ok()).unwrap_or(1.0)) }

/// Stands in for the view of the rain: nothing is in its way anywhere.
fn open_everywhere() -> u32 {
    thread_local! { static ONE: std::cell::Cell<u32> = const { std::cell::Cell::new(0) }; }
    ONE.with(|c| { if c.get() == 0 { let t = gfx::create(gl::TEXTURE_2D); unsafe { gl::TextureStorage2D(t, 1, gl::DEPTH_COMPONENT24, 1, 1); gl::ClearTexImage(t, 0, gl::DEPTH_COMPONENT, gl::FLOAT, &1f32 as *const f32 as *const _); gl::TextureParameteri(t, gl::TEXTURE_COMPARE_MODE, gl::COMPARE_REF_TO_TEXTURE as i32); gl::TextureParameteri(t, gl::TEXTURE_COMPARE_FUNC, gl::LEQUAL as i32); } gfx::reading(t, true, false, Wrap::Clamp, 0.0); c.set(t); } c.get() })
}

/// A cube around the camera; its corners are directions into the sky.
fn sky_box() -> u32 {
    thread_local! { static BOX: std::cell::Cell<u32> = const { std::cell::Cell::new(0) }; }
    BOX.with(|c| {
        if c.get() == 0 {
            let mut v = Vec::<f32>::new();
            for axis in 0..3 { for side in [-1.0f32, 1.0] { for (a, b) in [(-1.0f32, -1.0f32), (1.0, -1.0), (1.0, 1.0), (-1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)] { let mut p = [0.0; 3]; p[axis] = side; p[(axis + 1) % 3] = a; p[(axis + 2) % 3] = b; v.extend(p); } } }
            let (mut vao, b) = (0, gfx::buffer(&v.iter().flat_map(|f| f.to_ne_bytes()).collect::<Vec<_>>()));
            unsafe { gl::CreateVertexArrays(1, &mut vao); gl::VertexArrayVertexBuffer(vao, 0, b, 0, 12); gl::EnableVertexArrayAttrib(vao, 0); gl::VertexArrayAttribFormat(vao, 0, 3, gl::FLOAT, gl::FALSE, 0); gl::VertexArrayAttribBinding(vao, 0, 0); }
            c.set(vao);
        }
        c.get()
    })
}

fn bytes<T>(v: &[T]) -> &[u8] { unsafe { std::slice::from_raw_parts(v.as_ptr() as *const u8, std::mem::size_of_val(v)) } }
/// Tells data apart: equal marks mean equal data, for all that matters here.
pub fn mark(parts: &[&[u8]]) -> [u64; 2] {
    const K: u64 = 0x9E37_79B9_7F4A_7C15;
    let mut h = [K, !K, K.rotate_left(17), K.rotate_left(43)];
    for b in parts {
        let mut mix = |c: &[u8]| for (h, w) in h.iter_mut().zip(c.chunks_exact(8)) { *h = (*h ^ u64::from_le_bytes(w.try_into().unwrap())).wrapping_mul(K).rotate_left(31); };
        let all = b.chunks_exact(32); let rest = all.remainder(); all.for_each(&mut mix);
        let mut last = [0u8; 32]; last[..rest.len()].copy_from_slice(rest); mix(&last); mix(&[(b.len() as u64).to_le_bytes(); 4].concat());
    }
    [(h[0] ^ h[1].rotate_left(23)).wrapping_mul(K) ^ h[2], (h[2] ^ h[3].rotate_left(23)).wrapping_mul(K) ^ h[0]]
}

impl Drop for World {
    fn drop(&mut self) {
        gfx::discard(&self.made, &[]); gfx::discard(&[self.sun_target, self.lut, self.blank.white, self.blank.black, self.blank.flat, self.blank.mid, self.blank.half, self.blank.none, self.blank.cube], &[self.blocks]);
        if let Some(o) = &self.open { gfx::discard(&[o.raw, o.depth], &[]); }
        if let Some(g) = &self.geometry { unsafe { gl::DeleteVertexArrays(1, &g.vao); } gfx::discard(&[], &g.buffers); }
    }
}
