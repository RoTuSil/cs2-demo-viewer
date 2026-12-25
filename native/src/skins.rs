//! Puts skins together on the graphics card from the game's own ingredients: the weapon's masks and position map,
//! the paint's pattern and colours, and the wear and pattern seed recorded in the demo.
use crate::gfx::{self, Block, Defines, Program, Programs, Screen, Stream, Wrap};
use crate::store::{Paint, State, Store, Tex};
use anyhow::Result;
use glam::{Mat3, vec3};
use serde_json::Value;
use std::collections::{HashMap, VecDeque};
use std::rc::Rc;

const SIZE: i32 = 1024;
/// So many skins are put together at a time: all their ingredients together would fill the graphics card.
const TOGETHER: usize = 8;

/// The game's random stream: the seed of an item always places its pattern the same way.
struct Random { n: i64, y: i64, v: [i64; 32] }
impl Random {
    fn new(seed: i32) -> Random { let s = if seed == 0 { 1 } else { seed as i64 }; Random { n: if s < 0 { s } else { -s }, y: 0, v: [0; 32] } }
    fn step(&mut self) { let k = self.n / 127773; self.n = 16807 * (self.n - k * 127773) - 2836 * k; if self.n < 0 { self.n += 2147483647; } }
    fn next(&mut self) -> f32 {
        if self.n <= 0 || self.y == 0 { self.n = (-self.n).max(1); for j in (0..40).rev() { self.step(); if j < 32 { self.v[j] = self.n; } } self.y = self.v[0]; }
        self.step();
        let j = (self.y / 67108864) as usize;
        self.y = self.v[j]; self.v[j] = self.n;
        (self.y as f64 / 2147483647.0).min(1.0 - 1.2e-7) as f32
    }
}

/// Which paint, where its pattern lies, and how worn it is.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct Coat { pub kit: i32, pub seed: i32, pub wear: f32 }

/// Colour, and metal, roughness and shade.
pub struct Skin { pub color: u32, pub surface: u32 }
impl Drop for Skin { fn drop(&mut self) { gfx::drop_textures(&[self.color, self.surface]); } }

enum Made { Waiting, Ready(Rc<Skin>), Missing }
struct Making { key: String, pass: usize, set: Vec<(&'static str, Vec<f32>)>, need: Vec<(&'static str, Option<Tex>, u32)>, vital: usize }

pub struct Skins { made: HashMap<String, Made>, making: Vec<Making>, queue: VecDeque<(Coat, String, String)>, packer: (Rc<Program>, Block), fresh: [u32; 2], blocks: u32, passes: Vec<(Rc<Program>, Block)>, screen: Screen, frame: u32, white: u32, black: u32, grey: u32 }

fn numbers(p: &HashMap<String, Value>, k: &str) -> Option<Vec<f32>> { p.get(k).filter(|v| v.is_array()).map(|v| crate::world::list(Some(v))) }
fn number(p: &HashMap<String, Value>, k: &str, d: f32) -> f32 { p.get(k).map_or(d, |v| v.as_f64().map_or_else(|| v.as_bool().unwrap_or(false) as i32 as f32, |x| x as f32)) }
fn color(c: Option<Vec<f32>>) -> Vec<f32> { c.unwrap_or_else(|| vec![1.0; 3]).iter().take(3).map(|x| x.max(0.0).powf(2.2)).collect() }
fn named<'a>(t: &'a HashMap<String, Value>, k: &str) -> Option<&'a str> { t.get(k).and_then(Value::as_str) }
fn usable<'a>(t: &'a HashMap<String, Value>, k: &str) -> Option<&'a str> { named(t, k).filter(|n| !n.starts_with("default_")) }

/// scale, then rotate about the middle, then move
fn placement(scale: f32, degrees: f32, x: f32, y: f32) -> Mat3 {
    let (s, c) = degrees.to_radians().sin_cos(); let (s, c) = (s * scale, c * scale);
    Mat3::from_cols(vec3(c, s, 0.0), vec3(-s, c, 0.0), vec3(0.5 - 0.5 * c + 0.5 * s + x, 0.5 - 0.5 * s - 0.5 * c + y, 1.0))
}

impl Skins {
    pub fn new(programs: &mut Programs) -> Result<Skins> {
        let passes = [include_str!("../shaders/paint.frag"), include_str!("../shaders/glove.frag"), include_str!("../shaders/glove2.frag")].into_iter().map(|f| programs.get(include_str!("../shaders/post.vert"), f, &Defines::new()).map(|p| (p.clone(), p.block()))).collect::<Result<_>>()?;
        let packer = programs.get(include_str!("../shaders/post.vert"), include_str!("../shaders/pack.frag"), &Defines::new()).map(|p| (p.clone(), p.block()))?;
        let fresh = [0, 1].map(|_| { let id = gfx::create(gl::TEXTURE_2D); unsafe { gl::TextureStorage2D(id, 11, gl::RGBA8, SIZE, SIZE); } gfx::reading(id, true, true, Wrap::Repeat, 0.0); id });
        let blocks = gfx::create(gl::TEXTURE_2D); unsafe { gl::TextureStorage2D(blocks, 1, gl::RGBA32UI, SIZE / 4, SIZE / 4); } gfx::reading(blocks, false, false, Wrap::Clamp, 0.0);
        let mut frame = 0;
        unsafe { gl::CreateFramebuffers(1, &mut frame); gl::NamedFramebufferDrawBuffers(frame, 2, [gl::COLOR_ATTACHMENT0, gl::COLOR_ATTACHMENT1].as_ptr()); }
        Ok(Skins { made: HashMap::new(), making: vec![], queue: VecDeque::new(), packer, fresh, blocks, passes, screen: Screen::new(), frame, white: gfx::solid([255; 4]), black: gfx::solid([0; 4]), grey: gfx::solid([128, 255, 0, 0]) })
    }

    /// Finished look of one item: nothing while it is being made, or when the game has no such skin.
    pub fn get(&mut self, store: &Store, coat: &Coat, material: &str) -> (Option<Rc<Skin>>, State) {
        let key = format!("{material}|{}|{}|{}", coat.kit, coat.seed, coat.wear);
        match self.made.get(&key) { Some(Made::Ready(s)) => return (Some(s.clone()), State::Ready), Some(Made::Waiting) => return (None, State::Waiting), Some(Made::Missing) => return (None, State::Missing), None => {} }
        if !store.assets.index.kits.contains_key(&coat.kit) { self.made.insert(key, Made::Missing); return (None, State::Missing); }
        self.made.insert(key.clone(), Made::Waiting);
        self.queue.push_back((coat.clone(), material.into(), key));
        (None, State::Waiting)
    }

    pub fn legacy(&self, store: &Store, kit: i32) -> bool { store.assets.index.kits.get(&kit).is_none_or(|k| k.legacy != 0) }
    pub fn idle(&self) -> bool { self.making.is_empty() && self.queue.is_empty() }
    /// How many wait for their turn.
    pub fn left(&self) -> usize { self.queue.len() }
    /// Drops the paints that nothing wears. Each takes almost three megabytes on the graphics card.
    pub fn sweep(&mut self) { self.made.retain(|_, m| match m { Made::Ready(s) => Rc::strong_count(s) > 1, _ => true }); }
    pub fn count(&self) -> usize { self.made.values().filter(|m| matches!(m, Made::Ready(_))).count() }

    fn plan(&self, store: &Store, item: &Coat, material: &str, key: &str) -> Option<Making> {
        let kit = store.assets.index.kits.get(&item.kit)?;
        let get = |n: Option<&str>, srgb: bool, max: usize| n.map(|n| store.texture(n, srgb, max));
        if let (Some(o), true) = (&kit.own, kit.shader.contains("customglove")) { return self.newest_glove(item, o, key, &get); }
        if kit.shader == "csgo_customglove" { return self.glove(item, &kit.p, &kit.t, key, &get); }
        let input = store.assets.index.inputs.get(material)?;
        let (p, t, i) = (&kit.p, &kit.t, &input.t);
        let (style, own) = (number(p, "F_PAINT_STYLE", 0.0), |k: &str, d: f32| number(p, k, d));
        let zones = if own("g_bOverrideDefaultMasks", 0.0) != 0.0 { usable(t, "PaintByNumberMasks").or(usable(t, "Masks")) } else { None };
        let ao = if own("g_bOverrideAmbientOcclusion", 0.0) != 0.0 { usable(t, "AmbientOcclusion").or(named(i, "AmbientOcclusion")) } else { named(i, "AmbientOcclusion") };
        let (mut rng, off) = (Random::new(item.seed), numbers(p, "g_vPatternTexCoordOffset").unwrap_or_else(|| vec![0.0; 2]));
        let mut wide = |k: &str, i: usize, d: f32| kit.range.get(k).and_then(|r| r.get(i)).map_or(d, |r| r[0] + (r[1] - r[0]) * rng.next());
        let (x, y, turn) = (wide("g_vPatternTexCoordOffset", 0, off[0]), wide("g_vPatternTexCoordOffset", 1, off[1]), wide("g_flPatternTexCoordRotation", 0, own("g_flPatternTexCoordRotation", 0.0)));
        let (mut scale, thrown) = (own("g_flPatternTexCoordScale", 1.0), style == 2.0 || style == 5.0);
        // Keeps a pattern the same size on every weapon: how many inches one unit of the position map or of the UVs covers.
        if own("g_bIgnoreWeaponSizeScale", 0.0) == 0.0 { scale *= number(&input.p, "length", 32.0) / 36.0 / if thrown { 1.0 } else { number(&input.p, "uvScale", 1.0) }; }
        let mut placed = placement(scale, turn, x, y);
        // Found by comparing gradient skins with the previews that ship with the game.
        if thrown { placed *= Mat3::from_diagonal(vec3(1.6, 1.6, 1.0)); }
        let mut loose = || { let a = rng.next() * 360.0; let x = rng.next(); let y = rng.next(); placement(own("g_flWearTexCoordScale", 1.0), a, x, y).to_cols_array().to_vec() };
        let (wear_at, grunge_at) = (loose(), loose());
        let (rough, has) = (usable(t, "PaintRoughness"), |v: bool| vec![v as i32 as f32]);
        Some(Making {
            key: key.into(), pass: 0, vital: 0,
            need: vec![
                ("tBase", get(named(i, "Color"), true, 1024), self.white), ("tBaseRough", get(named(i, "Metalness"), false, 1024), self.grey), ("tMasks", get(named(i, "Masks"), false, 1024), self.white), ("tAo", get(ao, false, 1024), self.grey), ("tPosition", get(named(i, "Position"), false, 1024), self.black), ("tSurface", get(named(i, "Surface"), false, 1024), self.grey),
                ("tPattern", get(named(t, "Pattern"), false, 2048), self.white), ("tWear", get(named(t, "Wear"), false, 1024), self.black), ("tGrunge", get(named(t, "Grunge"), false, 1024), self.white), ("tRough", get(rough, false, 1024), self.white), ("tZones", get(zones, false, 1024), self.black),
            ],
            set: vec![
                ("uPattern", placed.to_cols_array().to_vec()), ("uWearAt", wear_at), ("uGrungeAt", grunge_at), ("uC0", color(numbers(p, "g_vColor0"))), ("uC1", color(numbers(p, "g_vColor1"))), ("uC2", color(numbers(p, "g_vColor2"))), ("uC3", color(numbers(p, "g_vColor3"))),
                // The demo holds the wear players see; the paint works with its position inside the range this skin allows.
                ("uWear", vec![item.wear]), ("uPaintRough", vec![own("g_flPaintRoughness", 0.4)]), ("uPaintMetal", vec![own("g_flPaintMetalness", -1.0)]), ("uBright", vec![own("g_flColorBrightness", 1.0)]), ("uEdge", vec![own("g_nPatternTextureHorizontalSampling", 0.0), own("g_nPatternTextureVerticalSampling", 0.0)]),
                ("uStyle", vec![style]), ("uHasRough", has(rough.is_some())), ("uHasZones", has(zones.is_some())),
            ],
        })
    }

    fn glove(&self, item: &Coat, p: &HashMap<String, Value>, t: &HashMap<String, Value>, key: &str, get: &dyn Fn(Option<&str>, bool, usize) -> Option<Tex>) -> Option<Making> {
        let (mask, mut rng) = (named(t, "LayerMask")?, Random::new(item.seed));
        let each = |k: &str, d: f32| (1..5).map(|i| number(p, &format!("{k}{i}"), d)).collect::<Vec<_>>();
        let mut need = vec![("tMask", get(Some(mask), false, 1024), self.white), ("tHollow", get(named(t, "Surface"), false, 1024), self.white), ("tPattern", get(named(t, "Pattern"), false, 1024), self.white)];
        for (i, n) in ["tD1", "tD2", "tD3", "tD4"].into_iter().enumerate() { need.push((n, get(named(t, &format!("Detail{}", i + 1)), false, 512), self.white)); }
        let turn = number(p, "g_fPatternTexCoordRotation", 0.0); let (x, y) = (rng.next(), rng.next());
        Some(Making { key: key.into(), pass: 1, vital: 1, need, set: vec![
            ("uTint", (1..9).flat_map(|i| color(numbers(p, &format!("g_vColorTint{i}")))).collect()), ("uPalette", numbers(p, "g_vPatternPaletteIndices").unwrap_or_else(|| vec![1.0; 4]).iter().map(|i| (i - 1.0).max(0.0)).collect()),
            ("uReplace", vec![if usable(t, "Pattern").is_some() { number(p, "g_nPatternReplaceIndex", 0.0) - 1.0 } else { -1.0 }]), ("uScale", each("g_fDetailScale", 1.0)), ("uMetalness", each("g_fDetailMetalness", 0.0)),
            ("uPattern", placement(number(p, "g_fPatternTexCoordScale", 1.0), turn, x, y).to_cols_array().to_vec()), ("uWear", vec![item.wear]),
        ] })
    }

    fn newest_glove(&self, item: &Coat, o: &Paint, key: &str, get: &dyn Fn(Option<&str>, bool, usize) -> Option<Tex>) -> Option<Making> {
        let (p, t) = (&o.p, &o.t);
        let mut need = vec![("tLayer", get(Some(named(t, "LayerId")?), false, 1024), self.white), ("tTint", get(Some(named(t, "TintId")?), false, 1024), self.white), ("tHollow", get(named(t, "ObjectProperties"), false, 1024), self.white), ("tPattern", get(named(t, "Pattern"), true, 1024), self.black)];
        for (i, (a, b)) in [("tTop1", "tUnder1"), ("tTop2", "tUnder2"), ("tTop3", "tUnder3"), ("tTop4", "tUnder4")].into_iter().enumerate() {
            let (top, under) = (format!("Surface{}", i + 1), format!("Substrate{}", i + 1));
            need.push((a, get(named(t, &top), true, 512), self.white)); need.push((b, get(named(t, &under).or(named(t, &top)), true, 512), self.white));
        }
        let (s, m) = (numbers(p, "g_vPatternTexCoordScale").unwrap_or_else(|| vec![1.0; 2]), numbers(p, "g_vPatternTexCoordOffset").unwrap_or_else(|| vec![0.0; 2]));
        let tinted = |k: String| { let c = numbers(p, &k).unwrap_or_else(|| vec![1.0, 1.0, 1.0, 0.0]); let mut v = color(Some(c.clone())); v.push(c.get(3).copied().unwrap_or(0.0)); v };
        let each = |k: &str| (1..5).map(|i| number(p, &format!("{k}{i}"), 1.0)).collect::<Vec<_>>();
        Some(Making { key: key.into(), pass: 2, vital: 2, need, set: vec![
            ("uId", (1..9).flat_map(|i| tinted(format!("g_vId{i}Color"))).collect()), ("uIdPattern", (1..9).map(|i| number(p, &format!("g_bId{i}Pattern"), 0.0)).collect()), ("uUv", (1..5).flat_map(|i| numbers(p, &format!("g_vUvScale{i}")).unwrap_or_else(|| vec![4.0; 2]).into_iter().take(2)).collect()),
            ("uBright", each("g_fSurfaceColorBrightness")), ("uSat", each("g_fSurfaceColorSaturation")), ("uTopTint", (1..5).flat_map(|i| tinted(format!("g_vSurfaceColorTint{i}"))).collect()), ("uPattern", Mat3::from_cols(vec3(s[0], 0.0, 0.0), vec3(0.0, s[1], 0.0), vec3(m[0], m[1], 1.0)).to_cols_array().to_vec()), ("uWear", vec![item.wear]),
        ] })
    }

    /// Puts together what has all its ingredients, at most `limit` of them.
    pub fn pump(&mut self, store: &Store, stream: &mut Stream, limit: usize) -> bool {
        let mut n = 0;
        while n < limit {
            while self.making.len() < TOGETHER { let Some((coat, material, key)) = self.queue.pop_front() else { break }; match self.plan(store, &coat, &material, &key) { Some(m) => self.making.push(m), None => { self.made.insert(key, Made::Missing); n += 1; } } }
            let Some(i) = self.making.iter().position(|m| m.need.iter().all(|x| x.1.as_ref().is_none_or(|t| t.settled()))) else { break };
            let m = self.making.swap_remove(i);
            let good = m.need[..m.vital].iter().all(|x| x.1.as_ref().is_some_and(|t| t.ready()));
            let made = if good { Made::Ready(Rc::new(self.compose(stream, &m))) } else { Made::Missing };
            self.made.insert(m.key, made);
            n += 1;
        }
        n > 0
    }

    fn compose(&self, stream: &mut Stream, m: &Making) -> Skin {
        let (p, block) = &self.passes[m.pass];
        let mut b = block.clone();
        for (k, v) in &m.set { b.set(k, v); }
        let at = stream.put(&b.bytes, 256);
        let [color, surface] = self.fresh;
        unsafe {
            gl::NamedFramebufferTexture(self.frame, gl::COLOR_ATTACHMENT0, color, 0); gl::NamedFramebufferTexture(self.frame, gl::COLOR_ATTACHMENT1, surface, 0);
            gl::BindFramebuffer(gl::FRAMEBUFFER, self.frame); gl::Viewport(0, 0, SIZE, SIZE);
            gl::Disable(gl::DEPTH_TEST); gl::Disable(gl::BLEND); gl::Disable(gl::CULL_FACE); gl::DepthMask(0);
            gl::UseProgram(p.id); gl::BindBufferRange(gl::UNIFORM_BUFFER, 1, stream.id, at as isize, b.bytes.len() as isize);
            for (n, t, blank) in &m.need { if let Some(u) = p.unit(n) { gl::BindTextureUnit(u as u32, t.as_ref().map_or(*blank, |t| t.or(*blank))); } }
            self.screen.draw();
            // With SKINS in the environment, for checks: writes what was put together to that folder.
            if let Ok(d) = std::env::var("SKINS") { for (n, t) in [("color", color), ("surface", surface)] { let mut b = vec![0u8; (SIZE * SIZE * 3) as usize]; gl::PixelStorei(gl::PACK_ALIGNMENT, 1); gl::GetTextureImage(t, 0, gl::RGB, gl::UNSIGNED_BYTE, b.len() as i32, b.as_mut_ptr() as *mut _); let _ = crate::write(&b, SIZE, SIZE, &format!("{d}/{}-{n}.png", m.key.replace(['|', '/', '\\', ':'], "_"))); } }
            gl::GenerateTextureMipmap(color); gl::GenerateTextureMipmap(surface);
            let [color, surface] = [color, surface].map(|t| self.pack(stream, t));
            gl::DepthMask(1);
            Skin { color, surface }
        }
    }

    /// A copy of a picture in a quarter of the memory, packed the way the game packs its own.
    fn pack(&self, stream: &mut Stream, from: u32) -> u32 {
        let to = gfx::create(gl::TEXTURE_2D); let (p, block) = &self.packer;
        unsafe {
            gl::TextureStorage2D(to, 9, gl::COMPRESSED_RGBA_BPTC_UNORM, SIZE, SIZE); gfx::reading(to, true, true, Wrap::Repeat, 4.0);
            gl::NamedFramebufferTexture(self.frame, gl::COLOR_ATTACHMENT0, self.blocks, 0); gl::NamedFramebufferTexture(self.frame, gl::COLOR_ATTACHMENT1, 0, 0);
            gl::UseProgram(p.id); gl::BindTextureUnit(p.unit("tFrom").unwrap_or(0) as u32, from);
            for level in 0..9 { // down to four pixels, the size of one block
                let n = (SIZE >> level) / 4; let mut b = block.clone(); b.set("uLevel", &[level as f32]);
                let at = stream.put(&b.bytes, 256); gl::BindBufferRange(gl::UNIFORM_BUFFER, 1, stream.id, at as isize, b.bytes.len() as isize);
                gl::Viewport(0, 0, n, n); self.screen.draw();
                gl::CopyImageSubData(self.blocks, gl::TEXTURE_2D, 0, 0, 0, 0, to, gl::TEXTURE_2D, level, 0, 0, 0, n, n, 1);
            }
        }
        to
    }
}
