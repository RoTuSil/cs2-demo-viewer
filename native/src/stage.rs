//! Everything that is needed to turn a moment of a demo into a picture.
use crate::lang::Says;
use crate::actors::Actors;
use crate::collide::{Collision, Ground};
use crate::demo::{Demo, State as Body, flag};
use crate::fire::Fire;
use crate::gfx::{Programs, Stream};
use crate::lamps::Lamps;
use crate::post::Post;
use crate::recoil::{SCALE, TRACKING, punch_at};
use crate::shade::Shade;
use crate::shots::Shots;
use std::rc::Rc;
use crate::steps::{self, Steps};
use crate::smoke::Smokes;
use crate::sprites::{Info, Kind};
use crate::store::{Assets, Store};
use crate::weather::{Air, Damp, Weather};
use crate::world::{Camera, Drawing, World, look_dir, to_world};
use anyhow::{Context, Result};
use glam::vec3;
use std::path::{Path, PathBuf};
use std::sync::Arc;

pub const FOV: f32 = 73.74;

/// How much work goes into a picture.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Quality { Fast, #[default] Normal, Finest, Real }
impl Quality { /// Whether the graphics card may do all it can, with props and lamps.
    pub fn top(self) -> bool { matches!(self, Quality::Finest | Quality::Real) } }
pub const QUALITIES: [(Quality, Says, Says); 4] = [(Quality::Fast, Says("Fast", "빠르게"), Says("Draws smaller and enlarges it. For when there are too few frames.", "작게 그려서 키웁니다. 프레임이 부족할 때 씁니다.")), (Quality::Normal, Says("Normal", "보통"), Says("The same quality as the game.", "게임과 같은 화질입니다.")), (Quality::Finest, Says("Finest", "최고"), Says("Draws as large as the graphics card can take and scales it down, with more reflections, shadows and depth in surfaces.", "그래픽카드가 버티는 만큼 크게 그려 줄이고, 반사와 그림자, 표면의 깊이를 더합니다.")), (Quality::Real, Says("Realistic", "실사"), Says("Adds the light of a real noon, dusty air, and the exposure and film colours of a camera to the finest quality. Looks different from CS2.", "최고 화질에 실제 한낮의 빛, 먼지 낀 공기, 카메라의 노출과 필름 색을 더합니다. CS2와는 다르게 보입니다."))];

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, serde::Serialize, serde::Deserialize)]
pub enum Cam { #[default] Eyes, Head, Body, Chase, Free }
const LEAN: &str = "cache/lean.txt";
/// How far the picture leans to the right, in degrees, as in Half-Life: it goes with the speed to the side, up to `MOST` at a full run. It hangs on a spring, so it comes a little late, swings past and back when somebody stops or turns around.
/// Worked out from the last second alone, so that it is the same whenever a moment is looked at.
fn leaning(demo: &Demo, tick: f64, slot: usize) -> f32 {
    const MOST: f32 = 2.6; const FULL: f32 = 240.0; const QUICK: f32 = 8.5; const STIFF: f32 = 0.5; const STEPS: usize = 40; const STEP: f32 = 0.03;
    let side = |k: f64| -> f32 {
        let (Some(a), Some(b)) = (demo.sample(k - 2.0, slot), demo.sample(k + 2.0, slot)) else { return 0.0 }; if !a.alive || !b.alive { return 0.0; }
        let (s, c) = b.yaw.to_radians().sin_cos(); let v = ((b.x - a.x) * s - (b.y - a.y) * c) * (demo.rate / 4.0) as f32; if v.abs() > 900.0 { 0.0 } else { (v / FULL).clamp(-1.0, 1.0) } // nobody is that fast: they were moved
    };
    let swing = QUICK * (1.0 - STIFF * STIFF).sqrt(); let (mut sum, mut all) = (0.0, 0.0);
    for i in 0..STEPS { let t = (i as f32 + 0.5) * STEP; let w = (-STIFF * QUICK * t).exp() * (swing * t).sin(); all += w; sum += w * side(tick - t as f64 * demo.rate); }
    MOST * sum / all
}
/// How a head moves against where its player looks, smoothed: place, direction (to the right, up and ahead of the camera) and lean, with whose it is and when that was.
/// `rest`: how it is held for good in this stance. Everybody bends the neck over a rifle; that is no movement, and the picture leaves out most of it.
#[derive(Clone, Copy)]
struct Swing { slot: usize, tick: f64, place: glam::Vec3, dir: glam::Vec3, roll: f32, rest: (glam::Vec3, f32) }
/// The way ahead and the way up of a head, as its bone has them.
const AHEAD: glam::Vec3 = glam::vec3(0.2996, 0.9389, 0.1698); const UPWARDS: glam::Vec3 = glam::vec3(0.9315, -0.3305, 0.1510);
/// How much of the head's own turning and tilting the picture takes over while somebody lives; a falling body takes all of it along.
const NOD: f32 = 0.32; const TILT: f32 = 0.75;
/// How quickly a stance counts as rest, per second.
const SETTLE: f32 = 1.4;
/// What stays of the way a head is held, in degrees: one or two, whatever the weapon. Quite level would look like a tripod.
fn held(rest: f32) -> f32 { 2.0 * rest / (rest.abs() + 1.6) }
/// How much of a flashbang the game shows behind the shoulder of whoever got it.
pub const OUTSIDE: f32 = 0.6;
/// Where the camera stands around a player: degrees and metres.
#[derive(Clone, Copy, Debug)]
pub struct Orbit { pub yaw: f32, pub pitch: f32, pub dist: f32 }

/// One picture within the window: whose view it is, and how big.
#[derive(Clone, Copy)]
pub struct Pane { pub name: &'static str, pub w: i32, pub h: i32 }
#[derive(Default, Clone, Copy, PartialEq)]
struct Past { slot: usize, pov: bool, tick: f64 }

/// A map with the floors and walls that belong to it.
type Place = (World, Option<Ground>, Option<Collision>);
/// The map that comes next, on its way to the graphics card while another one is in use.
struct Next { name: String, work: Option<Steps<Result<Place>>>, done: Option<Result<Place>> }

pub struct Stage {
    pub home: PathBuf, pub programs: Programs, pub stream: Stream, pub post: Post, pub world: Option<World>, pub actors: Actors, pub ground: Option<Ground>, pub collision: Option<Collision>, pub xray: bool, pub quality: Quality, /// How much larger than the window pictures are drawn; it follows what the graphics card can take.
    pub scale: f32, gauge: Gauge, /// Fine drawing is set aside for now, because the graphics card is too busy for it even at the plain size.
    pub thrifty: bool, /// Whether a film is on the page, and if so, whether it has dark weather: then its lamps are hung whatever the quality, or nothing would be seen.
    pub movie: Option<bool>, /// Films with the best quality are drawn this much larger, whatever the window does.
    pub film: Option<f32>, /// Distance the lens is set to, and how wide the blur beyond it gets, in parts of the picture's height.
    pub focus: Option<(f32, f32)>, /// Whether it blurs one's own gun as well.
    pub focus_hands: bool, actors_in_hand: bool, past: [Option<Past>; 4], scope: crate::scope::Scope, /// How far out of focus everything around a raised scope is, from 0 to 1.
    soft: f32, pub shots: Shots, pub fire: Fire, pub smokes: Smokes, pub weather: Weather, air: Air, shade: Shade, depth_only: std::rc::Rc<crate::gfx::Program>, screen: crate::gfx::Screen, of: String, next: Option<Next>, /// How the camera of each picture has been moving: where it was, when, and how fast it goes and turns.
    /// How much of a flashbang shows when the camera is not in the eyes of whoever got it.
    pub glare_outside: f32, /// Whether the picture leans when a player runs sideways.
    pub lean: bool, /// The camera of the last picture of the main window, and the point a player aims at while it sits in their head.
    pub seen_from: Option<Camera>, pub aim: Option<glam::Vec3>, /// To be set before `draw_view`: the camera sits in the head of the body that is seen from outside.
    pub in_head: bool, /// The same for a camera that they wear on the chest.
    pub on_chest: bool, /// How many times as large as in the game the recoil is in both.
    pub kick: f32, /// When a gun comes up to the camera on the chest, so that it looks over the sights.
    pub aiming: crate::irons::Aim, /// How strong it is for the gun and the arms of that body.
    pub push: f32, /// Where within a dot the next picture looks, if several are laid over each other, and whether something needs its depths afterwards.
    pub within: Option<[f32; 2]>, /// How far shots lift the muzzle of its gun on top of that.
    pub flip: f32, /// The same for everybody who is seen from outside.
    pub third: f32, /// How unsteady a gun is before the eye while the camera on the chest looks over its sights.
    pub unsteady: f32, /// How strongly the light of lamps spreads into a plus for a camera on the head or the chest, and in the picture that is being drawn.
    pub star: f32, pub starry: f32, stars: crate::stars::Stars, /// Where somebody looks right now who is played, ahead of what has been written down, and whose joints bullets need to know.
    pub looks: Option<(usize, f32, f32)>, pub aimed: Vec<usize>, /// A kill that is told of in the next picture.
    pub mark: Option<crate::marks::Mark>, marks: Option<crate::marks::Marks>, pub things: crate::things::Things, /// Rather wait for something than leave it out: for pictures and films.
    pub patient: bool, known_moves: std::cell::RefCell<Option<(String, Rc<crate::collide::Moves>)>>, swing: Option<Swing>, bangs: crate::bangs::Bangs, pub lamps: Lamps, damp: Damp, dressing: Dressing,
}

/// How far things are with what the finest quality puts into a map: it is made once for every map, in a process of its own, and then read bit by bit while the demo plays.
enum Dressing { None, Making(crate::library::Work, String), Reading(Steps<Result<World>>, String), Done(String) }

/// How long the graphics card takes for a picture, known a few pictures later without waiting for it.
#[derive(Default)]
struct Gauge { asked: std::collections::VecDeque<[u32; 2]>, open: Option<u32>, times: Vec<f32>, wait: u32, /** Pictures to go before it may get larger again. */ calm: u32, /** How long to stay calm the next time. */ long: u32 }
impl Gauge {
    fn stamp() -> u32 { let mut q = 0; unsafe { gl::GenQueries(1, &mut q); gl::QueryCounter(q, gl::TIMESTAMP); } q }
    fn begin(&mut self, main: bool) { if main && self.open.is_none() && self.asked.len() < 6 { self.open = Some(Gauge::stamp()); } }
    fn end(&mut self, main: bool) { if let (true, Some(a)) = (main, self.open.take()) { self.asked.push_back([a, Gauge::stamp()]); } }
    fn read(&mut self) { unsafe { while let Some(q) = self.asked.front().copied() { let mut there = 0; gl::GetQueryObjectiv(q[1], gl::QUERY_RESULT_AVAILABLE, &mut there); if there == 0 { break; } let t = q.map(|q| { let mut t = 0u64; gl::GetQueryObjectui64v(q, gl::QUERY_RESULT, &mut t); t }); gl::DeleteQueries(2, q.as_ptr()); self.asked.pop_front(); self.times.push((t[1].saturating_sub(t[0])) as f32 / 1e6); } } }
}

/// The game gives angles of view across a 4:3 picture; this is the one from top to bottom.
pub fn vertical(across: f32) -> f32 { (2.0 * ((across / 2.0).to_radians().tan() * 0.75).atan()).to_degrees() }
/// Vertical angle of view through a scope. The game gives them across a 4:3 picture.
fn zoomed(eq: i32, level: i32) -> f32 {
    let l: [f32; 2] = match eq { 306 | 310 | 311 => [40.0, 15.0], 309 => [40.0, 10.0], _ => [45.0; 2] };
    (2.0 * ((l[(level - 1).clamp(0, 1) as usize] / 2.0).to_radians().tan() * 0.75).atan()).to_degrees()
}

/// Puts the camera where a player's eyes are in their body, so that it nods with every step and turns, tilts and falls with them. The way they look stays the way of the picture for the most part.
fn follow_head(swing: &mut Option<Swing>, camera: Camera, (at, turn): (glam::Vec3, glam::Quat), (slot, tick, rate): (usize, f64, f64), alive: bool) -> Camera {
    let (ahead, up) = (turn * AHEAD, turn * UPWARDS); if std::env::var_os("SKULL").is_some() { let b = turn.conjugate(); println!("ahead {:.2?} up {:.2?}", (b * camera.dir).to_array(), (b * glam::Vec3::Y).to_array()); }
    let side = ahead.cross(glam::Vec3::Y).normalize_or(glam::Vec3::X); let lean = up.dot(side).atan2(up.dot(side.cross(ahead))).to_degrees();
    let (right, over) = { let r = camera.dir.cross(glam::Vec3::Y).normalize_or(glam::Vec3::X); (r, r.cross(camera.dir)) }; let own = |v: glam::Vec3| vec3(v.dot(right), v.dot(over), v.dot(camera.dir));
    let raw = (own((ahead - camera.dir).clamp_length_max(if alive { 0.7 } else { 2.0 })), if alive { lean.clamp(-40.0, 40.0) } else { lean });
    let past = swing.filter(|w| w.slot == slot && tick >= w.tick && tick - w.tick < rate * 0.4); let dt = past.map_or(0.0, |w| ((tick - w.tick) / rate) as f32); let k = |quick: f32| 1.0 - (-dt * quick).exp();
    let rest = past.map_or(raw, |w| if alive { let much = raw.1 - w.rest.1; let u = k(SETTLE + 0.4 * much.abs()); (w.rest.0.lerp(raw.0, u), w.rest.1 + much * u) } else { w.rest }); // the further off, the sooner: another weapon is another stance
    let (dir, roll) = if alive { ((raw.0 - rest.0) * NOD, (raw.1 - rest.1) * TILT + held(rest.1)) } else { raw }; let want = Swing { slot, tick, place: at - camera.eye, dir, roll, rest };
    // A body's joints jump a little from picture to picture; eyes do not.
    let s = match past { Some(w) => { let (a, b) = if alive { (k(26.0), k(13.0)) } else { (1.0, k(18.0)) }; let round = (want.roll - w.roll + 540.0).rem_euclid(360.0) - 180.0; Swing { place: w.place.lerp(want.place, a), dir: w.dir.lerp(want.dir, b), roll: w.roll + round * b, ..want } } None => want };
    *swing = Some(s); let to = right * s.dir.x + over * s.dir.y + camera.dir * (1.0 + s.dir.z); Camera { eye: camera.eye + s.place, dir: to.normalize_or(camera.dir), roll: camera.roll + s.roll, ..camera }
}

impl Stage {
    pub fn new(home: &Path) -> Result<Stage> {
        let mut programs = Programs::default();
        let store = Store::new(Arc::new(Assets::open(home)?));
        let info: Info = serde_json::from_slice(&std::fs::read(home.join("cache/fx/fx.json")).context(tr!("There are no effect files", "효과 파일이 없습니다"))?).context("fx.json")?;
        let (shots, fire, smokes) = (Shots::new(&info, &store, &mut programs)?, Fire::new(&info, &store, &mut programs)?, Smokes::new(&mut programs)?);
        let mut actors = Actors::load(home, store, &mut programs)?;
        actors.flash_picture = shots.picture(Kind::Flash);
        for n in crate::shots::CASES { actors.warm(&format!("shell-{n}")); }
        Ok(Stage { aiming: Default::default(), mark: None, marks: crate::marks::Marks::new(home, &mut programs).map_err(|e| eprintln!("{e:#}")).ok(), scope: crate::scope::Scope::new(&mut programs)?, focus_hands: false, seen_from: None, aim: None, in_head: false, on_chest: false, kick: crate::recoil::MORE, push: 1.0, within: None, flip: 1.0, third: 1.0, unsteady: 1.0, star: 1.0, starry: 0.0, stars: crate::stars::Stars::new(&mut programs)?, looks: None, aimed: vec![], things: Default::default(), patient: false, known_moves: Default::default(), swing: None, glare_outside: OUTSIDE, lean: std::fs::read_to_string(home.join(LEAN)).map_or(true, |s| s.trim() != "0"), bangs: Default::default(), weather: Weather::default(), air: Air::new(&mut programs)?, depth_only: programs.get(include_str!("../shaders/post.vert"), "in vec2 vUv; out vec4 outColor; void main() { outColor = vec4(1.0); }", &crate::gfx::Defines::new())?, screen: crate::gfx::Screen::new(), shade: Shade::new(&mut programs)?, shots, fire, smokes, of: String::new(), actors, post: Post::new(&mut programs)?, stream: Stream::new(16 << 20), home: home.into(), programs, world: None, ground: None, collision: None, xray: false, quality: Quality::Normal, scale: 1.0, thrifty: false, movie: None, film: None, gauge: Gauge::default(), focus: None, actors_in_hand: false, past: [None; 4], soft: 0.0, next: None, lamps: Lamps::default(), damp: Damp::default(), dressing: Dressing::None })
    }

    pub fn load_map(&mut self, name: &str, tell: &mut dyn FnMut(&str, f32)) -> Result<()> {
        if self.world.as_ref().is_some_and(|w| w.name == name) { return Ok(()); }
        let adorned = self.adorned(); let place = match self.next.take().filter(|n| n.name == name) {
            Some(mut n) => { let left = n.work.as_mut().and_then(|w| w.step(None)); n.done.or(left).context("the map has not been loaded")?? }
            None => { self.world = None; self.ground = None; self.collision = None; crate::gfx::empty(usize::MAX); Stage::place(&self.home.join("cache/maps"), name, &mut self.programs, adorned, tell)? }
        };
        self.of.clear(); self.past = [None; 4]; self.dressing = Dressing::None;
        self.world = Some(place.0); self.ground = place.1; self.collision = place.2; self.programs.next_map(2);
        Ok(())
    }
    /// `dressed`: with plants, litter and lamps, if they have been made for this map.
    fn place(maps: &Path, name: &str, programs: &mut Programs, dressed: bool, tell: &mut dyn FnMut(&str, f32)) -> Result<Place> {
        let dir = maps.join(name);
        let (ground, walls) = steps::away(move || (Ground::load(&dir).ok(), Collision::load(&dir).ok()));
        let mut w = World::load(maps, name, programs, tell)?;
        if dressed && Stage::dress_made(maps, name) { if let Err(e) = World::dress(maps, name, programs).and_then(|d| w.wear(d, programs)) { eprintln!("dress: {e:#}"); } }
        Ok((w, ground, walls))
    }
    fn dress_made(maps: &Path, name: &str) -> bool {
        static VERSION: std::sync::OnceLock<String> = std::sync::OnceLock::new(); let v = VERSION.get_or_init(|| crate::files::find_game().map(|g| crate::files::game_version(&g)).unwrap_or_default());
        crate::library::fresh(&crate::library::dress_folder(maps, name).join("map.json"), crate::convert::dress::FORMAT, v)
    }

    /// Begins to load the map that comes next, next to the one in use, if the graphics card has room for both. Returns whether it has.
    pub fn prepare(&mut self, name: &str) -> bool {
        if self.world.as_ref().is_some_and(|w| w.name == name) { self.next = None; return true; }
        if self.next.as_ref().is_some_and(|n| n.name == name) { return true; }
        self.next = None;
        let (maps, name) = (self.home.join("cache/maps"), name.to_string());
        let size = |f: &str| std::fs::metadata(maps.join(&name).join(f)).map_or(0, |m| m.len());
        // Geometry is packed in the file; pictures can come small at first; the sun's shadows take 128 megabytes.
        let need = size("textures.bin") / 5 + size("geometry.bin") * 7 / 2 + size("probes.bin") * 2 + (430 << 20);
        let room = crate::gfx::free().unwrap_or(0); if std::env::var_os("LAPS").is_some() { eprintln!("  {name}: needs {} MB, there are {}", need >> 20, room >> 20); }
        if need > room { return false; }
        let (mut programs, own, dressed) = (self.programs.clone(), name.clone(), self.adorned() && room > need + (260 << 20));
        match Steps::new(move || Stage::place(&maps, &own, &mut programs, dressed, &mut |_, _| {})) { Ok(w) => self.next = Some(Next { name, work: Some(w), done: None }), Err(e) => eprintln!("{e}") }
        true
    }
    /// Ladders and unseen walls of the map that is shown, read when somebody first plays on it.
    pub fn moves(&self) -> Option<Rc<crate::collide::Moves>> {
        let (map, walls) = (self.world.as_ref()?.name.clone(), self.collision.as_ref()?); let mut had = self.known_moves.borrow_mut(); if let Some((n, m)) = &*had { if *n == map { return Some(m.clone()); } }
        match crate::collide::Moves::load(&self.home, &map, walls) { Ok(m) => { let m = Rc::new(m); *had = Some((map, m.clone())); Some(m) } Err(e) => { eprintln!("{e:#}"); None } }
    }
    /// How wet everybody is at a tick, and how far up their legs.
    pub fn wet(&mut self, demo: &Demo, tick: f64) -> Vec<crate::weather::Soak> { self.world.as_ref().map_or(vec![], |w| self.damp.all(demo, tick, &self.weather, self.collision.as_ref(), w)) }
    /// Brings a map from the disk into memory, so that loading it later has to wait for nothing but the graphics card.
    pub fn fetch(&self, name: &str) {
        let dir = self.home.join("cache/maps").join(name);
        std::thread::spawn(move || for f in ["textures.bin", "geometry.bin", "sky/textures.bin", "sky/geometry.bin", "probes.bin", "collide.bin"] { if let Ok(mut f) = std::fs::File::open(dir.join(f)) { let _ = std::io::copy(&mut f, &mut std::io::sink()); } });
    }
    /// Forgets what it knows of a demo: it begins anew under the same name.
    pub fn fresh(&mut self) { self.of.clear(); self.actors.fresh(); self.past = [None; 4]; self.swing = None; }
    /// Goes on with it for a moment.
    pub fn step(&mut self, time: std::time::Duration) { if let Some(n) = &mut self.next { if let Some(w) = &mut n.work { if let Some(r) = w.step(Some(time)) { n.done = Some(r); n.work = None; } } } }
    /// Whether another map is on its way.
    pub fn busy(&self) -> bool { self.next.is_some() }
    pub fn forget_next(&mut self) { self.next = None; }
    /// Whether a demo on this map can start at once.
    pub fn at_hand(&self, name: &str) -> bool { self.world.as_ref().is_some_and(|w| w.name == name) || self.next.as_ref().is_some_and(|n| n.name == name && matches!(n.done, Some(Ok(_)))) }

    /// Stands in for a map that is not there: nothing but light.
    pub fn no_map(&mut self, name: &str) { self.of.clear(); self.world = World::empty(name, &mut self.programs).map_err(|e| eprintln!("{e:#}")).ok(); self.ground = None; self.collision = None; }

    pub fn set_lean(&mut self, on: bool) { self.lean = on; let _ = std::fs::write(self.home.join(LEAN), if on { "1" } else { "0" }); }
    /// Sets a camera to what a player sees; behind their shoulder, or over their body, when `cam` or fate wants it so.
    pub fn look_through(&self, demo: &Demo, tick: f64, slot: usize, cam: Cam, orbit: Orbit, aspect: f32) -> Option<(Camera, Body, Option<f64>)> {
        let (o, dead) = demo.body(tick, slot)?;
        let mut o = o; if let (None, Some((p, yaw, pitch))) = (&dead, demo.smooth(tick, slot)) { (o.x, o.y, o.z, o.yaw, o.pitch) = (p[0], p[1], p[2], yaw, pitch); }
        if let Some((_, y, p)) = self.looks.filter(|l| l.0 == slot && dead.is_none()) { (o.yaw, o.pitch) = (y, p); }
        let (mut fov, mut at) = (FOV, to_world(o.x, o.y, o.z + if dead.is_some() { 20.0 } else { 64.0 - 18.0 * o.duck }));
        if let Some(b) = dead.and_then(|d| self.actors.body_at(slot, d, (tick - d.k) / demo.rate)) { at = b + vec3(0.0, 0.35, 0.0); }
        let inside = matches!(cam, Cam::Eyes | Cam::Head | Cam::Body); let (eye, dir); let roll = if self.lean && inside && dead.is_none() { leaning(demo, tick, slot) } else { 0.0 };
        if inside && dead.is_none() {
            let (k, f) = (punch_at(demo, slot, tick), SCALE * TRACKING);
            dir = look_dir(o.yaw + k.vy + k.ay * f, o.pitch + k.vx + k.ax * f); eye = at;
            if cam == Cam::Eyes && crate::scope::rifle(demo.eq(o.weapon)) { let tan = |a: f32| (a / 2.0).to_radians().tan(); let much = crate::scope::raised(demo, tick, slot, true, crate::irons::Aim::Off, &|_| 0.0); fov = 2.0 * (tan(FOV) + (tan(zoomed(308, 1)) - tan(FOV)) * much).atan().to_degrees(); }
            else if cam == Cam::Eyes && o.has(flag::SCOPED) { fov = zoomed(demo.eq(o.weapon), demo.zoom(slot, tick)); }
        } else {
            dir = look_dir(o.yaw + orbit.yaw, if inside { 0.0 } else { o.pitch * 0.4 } + orbit.pitch);
            // Walls stop the camera on its way back from the player.
            let back = vec3(0.0, 0.25, 0.0) - dir * orbit.dist; let long = back.length();
            let wall = self.collision.as_ref().and_then(|c| c.ray(at, back / long, long + 0.2)).map(|h| h.dist);
            eye = at + back / long * wall.map_or(long, |w| (w - 0.2).max(0.1).min(long));
        }
        Some((Camera { eye, dir, fov, aspect, near: 0.05, far: 1200.0, hands: vertical(demo.view_of(slot)[0]), roll }, o, dead.map(|d| d.k)))
    }

    /// Draws the scene as one player sees it, up to the last step: `Post::finish` puts it on the screen. Returns how much of a scope is in view.
    pub fn draw_view(&mut self, demo: &Demo, tick: f64, mut camera: Camera, slot: usize, pov: bool, pane: Pane) -> Result<f32> {
        let glassy = pane.name.starts_with("glass"); let told = if glassy { None } else { self.mark.take().filter(|_| demo.sample(tick, slot).is_some_and(|o| o.alive && crate::marks::gun(demo.eq(o.weapon)))) };
        let chest = std::mem::take(&mut self.on_chest) && !pov; let head = std::mem::take(&mut self.in_head) && !pov || chest; let glass = pane.name.starts_with("glass"); let own = !glass && pane.name != "pip";
        // What the scope shows comes first: the player's view as it is in the game, without the player.
        let aimed = pov && demo.sample(tick, slot).is_some_and(|o| crate::scope::rifle(demo.eq(o.weapon))); let how = if chest { self.aiming } else { crate::irons::Aim::Off }; let clips = (how != crate::irons::Aim::Off).then(|| self.actors.view_clips());
        // What the hands have held in the last moments, with the names of its clips.
        let mut had: Vec<(usize, String)> = vec![]; if clips.is_some() { for i in 0..16 { let t = tick - i as f64 * 0.06 * demo.rate; if let Some(o) = demo.sample(t, slot).filter(|o| o.alive && !had.iter().any(|h| h.0 == o.weapon)) { had.push((o.weapon, self.actors.hand_key(demo, t, slot))); } } }
        let length_at = |t: f64, c: &str| clips.as_ref().zip(demo.sample(t, slot).and_then(|o| had.iter().find(|h| h.0 == o.weapon))).map_or(0.0, |(s, h)| s.length(&format!("{}/{c}", h.1))); let length = |c: &str| length_at(tick, c);
        let up = if head || aimed { crate::scope::raised(demo, tick, slot, aimed, how, &length) } else { 0.0 }; let up = if up > 0.02 { up } else { 0.0 };
        let level = if up == 0.0 && !glass { crate::irons::raised(demo, tick, slot, how, &length) } else { 0.0 };
        // The camera leaves a gun that is put away later than the hands do.
        let (from_glass, from_irons) = if head && !glass { let g = crate::scope::eye(demo, tick, slot, how, &length_at); (if g > 0.02 { g.max(up) } else { up }, if up == 0.0 { crate::irons::eye(demo, tick, slot, how, &length_at).max(level) } else { level }) } else { (up, level) };
        // Whoever dies over their sights lets go of them: the lens and the camera take a moment to be where they were worn.
        let let_go = if how == crate::irons::Aim::Off { 0.0 } else { demo.body(tick, slot).and_then(|b| b.1.map(|d| (d.k, ((tick - d.k) / demo.rate) as f32))).filter(|d| (0.0..0.35).contains(&d.1)).map_or(0.0, |(k, t)| { let u = 1.0 - t / 0.35; crate::irons::eye(demo, k - 2.0, slot, how, &length_at) * u * u * (3.0 - 2.0 * u) }) };
        if up > 0.0 && self.world.is_some() { if let Some(o) = demo.sample(tick, slot) {
            let part = if aimed { crate::scope::SHARE } else { crate::scope::part() }; let fov = 2.0 * ((if aimed { camera.fov } else { zoomed(demo.eq(o.weapon), if crate::irons::glassy(demo.eq(o.weapon)) { 1 } else { demo.zoom(slot, tick) }) } / 2.0).to_radians().tan() * part).atan().to_degrees(); let side = (pane.h as f32 * if chest { 0.5 } else { part } / 16.0).ceil() as i32 * 16;
            self.draw_view(demo, tick, Camera { fov, aspect: 1.0, ..camera }, slot, false, Pane { name: if own { "glass" } else { "glass of pip" }, w: side, h: side })?;
        } }
        let time = (tick / demo.rate) as f32;
        // What was worked out for another demo or map is of no use here.
        if self.of != demo.meta.id { self.of = demo.meta.id.clone(); self.shots.clear(); self.fire.clear(); self.smokes.clear(); self.post.forget_glares(); }
        let Some(world) = self.world.as_mut() else { return Ok(0.0) };
        let hide = (pov || glass).then_some(slot);
        crate::lap("");
        self.actors.begin(pane.name == "glass" || own && up == 0.0); self.actors.eyes = None; self.actors.damp = self.damp.all(demo, tick, &self.weather, self.collision.as_ref(), world); self.damp.bind(&self.actors.store); crate::lap("wet");
        let kick = self.kick; self.actors.kick = kick; self.actors.push = self.push; self.actors.aimed = level.max(up); self.actors.flip = self.flip; self.actors.third = self.third; self.actors.within = head.then_some(slot); self.actors.worn = chest; self.actors.marked = told.map(|_| slot); self.actors.wanted = crate::zeus::victims(demo, tick).iter().map(|v| v.0).chain(self.aimed.iter().copied()).collect();
        let step = self.actors.state.get(slot).and_then(|s| s.as_ref()).map_or((0.0, 0.0), |s| (s.swing, s.speed));
        let (aim, swing, walls, mut seen, mut mark) = (camera, &mut self.swing, self.collision.as_ref(), None, None);
        let bent = chest.then(|| crate::bodycam::lens(camera.aspect, from_irons.max(let_go))); let loose = self.actors.loose; let (push, unsteady) = (self.push, self.unsteady); if own { self.post.bend(pane.name, bent); }
        let mut look = |at: glam::Vec3, turn: glam::Quat, worn: glam::Vec3| {
            let eyes = at; let at = if chest { worn } else { at };
            let alive = demo.sample(tick, slot).is_some_and(|o| o.alive); let hit = |from: glam::Vec3, way: glam::Vec3, far: f32| walls.and_then(|c| c.ray(from, way, far)).map(|h| h.dist);
            if alive { mark = Some(aim.eye + aim.dir * hit(aim.eye, aim.dir, 200.0).unwrap_or(200.0)); }
            let mut c = follow_head(swing, aim, (at, turn), (slot, tick, demo.rate), alive);
            // Heads lean into walls; the camera stops before them.
            let from = if alive { c.eye - swing.map_or(glam::Vec3::ZERO, |s| s.place) } else { at + vec3(0.0, 0.12, 0.0) }; let way = c.eye - from; let l = way.length(); if l > 0.02 { if let Some(w) = hit(from, way / l, l + 0.12) { c.eye = from + way / l * (w - 0.12).max(0.0).min(l); } }
            let (near_glass, near_irons) = (from_glass, from_irons); if near_glass > 0.0 && !chest {
                // Whoever aims holds the head still, close behind the scope.
                let tan = |a: f32| (a / 2.0).to_radians().tan(); let still = near_glass * 0.9; c.dir = c.dir.lerp(aim.dir, still).normalize(); c.roll += (aim.roll - c.roll) * still; c.fov = 2.0 * (tan(c.fov) + (tan(crate::scope::NARROW) - tan(c.fov)) * near_glass).atan().to_degrees(); c.near = 0.02;
            }
            if let Some(b) = bent { crate::bodycam::hold(demo, tick, slot, &aim, &mut c, alive, step.1, kick, loose); c.fov = b.fov; c.near = 0.03;
                if let_go > 0.0 { c.eye = c.eye.lerp(eyes, let_go); }
                // Whoever aims turns the whole body along, and the camera looks a little towards the scope.
                if near_glass > 0.0 && alive { let right = aim.dir.cross(glam::Vec3::Y).normalize_or(glam::Vec3::X); let to = (aim.dir + right * 0.09 - glam::Vec3::Y * 0.03).normalize(); c.dir = c.dir.lerp(to, near_glass * 0.6).normalize_or(aim.dir); }
                // Over the sights it looks from where the eye is, along the gun. Only a little of the lag and the shaking stays.
                if near_irons > 0.0 && alive { let way = eyes + aim.dir * crate::irons::AHEAD - aim.eye; let l = way.length().max(1e-3); let to = aim.eye + way / l * hit(aim.eye, way / l, l + 0.1).map_or(l, |w| (w - 0.1).clamp(0.0, l)); c.eye = c.eye.lerp(to, near_irons); c.dir = c.dir.lerp(aim.dir, near_irons * 0.82).normalize_or(aim.dir); c.roll += (aim.roll - c.roll) * near_irons * 0.7; } }
            if alive && (chest || kick != 1.0) {
                // What the game does to the view, once more or less, and on top of it the blow of every shot. Whoever aims holds against it.
                let (p, s, more) = (punch_at(demo, slot, tick), crate::recoil::shove(demo, slot, tick), (kick - 1.0).max(0.0)); let f = SCALE * TRACKING; let calm = 1.0 - 0.5 * near_glass.max(near_irons * (1.0 - 0.3 * unsteady.min(1.5))); let real = if chest { kick * 0.55 } else { kick - 1.0 }; // a chest is thrown up less than a head
                let (rise, aside) = (((s.up * more - (p.vx + p.ax * f) * real) * calm).clamp(-14.0, 20.0), ((s.side * more + (p.vy + p.ay * f) * real) * calm).clamp(-12.0, 12.0));
                let right = c.dir.cross(glam::Vec3::Y).normalize_or(glam::Vec3::X); let rise = rise.to_radians().min(c.dir.y.clamp(-1.0, 1.0).acos() - 0.09); // never over the top
                c.dir = (glam::Quat::from_rotation_y(aside.to_radians()) * glam::Quat::from_axis_angle(right, rise) * c.dir).normalize(); c.roll += s.roll * more * calm;
                let back = s.back * more; if hit(c.eye, -c.dir, back + 0.1).is_none() { c.eye -= c.dir * back; }
            }
            seen = Some(c); if level > 0.0 && alive { let mut s = crate::scope::Sight::new(demo, tick, slot, c.eye, &aim, level, step, 1.0); s.irons = true; if chest { s = s.shaken(&crate::irons::shake(demo, tick, slot, step, push, unsteady)); } return (Some(s), Some(c)); } ((up > 0.0 && alive).then(|| crate::scope::Sight::new(demo, tick, slot, c.eye, &aim, up, step, 1.0).felt(demo, tick, slot, kick)).map(|s| if chest { s.beside().shaken(&crate::irons::shake(demo, tick, slot, step, push, unsteady)) } else { s }), Some(c))
        };
        self.actors.update(demo, tick, time, hide, &world.probes, self.collision.as_ref(), &mut look); self.actors.within = None; crate::lap("players");
        // The own body is drawn like the hands of the first person; seen through the same lens as everything else it stays where it is.
        if let Some(c) = seen { camera = Camera { hands: c.fov, ..c }; }
        // The end of a barrel that sticks in a wall is seen in front of it, and so is what comes out.
        if head && seen.is_some() { if let (Some(m), Some(c)) = (self.actors.muzzles.get_mut(&slot), self.collision.as_ref()) { let way = *m - camera.eye; let l = way.length(); if l > 0.05 { if let Some(h) = c.ray(camera.eye, way / l, l + 0.04) { *m = camera.eye + way / l * (h.dist - 0.06).max(0.04); } } } }
        if own { self.aim = mark; self.seen_from = Some(camera); }
        self.actors.lying(&world.probes, demo, tick); crate::lap("weapons on the ground");
        self.actors_in_hand = pov; self.soft = if aimed { up } else { 0.0 }; if pov { let sight = (aimed && up > 0.0).then(|| crate::scope::Sight::new(demo, tick, slot, camera.eye, &camera, up, step, 0.4)); self.actors.view(demo, tick, slot, &camera, &world.probes, sight); }
        if pov && self.actors.hold.is_some_and(|h| !h.front) { self.actors.hold = None; } // the gun of the body that only throws a shadow
        crate::lap("hands");
        self.things.update(&self.home, demo, tick, world, &mut self.shots, self.collision.as_ref(), self.film.is_some() || self.patient); world.look_again(&mut self.programs)?; crate::lap("things");
        world.flashes = self.shots.update(demo, tick, &camera, &mut self.actors, hide, &world.probes, self.collision.as_ref(), &self.things); crate::lap("shots");
        world.fires = self.fire.update(demo, tick, &camera, self.collision.as_ref()); crate::lap("fire");
        self.smokes.own = head; let smoky = self.smokes.update(demo, tick, &camera, world, self.collision.as_ref()) && !crate::weather::without("smoke"); let sun = world.light.as_ref().map_or(glam::Vec3::ZERO, |l| l.sun); world.smoked = if smoky { self.smokes.shadows(sun, (tick / demo.rate) as f32) } else { [0.0; 16] }; crate::lap("smoke");
        // The eye needs a moment to get used to another brightness, but not after a jump in time or to someone else.
        let past = &mut self.past[match pane.name { "pip" => 1, "glass" => 2, "glass of pip" => 3, _ => 0 }];
        let step = past.filter(|p| p.slot == slot && p.pov == pov && tick >= p.tick && tick - p.tick < demo.rate * 0.5).map_or(-1.0, |p| ((tick - p.tick) / demo.rate) as f32);
        *past = Some(Past { slot, pov, tick });
        // Through a sniper's scope the picture is round; its lines blur while the shooter moves.
        let scope = if pov { demo.sample(tick, slot).filter(|o| o.alive && o.has(flag::SCOPED) && [306, 309, 310, 311].contains(&demo.eq(o.weapon))).map_or(0.0, |_| 1.0 + (self.actors.state.get(slot).and_then(|s| s.as_ref()).map_or(0.0, |s| s.speed) / 160.0).min(1.0)) } else { 0.0 };
        // A flashbang in the eyes of whoever is followed: as strong as in the game from there, and weaker from behind them.
        let share = if pov || head { if std::env::var_os("GLARE").is_some() { 0.0 } else { 1.0 } } else { self.glare_outside };
        self.post.glare(pane.name, if share > 0.0 && !glass { demo.glare(tick, slot).map(|(k, l)| ((slot, k, pov), tick, l.map(|v| v * share))) } else { None });
        if std::env::var("GUN").is_ok_and(|s| s.parse() == Ok(slot)) { let m = camera.view() * self.actors.gun; let (p, a) = (m.w_axis, m.transform_vector3(glam::Vec3::Z).normalize_or_zero()); println!("gun {tick:.2} {:.3} {:.3} {:.3} {:.2} {:.2} lens {:.2} at {:.3} {:.3} {:.3} looks {:.2} {:.2} leans {:.2}{}", p.x * 100.0, p.y * 100.0, -p.z * 100.0, a.x.atan2(-a.z).to_degrees(), a.y.clamp(-1.0, 1.0).asin().to_degrees(), camera.fov, camera.eye.x, camera.eye.y, camera.eye.z, camera.dir.x.atan2(camera.dir.z).to_degrees(), camera.dir.y.asin().to_degrees(), camera.roll, {
            // Where rear sight and front sight are in the picture, in degrees from its middle.
            let at = |v: glam::Vec3| { let q = m.transform_point3(v); format!(" {:.2} {:.2}", (q.x / -q.z).atan().to_degrees(), (q.y / -q.z).atan().to_degrees()) }; demo.sample(tick, slot).and_then(|o| crate::irons::of(demo.eq(o.weapon), true)).map_or(String::new(), |i| format!(" sights{}{}", at(i.rear), at(i.front))) }); }
        self.starry = if own && (head || self.starry < 0.0) { self.star } else { 0.0 }; self.air.halo = 1.0 - 0.72 * self.starry.min(1.0); if let Some([x, y]) = self.within.filter(|_| own) { let one = bent.map_or(2.0 * (camera.fov.to_radians() * 0.5).tan(), |b| 2.0 * b.up) / pane.h as f32; let right = camera.dir.cross(camera.up()).normalize_or(glam::Vec3::X); camera.dir = (camera.dir + right * x * one + right.cross(camera.dir) * y * one).normalize(); }
        self.picture(camera, tick / demo.rate, pane, step, smoky, (told, if chest { 0.0 } else { up }))?; crate::lap("drawing");
        Ok(scope)
    }

    /// From the scene as it stands to light and bloom.
    fn picture(&mut self, camera: Camera, seconds: f64, pane: Pane, step: f32, smoky: bool, (told, aimed): (Option<crate::marks::Mark>, f32)) -> Result<()> {
        // The size it is drawn at; the last step brings it to the size it is shown at.
        let glass = pane.name.starts_with("glass"); let small = glass || pane.name == "pip"; let fine = self.film.is_some() || self.quality.top() && !self.thrifty; let scale = if let Some(s) = self.film { s } else if self.within.is_some() && self.quality != Quality::Fast { 1.0 } else { match self.quality { Quality::Fast => 0.7, Quality::Normal => 1.0, Quality::Finest | Quality::Real => if small { self.scale.min(1.5) } else { self.scale } } };
        let scale = if self.post.bent(pane.name) && self.quality != Quality::Fast { scale.max(1.0) * if self.within.is_some() { crate::blur::told("FILM_BENT").unwrap_or(1.2) } else if scale < 1.4 { 1.3 } else { 1.0 } } else { scale }; // its middle is enlarged later
        let pane = Pane { name: pane.name, w: ((pane.w as f32 * scale).round() as i32).max(8), h: ((pane.h as f32 * scale).round() as i32).max(8) }; self.gauge.begin(pane.name != "pip");
        let heads: Vec<glam::Vec3> = if self.weather.on && self.weather.rain > 0.0 { self.actors.seen.iter().filter(|s| !s.dead && s.at.distance_squared(camera.eye) > 0.3).map(|s| s.at - vec3(0.0, 0.24, 0.0)).collect() } else { vec![] };
        let (world, time) = (self.world.as_mut().unwrap(), seconds as f32); world.fine = fine; world.real = self.quality == Quality::Real; self.post.real = world.real;
        if world.dressed { self.lamps.prepare(world, &mut self.programs, if self.movie.is_some() { usize::MAX } else { 2 })?; } self.lamps.choose(world, &self.weather, &camera, seconds); self.bangs.light(world, &mut self.programs, &self.shots.bangs)?;
        self.air.many = self.post.many; let airy = self.air.light(&self.weather, world, &mut self.programs, seconds)?;
        use crate::gfx::mark; mark("");
        self.shade.cast(&mut self.stream, &mut self.actors, world, &mut self.programs, &camera, self.actors_in_hand)?;
        let through = self.actors.glass.filter(|_| !glass).zip(self.post.picture(if small { "glass of pip" } else { "glass" })); let inside = self.actors_in_hand; let soft = if glass { 0.0 } else { self.soft };
        self.post.samples = if self.within.is_some() { crate::blur::told("FILM_MSAA").map_or(2, |n| n as i32) } else { 4 }; // several pictures smooth each other's edges
        let target = self.post.pane(pane.name, pane.w, pane.h);
        target.bind();
        unsafe { gl::ClearColor(0.0, 0.0, 0.0, 1.0); gl::DepthMask(1); gl::StencilMask(255); gl::ClearStencil(0); gl::Clear(gl::COLOR_BUFFER_BIT | gl::DEPTH_BUFFER_BIT | gl::STENCIL_BUFFER_BIT); gl::Enable(gl::DEPTH_TEST); gl::DepthFunc(gl::LEQUAL); }
        {
            let mut d = Drawing { stream: &mut self.stream, camera, time, target };
            mark("shadows"); world.shaded = None; self.shade.plain();
            crate::lap("d shadows");
            // The depth of everything solid first: whatever is hidden costs nothing after that, and corners are found from it.
            unsafe { gl::Enable(gl::STENCIL_TEST); gl::StencilFunc(gl::ALWAYS, 1, 255); gl::StencilOp(gl::KEEP, gl::KEEP, gl::REPLACE); }
            world.draw_depth(&mut d, &mut self.programs)?;
            unsafe { gl::ColorMask(0, 0, 0, 0); } self.actors.dark(d.stream, &mut self.programs, crate::actors::Dark::Eyes)?; mark("depth");
            // The surroundings only where nothing of the map is in front of them, with a camera that reaches much further. Their depth means nothing to the map and is taken away again.
            unsafe { gl::StencilFunc(gl::EQUAL, 0, 255); gl::StencilOp(gl::KEEP, gl::KEEP, gl::KEEP); gl::ColorMask(1, 1, 1, 1); }
            world.draw_behind(&mut d);
            unsafe { gl::ColorMask(0, 0, 0, 0); gl::DepthMask(1); gl::DepthFunc(gl::ALWAYS); gl::DepthRange(1.0, 1.0); gl::Disable(gl::CULL_FACE); gl::Disable(gl::BLEND); gl::UseProgram(self.depth_only.id); }
            crate::lap("d depth and sky"); self.screen.draw(); unsafe { gl::DepthRange(0.0, 1.0); gl::DepthFunc(gl::LEQUAL); gl::ColorMask(1, 1, 1, 1); gl::Disable(gl::STENCIL_TEST); } mark("sky");
            self.shade.corners(d.stream, pane.name, target.depths(), (pane.w, pane.h), &camera);
            target.bind(); world.shaded = Some([1.0 / pane.w as f32, 1.0 / pane.h as f32]); world.again(&mut d); mark("corners");
            world.draw(&mut d, 0.0, 1.5); mark("map"); crate::lap("d map");
            self.actors.draw(&mut d, world, &mut self.programs, self.xray)?; mark("players");
            if let Some((g, p)) = through { let slow = self.past[0].and_then(|p| self.actors.state.get(p.slot)?.as_ref().map(|s| s.speed)).unwrap_or(0.0); self.scope.draw(d.stream, &g, p, (slow / 160.0).min(1.0), inside.then_some(camera.aspect)); }
            if fine { unsafe { gl::ColorMask(1, 1, 1, 0); } } // from here on nothing says any more how much of a mirror it is crate::lap("d players");
            world.draw(&mut d, 1.5, 3.4);
            self.shots.draw_marks(&mut d);
            world.draw(&mut d, 3.4, 99.0); mark("overlays");
            let light = world.light.as_ref().unwrap();
            self.fire.draw_smoke(&mut d, light);
            self.shots.draw_sprites(&mut d, light);
            self.fire.draw_flames(&mut d, light);
            self.actors.draw_flash(&mut d);
            self.shots.draw_glow(&mut d);
            unsafe { gl::DepthMask(1); gl::Disable(gl::BLEND); }
        }
        unsafe { gl::ColorMask(1, 1, 1, 1); } mark("effects"); target.finish(self.patient || told.is_some() || smoky || airy || self.focus.is_some() || soft > 0.0 || self.starry > 0.0 || self.within.is_some()); mark("resolve");
        let mut from = None;
        if smoky { self.post.mixed(pane.name); self.smokes.draw(&mut self.stream, self.post.scene(pane.name), self.post.mix(pane.name), world); from = Some(self.post.mix(pane.name).color); }
        mark("smoke"); if airy { let scene = self.post.scene(pane.name); from = Some(self.air.draw(&mut self.stream, &self.weather, world, &camera, &heads, seconds, (pane.name, from.unwrap_or(scene.color), scene, if smoky { self.smokes.far } else { 0 }))); }
        mark("weather"); if let Some(f) = self.focus.or((soft > 0.0).then_some((10.0, 0.0))).filter(|_| !glass) { let source = from.unwrap_or(self.post.scene(pane.name).color); from = Some(self.post.focus(&mut self.stream, pane.name, source, f, self.focus_hands, self.actors.glass.map_or([0.0; 4], |g| g.spot(&camera, inside)), soft * 0.0085)); }
        if glass { self.post.keep(pane.name, from); return Ok(()); } // the eye sees it together with everything else
        let (hold, grown, marks) = (self.actors.hold, self.post.grown(pane.name), &self.marks);
        self.post.prepare(&mut self.stream, pane.name, from, world, step, &mut |stream, on| if let (Some(m), Some(k)) = (&told, marks) { k.draw(stream, m, hold.as_ref(), &camera, on, (pane.w, pane.h), (aimed, grown)); });
        let list = if self.starry > 0.0 { let w = &self.weather; let clear = if w.on { (1.0 - w.clouds * 0.9 - w.rain * 0.7 - w.sand * 0.6 - w.fog * 0.6).max(0.0) * (1.0 - w.dark).max(0.0) } else { 1.0 }; crate::stars::Stars::list(world, &camera, clear) } else { vec![] };
        self.post.stars(&mut self.stream, pane.name, (self.starry > 0.0).then_some((&mut self.stars, &list[..], self.starry))); mark("bloom"); self.gauge.end(pane.name != "pip");
        Ok(())
    }

    /// How much of the sky is open above a spot, from 0 to 1.
    pub fn open_sky(&self, at: glam::Vec3) -> f32 {
        let Some(c) = &self.collision else { return 1.0 };
        [(0.0, 0.0), (0.55, 0.0), (-0.55, 0.0), (0.0, 0.55), (0.0, -0.55), (0.9, 0.9), (-0.9, -0.9)].iter().filter(|(x, z)| c.ray(at, vec3(*x, 1.0, *z).normalize(), 70.0).is_none()).count() as f32 / 7.0
    }

    /// Pictures get larger while the graphics card has time to spare, and smaller when it falls behind or other programs need it or its memory. `w`, `h`: the size they are shown at.
    pub fn adapt(&mut self, w: i32, h: i32) {
        self.gauge.read(); if !self.quality.top() { self.gauge.times.clear(); self.gauge.calm = 0; self.gauge.long = 0; self.scale = 1.0; self.thrifty = false; return; }
        self.gauge.calm = self.gauge.calm.saturating_sub(1);
        if self.gauge.wait > 0 { self.gauge.wait -= 1; self.gauge.times.clear(); return; } if self.gauge.times.len() < 24 { return; }
        let mut l = std::mem::take(&mut self.gauge.times); l.sort_by(f32::total_cmp); let ms = l[l.len() / 2]; let was = self.scale;
        // Room for the next larger size: samples, colours and the steps after them take some 120 bytes for every pixel.
        let bytes = |s: f32| (w as f32 * h as f32 * s * s * 120.0) as u64; let room = crate::gfx::free().unwrap_or(u64::MAX / 2); let more = |s: f32| bytes(s) < bytes(was) + room.saturating_sub(400 << 20);
        if ms > 19.0 && was <= 1.0 { self.thrifty = true; } else if self.thrifty { if ms < 6.0 && self.gauge.calm == 0 { self.thrifty = false; self.gauge.wait = 12; } } else if ms > 13.5 { self.scale = (was - if ms > 19.0 { 0.25 } else { 0.125 }).max(1.0); } else if self.gauge.calm == 0 && ms * ((was + 0.125) / was).powi(2) < 11.5 && was < 2.0 && more(was + 0.125) { self.scale = was + 0.125; } if room < 200 << 20 { self.scale = (was - 0.25).max(1.0); }
        // What was too much a moment ago is not tried again at once, and each time it takes longer until it is.
        if self.scale < was || self.thrifty && self.gauge.calm == 0 { self.gauge.long = (self.gauge.long * 2).clamp(300, 4800); self.gauge.calm = self.gauge.long; }
        if self.scale != was { self.gauge.wait = 12; if std::env::var_os("SCALES").is_some() { println!("{ms:.1} ms, {} MB free: {was} to {}", room >> 20, self.scale); } }
    }

    /// Makes room while the computer has little memory left: the next map, larger pictures and old shaders go first; if it is `urgent`, what the finest quality added to the map and then the sharpness of its textures, a part with every call. All of it comes back once there is room. Returns whether there was anything to give.
    pub fn relieve(&mut self, urgent: bool) -> bool {
        let mut any = self.next.take().is_some(); if self.film.is_none() && self.scale > 1.0 { self.scale = 1.0; any = true; } self.gauge.calm = self.gauge.calm.max(1200); self.gauge.wait = 12;
        self.programs.next_map(1);
        if urgent {
            if matches!(self.dressing, Dressing::Reading(..)) { self.dressing = Dressing::None; any = true; }
            if let Some(w) = &mut self.world { if w.undress(&mut self.programs) { self.dressing = Dressing::None; any = true; } else { any |= w.blur(400 << 20); } } }
        crate::gfx::empty(usize::MAX); any
    }

    /// The eye is used to the light at once in the next picture: something was changed while time stands still.
    pub fn look_anew(&mut self) { self.past = [None; 4]; }
    /// How much whoever is followed looks at what they hold.
    pub fn admires(&mut self, demo: &Demo, slot: usize, tick: f64, long: f64) -> f32 { let clips = self.actors.view_clips(); crate::action::admires(demo, slot, tick, long, &mut |k| clips.length(&format!("{}/look", self.actors.hand_key(demo, k, slot)))) }
    /// Whether plants, litter and lamps are wanted.
    fn adorned(&self) -> bool { self.quality.top() || self.film.is_some() || self.movie == Some(true) }
    /// Goes on for a moment with them, or until they are there. Returns what there is to say about it.
    pub fn dress_up(&mut self, time: Option<std::time::Duration>) -> Option<&'static str> {
        let wanted = self.adorned(); let Some(w) = &mut self.world else { return None };
        if w.dress.is_some() { if let Err(e) = w.show_dress(wanted, &mut self.programs) { eprintln!("{e:#}"); } return None; } if !wanted || self.next.is_some() && time.is_some() { return None; }
        let (maps, name) = (self.home.join("cache/maps"), w.name.clone());
        match &mut self.dressing {
            Dressing::Done(n) if *n == name => None,
            Dressing::Making(work, n) if *n == name => match work.result() { None => return Some(tr!("Preparing props", "소품을 준비하는 중")), Some(Ok(())) => { self.dressing = Dressing::None; None } Some(Err(e)) => { eprintln!("dress: {e}"); self.dressing = Dressing::Done(name); None } },
            Dressing::Reading(s, n) if *n == name => { if let Some(r) = s.step(time) { match r.and_then(|d| w.wear(d, &mut self.programs)) { Ok(()) => {} Err(e) => eprintln!("dress: {e:#}") } self.dressing = Dressing::Done(name); } None }
            _ => {
                if !maps.join(&name).join("collide.json").exists() { self.dressing = Dressing::Done(name); return None; }
                if !Stage::dress_made(&maps, &name) { self.dressing = Dressing::Making(crate::library::Work::convert(&self.home, &["--dress", &name]), name); return Some(tr!("Preparing props", "소품을 준비하는 중")); }
                if crate::gfx::free().is_some_and(|r| r < 500 << 20) { return None; } // later, when there is room
                let (mut programs, own) = (self.programs.clone(), name.clone());
                match Steps::new(move || World::dress(&maps, &own, &mut programs)) { Ok(s) => self.dressing = Dressing::Reading(s, name), Err(e) => { eprintln!("{e}"); self.dressing = Dressing::Done(name); } } None
            }
        }
    }

    /// Moves everybody without drawing them.
    pub fn pose(&mut self, demo: &Demo, tick: f64, slot: usize, camera: &Camera, pov: bool) {
        let Some(world) = &self.world else { return };
        self.actors.begin(true); self.actors.eyes = None;
        self.actors.update(demo, tick, (tick / demo.rate) as f32, pov.then_some(slot), &world.probes, self.collision.as_ref(), &mut |_, _, _| (None, None));
        if pov { self.actors.view(demo, tick, slot, camera, &world.probes, None); }
    }

    /// Takes in what has arrived in the background. Without a time limit, everything that is there.
    pub fn pump(&mut self, until: Option<std::time::Instant>) -> bool { let a = self.actors.pump(&mut self.stream, until, if until.is_some() { 1 } else { 12 }); self.shots.pump(&mut self.stream); a }
}
