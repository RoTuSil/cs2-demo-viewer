//! Weather laid over a map: clouds, rain, snow, fog, blown sand and thunderstorms. Everything follows the time of the demo, so it slows down and stands still with it.
use crate::lang::Says;
use crate::collide::Collision;
use crate::demo::Demo;
use crate::gfx::{self, Block, Defines, Program, Programs, Screen, Stream, Target};
use crate::store::{Store, Tex};
use crate::world::{Camera, World, list, to_world};
use anyhow::Result;
use glam::{Vec3, Vec4, vec3};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::rc::Rc;

/// What can be set, all from 0 to 1 except the direction in degrees.
#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Debug)]
#[serde(default)]
pub struct Weather { pub on: bool, pub clouds: f32, pub rain: f32, pub snow: f32, pub sand: f32, pub fog: f32, pub ground: f32, pub wind: f32, pub toward: f32, pub dark: f32, pub thunder: f32, pub sound: f32 }
impl Default for Weather { fn default() -> Weather { Weather { on: false, clouds: 0.0, rain: 0.0, snow: 0.0, sand: 0.0, fog: 0.0, ground: 0.0, wind: 0.15, toward: 40.0, dark: 0.0, thunder: 0.0, sound: 0.7 } } }

const NONE: Weather = Weather { on: true, clouds: 0.0, rain: 0.0, snow: 0.0, sand: 0.0, fog: 0.0, ground: 0.0, wind: 0.15, toward: 40.0, dark: 0.0, thunder: 0.0, sound: 0.7 };
pub const PRESETS: [(Says, Weather); 10] = [
    (Says("None", "원래대로"), Weather { on: false, ..NONE }),
    (Says("Cloudy", "흐림"), Weather { clouds: 1.0, fog: 0.06, ..NONE }),
    (Says("Drizzle", "이슬비"), Weather { clouds: 0.95, rain: 0.25, fog: 0.16, ground: 0.45, ..NONE }),
    (Says("Rain", "비"), Weather { clouds: 1.0, rain: 0.6, fog: 0.22, ground: 0.75, wind: 0.25, dark: 0.12, ..NONE }),
    (Says("Thunderstorm", "천둥 번개"), Weather { clouds: 1.0, rain: 1.0, fog: 0.3, ground: 1.0, wind: 0.5, dark: 0.26, thunder: 0.8, ..NONE }),
    (Says("Snow", "눈"), Weather { clouds: 1.0, snow: 0.5, fog: 0.2, ground: 0.7, wind: 0.12, ..NONE }),
    (Says("Blizzard", "눈보라"), Weather { clouds: 1.0, snow: 1.0, fog: 0.62, ground: 0.95, wind: 0.85, dark: 0.1, ..NONE }),
    (Says("Fog", "안개"), Weather { clouds: 0.55, fog: 0.72, ground: 0.12, wind: 0.08, ..NONE }),
    (Says("Sandstorm", "모래바람"), Weather { clouds: 0.35, sand: 0.8, fog: 0.45, wind: 0.8, ..NONE }),
    (Says("After the rain", "비 갠 뒤"), Weather { clouds: 0.25, fog: 0.1, ground: 0.6, ..NONE }),
];

impl Weather {
    pub fn read(home: &Path) -> Weather { std::fs::read(home.join("weather.json")).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default() }
    pub fn write(&self, home: &Path) { let part = home.join("weather.json.part"); if std::fs::write(&part, serde_json::to_vec_pretty(self).unwrap_or_default()).is_ok() { let _ = std::fs::rename(part, home.join("weather.json")); } }
    /// A mark such as `rain=0.6,fog=0.3` over one of the presets by its number, for checks: `4,dark=0.8`.
    pub fn parse(text: &str) -> Weather {
        let mut parts = text.split(','); let first = parts.next().and_then(|n| n.parse::<usize>().ok()).and_then(|n| PRESETS.get(n)).map_or(NONE, |p| p.1);
        let mut v = serde_json::to_value(first).unwrap();
        for (k, x) in parts.filter_map(|p| p.split_once('=')) { if let Ok(x) = x.parse::<f32>() { v[k] = serde_json::json!(x); } }
        serde_json::from_value(v).unwrap_or(first)
    }
    /// How strong the wind is and where it goes, in metres per second.
    pub fn blows(&self) -> Vec3 { let (s, c) = self.toward.to_radians().sin_cos(); vec3(s, 0.0, c) * self.wind * 13.0 }
    fn falls(&self) -> Vec3 { if self.sand > self.rain.max(self.snow) { self.blows() * 1.2 + vec3(0.0, -2.4, 0.0) } else if self.snow > self.rain { self.blows() * 0.62 + vec3(0.0, -1.25, 0.0) } else { self.blows() * 0.42 + vec3(0.0, -6.4, 0.0) } }
}

fn dice(n: i64, k: i64) -> f32 { let mut x = (n.wrapping_mul(0x9E37_79B9) ^ k.wrapping_mul(0x85EB_CA6B)) as u64; x ^= x >> 13; x = x.wrapping_mul(0xC2B2_AE35_27D4_EB4F); x ^= x >> 29; (x & 0xFF_FFFF) as f32 / 16777216.0 }

/// A stroke of lightning: when, which way, how far off in metres, and its shape.
#[derive(Clone, Copy, Debug)]
pub struct Bolt { pub at: f64, pub way: f32, pub far: f32, pub shape: f32 }
/// The strokes around a time in seconds. They come from the time alone, so going back shows the same storm.
pub fn bolts(w: &Weather, from: f64, to: f64) -> Vec<Bolt> {
    if !w.on || w.thunder <= 0.0 { return vec![]; }
    let every = 15.0 - 11.0 * w.thunder as f64;
    ((from / every).floor() as i64 - 1..=(to / every).ceil() as i64).filter_map(|n| { let at = (n as f64 + 0.15 + 0.7 * dice(n, 1) as f64) * every; (at >= from && at < to).then(|| Bolt { at, way: dice(n, 2) * std::f32::consts::TAU, far: 250.0 + 2600.0 * dice(n, 3).powi(2), shape: dice(n, 4) * 90.0 + 1.0 }) }).collect()
}
/// How bright a stroke still is after so many seconds: a few flickers, then it dies away.
fn flicker(t: f32, shape: f32) -> f32 {
    if !(0.0..1.2).contains(&t) { return 0.0; }
    let n = 2 + (shape as i32 % 3); (0..n).map(|i| { let s = i as f32 * (0.07 + 0.05 * (shape * (1.3 + i as f32)).fract()); let u = t - s; if u < 0.0 { 0.0 } else { (1.0 - i as f32 * 0.22) * (-u * 16.0).exp() } }).fold(0.0, f32::max) + 0.12 * (-t * 5.0).exp()
}

/// Seconds the shutter is open: how far a drop goes in one picture.
pub const SHUTTER: f32 = 1.0 / 60.0;
/// Where the shaders find the game's pictures of standing drops and of water that runs down.
pub const DROPS: u32 = 28; pub const FLOWS: u32 = 27;

/// How wet somebody is, from 0 to 1, up to which height above their feet from wading, in metres, and one bit for each of the last 24 seconds: whether they stood in the rain, the present second first.
#[derive(Clone, Copy, Default)]
pub struct Soak { pub wet: f32, pub legs: f32, pub sky: u32 }
impl Soak {
    /// As the shader takes it: 24 bits fit into such a number exactly.
    pub fn all(self) -> [f32; 3] { [self.wet, self.legs, self.sky as f32] }
    /// For what is held in the hands.
    pub fn dry_legs(self) -> [f32; 3] { [self.wet, 0.0, self.sky as f32] }
}
/// Seconds until about a third of the water is left under a roof.
const DRIES: f32 = 12.0;
#[derive(Clone, Copy)]
struct Moment { open: bool, sea: f32, at: Option<Vec3> }
/// How wet players are. Rain soaks them within seconds. Under a roof no new drops fall on them, the water runs off and dries, and after half a minute hardly any is left; whoever waded through water has wet legs for a while.
#[derive(Default)]
pub struct Damp { of: String, from: Vec3, seen: HashMap<(usize, i64), Moment>, pictures: Option<[Tex; 2]>, none: u32 }
impl Damp {
    /// For every player.
    pub fn all(&mut self, demo: &Demo, tick: f64, w: &Weather, walls: Option<&Collision>, world: &World) -> Vec<Soak> {
        let rain = if w.on { w.rain } else { 0.0 }; let from = -w.falls().normalize();
        if self.of != demo.meta.id || self.from.distance_squared(from) > 1e-4 || self.seen.len() > 60_000 { self.of = demo.meta.id.clone(); self.from = from; self.seen.clear(); }
        let (now, seas) = (tick / demo.rate, world.seas()); if rain <= 0.0 && seas.is_empty() { return vec![]; }
        (0..demo.players.len()).map(|slot| {
            let (last, mut k, mut open) = (now.floor() as i64, Soak::default(), false); let mut was: Option<Vec3> = None;
            for s in last - 45..=last {
                let m = *self.seen.entry((slot, s)).or_insert_with(|| match demo.sample(s as f64 * demo.rate, slot).filter(|o| o.alive) {
                    Some(o) => { let p = to_world(o.x, o.y, o.z); Moment { open: rain > 0.0 && walls.is_none_or(|c| c.ray(p + vec3(0.0, 1.7, 0.0), from, 90.0).is_none()), sea: seas.iter().filter(|(a, b)| p.x > a.x && p.z > a.z && p.x < b.x && p.z < b.z && p.y < b.y - 0.04 && p.y > b.y - 2.2).map(|(_, b)| b.y - p.y).fold(0.0, f32::max), at: Some(p) } }
                    None => Moment { open: false, sea: 0.0, at: None },
                });
                // Whoever has died stays where they were. A new round begins dry: nobody covers sixteen metres in a second.
                let o = if m.at.is_some() { m.open } else { open };
                if s == last - 45 { if o { k.wet = 0.9 * rain.min(1.0).sqrt(); } } else if m.at.is_some_and(|p| was.is_none_or(|q| q.distance_squared(p) > 256.0)) { k = Soak::default(); }
                was = m.at; open = o; k.sky = (k.sky << 1 | o as u32) & 0xff_ffff;
                let long = if s == last { (now - s as f64) as f32 } else { 1.0 };
                if o { let most = (0.45 + rain * 0.7).min(1.0); k.wet += (most - k.wet).max(0.0) * (1.0 - (-long * (0.1 + 0.35 * rain)).exp()); } else { k.wet *= (-long / DRIES).exp(); }
                k.legs = if m.sea > 0.0 { k.legs.max(m.sea) } else { (k.legs - long * 0.03).max(0.0) };
            }
            k
        }).collect()
    }
    /// Gives the shaders the pictures of the drops, or nothing until they are there.
    pub fn bind(&mut self, store: &Store) {
        let l = self.pictures.get_or_insert_with(|| ["water_droplets", "water_flowing"].map(|n| store.texture(n, false, 256))); if self.none == 0 { self.none = gfx::solid([128, 128, 0, 0]); }
        unsafe { gl::BindTextureUnit(DROPS, l[0].or(self.none)); gl::BindTextureUnit(FLOWS, l[1].or(self.none)); }
    }
}
/// For checks: WITHOUT=fall,splash in the environment leaves out what falls or what splashes, and smoke the smoke of grenades, so that two pictures show where there is any.
pub fn without(what: &str) -> bool { static ALL: std::sync::OnceLock<String> = std::sync::OnceLock::new(); ALL.get_or_init(|| std::env::var("WITHOUT").unwrap_or_default()).split(',').any(|w| w == what) }

type Pass = (Rc<Program>, Block);
struct Pane { name: &'static str, half: Target, whole: Target }
/// How much stronger the sun is than in the game, measured by its shade, where the picture is to look real: at noon eight to ten times as much light falls on what it shines on.
const NOON: f32 = 2.7;
pub struct Air { /// How much of the round glow of lamps is left where a lens spreads their light by itself.
    pub halo: f32, /// As in `Post::many`.
    pub many: [f32; 2], life: Pass, air: Pass, compose: Pass, drops: Pass, splash: Pass, panes: Vec<Pane>, screen: Screen, clear: u32, nothing: u32, sun: Option<(String, [f32; 3], Vec<f32>)> }

impl Air {
    pub fn new(programs: &mut Programs) -> Result<Air> {
        let post = include_str!("../shaders/post.vert"); let one = |p: Rc<Program>| { let b = p.block(); (p, b) };
        let vertex: Defines = [("IN_VERTEX".to_string(), 1)].into_iter().collect();
        let mut nothing = 0; unsafe { gl::CreateVertexArrays(1, &mut nothing); }
        Ok(Air { halo: 1.0, many: [0.0, 1.0],
            life: one(programs.get(include_str!("../shaders/life.vert"), include_str!("../shaders/life.frag"), &vertex)?),
            air: one(programs.get(post, include_str!("../shaders/air.frag"), &Defines::new())?), compose: one(programs.get(post, include_str!("../shaders/compose.frag"), &Defines::new())?),
            drops: one(programs.get(include_str!("../shaders/drops.vert"), include_str!("../shaders/drops.frag"), &vertex)?), splash: one(programs.get(include_str!("../shaders/splash.vert"), include_str!("../shaders/splash.frag"), &vertex)?),
            panes: vec![], screen: Screen::new(), clear: gfx::solid([0; 4]), nothing, sun: None,
        })
    }

    /// Changes the light of the map to what the weather leaves of it. Returns whether there is anything to draw over the picture.
    pub fn light(&mut self, w: &Weather, world: &mut World, programs: &mut Programs, time: f64) -> Result<bool> {
        if !w.on {
            world.over.clear(); if !world.fine { return Ok(false); }
            // At the finest, the sun shows in the dust that is always in the air.
            let strong = if world.real { NOON } else { 1.0 }; let c = world.light.as_ref().unwrap().sun_color.iter().map(|c| c * strong).collect(); world.over = vec![("uLit", vec![1.0, 1.0, 1.0, 0.0]), ("uSunColor", c)]; world.open_to(programs, vec3(0.02, 1.0, 0.03).normalize())?; return Ok(true);
        }
        let light = world.light.as_ref().unwrap();
        if self.sun.as_ref().is_none_or(|s| s.0 != world.name) { self.sun = Some((world.name.clone(), light.sun_color, light.haze.clone())); }
        let (_, sun, haze) = self.sun.clone().unwrap();
        let flash: f32 = bolts(w, time - 1.2, time + 0.001).iter().map(|b| flicker((time - b.at) as f32, b.shape) * (1.35 - b.far / 3200.0)).fold(0.0, f32::max);
        let (cover, dusty) = (w.clouds.clamp(0.0, 1.0), w.sand.clamp(0.0, 1.0));
        // Under clouds the sun is gone long before the sky gets much darker; night takes both.
        let night = (-4.1 * w.dark.powf(1.25)).exp(); let through = (1.0 - cover).powf(1.6) * (1.0 - 0.72 * dusty);
        let cool = Vec3::ONE.lerp(vec3(0.55, 0.70, 1.0), (w.dark * 0.85).min(1.0)).lerp(vec3(1.04, 0.90, 0.70), dusty * 0.6);
        let left = cool * night * (1.0 + 0.16 * cover) * (1.0 - 0.18 * dusty) * (1.0 - 0.2 * w.rain);
        let now = left + vec3(0.72, 0.84, 1.15) * flash * 2.1 * (0.35 + 0.65 * (1.0 - night));
        // The clouds take their brightness from the light the map's sky gives, so they fit every map.
        let sky = Vec3::from(light.sky_up); let level = sky.dot(vec3(0.2126, 0.7152, 0.0722)).clamp(0.35, 2.5);
        let grey = vec3(0.92, 0.97, 1.05) * level * 0.78 * night * (1.0 - 0.45 * (w.rain * 0.7 + w.thunder * 0.5).min(1.0)) * cool;
        let grey = grey.lerp(vec3(0.95, 0.72, 0.46) * level * 0.72 * night, dusty);
        let wet = if w.snow > 0.02 { 0.0 } else { (w.ground * 1.5).min(1.0) }; let pools = if w.snow > 0.02 { 0.0 } else { ((w.ground - 0.25) / 0.75).max(0.0) * 0.43 };
        let last = bolts(w, time - 0.4, time + 0.001).last().copied(); let seen = last.map_or(0.0, |b| flicker((time - b.at) as f32, b.shape));
        world.over = vec![
            ("uLit", vec![now.x, now.y, now.z, cover.max(dusty * 0.9)]), ("uDull", vec![grey.x, grey.y, grey.z, (time * (0.006 + w.wind as f64 * 0.045)).rem_euclid(1000.0) as f32]),
            ("uSoak", vec![wet, pools, if w.snow > 0.02 { w.ground } else { 0.0 }, w.rain]), ("uSunColor", sun.iter().map(|c| c * through * night.powf(1.3) * if world.real { NOON } else { 1.0 }).collect()),
            ("uHazeColor", haze.iter().enumerate().map(|(i, h)| if i < 3 { h * left[i] } else { *h }).collect()), ("uBolt", last.map_or(vec![0.0; 4], |b| vec![b.way, b.shape, seen * 1.5, if b.far < 1900.0 { seen } else { 0.0 }])),
        ];
        // Somewhat slanted rain gets under the edges of roofs. The direction moves in small steps: each new one asks for the map to be drawn again.
        let fall = w.falls(); let light_ = if w.snow > w.rain || dusty > 0.0 { 0.04 } else { 1.0 }; let from = vec3(-fall.x * light_, -fall.y, -fall.z * light_).normalize(); let from = ((from * 60.0).round() / 60.0).normalize();
        world.open_to(programs, from)?;
        Ok(true)
    }

    fn pane(&mut self, name: &'static str, w: i32, h: i32) -> usize {
        if let Some(i) = self.panes.iter().position(|p| p.name == name && p.whole.w == w && p.whole.h == h) { return i; }
        self.panes.retain(|p| p.name != name);
        self.panes.push(Pane { name, half: Target::new((w + 1) / 2, (h + 1) / 2, gl::RGBA16F, true, false), whole: Target::new(w, h, gl::RGBA16F, true, false) });
        self.panes.len() - 1
    }

    fn ready(stream: &mut Stream, pass: &Pass, set: &[(&str, &[f32])], textures: &dyn Fn(&str) -> u32) {
        let mut b = pass.1.clone(); for (k, v) in set { b.set(k, v); }
        let at = stream.put(&b.bytes, 256);
        unsafe {
            gl::UseProgram(pass.0.id); gl::BindBufferRange(gl::UNIFORM_BUFFER, 1, stream.id, at as isize, b.bytes.len() as isize);
            for (i, n) in pass.0.samplers.iter().enumerate() { gl::BindTextureUnit(i as u32, textures(n)); }
        }
    }

    /// Fog, puddles and whatever falls, over a finished scene. Returns the picture with all of it.
    #[allow(clippy::too_many_arguments)]
    pub fn draw(&mut self, stream: &mut Stream, w: &Weather, world: &World, camera: &Camera, heads: &[Vec3], time: f64, (name, color, scene, smoke): (&'static str, u32, &Target, u32)) -> u32 {
        let dust = Weather { on: true, fog: if world.real { 0.135 } else { 0.095 }, ..NONE }; let w = if w.on { w } else { &dust };
        let (light, open) = (world.light.as_ref().unwrap(), world.open.as_ref()); let Some(open) = open else { return color };
        let i = self.pane(name, scene.w, scene.h); let p = &self.panes[i]; let smoke = if smoke != 0 { smoke } else { self.clear };
        let up = (camera.fov.to_radians() * 0.5).tan(); let across = camera.dir.cross(camera.up()).normalize_or(Vec3::X); let upward = across.cross(camera.dir);
        let (a, u, f) = ((across * up * camera.aspect).to_array(), (upward * up).to_array(), camera.dir.to_array());
        let over = |n: &str| world.over.iter().find(|o| o.0 == n).map_or(Vec4::ZERO, |o| Vec4::new(o.1[0], o.1[1], o.1[2], *o.1.get(3).unwrap_or(&0.0)));
        let (dull, lit, sun) = (over("uDull").truncate(), over("uLit").truncate(), over("uSunColor").truncate());
        // Rain and snow in the distance make a haze of their own.
        let base = world.info.get("bounds").map_or(0.0, |b| list(Some(b)).get(1).copied().unwrap_or(0.0)); let foggy = w.fog.powf(2.2) * 0.17 + w.rain * 0.0022 + w.snow * 0.006 + w.sand.powf(1.5) * 0.045; let sky = Vec3::from(light.sky_up) * 0.62 * lit;
        let misty = sky.lerp(dull * 0.86, w.clouds.max(w.sand)); let misty = misty.lerp(vec3(0.95, 0.70, 0.42) * misty.max_element() * 1.05, w.sand.min(1.0));
        let blow = w.blows(); let ground = camera.eye.y.min(base + 30.0) - 2.0;
        let drift = |v: Vec3, across: f64, high: f64| -> [f32; 3] { [(v.x as f64 * time).rem_euclid(across) as f32, (v.y as f64 * time).rem_euclid(high) as f32, (v.z as f64 * time).rem_euclid(across) as f32] };
        let move_ = drift(-vec3(blow.x, 0.25, blow.z) * 0.8, 2000.0, 2000.0);
        unsafe { gl::Disable(gl::DEPTH_TEST); gl::DepthMask(0); gl::Disable(gl::CULL_FACE); gl::Disable(gl::BLEND); }
        if foggy > 0.0 {
            p.half.bind();
            Air::ready(stream, &self.air, &[("uAir", &{ let m = if world.real { misty * vec3(0.92, 1.05, 1.25) } else { misty }; [m.x, m.y, m.z, foggy] }), ("uAirShape", &[ground, 0.035 + 0.02 * w.fog, 0.5 + 1.1 * (w.fog + w.sand).min(1.0), 0.4]), ("uAirMove", &[move_[0], move_[1], move_[2], 0.0]), ("uMany", &self.many), ("uAirRain", &{ let f = w.falls(); [-f.x / f.y, -f.z / f.y, w.rain * 0.011, 0.0] }), ("uForward", &f), ("uAcross", &a), ("uUpward", &u), ("uAirSun", &(if world.real { sun.lerp(Vec3::splat(sun.element_sum() / 3.0), 0.6) * 0.62 } else { sun * 0.85 }).to_array())],
                &|n| match n { "tDepth" => scene.depth, "tSmokeFar" => smoke, n => light.texture(n) });
            self.screen.draw();
        }
        // What lives in the air of this map: how much sand, how many leaves and in which colours, fluff, fireflies.
        let (sandy, leafy, fluff, flies, dye) = { let n = world.name.as_str(); let has = |l: &[&str]| l.iter().any(|k| n.contains(k)); let olive = [0.20, 0.24, 0.07, 0.0, 0.42, 0.28, 0.07, 0.0]; let autumn = [0.45, 0.22, 0.05, 0.0, 0.50, 0.38, 0.08, 0.0]; if has(&["dust", "mirage", "anubis"]) { (1.0, 0.0, 0.3, 0.0, olive) } else if has(&["ancient", "aztec"]) { (0.0, 1.0, 0.8, 1.0, [0.12, 0.24, 0.05, 0.0, 0.30, 0.34, 0.07, 0.0]) } else if has(&["inferno", "italy"]) { (0.0, 0.7, 0.8, 0.3, olive) } else if has(&["overpass", "cache"]) { (0.0, 0.9, 0.7, 0.4, autumn) } else if has(&["office", "vertigo"]) { (0.0, 0.0, 0.0, 0.0, olive) } else { (0.0, 0.35, 0.4, 0.0, autumn) } };
        let lively = world.dressed; let bright = sun.max_element(); let heat = if lively && sandy > 0.0 { (bright / 2.0).min(1.0) * (1.0 - w.rain).max(0.0) } else { 0.0 };
        p.whole.bind();
        Air::ready(stream, &self.compose, &[("uForward", &f), ("uAcross", &a), ("uUpward", &u), ("uFoggy", &[(foggy > 0.0) as i32 as f32]), ("uHeat", &[heat])], &|n| match n { "tDepth" => scene.depth, "tScene" => color, "tAir" => p.half.color, "tSmokeFar" => smoke, n => light.texture(n) });
        self.screen.draw();
        let tiny = 2.0 * up / scene.h as f32; let falls = w.falls(); let glint = sky.max(dull * 0.9) * 1.3 + sun * 0.12; // under a bright sky drops would outshine everything
        let gray = vec3(0.2126, 0.7152, 0.0722); let level = glint.dot(gray);
        // How much they are held back is a matter of the map by day. In the dark they lose as much as everything else, and a little more: there is no bright sky left for them to show.
        let left = lit.dot(gray).clamp(0.004, 1.0); let glint = glint * (0.30 / (level / left).max(1e-3)).min(1.0).powf(0.75) * left.powf(0.12); if std::env::var_os("GLINT").is_some() { println!("glint {level:.2} on {}", world.name); }
        unsafe { gl::Enable(gl::BLEND); gl::BlendFuncSeparate(gl::ONE, gl::ONE_MINUS_SRC_ALPHA, gl::ONE, gl::ONE_MINUS_SRC_ALPHA); gl::BindVertexArray(self.nothing); }
        let textures = |n: &str| match n { "tDepth" => scene.depth, "tScene" => color, "tOpenRaw" => open.raw, "tSmokeFar" => smoke, n => light.texture(n) };
        if lively {
            let bounds = world.info.get("bounds").map_or(vec![], |b| list(Some(b))); let still = 1.0 - (w.rain * 2.0).min(1.0); let gloom = (1.0 - lit.max_element()).clamp(0.0, 1.0); let breeze = blow * 0.5 + vec3(0.35, 0.0, 0.22); let back = open.matrix.inverse().to_cols_array(); let around = sky.max(dull * 0.8);
            let bulbs: Vec<f32> = world.lamps.iter().flat_map(|l| l.bulb.at.extend(l.bulb.size).to_array()).collect(); let tubes: Vec<f32> = world.lamps.iter().flat_map(|l| l.bulb.long.extend(0.0).to_array()).collect();
            let mut some = |count: f32, bits: [f32; 4], way: [f32; 4], dye: [f32; 8]| {
                let n = count as i32; if n <= 0 || way[3] <= 0.0 { return; }
                Air::ready(stream, &self.life, &[("uBits", &bits), ("uWay", &way), ("uDye", &dye), ("uOpenBack", &back), ("uForward", &f), ("uAir", &around.to_array()), ("uPixel", &[tiny]), ("uBulbs", &bulbs), ("uTubes", &tubes)], &textures); unsafe { gl::DrawArraysInstanced(gl::TRIANGLE_STRIP, 0, 4, n); }
            };
            let flock = if bounds.len() > 5 { vec3((bounds[0] + bounds[3]) * 0.5, base + 46.0, (bounds[2] + bounds[5]) * 0.5) } else { vec3(0.0, 45.0, 0.0) };
            some(16.0, [6.0, 0.0, 0.0, 0.62], [0.0, 0.0, 0.0, still * (1.0 - w.snow).max(0.0) * (1.0 - gloom * 1.4).clamp(0.0, 1.0)], [flock.x, flock.y, flock.z, 0.0, 0.0, 0.0, 0.0, 0.0]);
            some(240.0 * sandy, [5.0, 46.0, 8.0, 2.6], [breeze.x * 3.4 + 0.8, 0.0, breeze.z * 3.4 + 0.5, (0.16 + 0.35 * w.wind) * still], [0.86, 0.66, 0.42, 0.0, 0.0, 0.0, 0.0, 0.0]);
            some(110.0 * leafy * (0.6 + 1.6 * w.wind), [1.0, 34.0, 14.0, 0.032], [breeze.x * 1.5, -0.62, breeze.z * 1.5, 1.0 - 0.5 * w.rain], dye);
            some(150.0 * fluff, [2.0, 20.0, 9.0, 0.007], [breeze.x * 0.7, 0.03, breeze.z * 0.7, 0.55 * still], dye);
            some(1500.0, [0.0, 9.0, 6.0, 0.0011], [breeze.x * 0.22, -0.02, breeze.z * 0.22, 0.5 * still], dye);
            some(150.0 * flies, [4.0, 32.0, 10.0, 0.02], [0.0, 0.0, 0.0, still * ((gloom - 0.45) * 2.5).clamp(0.0, 1.0)], dye);
            some(world.lamps.len() as f32 * 9.0, [3.0, 0.0, 0.0, 0.017], [0.0, 0.0, 0.0, still], dye); some(world.lamps.len() as f32, [7.0, 0.0, 0.0, 1.25], [0.0, 0.0, 0.0, 0.5 * self.halo], dye);
        }
        // Near drops large and few, far ones many and faint. Each layer falls at its own speed.
        let mut fall = |count: f32, size: [f32; 4], speed: Vec3, kind: f32, strength: f32, color: Vec3, seed: f32, swirl: f32| {
            let n = count as i32; if n <= 0 || without("fall") { return; }
            Air::ready(stream, &self.drops, &[("uBox", &size), ("uFall", &[speed.x, speed.y, speed.z, kind]), ("uShow", &[strength, tiny, seed, swirl]), ("uDrift", &drift(speed, size[0] as f64, size[1] as f64)), ("uForward", &f), ("uDropColor", &color.to_array()), ("uShutter", &[SHUTTER, scene.w as f32 * 0.5, scene.h as f32 * 0.5, scene.h as f32 * 0.5 / up])], &textures);
            unsafe { gl::DrawArraysInstanced(gl::TRIANGLE_STRIP, 0, 4, n); }
        };
        if w.rain > 0.0 {
            let much = w.rain.powf(1.25);
            fall(6500.0 * much, [9.0, 7.0, 0.0, 0.0], falls, 0.0, 0.55, glint * 1.5, 0.0, 0.0);
            fall(52000.0 * much, [26.0, 17.0, 0.0, 0.0], falls, 0.0, 1.0, glint * 2.0, 9000.0, 0.0);
            fall(95000.0 * much, [62.0, 30.0, 0.0, 0.0], falls, 0.0, 1.5, glint * 2.2, 70000.0, 0.0);
        }
        if w.snow > 0.0 {
            let much = w.snow; let white = (sky.max(dull) * 1.15 + sun * 0.3).max(Vec3::splat(0.0));
            fall(3600.0 * much, [9.0, 8.0, 0.0052, 0.012], falls * 1.12, 1.0, 0.85, white, 0.0, 0.16);
            fall(15000.0 * much, [22.0, 16.0, 0.0068, 0.012], falls, 1.0, 0.8, white, 9000.0, 0.22);
            fall(19000.0 * much, [50.0, 28.0, 0.011, 0.012], falls * 0.86, 1.0, 0.7, white, 31000.0, 0.3);
        }
        if w.sand > 0.0 {
            let tan = vec3(1.0, 0.78, 0.52) * (sky.max_element() * 0.9 + sun.max_element() * 0.25);
            fall(6000.0 * w.sand, [10.0, 7.0, 0.0022, 0.02], falls, 1.0, 0.5, tan, 0.0, 0.25);
            fall(15000.0 * w.sand, [28.0, 14.0, 0.004, 0.02], falls * 0.85, 1.0, 0.4, tan, 9000.0, 0.4);
        }
        if w.rain > 0.0 && !without("splash") {
            let near: Vec<Vec3> = heads.iter().copied().filter(|h| h.distance_squared(camera.eye) < 500.0).take(12).collect(); let own = near.len() as f32 * 70.0 * w.rain;
            let mut spots = [0.0f32; 48]; for (s, h) in spots.chunks_mut(4).zip(&near) { s[..3].copy_from_slice(&h.to_array()); }
            Air::ready(stream, &self.splash, &[("uOpenBack", &open.matrix.inverse().to_cols_array()), ("uShow", &[1.0 * w.rain.powf(0.3), tiny, near.len() as f32, own]), ("uHeads", &spots), ("uForward", &f), ("uDropColor", &(glint * 2.2).to_array())], &textures);
            unsafe { gl::DrawArraysInstanced(gl::TRIANGLE_STRIP, 0, 4, (own + 15000.0 * w.rain.powf(1.2)) as i32); }
        }
        unsafe { gl::Disable(gl::BLEND); gl::DepthMask(1); }
        p.whole.color
    }
}
impl Drop for Air { fn drop(&mut self) { unsafe { gl::DeleteVertexArrays(1, &self.nothing); } } }

// ---- what is to be heard -------------------------------------------------------------------

pub const HEARD: [(&str, &str); 11] = [
    ("rain", "sounds/diagnostics/rain_heavy_lp_01"), ("drizzle", "sounds/diagnostics/rain_light_lp_01"), ("wind", "sounds/diagnostics/wind_med_foliage_lp_01"),
    ("near0", "sounds/diagnostics/ambient/thunder/thunder_close_01"), ("near1", "sounds/diagnostics/ambient/thunder/thunder_close_02"), ("near2", "sounds/diagnostics/ambient/thunder/thunder_close_03"), ("near3", "sounds/diagnostics/ambient/thunder/thunder_close_04"),
    ("far0", "sounds/diagnostics/ambient/thunder/thunder_distant_01"), ("far1", "sounds/diagnostics/ambient/thunder/thunder_distant_02"), ("far2", "sounds/diagnostics/ambient/thunder/thunder_distant_03"), ("far3", "sounds/diagnostics/ambient/thunder/thunder_distant_04"),
];
/// The file a sound of the weather lies in, once it has been taken from the game.
pub fn recording(dir: &Path, name: &str) -> Option<PathBuf> { ["wav", "mp3"].iter().map(|e| dir.join(format!("weather/{name}.{e}"))).find(|f| f.exists()) }
/// Takes the sounds of rain, wind and thunder from the game, if that has not been done.
pub fn sounds(home: &Path) -> Result<()> {
    let dir = home.join("cache/sounds"); if HEARD.iter().all(|h| recording(&dir, h.0).is_some()) { return Ok(()); }
    let files = crate::files::GameFiles::open(&crate::files::find_game()?, &[])?; std::fs::create_dir_all(dir.join("weather"))?;
    for (name, from) in HEARD { if let Some((b, end)) = files.read(&format!("{from}.vsnd_c")).and_then(|b| crate::convert::sounds::sound(&b)) { let f = dir.join(format!("weather/{name}.{end}")); let part = f.with_extension("part"); std::fs::write(&part, b)?; std::fs::rename(part, f)?; } else { eprintln!("no sound {from}"); } }
    Ok(())
}
