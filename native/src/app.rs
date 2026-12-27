//! The window: what is on it, what the user does with it, and how one demo follows the other.
use crate::demo::{Demo, Meta, Progress};
use crate::folders::{Folders, View};
use crate::parse_all::All;
use crate::library::{self, Highlights, Match, Moment, Person, Query, Work};
use crate::movie::{Clip, Movie, Shot};
use crate::sound::Sound;
use crate::studio::{self, Do, Studio};
use crate::stage::{Cam, Orbit, Pane, QUALITIES, Quality, Stage};
use crate::lens::Lens;
use crate::board::Board;
use crate::marks::Way as Marks;
use crate::ui::{self, Extras, Wait};
use crate::weather::Weather;
use crate::world::{Camera, look_dir, to_world};
use crate::{Screen, files, gfx, memory, open};
use anyhow::{Context, Result, anyhow};
use egui::Key;
use glam::Vec3;
use glutin::display::GetGlDisplay;
use glutin::prelude::*;
use glutin::surface::SwapInterval;
use std::collections::HashSet;
use std::num::NonZeroU32;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::{Arc, Mutex};
use std::sync::atomic::Ordering;
use std::sync::mpsc::{Receiver, channel};
use std::time::{Duration, Instant};
use winit::application::ApplicationHandler;
use winit::event::WindowEvent;
use winit::event_loop::{ActiveEventLoop, ControlFlow};
use winit::window::{Fullscreen, WindowId};

pub fn clock(s: f64) -> String { let s = s.ceil().max(0.0) as i64; format!("{}:{:02}", s / 60, s % 60) }

/// What the user asked for.
pub enum Act { /// Everything in Korean, or in English.
    Speak(bool), /// The page of a demo, playing it from a tick with a player, and leaving the page.
    Board(Meta), Begin(Meta, Option<f64>, Option<usize>), Shut, /// Everything about a scene that is played by hand.
    Shot(crate::play::Cut), Bare(String, u8), Forget(Meta), Roll(Vec<Match>, usize, usize), Browse, Open(PathBuf), PickFolder(Want), ParseAll(bool), Folder(Want, Option<PathBuf>), Back, Skip, Seek(f64), Round(i32), Toggle, Cam(Cam), Follow(usize), Volume(f32), Kick(f32, f32, f32), Marks(Marks, f32, f32), Weather(Weather), Quality(Quality), Rays(bool), Lean(bool), Closet, Swap(usize, crate::swaps::Swap), Lens(Lens), Studio(Do), Xray, Step(i32), Jump(usize, usize), EndReel }

/// What is to be done with a folder: look there for demos, no longer do so, or keep parsed demos there.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Want { Add, Remove, Keep }
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Tab { Demos, Maps, People, Finds, Films, Folders }
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Order { New, Old, Map, Best }
impl Order { pub fn name(self) -> &'static str { match self { Order::New => tr!("Newest demos first", "최근 데모부터"), Order::Old => tr!("Oldest demos first", "오래된 데모부터"), Order::Map => tr!("Same maps together", "같은 맵끼리"), Order::Best => tr!("Best moments first", "좋은 장면이 있는 데모부터") } } }

/// The first page: demos, and what was searched for in them.
pub struct Shelf {
    pub tab: Tab, /// The demo whose page is open.
    pub board: Option<Board>, /// The scene that is about to be removed.
    pub sure_take: String, /// Maps to play on without a demo, whether they are ready, and for which team.
    pub bare: Vec<(String, bool)>, pub side: u8, /// Stars and words about demos, whether only those with a star are listed, and whose record is open.
    pub notes: library::Notes, pub starred: bool, /// Whether highlights go into a film with everything between their kills.
    pub whole: bool, pub career: Option<(Person, library::Career)>, pub seek: String, pub demos: Vec<Meta>, pub maps: Vec<(String, usize)>, pub map: String, pub file: String, pub note: String, pub scanning: bool, pub highlights: Option<Highlights>, pub query: Query, pub who: String, pub people: Vec<Person>, /// The players that were chosen.
    pub chosen: Vec<Person>, pub choosing: bool, pub arming: bool,
    /// Frag movies that were begun, and the one that is about to be deleted.
    pub films: Vec<(PathBuf, Movie)>, pub sure: Option<PathBuf>,
    pub all: Option<Arc<All>>, pub all_note: (String, bool), pub folders: View, pub trouble: Arc<Mutex<String>>, pub changing: bool,
    pub found: Vec<Match>, pub picked: HashSet<String>, pub unfolded: HashSet<String>, pub order: Order, pub stale: bool, pub dots: Vec<[i32; 3]>, pub drawing: ui::Drawing, pub names: std::sync::Arc<std::sync::OnceLock<std::collections::HashMap<String, String>>>, known: usize, asked: Instant,
}
impl Shelf {
    /// What a part of the map is called: in Korean, if the game has a name for it.
    pub fn place(&self, z: &str) -> String { self.names.get().filter(|_| crate::lang::korean()).and_then(|n| n.get(&z.to_lowercase())).cloned().unwrap_or_else(|| if z == "Window" { tr!("Window", "창문").into() } else { library::spaced(z) }) }
    pub fn sort(&mut self) {
        match self.order { Order::New => self.found.sort_by_key(|m| -m.meta.date), Order::Old => self.found.sort_by_key(|m| m.meta.date), Order::Map => self.found.sort_by(|a, b| a.meta.map.cmp(&b.meta.map).then(b.meta.date.cmp(&a.meta.date))), Order::Best => self.found.sort_by(|a, b| b.best.total_cmp(&a.best).then(b.meta.date.cmp(&a.meta.date))) }
    }
    /// Searches again when something was changed, and now and then while demos are still being looked through.
    fn search(&mut self) {
        let Some(h) = &self.highlights else { return };
        let done = h.done.load(Ordering::Relaxed);
        if !self.stale && (done == self.known || self.asked.elapsed().as_millis() < 700) { return; }
        self.stale = false; self.known = done; self.asked = Instant::now();
        (self.found, self.dots) = h.search(&self.demos, &self.query); self.drawing.changed();
        self.sort();
    }
}

/// Plays the chosen moments one after the other, each through the eyes of the player who made it. They may come from many demos.
pub struct Reel { pub tape: Vec<Match>, pub d: usize, pub i: usize, part: usize, pub loose: bool, pub open: bool, pub show: bool, pub unfolded: HashSet<usize> }
impl Reel { pub fn moment(&self) -> &Moment { &self.tape[self.d].moments[self.i] } }

pub struct Radar { pub upper: egui::TextureHandle, pub lower: Option<egui::TextureHandle>, pub x: f32, pub y: f32, pub scale: f32, pub split: Option<f32> }
#[derive(Clone, Copy)]
pub struct Free { pub pos: Vec3, pub yaw: f32, pub pitch: f32 }

/// A demo being watched.
/// How somebody likes to watch: it stays the same from demo to demo, and from one start of the program to the next.
#[derive(Clone, Copy, PartialEq, Debug, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct Habit { pub cam: Cam, /// Behind the shoulder: to the side, upwards, and how far away.
    pub orbit: [f32; 3], pub rival: bool, pub bare: bool, pub xray: bool, /// How many times as large as in the game the recoil is for a camera on the head or the chest.
    pub kick: f32, /// How strong it is for the gun and the arms: one is as it is meant to be.
    pub push: f32, /// How strong it is for whoever is seen from outside: one is as in the game.
    pub third: f32, /// Whether the keys a player holds are shown.
    pub press: bool, /// Whose movements the hands show to a camera on the body.
    pub arms: crate::actors::Arms, /// How much hands with a knife move along with the body before the camera on the chest.
    pub loose: f32, /// When a gun comes up to the camera on the chest, and how unsteady it is there.
    pub aims: crate::irons::Aim, pub shake: f32, /// How far shots lift the muzzle.
    pub flip: f32, /// How strongly the light of lamps spreads into a plus.
    pub star: f32, /// What tells of a kill in the picture.
    pub marks: Marks, pub mark_size: f32, pub mark_open: f32 }
impl Default for Habit { fn default() -> Habit { Habit { cam: Cam::Eyes, orbit: [0.0, 12.0, 3.2], rival: true, bare: false, xray: false, kick: crate::recoil::MORE, push: 1.0, third: 1.0, press: false, arms: Default::default(), loose: 1.0, aims: Default::default(), shake: 1.0, flip: 1.0, star: 1.0, marks: Marks::Gun, mark_size: 1.0, mark_open: 35.0 } } }
impl Habit {
    const FILE: &'static str = "view.json";
    fn read(home: &std::path::Path) -> Habit {
        let Ok(b) = std::fs::read(home.join(Habit::FILE)) else { return Habit::default() }; let mut h: Habit = serde_json::from_slice(&b).unwrap_or_default();
        // Whoever has set the recoil before the gun had one of its own gets as much of that.
        if !String::from_utf8_lossy(&b).contains("\"push\"") { h.push = (h.kick - 1.0).max(0.0) / (crate::recoil::MORE - 1.0); h.push = if h.push > 1.0 { (1.0 + (h.push - 1.0) * 0.53).min(3.0) } else { h.push }; h.push = (h.push * 20.0).round() / 20.0; }
        h
    }
    fn write(&self, home: &std::path::Path) { if let Ok(b) = serde_json::to_vec_pretty(self) { let _ = std::fs::write(home.join(Habit::FILE), b); } }
}

pub struct Watch { pub demo: Rc<Demo>, pub tick: f64, pub playing: bool, pub speed: f64, pub cam: Cam, pub focus: usize, pub rival: bool, pub free: Free, pub orbit: Orbit, pub reel: Option<Reel>, pub order: Vec<usize>, pub radar: Option<Radar>, pub volume: f32, pub bare: bool, pub dirty: bool, pub weather: Weather, /// Whether the page about the weather is open.
    pub sky: bool, pub quality: Quality, /// Whether sounds are followed with rays.
    pub rays: bool, /// Whether the picture leans when a player runs sideways.
    pub lean: bool, /// The page on which skins are changed, if it is open.
    pub closet: Option<crate::wardrobe::Closet>, /// How the camera's lens is set, where its focus stands, and whether the page about it is open.
    pub lens: Lens, /// Where the focus follows whatever is looked at, and where it really is: on the gun, while that is looked at.
    pub sharp: Option<f32>, pub shown: Option<f32>, pub lenses: bool, /// The recoil in the views from the body, and whether the page about it is open.
    pub kick: f32, pub push: f32, pub third: f32, /// A stretch that is played again and again, words typed to go somewhere, and whether pressed keys are shown.
    pub again: (Option<f64>, Option<f64>), pub goto: Option<String>, pub press: bool, pub arms: crate::actors::Arms, pub loose: f32, pub aims: crate::irons::Aim, pub shake: f32, pub flip: f32, pub star: f32, pub kicks: bool, /// What tells of a kill, and where everybody was in the last picture.
    pub marks: Marks, pub mark_size: f32, pub mark_open: f32 }

impl Watch {
    fn seek(&mut self, t: f64) { self.tick = t.clamp(self.demo.first, self.demo.last); self.dirty = true; }
    fn round(&mut self, step: i32) {
        let (d, live) = (self.demo.clone(), |r: &crate::demo::Round| r.live.map_or(r.k, |l| l - self.demo.rate * 2.0));
        let Some(r) = d.round_at(self.tick) else { return };
        let to = if step < 0 && self.tick - live(r) > d.rate * 3.0 { Some(r) } else { d.rounds.get((r.n as i32 - 1 + step).max(0) as usize) };
        if let Some(t) = to.map(live) { self.free_reel(); self.seek(t); }
    }
    /// Whoever seeks away by hand is left alone until they pick a moment again.
    fn free_reel(&mut self) { if let Some(r) = &mut self.reel { r.loose = true; } }
    fn cam(&mut self, c: Cam, at: Vec3) {
        if c == Cam::Free && self.cam != Cam::Free { self.free.pos = at; if let Some(o) = self.demo.sample(self.tick, self.focus) { self.free.yaw = o.yaw; self.free.pitch = o.pitch; } }
        self.cam = c; self.dirty = true;
    }
    fn follow(&mut self, slot: usize) { self.focus = slot; if self.cam == Cam::Free { self.cam = Cam::Eyes; } self.dirty = true; }
    /// Goes to a moment of the reel's own demo.
    fn go(&mut self, i: usize) { if let Some(r) = &mut self.reel { r.i = i; r.part = 0; r.loose = false; } self.cut(); }
    fn cut(&mut self) {
        let Some(r) = &self.reel else { return };
        let (m, part) = (r.moment().clone(), r.part);
        if let Some(s) = self.demo.players.iter().position(|p| p.steam == m.steam) { self.follow(s); }
        self.seek(m.parts[part][0]); self.playing = true;
    }
    /// Whoever the player in view is about to kill or be killed by; they stay on for a moment after it happened.
    fn opponent(&self) -> Option<usize> {
        let (l, rate, me) = (&self.demo.kills, self.demo.rate, self.focus as i32);
        l[crate::demo::after(l, self.tick - rate * 1.4)..].iter().take_while(|k| k.k < self.tick + rate * 4.0).filter(|k| k.a >= 0 && k.a != k.v).find_map(|k| if k.a == me { Some(k.v as usize) } else if k.v == me { Some(k.a as usize) } else { None })
    }
}

type Show = Option<(Vec<Match>, usize, usize)>;
/// Puts the small picture of the other side into its corner of the picture that is being made.
fn in_corner(stage: &mut Stage, m: &Movie, rival: Option<(usize, f32)>, (w, h): (i32, i32)) {
    let (Some((_, scope)), Some(world)) = (rival, stage.world.as_ref()) else { return }; let q = studio::corner(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(w as f32, h as f32)), m); let (pw, ph) = ((q.width().round() as i32).max(16), (q.height().round() as i32).max(16));
    unsafe { gl::Viewport(q.left().round() as i32, h - q.top().round() as i32 - ph, pw, ph); } stage.post.finish(&mut stage.stream, "pip", world, scope, pw as f32 / ph as f32, ph as f32); unsafe { gl::Viewport(0, 0, w, h); }
}
/// A demo on its way: read in one thread, its map and models made ready beside it.
struct Loading { meta: Meta, show: Show, got: Receiver<Result<Demo>>, progress: Arc<Progress>, demo: Option<Rc<Demo>>, work: Work, asked: bool, all: usize, failed: Option<(String, Instant)>, begun: bool }
/// The demo after this one, made ready while this one plays.
struct Ahead { id: String, got: Receiver<Result<Demo>>, progress: Arc<Progress>, demo: Option<Rc<Demo>>, at: usize, work: Work, ready: bool, placed: bool, tries: u32 }
impl Drop for Ahead { fn drop(&mut self) { if self.demo.is_none() { self.progress.stop.store(true, Ordering::Relaxed); } } }

/// Lays one picture over another, for scenes that grow out of each other and for several moments in one picture.
struct Melt { program: Rc<gfx::Program>, block: gfx::Block, screen: gfx::Screen, now: gfx::Target, last: gfx::Target }
impl Melt {
    fn new(programs: &mut gfx::Programs) -> Result<Melt> {
        let p = programs.get(include_str!("../shaders/post.vert"), "in vec2 vUv; out vec4 outColor; uniform sampler2D tFrom; uniform float uMuch; void main() { outColor = vec4(texture(tFrom, vUv).rgb, uMuch); }", &gfx::Defines::new())?;
        let t = || gfx::Target::new(16, 16, gl::RGBA8, true, false); Ok(Melt { block: p.block(), program: p, screen: gfx::Screen::new(), now: t(), last: t() })
    }
    fn fit(&mut self, w: i32, h: i32) { if self.now.w != w || self.now.h != h { self.now = gfx::Target::new(w, h, gl::RGBA8, true, false); self.last = gfx::Target::new(w, h, gl::RGBA8, true, false); } }
    fn keep(&mut self) { std::mem::swap(&mut self.now, &mut self.last); }
    fn over(&self, stream: &mut gfx::Stream, much: f32) { if much > 0.0 { self.put(stream, &self.now, self.last.color, much); } }
    fn draw(&self, stream: &mut gfx::Stream, from: u32, much: f32) {
        let mut b = self.block.clone(); b.set("uMuch", &[much]); let at = stream.put(&b.bytes, 256);
        unsafe { gl::Disable(gl::DEPTH_TEST); gl::DepthMask(0); gl::Disable(gl::CULL_FACE); gl::Enable(gl::BLEND); gl::UseProgram(self.program.id); gl::BindBufferRange(gl::UNIFORM_BUFFER, 1, stream.id, at as isize, b.bytes.len() as isize); gl::BindTextureUnit(0, from); }
        self.screen.draw(); unsafe { gl::Disable(gl::BLEND); gl::DepthMask(1); }
    }
    fn put(&self, stream: &mut gfx::Stream, to: &gfx::Target, from: u32, much: f32) { to.bind(); unsafe { gl::BlendFuncSeparate(gl::SRC_ALPHA, gl::ONE_MINUS_SRC_ALPHA, gl::ONE, gl::ONE); } self.draw(stream, from, much); }
    fn add(&self, stream: &mut gfx::Stream, to: &gfx::Target, from: u32, much: f32, first: bool) { to.bind(); unsafe { gl::BlendFuncSeparate(gl::SRC_ALPHA, if first { gl::ZERO } else { gl::ONE }, gl::ONE, gl::ZERO); } self.draw(stream, from, much); }
}

/// What the page of a movie shows, and how many pictures of it there have been since everything it needs was there. After `SETTLED` of them the last one stands until something changes.
struct Still { movie: Movie, at: f64, size: (i32, i32), fly: Option<[f32; 5]>, dressed: bool, n: u32 }
const SETTLED: u32 = 45; // lamps cast their first shadows a few at a time
enum Mode { Preparing(Work), Shelf, Loading(Box<Loading>), Watching(Box<Watch>) }

pub struct App {
    pub args: Vec<String>, /// How the last demo was watched, and since when that has not been written down.
    habit: Habit, unsaved: Option<Instant>, home: PathBuf, version: String, screen: Option<Screen>, egui: Option<(egui_winit::State, egui_glow::Painter)>, stage: Option<Stage>, sound: Sound, shelf: Shelf, mode: Mode, scan: Option<Receiver<(Vec<Meta>, View)>>, picked: Option<Receiver<Option<PathBuf>>>, wanted: Option<(Want, Receiver<Option<PathBuf>>)>, changed: Option<Receiver<bool>>, looked: (Instant, Option<Receiver<View>>), ahead: Option<Ahead>, camera: Camera, last: Instant, scope: f32, rival: Option<(usize, f32)>,
    /// Where the demo that is about to open begins: at which tick, and with whom.
    begin: Option<(Option<f64>, Option<usize>)>,
    /// A scene that is being played by hand.
    play: Option<Box<crate::play::Play>>, scripted_play: bool,
    /// The picture on the page of a movie, while nothing changes.
    still: Option<Still>,
    /// In which scene of a film, when in it, and how far away the lens was sharp last.
    focused: (usize, f64, Option<f32>), /// For `until`: since when, the last picture, and how long each took.
    bench: Option<(Instant, Instant, Vec<f32>)>,
    film_on: bool, stats: String, counted: (Instant, u32, f32), misses: usize, film_eyes: bool, note: Option<(String, Instant)>, pub result: Result<()>, dropping: bool, volume: f32, first: Option<String>, scene: bool, script: std::collections::VecDeque<String>,
    /// The weather that was chosen last, and when it was changed: it is written down once it has been left alone for a moment.
    quality: Quality, weather: Weather, saved: Option<Instant>,
    /// The frag movie that is being worked on.
    studio: Option<Studio>, tune: Option<Receiver<Option<PathBuf>>>, second: Option<(egui::Context, egui_glow::Painter)>, melt: Option<Melt>,
    slowest: Vec<f32>, tidy: u32, /// When somebody's skins were changed last, and the pictures for the page on which that is done.
    dressed: Option<Instant>, icons: crate::icons::Icons, sharp: u32, saving: u32, room: u64, warm: Option<String>, change: Option<(Instant, Vec<(&'static str, f32)>)>,
}

fn read(home: &std::path::Path, meta: Meta) -> (Receiver<Result<Demo>>, Arc<Progress>) {
    let ((tell, got), progress, home) = (channel(), Arc::new(Progress::default()), home.to_path_buf());
    let p = progress.clone();
    std::thread::spawn(move || { let _ = tell.send(if library::is_bare(&meta) { crate::play::empty(&home, meta) } else { Demo::load(&home, meta, &p) }); });
    (got, progress)
}

/// The game's picture of a map from above, from the folder of the map and what is written down of it.
pub fn radar_of(ctx: &egui::Context, dir: &std::path::Path, info: &serde_json::Value) -> Option<Radar> {
    let r = &info["radar"];
    let load = |i: i64| -> Option<egui::TextureHandle> {
        use std::io::{Read, Seek, SeekFrom};
        let t = &info["textures"][usize::try_from(i).ok()?]; let m = &t["mips"][0];
        let n = |v: &serde_json::Value| v.as_u64().unwrap_or(0);
        let format = t["format"].as_str().filter(|f| f.ends_with('8') && f.len() == 5)?;
        let mut f = std::fs::File::open(dir.join("textures.bin")).ok()?;
        f.seek(SeekFrom::Start(n(&t["offset"]) + n(&m["at"]))).ok()?;
        let mut b = vec![0; n(&m["n"]) as usize]; f.read_exact(&mut b).ok()?;
        if format == "bgra8" { for p in b.chunks_exact_mut(4) { p.swap(0, 2); } }
        Some(ctx.load_texture("radar", egui::ColorImage::from_rgba_unmultiplied([n(&m["w"]) as usize, n(&m["h"]) as usize], &b), egui::TextureOptions::LINEAR))
    };
    let v = |k: &str| r[k].as_f64().unwrap_or(0.0) as f32;
    Some(Radar { upper: load(r["tex"].as_i64()?)?, lower: r["lower"].as_i64().and_then(load), x: v("x"), y: v("y"), scale: v("scale"), split: r["split"].as_f64().map(|x| x as f32) })
}

impl App {
    pub fn new(args: Vec<String>, home: PathBuf) -> App {
        let sound = Sound::new(&home);
        let after = |k: &str| args.iter().position(|a| a == k).and_then(|i| args.get(i + 1).cloned());
        let first = after("--demo").or_else(|| args.iter().find(|a| a.to_lowercase().contains(".dem")).cloned());
        let scripted = args.iter().any(|a| a == "--script"); let volume = std::fs::read_to_string(home.join("cache/volume.txt")).ok().and_then(|v| v.trim().parse().ok()).unwrap_or(0.5);
        App {
            quality: std::fs::read_to_string(home.join("cache/quality.txt")).ok().and_then(|q| q.trim().parse::<usize>().ok()).and_then(|q| QUALITIES.get(q)).map_or(Quality::Normal, |q| q.0), weather: Weather::read(&home), saved: None, studio: None, tune: None, second: None, melt: None,
            script: after("--script").map(|s| s.split(';').map(|x| x.trim().to_string()).collect()).unwrap_or_default(), habit: Habit::read(&home), unsaved: None, slowest: vec![], tidy: 0, dressed: None, icons: Default::default(), sharp: 0, saving: 0, room: 0, warm: None, change: None, args, version: String::new(), screen: None, egui: None, stage: None, sound, mode: Mode::Shelf, scan: None, picked: None, wanted: None, changed: None, looked: (Instant::now(), None), ahead: None, camera: Camera { eye: Vec3::ZERO, dir: Vec3::Z, fov: 73.74, aspect: 1.0, near: 0.05, far: 1200.0, hands: crate::world::HANDS, roll: 0.0 }, last: Instant::now(), scope: 0.0, rival: None,
            shelf: Shelf { board: None, sure_take: String::new(), bare: vec![], side: 2, notes: library::Notes::read(&home), starred: false, whole: std::fs::read_to_string(home.join("cache/whole.txt")).map_or(true, |t| t.trim() != "0"), career: None, seek: String::new(), films: Movie::list(&home), sure: None, all: None, all_note: Default::default(), folders: View::default(), trouble: Default::default(), changing: false, tab: Tab::Demos, demos: vec![], maps: vec![], map: String::new(), file: String::new(), note: String::new(), scanning: true, highlights: None, query: Query::default(), who: String::new(), people: vec![], chosen: vec![], choosing: false, arming: false, found: vec![], picked: HashSet::new(), unfolded: HashSet::new(), dots: vec![], drawing: Default::default(), names: Default::default(), order: Order::New, stale: true, known: 0, asked: Instant::now() },
            begin: None, play: None, scripted_play: scripted, still: None, focused: (usize::MAX, 0.0, None), bench: None, film_on: false, stats: String::new(), counted: (Instant::now(), 0, 0.0), misses: 0, film_eyes: false, note: None, result: Ok(()), dropping: false, volume, first, scene: false, home,
        }
    }

    fn setup(&mut self, events: &ActiveEventLoop) -> Result<()> {
        // `--size <w>x<h>`: how large the window opens.
        let size = self.args.iter().skip_while(|a| *a != "--size").nth(1).and_then(|a| a.split_once('x')).and_then(|(w, h)| Some((w.parse().ok()?, h.parse().ok()?))).unwrap_or((1600, 900));
        let s = open(events, tr!("Demo Viewer", "데모 상영실"), size, true, self.args.iter().any(|a| a == "--debug"))?;
        let _ = s.surface.set_swap_interval(&s.context, if self.args.iter().any(|a| a == "--fast") { SwapInterval::DontWait } else { SwapInterval::Wait(NonZeroU32::new(1).unwrap()) });
        let display = s.context.display();
        let glow = Arc::new(unsafe { egui_glow::glow::Context::from_loader_function(|n| display.get_proc_address(&std::ffi::CString::new(n).unwrap()) as *const _) });
        let ctx = egui::Context::default();
        ctx.set_fonts(ui::fonts()); ui::style(&ctx);
        let state = egui_winit::State::new(ctx, egui::ViewportId::ROOT, &s.window, Some(s.window.scale_factor() as f32), None, Some(8192));
        crate::held("window");
        self.egui = Some((state, egui_glow::Painter::new(glow, "", None, false).map_err(|e| anyhow!("{e}"))?));
        self.screen = Some(s);
        if let Err(e) = self.sound.open() { eprintln!("sound: {e:#}"); }
        self.sound.set_volume(self.volume);
        match files::find_game() {
            Ok(g) => { self.version = files::game_version(&g); self.mode = Mode::Preparing(if library::models_ready(&self.home, &self.version) { Work::ready() } else { Work::convert(&self.home, &["--models"]) }); }
            Err(e) => self.shelf.note = format!("{e:#}"),
        }
        self.rescan();
        let names = self.shelf.names.clone(); std::thread::spawn(move || { let _ = names.set(library::place_names()); });
        Ok(())
    }

    fn rescan(&mut self) { self.shelf.bare = library::all_maps(&self.home); let ((tell, got), home) = (channel(), self.home.clone()); self.shelf.scanning = true; std::thread::spawn(move || { let l = library::scan(&home); let v = Folders::view(&home, &l); let _ = tell.send((l, v)); }); self.scan = Some(got); }

    /// Does what was asked for with a folder, aside: a disk may have to start first. Then parsed demos move, one by one, while everything goes on.
    fn folder(&mut self, want: Want, dir: Option<PathBuf>) {
        if self.shelf.changing { return; }
        let ((tell, got), home, trouble) = (channel(), self.home.clone(), self.shelf.trouble.clone());
        self.shelf.changing = true; trouble.lock().unwrap().clear(); self.changed = Some(got);
        std::thread::spawn(move || {
            let done = match (want, &dir) { (Want::Add, Some(d)) => Folders::add(&home, d), (Want::Remove, Some(d)) => Folders::remove(&home, d), (Want::Keep, d) => Folders::keep_in(&home, d.as_deref()), _ => Ok(()) };
            let ok = done.is_ok(); let _ = tell.send(ok);
            if let Err(e) = done.and_then(|_| if want == Want::Keep { Folders::carry(&home) } else { Ok(()) }) { *trouble.lock().unwrap() = format!("{e:#}"); }
        });
    }
    /// Keeps the page about folders up to date while files are moving.
    fn look(&mut self) {
        if let Some(a) = self.shelf.all.take_if(|a| a.over.load(Ordering::Relaxed)) {
            let (done, failed, trouble) = (a.done.load(Ordering::Relaxed), a.failed.load(Ordering::Relaxed), a.trouble.lock().unwrap().clone());
            self.shelf.all_note = if !trouble.is_empty() { (trouble, true) } else if a.stop.load(Ordering::Relaxed) { (trf!("Stopped. Demos parsed: {done}.", "멈췄습니다. 데모 {done}개를 파싱했습니다."), false) } else if failed > 0 { (trf!("Demos parsed: {done}. Could not be read: {failed}.", "데모 {done}개를 파싱했습니다. {failed}개는 읽지 못했습니다."), false) } else { (trf!("All demos are parsed ({done}).", "데모 {done}개를 모두 파싱했습니다."), false) };
            self.rescan();
        }
        if let Some(ok) = self.changed.as_ref().and_then(|c| c.try_recv().ok()) { self.changed = None; self.shelf.changing = false; if ok { self.rescan(); } }
        if let Some(v) = self.looked.1.as_ref().and_then(|l| l.try_recv().ok()) { self.looked = (Instant::now(), None); self.shelf.folders = v; }
        if self.shelf.folders.waiting > 0 && self.shelf.tab == Tab::Folders && self.looked.1.is_none() && self.looked.0.elapsed().as_millis() > 400 {
            let ((tell, got), home, l) = (channel(), self.home.clone(), self.shelf.demos.clone());
            std::thread::spawn(move || { let _ = tell.send(Folders::view(&home, &l)); }); self.looked.1 = Some(got);
        }
    }

    /// Takes over the list of demos once it is there.
    fn listed(&mut self) {
        let Some((l, v)) = self.scan.as_ref().and_then(|s| s.try_recv().ok()) else { return };
        self.scan = None; self.shelf.folders = v; self.shelf.scanning = false; crate::held("list");
        let same = l.len() == self.shelf.demos.len() && l.iter().zip(&self.shelf.demos).all(|(a, b)| a.id == b.id);
        if !same || self.shelf.highlights.is_none() {
            let mut n = std::collections::HashMap::<String, usize>::new();
            for d in &l { *n.entry(d.map.clone()).or_default() += 1; }
            self.shelf.maps = n.into_iter().filter(|m| !m.0.is_empty()).collect(); self.shelf.maps.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
            self.shelf.highlights = Some(Highlights::start(&self.home, &l.iter().filter(|m| !library::is_take(m)).cloned().collect::<Vec<_>>())); self.shelf.demos = l; self.shelf.stale = true;
        }
        if let Some(f) = self.first.take() { if let Some(d) = self.shelf.demos.iter().find(|d| d.id == f) { let d = d.clone(); self.play(d, None); } else { self.open_file(PathBuf::from(f)); } }
    }

    /// Opens the page of a demo. It is read for that, and while the page is being looked at everything gets ready for it to play.
    fn board(&mut self, meta: Meta) {
        // A scene played by hand has no score to show: it starts at once.
        if library::is_take(&meta) { self.begin = library::take_start(&self.home, &meta.id).map(|(k, s)| (Some(k), Some(s))); self.play(meta, None); return; }
        let (got, progress) = read(&self.home, meta.clone()); let there = !self.version.is_empty() && library::map_ready(&self.home, &meta.map, &self.version);
        self.ahead = Some(Ahead { id: meta.id.clone(), got, progress, demo: None, at: 0, work: Work::ready(), ready: false, placed: !there, tries: 0 }); let was = self.shelf.board.take(); let mut b = Board::new(&self.home, meta); if let Some(w) = was { b.keep(w); } self.shelf.board = Some(b);
    }

    fn open_file(&mut self, f: PathBuf) { match library::open(&self.home, &f) { Ok(d) => { self.shelf.note.clear(); if matches!(self.mode, Mode::Shelf) && self.stage.is_some() { self.board(d); } else { if matches!(self.mode, Mode::Watching(_)) { self.leave(); self.board(d); } else { self.play(d, None); } } self.rescan(); } Err(e) => { self.shelf.note = format!("{e:#}"); if !matches!(self.mode, Mode::Preparing(_)) { self.leave(); } } } }
    fn leave(&mut self) {
        self.sound.silence(); self.ahead = None;
        // Back to its page, if that is where it was begun from.
        if let (Some(b), Mode::Watching(w)) = (&self.shelf.board, &self.mode) { if b.meta.id == w.demo.meta.id { let (_, got) = channel(); self.ahead = Some(Ahead { id: b.meta.id.clone(), got, progress: Default::default(), demo: Some(w.demo.clone()), at: 0, work: Work::ready(), ready: false, placed: true, tries: 0 }); } else { self.shelf.board = None; } }
        self.mode = Mode::Shelf; self.watching(false); if let Some(s) = &mut self.stage { s.actors.only(None); s.forget_next(); } self.rescan();
    }
    fn watching(&self, on: bool) { if let Some(a) = &self.shelf.all { a.watching.store(on, Ordering::Relaxed); } if let Some(h) = &self.shelf.highlights { h.watching.store(on, Ordering::Relaxed); } }
    fn needs(&self, map: &str) -> Work { if self.version.is_empty() || library::map_ready(&self.home, map, &self.version) { Work::ready() } else { Work::convert(&self.home, &["--convert", map]) } }

    fn play(&mut self, meta: Meta, show: Show) {
        // The demo that is open already needs no loading.
        if let (Mode::Watching(w), Some((tape, d, i))) = (&mut self.mode, &show) { if w.demo.meta.id == meta.id { w.reel = Some(Reel { tape: tape.clone(), d: *d, i: *i, part: 0, loose: false, open: false, show: false, unfolded: HashSet::from([*d]) }); w.go(*i); self.read_ahead(); return; } }
        self.sound.silence(); self.watching(true);
        self.change = Some((Instant::now(), vec![]));
        let known = self.ahead.take().filter(|a| a.id == meta.id); let page = show.is_none() && self.shelf.board.as_ref().is_some_and(|b| b.meta.id == meta.id); if !page { self.shelf.board = None; }
        // Everything is there: straight on with the next scene, like a cut in a film.
        if let (Some(a), Some(s), true) = (&known, &mut self.stage, page || show.is_some() || self.studio.as_ref().is_some_and(|s| s.on)) { if let (Some(d), true) = (a.demo.clone(), a.ready && self.sound.ready()) { if s.at_hand(&d.map) && s.load_map(&d.map, &mut |_, _| {}).is_ok() { s.actors.fresh(); self.mark("cut"); self.start(d, show, true); return; } } }
        let (got, progress, demo, work) = match known {
            Some(mut a) => { let d = a.demo.take(); let (_, none) = channel::<Result<Demo>>(); (std::mem::replace(&mut a.got, none), std::mem::take(&mut a.progress), d, if page { self.needs(&meta.map) } else { a.work.clone() }) }
            None => { let (g, p) = read(&self.home, meta.clone()); (g, p, None, self.needs(&meta.map)) }
        };
        self.mode = Mode::Loading(Box::new(Loading { meta, show, got, progress, demo, work, asked: false, all: 0, failed: None, begun: false }));
    }

    /// Reads the demo that comes next in a reel, and has its map converted, while this one plays.
    fn read_ahead(&mut self) {
        let Mode::Watching(w) = &self.mode else { return };
        // A movie goes on with the next scene that is from another demo.
        let film = self.studio.as_ref().filter(|s| s.on).map(|s| { let (m, i) = match &s.film { Some(f) => (&f.movie, Movie::at(&f.tables, f.n as f64 / f.movie.fps as f64)), None => (&s.movie, Movie::at(&s.tables, s.at)) }; let i = i.map_or(0, |x| x.0); m.clips.iter().skip(i + 1).find(|c| c.demo != w.demo.meta.id).and_then(|c| self.shelf.demos.iter().find(|d| d.id == c.demo).cloned()) });
        if let Some(next) = film { let Some(next) = next else { self.ahead = None; return }; if self.ahead.as_ref().is_some_and(|a| a.id == next.id) { return; } let (got, progress) = read(&self.home, next.clone()); self.ahead = Some(Ahead { id: next.id.clone(), got, progress, demo: None, at: 0, work: self.needs(&next.map), ready: false, placed: false, tries: 0 }); return; }
        let Some(r) = &w.reel else { self.ahead = None; return };
        let Some(next) = r.tape.get(r.d + 1).map(|t| t.meta.clone()) else { self.ahead = None; return };
        if self.ahead.as_ref().is_some_and(|a| a.id == next.id) { return; }
        library::read_early(&self.home, r.tape.iter().skip(r.d + 2).take(3).map(|t| t.meta.clone()).collect());
        let (got, progress) = read(&self.home, next.clone());
        self.ahead = Some(Ahead { id: next.id.clone(), got, progress, demo: None, at: 0, work: self.needs(&next.map), ready: false, placed: false, tries: 0 });
    }

    fn act(&mut self, a: Act) {
        match a {
            Act::Board(m) => self.board(m),
            Act::Shot(c) => self.shot(c),
            Act::Bare(map, team) => self.play(library::bare(&map, team), None),
            Act::Forget(m) => { if library::is_take(&m) { library::drop_take(&self.home, &m.id); self.shelf.demos.retain(|d| d.id != m.id); self.shelf.sure_take.clear(); } }
            Act::Begin(m, tick, slot) => { self.begin = Some((tick, slot)); self.play(m, None); }
            Act::Shut => { self.shelf.board = None; self.ahead = None; if let Some(s) = &mut self.stage { s.forget_next(); } }
            Act::Roll(t, d, i) => { let m = t[d].meta.clone(); self.play(m, Some((t, d, i))); }
            Act::Speak(korean) => { crate::lang::choose(&self.home, korean); self.shelf.stale = true; self.shelf.note.clear(); if let Some(s) = &self.screen { s.window.set_title(tr!("Demo Viewer", "데모 상영실")); } }
            Act::Browse => { let (tell, got) = channel(); std::thread::spawn(move || { let _ = tell.send(rfd::FileDialog::new().set_title(tr!("Open a demo", "데모 열기")).add_filter(tr!("Demos", "데모"), &["dem", "gz", "zst"]).pick_file()); }); self.picked = Some(got); }
            Act::Open(f) if f.is_dir() => { self.shelf.tab = Tab::Folders; self.folder(Want::Add, Some(f)); }
            Act::Open(f) => self.open_file(f),
            Act::ParseAll(true) => if self.shelf.all.is_none() { self.shelf.all_note = Default::default(); self.shelf.all = Some(All::start(&self.home, &self.shelf.demos.iter().filter(|m| !library::is_take(m)).cloned().collect::<Vec<_>>(), usize::MAX)); }
            Act::ParseAll(false) => if let Some(a) = &self.shelf.all { a.stop.store(true, Ordering::Relaxed); }
            Act::PickFolder(w) => { let (tell, got) = channel(); std::thread::spawn(move || { let _ = tell.send(rfd::FileDialog::new().set_title(if w == Want::Keep { tr!("Folder for parsed files", "파싱 파일을 둘 폴더") } else { tr!("Folder to look for demos in", "데모를 찾을 폴더") }).pick_folder()); }); self.wanted = Some((w, got)); }
            Act::Folder(w, d) => self.folder(w, d),
            Act::Studio(d) => self.studio(d),
            Act::Back => self.leave(),
            Act::Skip => if let Mode::Loading(l) = &mut self.mode { if let Some((t, d, _)) = l.show.take() { if d + 1 < t.len() { self.act(Act::Roll(t, d + 1, 0)); } else { self.leave(); } } },
            other => {
                let (at, Mode::Watching(w)) = (self.camera.eye, &mut self.mode) else { return };
                match other {
                    Act::Seek(t) => { w.free_reel(); w.seek(t); }
                    Act::Round(n) => w.round(n),
                    Act::Toggle => { w.playing = !w.playing; if w.playing && w.tick >= w.demo.last { let f = w.demo.first; w.seek(f); } }
                    Act::Cam(c) => w.cam(c, at),
                    Act::Follow(s) => w.follow(s),
                    Act::Volume(v) => { self.volume = v; self.sound.set_volume(v); let _ = std::fs::write(self.home.join("cache/volume.txt"), v.to_string()); }
                    Act::Weather(v) => { w.weather = v; w.dirty = true; self.weather = v; if let Some(s) = &mut self.stage { s.weather = v; if !w.playing { s.look_anew(); } } self.saved = Some(Instant::now()); if v.on { self.sound.weather(&self.home); } }
                    Act::Quality(q) => { w.quality = q; w.dirty = true; self.quality = q; if let Some(s) = &mut self.stage { s.quality = q; s.scale = 1.0; if !w.playing { s.look_anew(); } } let _ = std::fs::write(self.home.join("cache/quality.txt"), (q as u8).to_string()); }
                    Act::Rays(on) => { w.rays = on; self.sound.set_rays(on, &self.home); }
                    Act::Kick(k, p, t) => { w.kick = k; w.push = p; w.third = t; w.dirty = true; }
                    Act::Marks(m, size, open) => { w.marks = m; w.mark_size = size; w.mark_open = open; w.dirty = true; }
                    Act::Lens(l) => { w.lens = l; w.dirty = true; l.write(&self.home); }
                    Act::Closet => w.closet = if w.closet.is_some() { None } else { Some(Default::default()) },
                    Act::Swap(slot, s) => { if let Err(e) = w.demo.set_swap(&self.home, slot, s) { self.note = Some((trf!("The changed skin could not be saved: {e}", "바꾼 스킨을 저장하지 못했습니다: {e}"), Instant::now())); } w.dirty = true; self.dressed = Some(Instant::now()); }
                    Act::Lean(on) => { w.lean = on; w.dirty = true; if let Some(s) = &mut self.stage { s.set_lean(on); } }
                    Act::Xray => { if let Some(s) = &mut self.stage { s.xray = !s.xray; } w.dirty = true; }
                    Act::EndReel => { w.reel = None; self.ahead = None; if let Some(s) = &mut self.stage { s.forget_next(); } }
                    Act::Step(by) => { if let Some(r) = &w.reel { let (d, i) = (r.d as i32, r.i as i32 + by); if i < 0 { if d > 0 { let k = r.tape[d as usize - 1].moments.len() - 1; self.act(Act::Jump(d as usize - 1, k)); } } else if (i as usize) < r.tape[r.d].moments.len() { w.go(i as usize); } else if r.d + 1 < r.tape.len() { let d = r.d + 1; self.act(Act::Jump(d, 0)); } } }
                    Act::Jump(d, i) => { if let Some(r) = &w.reel { if r.d == d { w.go(i); } else { let t = r.tape.clone(); self.act(Act::Roll(t, d, i)); } } }
                    _ => {}
                }
            }
        }
    }

    /// Draws a page with a few words at once: for work that keeps the window busy.
    fn say(screen: &Screen, egui: &mut (egui_winit::State, egui_glow::Painter), w: Wait) { App::paint(screen, egui, &mut |ui| ui::wait(ui, &w, &mut vec![])); let _ = screen.surface.swap_buffers(&screen.context); }

    fn paint(screen: &Screen, (state, painter): &mut (egui_winit::State, egui_glow::Painter), build: &mut dyn FnMut(&mut egui::Ui)) -> Duration {
        let (size, input) = (screen.window.inner_size(), state.take_egui_input(&screen.window));
        let ctx = state.egui_ctx().clone();
        let mut out = ctx.run_ui(input, |ui| build(ui));
        state.handle_platform_output(&screen.window, out.platform_output);
        let shapes = ctx.tessellate(out.shapes, out.pixels_per_point);
        unsafe { gl::BindFramebuffer(gl::FRAMEBUFFER, 0); gl::Viewport(0, 0, size.width as i32, size.height as i32); gl::Disable(gl::DEPTH_TEST); gl::BindVertexArray(0); gl::ColorMask(1, 1, 1, 1); }
        painter.paint_and_update_textures([size.width, size.height], out.pixels_per_point, &shapes, &mut out.textures_delta);
        unsafe { gl::Disable(gl::SCISSOR_TEST); gl::Disable(gl::BLEND); }
        out.viewport_output.values().map(|v| v.repaint_delay).min().unwrap_or(Duration::MAX)
    }

    /// For checks: how long after the change to another demo something was done.
    fn mark(&mut self, what: &'static str) { if let Some((t, l)) = &mut self.change { if l.iter().all(|x| x.0 != what) { l.push((what, t.elapsed().as_secs_f32() * 1000.0)); } } }

    /// One step on the way to a demo that plays. Nothing is shown before it is complete: map, skins, agents and sounds.
    fn load(&mut self) -> Option<(String, String, Option<f32>)> {
        let Mode::Loading(l) = &mut self.mode else { return None };
        if let Some((e, t)) = &l.failed {
            // One demo that cannot be opened does not end the evening, unless it is one after the other.
            let more = l.show.as_ref().is_some_and(|(t, d, _)| d + 1 < t.len()) && self.misses < 4;
            if more && t.elapsed().as_secs_f32() > 2.5 { self.misses += 1; self.act(Act::Skip); return None; }
            return Some((if more { trf!("{} The demo could not be opened, going on with the next one", "{} 데모를 열지 못해 다음 데모로 넘어갑니다", l.meta.name) } else { e.clone() }, if more { e.clone() } else { String::new() }, None));
        }
        if l.demo.is_none() { match l.got.try_recv() { Ok(Ok(d)) => l.demo = Some(Rc::new(d)), Ok(Err(e)) => { l.failed = Some((format!("{e:#}"), Instant::now())); return self.load(); } Err(_) => {} } }
        let map = l.demo.as_ref().map_or(l.meta.map.clone(), |d| d.map.clone());
        if l.work.result().is_none() { let t = l.work.text.lock().unwrap().clone(); return Some((trf!("Preparing the map {map}", "{map} 맵을 준비하는 중"), if t.is_empty() { tr!("A map is converted only once, when it is opened for the first time.", "처음 여는 맵은 한 번만 변환합니다.").into() } else { t }, None)); }
        if l.demo.is_some() && !l.begun { if let Some((t, m)) = &mut self.change { m.push(("demo read", t.elapsed().as_secs_f32() * 1000.0)); } }
        let Some(demo) = l.demo.clone() else { let r = l.progress.rounds.load(Ordering::Relaxed); return Some((tr!("Reading the demo", "데모를 읽는 중").into(), if r > 0 { trf!("{map}, read up to round {r}", "{map}, {r}라운드까지 읽음") } else { map }, None)); };
        let stage = self.stage.as_mut()?;
        if !l.begun {
            l.begun = true;
            let (screen, egui) = (self.screen.as_ref().unwrap(), self.egui.as_mut().unwrap());
            crate::held("demo");
            stage.actors.fresh(); stage.actors.only(Some(&demo)); // whatever this demo does not show goes
            self.sound.preload(&demo); crate::held("sound");
            let mut drawn = Instant::now() - Duration::from_secs(1);
            if let Err(e) = l.work.result().unwrap().map_err(|e| anyhow!(e)).and_then(|_| stage.load_map(&map, &mut |t, s| if drawn.elapsed().as_millis() > 60 { drawn = Instant::now(); App::say(screen, egui, Wait { which: "", text: t, note: &map, share: Some(s), skip: false, out: false }) })) {
                // Players and shots can be seen without a map as well.
                self.note = Some((trf!("Playing without the map: {e:#}", "맵 없이 재생합니다: {e:#}"), Instant::now()));
                stage.no_map(&map);
            }
            self.mark("map there");
            return Some((tr!("Loading the skins of players and weapons", "선수와 무기의 스킨을 불러오는 중").into(), String::new(), None));
        }
        // What arrives can ask for more: a knife's model comes first, then its paint.
        let store = &stage.actors.store;
        if !l.asked { l.asked = true; l.all = store.asked.get() - store.open.get(); }
        let until = Instant::now() + Duration::from_millis(30);
        while Instant::now() < until { if !stage.pump(None) { if stage.actors.store.idle() && stage.actors.skins.idle() { break; } std::thread::sleep(Duration::from_millis(1)); } }
        let done = stage.actors.ask(&demo) && self.sound.ready();
        stage.pump(None);
        if !done { let s = &stage.actors.store; let got = s.asked.get() - l.all; let (all, n) = (got + 6 * stage.actors.skins.left(), got - s.open.get()); return Some((tr!("Loading the skins of players and weapons", "선수와 무기의 스킨을 불러오는 중").into(), format!("{n} / {all}"), Some(n as f32 / all.max(1) as f32))); }
        let show = l.show.take(); crate::held("skins"); self.mark("skins there");
        self.start(demo, show, false); crate::held("start"); self.mark("first pictures made");
        None
    }

    /// `cut`: another demo was playing right before, and nothing of this one is missing.
    fn start(&mut self, demo: Rc<Demo>, show: Show, cut: bool) {
        let live = demo.rounds.first().map_or(demo.first, |r| r.live.map_or(r.k, |l| l - demo.rate * 2.0));
        let tick = self.args.iter().position(|a| a == "--tick").and_then(|i| self.args.get(i + 1)?.parse().ok()).unwrap_or(live); let begin = self.begin.take().unwrap_or_default(); let tick = begin.0.unwrap_or(tick).clamp(demo.first, demo.last);
        let focus = begin.1.filter(|s| *s < demo.players.len()).unwrap_or_else(|| (0..demo.players.len()).find(|i| demo.sample(tick, *i).is_some_and(|o| o.alive && o.team > 1)).unwrap_or(0));
        let free = demo.sample(tick, focus).map_or(Free { pos: Vec3::new(0.0, 20.0, 0.0), yaw: 0.0, pitch: 30.0 }, |o| Free { pos: to_world(o.x, o.y, o.z + 500.0), yaw: o.yaw, pitch: 30.0 });
        let (radar, before) = (self.radar(), if let Mode::Watching(w) = &self.mode { w.speed } else { 1.0 }); let habit = self.habit;
        if !demo.error.is_empty() { self.note = Some((trf!("Part of the demo could not be read: {}", "데모 일부를 읽지 못했습니다: {}", demo.error), Instant::now())); }
        let mut w = Watch { tick, playing: true, speed: before, cam: habit.cam, focus, rival: habit.rival, free, orbit: Orbit { yaw: habit.orbit[0], pitch: habit.orbit[1], dist: habit.orbit[2] }, reel: None, order: vec![], radar, volume: self.volume, bare: habit.bare, dirty: true, weather: self.weather, sky: false, quality: self.quality, rays: self.sound.chosen, lean: self.stage.as_ref().is_none_or(|s| s.lean), closet: None, lens: Lens::read(&self.home), sharp: None, shown: None, lenses: false, kick: habit.kick, push: habit.push, third: habit.third, again: (None, None), goto: None, press: habit.press, arms: habit.arms, loose: habit.loose, aims: habit.aims, shake: habit.shake, flip: habit.flip, star: habit.star, kicks: false, marks: habit.marks, mark_size: habit.mark_size, mark_open: habit.mark_open, demo };
        if let Some(s) = &mut self.stage { s.xray = habit.xray; }
        if let Some((tape, d, i)) = show { let i = i.min(tape[d].moments.len() - 1); w.reel = Some(Reel { tape, d, i, part: 0, loose: false, open: false, show: false, unfolded: HashSet::from([d]) }); w.cut(); }
        let keep = w.focus; self.mark("set up");
        // A few pictures in secret, from where playback will begin: only when the graphics card has caught up does anything appear and move.
        let (at, playing, size) = (w.tick, std::mem::take(&mut w.playing), self.screen.as_ref().unwrap().window.inner_size());
        let points = self.screen.as_ref().unwrap().window.scale_factor() as f32;
        crate::lap(""); if !cut { unsafe { gl::Finish(); } } crate::lap("graphics card before"); if let Some(s) = &mut self.stage { if let Err(e) = s.actors.compile(&mut s.programs) { eprintln!("{e:#}"); } } crate::lap("compile");
        self.mode = Mode::Watching(Box::new(w)); self.scene = false;
        // The first shows somebody being shot, with an opponent in the corner, so that everything has been drawn once; on a map that was there before it all has been.
        let map = self.stage.as_ref().and_then(|s| s.world.as_ref()).map(|w| w.name.clone()); let warm = map.is_some() && self.warm == map; self.warm = map;
        for i in if cut { 3 } else { warm as usize }..3 {
            if let Mode::Watching(w) = &mut self.mode { w.dirty = true; if i == 0 { if let Some(k) = w.demo.kills.iter().find(|k| k.a >= 0 && k.a != k.v) { w.tick = k.k; w.focus = k.a as usize; } } else { w.tick = at; w.focus = if w.reel.is_some() { keep } else { focus }; } }
            if let Err(e) = self.show(0.0, (size.width as i32, size.height as i32), points) { eprintln!("{e:#}"); }
            crate::lap("rest"); unsafe { gl::Finish(); } crate::lap("graphics card");
            if let Some(s) = &mut self.stage { s.stream.next(); s.pump(None); } crate::lap("pump");
            self.mark(["picture 1", "picture 2", "picture 3"][i]);
        }
        if let Mode::Watching(w) = &mut self.mode { w.playing = playing; w.dirty = true; }
        self.sound.at(at); self.misses = 0; self.last = Instant::now();
        // What only the demo before needed is cleared away a moment later, and the one after this is looked at then.
        self.tidy = if cut { 12 } else { 0 }; if !cut { self.read_ahead(); }
        // On a map without a demo there is nothing to watch: one plays at once.
        if matches!(&self.mode, Mode::Watching(w) if library::is_bare(&w.demo.meta)) { self.shot(crate::play::Cut::Start); }
    }

    // ---- scenes played by hand -----------------------------------------------------------------

    /// Takes the mouse for turning around, or gives it back.
    fn catch(&mut self, on: bool) {
        // A script plays without the mouse: that belongs to whoever sits at the computer.
        if self.scripted_play { if let Some(p) = &mut self.play { p.keys.clear(); p.buttons = [false; 2]; } return; }
        let Some(s) = &self.screen else { return }; use winit::window::CursorGrabMode as G; if let Some(p) = &mut self.play { p.caught = on; p.keys.clear(); p.buttons = [false; 2]; }
        if on { let _ = s.window.set_cursor_grab(G::Locked).or_else(|_| s.window.set_cursor_grab(G::Confined)); } else { let _ = s.window.set_cursor_grab(G::None); } s.window.set_cursor_visible(!on);
    }
    fn shot(&mut self, c: crate::play::Cut) {
        use crate::play::{Cut, Play, Session}; use sha1::Digest; let note = |s: &mut App, t: String| s.note = Some((t, Instant::now()));
        match c {
            Cut::Start => {
                if self.studio.as_ref().is_some_and(|s| s.on) { self.studio(Do::Close); } // from the moment the film stands at
                let Mode::Watching(w) = &mut self.mode else { return }; let Some(stage) = self.stage.as_ref().filter(|s| s.collision.is_some()) else { note(self, tr!("The shape of this map's walls is not known, so it cannot be played.", "이 맵에는 벽의 모양이 없어 직접 촬영할 수 없습니다.").into()); return };
                let guns: crate::play::Guns = std::fs::read(self.home.join("cache/fx/guns.json")).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default(); if guns.is_empty() { note(self, tr!("The weapons' numbers are missing. Please start the program again.", "총의 수치가 없습니다. 프로그램을 다시 시작해 주세요.").into()); return; }
                let id: String = sha1::Sha1::digest(format!("{}|{:?}", w.demo.meta.id, std::time::SystemTime::now())).iter().take(8).map(|b| format!("{b:02x}")).collect(); let bones = stage.actors.bone_names();
                let moves = stage.moves(); let Some((s, mut d)) = Session::new(w.demo.clone(), w.tick, w.focus, Rc::new(guns), moves, bones, id.clone()) else { note(self, tr!("This works while you are watching a player who is alive.", "살아 있는 선수를 보고 있을 때 시작할 수 있습니다.").into()); return };
                // What was read from the demo's file besides belongs to this one as well.
                for k in ["own", "things"] { let at = |id: &str| self.home.join("cache").join(k).join(format!("{id}.json")); let _ = std::fs::copy(at(&w.demo.meta.id), at(&id)); }
                d.meta.file = library::take_file(&self.home, &id); let back = (w.demo.clone(), w.tick, w.cam); w.reel = None; w.speed = 1.0; w.kicks = false; w.lenses = false; w.sky = false; w.closet = None; if w.cam == Cam::Free { w.cam = Cam::Eyes; } w.tick = s.from; w.demo = Rc::new(d); w.playing = true; w.dirty = true; self.sound.at(s.from);
                let sense = std::fs::read_to_string(self.home.join("cache/sense.txt")).ok().and_then(|t| t.trim().parse().ok()).unwrap_or(1.0); let mut s = s; s.sense = sense; self.play = Some(Box::new(Play { s, keys: Default::default(), buttons: [false; 2], back, caught: false, begun: Instant::now() })); self.ahead = None; self.catch(true);
            }
            Cut::Go => { let Some(p) = &mut self.play else { return }; p.s.paused = !p.s.paused; let on = !p.s.paused; self.catch(on); }
            Cut::Again => {
                let Some(p) = &mut self.play else { return }; let Mode::Watching(w) = &mut self.mode else { return }; let (guns, bones, id) = (p.s.guns.clone(), p.s.bones.clone(), w.demo.meta.id.clone()); let file = w.demo.meta.file.clone();
                if let Some((mut s, mut d)) = Session::new(p.s.src.clone(), p.s.from, p.s.me, guns, p.s.moves.clone(), bones, id) { d.meta.file = file; s.sense = p.s.sense; s.shoots = p.s.shoots; if let Some(a) = p.s.men[p.s.me].arm().filter(|a| a.eq < 400) { if s.men[s.me].arm().is_none_or(|b| b.eq != a.eq) { s.asked.push(crate::play::Ask::Gun(a.eq)); } } for x in p.s.src.weapons.len()..w.demo.weapons.len() { d.weapons.push(w.demo.weapons[x].clone()); } s.again(&p.s.placed.clone(), &mut d); w.tick = s.from; w.demo = Rc::new(d); w.dirty = true; p.s = s; p.keys.clear(); self.sound.at(w.tick); if let Some(s) = &mut self.stage { s.fresh(); } self.catch(true); }
            }
            Cut::Ask(a) => if let Some(p) = &mut self.play { p.s.asked.push(a); },
            Cut::Shoots(on) => if let Some(p) = &mut self.play { p.s.shoots = on; p.s.say(if on { tr!("Opponents shoot", "상대가 쏩니다") } else { tr!("Opponents do not shoot", "상대가 쏘지 않습니다") }); },
            Cut::Sense(v) => { if let Some(p) = &mut self.play { p.s.sense = v; } let _ = std::fs::write(self.home.join("cache/sense.txt"), v.to_string()); }
            Cut::Begin => if let Some(p) = &mut self.play { p.s.begin = p.s.now; p.s.say(tr!("The scene starts here", "여기부터 장면으로 씁니다")); },
            Cut::Drop => { self.catch(false); let Some(p) = self.play.take() else { return }; let Mode::Watching(w) = &mut self.mode else { return }; for k in ["own", "things"] { let _ = std::fs::remove_file(self.home.join("cache").join(k).join(format!("{}.json", w.demo.meta.id))); } (w.demo, w.tick, w.cam) = p.back; w.playing = false; w.dirty = true; let bare = library::is_bare(&w.demo.meta); self.sound.at(w.tick); if let Some(s) = &mut self.stage { s.looks = None; s.aimed.clear(); s.fresh(); } if bare { self.leave(); } }
            Cut::Keep | Cut::Film => {
                self.catch(false); let Some(p) = self.play.take() else { return }; let Mode::Watching(w) = &mut self.mode else { return }; let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |t| t.as_millis() as i64); let s = &p.s; let n = library::takes(&self.home).len() + 1;
                if let Some(d) = Rc::get_mut(&mut w.demo) { d.meta.name = trf!("Recording {n} · {}", "직접 촬영 {n} · {}", if library::is_bare(&s.src.meta) { s.src.map.split_once('_').map_or("", |m| m.1) } else { s.src.players.get(s.me).map_or("", |p| p.name.as_str()) }); d.meta.date = now; }
                let d = w.demo.clone(); let done = std::fs::create_dir_all(self.home.join("takes")).map_err(anyhow::Error::from).and_then(|_| d.write(&d.meta.file)).and_then(|_| library::keep_take(&self.home, &d.meta, s.begin, s.now, s.me)); if let Some(s) = &mut self.stage { s.looks = None; s.aimed.clear(); }
                w.tick = s.begin; w.playing = false; w.dirty = true; let (from, to, me) = (s.begin, s.now, s.me); self.sound.at(from);
                match done { Err(e) => note(self, trf!("Could not be saved: {e:#}", "저장하지 못했습니다: {e:#}")), Ok(()) => {
                    let mut m = d.meta.clone(); m.size = std::fs::metadata(&m.file).map_or(0, |f| f.len()); self.shelf.demos.insert(0, m); let name = d.meta.name.clone(); note(self, trf!("Saved as \"{name}\". It is at the top of the list of demos.", "\"{name}\"(으)로 저장했습니다. 데모 목록 맨 위에 있습니다."));
                    if c == Cut::Film { let Some(q) = d.players.get(me) else { return }; let shot = match p.back.2 { Cam::Head => Shot::Head, Cam::Body => Shot::Body, Cam::Chase => Shot::Chase, _ => Shot::Eyes }; let kills = d.kills.iter().filter(|x| x.a == me as i32 && x.k >= from && x.k <= to).map(|x| x.k).collect(); let clip = Clip { demo: d.meta.id.clone(), map: d.map.clone(), steam: q.steam.clone(), title: name, from, to, rate: d.rate, kills, shot, ..Default::default() }; let s = self.some_studio(); let i = if s.movie.clips.is_empty() { 0 } else { (s.pick + 1).min(s.movie.clips.len()) }; s.movie.clips.insert(i, clip); s.pick = i; s.touch(); s.save(true); let at = Movie::begins(&s.tables, i); s.go(at); self.enter(); }
                } }
            }
        }
    }

    // ---- frag movies ---------------------------------------------------------------------------

    /// The movie that is being worked on, or the one that was last, or a new one.
    fn some_studio(&mut self) -> &mut Studio {
        if self.studio.is_none() { let (f, m) = self.shelf.films.first().cloned().filter(|x| x.0.exists()).unwrap_or_else(|| Movie::fresh(&self.home)); self.studio = Some(Studio::new(f, m)); }
        self.studio.as_mut().unwrap()
    }
    fn studio(&mut self, d: Do) {
        match d {
            // From the first page a new one; while a demo is open the one that was begun.
            Do::New => {
                if matches!(self.mode, Mode::Shelf) { let (f, m) = Movie::fresh(&self.home); if let Some(s) = &mut self.studio { s.save(true); } let _ = m.write(&f); self.studio = Some(Studio::new(f, m)); self.shelf.films = Movie::list(&self.home); self.note = Some((tr!("A new frag movie was made. Add scenes to it from \"Find highlights\".", "새 프랙무비를 만들었습니다. \"하이라이트 찾기\"에서 장면을 담으세요.").into(), Instant::now())); self.shelf.tab = Tab::Finds; return; }
                self.some_studio(); self.enter();
            }
            Do::Open(f) => { if let Some(s) = &mut self.studio { s.save(true); } match Movie::read(&f) { Ok(m) => { let empty = m.clips.is_empty(); self.studio = Some(Studio::new(f, m)); if empty { self.shelf.tab = Tab::Finds; self.note = Some((tr!("There are no scenes yet. Find highlights and press \"Add\".", "아직 장면이 없습니다. 하이라이트를 찾아 \"담기\"를 누르세요.").into(), Instant::now())); } else { self.enter(); } } Err(e) => self.shelf.note = format!("{e:#}") } }
            Do::Close => { if let Some(s) = &mut self.studio { s.on = false; s.playing = false; s.save(true); } self.sound.music(None); self.sound.pace(1.0); self.shelf.films = Movie::list(&self.home); if let Some(s) = &mut self.stage { s.weather = self.weather; s.focus = None; s.post.look = [0.0; 6]; } if let Mode::Watching(w) = &mut self.mode { w.dirty = true; } }
            Do::Remove(f) => { let _ = std::fs::remove_file(&f); if self.studio.as_ref().is_some_and(|s| s.file == f) { self.studio = None; } self.shelf.films = Movie::list(&self.home); }
            Do::Take(m, only) => self.studio(Do::TakeAll(vec![if let Some(k) = only { let mut m = m; m.moments = Arc::new(vec![m.moments[k].clone()]); m } else { m }])),
            Do::TakeAll(mut l) => { let whole = self.shelf.whole; let mut n: usize = l.iter().map(|m| m.moments.len()).sum(); const MOST: usize = 150;
                // Far too many for one film: only the best of them.
                if n > MOST { let mut s: Vec<f32> = l.iter().flat_map(|m| m.moments.iter().map(|x| x.score)).collect(); s.sort_by(|a, b| b.total_cmp(a)); let least = s[MOST - 1]; for m in &mut l { m.moments = Arc::new(m.moments.iter().filter(|x| x.score >= least).cloned().collect()); } let mut left = MOST; for m in &mut l { let k = m.moments.len().min(left); m.moments = Arc::new(m.moments[..k].to_vec()); left -= k; } l.retain(|m| !m.moments.is_empty()); n = l.iter().map(|m| m.moments.len()).sum(); } let s = self.some_studio(); for m in &l { let rate = m.rate; s.movie.take(m, None, rate, whole); } s.touch(); s.save(true); let name = s.movie.name.clone(); self.note = Some((trf!("{n} scenes were added to \"{name}\". Edit it under Frag movies.", "\"{name}\"에 장면 {n}개를 담았습니다. 프랙무비 탭에서 편집할 수 있습니다."), Instant::now())); self.shelf.films = Movie::list(&self.home); }
            Do::Here => if let Mode::Watching(w) = &self.mode {
                let (d, k, slot) = (w.demo.clone(), w.tick, w.focus); let Some(p) = d.players.get(slot) else { return }; let (from, to) = ((k - d.rate * 3.0).max(d.first), (k + d.rate * 3.0).min(d.last));
                let kills = d.kills.iter().filter(|x| x.a == slot as i32 && x.k >= from && x.k <= to).map(|x| x.k).collect(); let c = Clip { demo: d.meta.id.clone(), map: d.map.clone(), steam: p.steam.clone(), title: p.name.clone(), from, to, rate: d.rate, kills, ..Default::default() };
                if let Some(s) = &mut self.studio { let i = if s.movie.clips.is_empty() { 0 } else { s.pick + 1 }; s.movie.clips.insert(i, c); s.pick = i; s.touch(); let at = Movie::begins(&s.tables, i) + 3.0; s.go(at); }
            },
            Do::PickMusic => { let (tell, got) = channel(); std::thread::spawn(move || { let _ = tell.send(rfd::FileDialog::new().set_title(tr!("Choose music", "음악 고르기")).add_filter(tr!("Music", "음악"), &["mp3", "wav", "flac", "m4a", "ogg", "opus", "aac", "mp4", "webm"]).pick_file()); }); self.tune = Some(got); }
            Do::NoMusic => { if let Some(s) = &mut self.studio { s.movie.music = None; s.touch(); } self.sound.music(None); }
            Do::Export => if let Some(s) = &mut self.studio {
                s.playing = false; s.fly = false; s.done = None; let name: String = s.movie.name.chars().map(|c| if "\\/:*?\"<>|".contains(c) { '_' } else { c }).collect();
                let out = std::env::var_os("DEMOVIEW_FILMS").map_or_else(|| Some(Movie::dir(&self.home).join("영상")).filter(|d| d.is_dir()).unwrap_or_else(|| Movie::dir(&self.home).join("videos")), PathBuf::from); let mut f = out.join(format!("{name}.mp4")); let mut n = 2; while f.exists() { f = out.join(format!("{name} ({n}).mp4")); n += 1; }
                self.sound.silence(); self.sound.music(None);
                let Some(stage) = &mut self.stage else { return };
                match crate::film::Film::new(s.movie.clone(), f, &self.home, &mut stage.programs) { Ok(mut x) => { x.sound.with_rays(s.movie.rays.unwrap_or(self.sound.chosen)); if let (Some(t), Some(_)) = (&s.tune, &s.movie.music) { x.sound.music(Some((t.clip.clone(), s.movie.music_from, s.movie.music_gain))); } s.film = Some(x); s.was = usize::MAX; s.held = None; } Err(e) => s.note = format!("{e:#}") }
            },
            Do::Stop => if let Some(f) = self.studio.as_mut().and_then(|s| s.film.as_mut()) { f.cancel(); },
            Do::Show(f) => { let _ = std::process::Command::new("explorer").arg(format!("/select,{}", f.display())).spawn(); }
        }
    }
    /// Opens the page of the movie. The demo of the scene that is shown gets loaded if another one, or none, is open.
    fn enter(&mut self) {
        let Some(s) = &mut self.studio else { return }; s.on = true; s.playing = false; s.was = usize::MAX;
        if let Mode::Watching(w) = &mut self.mode { w.playing = false; w.dirty = true; w.sky = false; return; }
        let demo = Movie::at(&s.tables, s.at).map(|x| s.movie.clips[x.0].demo.clone()); let meta = demo.and_then(|d| self.shelf.demos.iter().find(|m| m.id == d).cloned());
        match meta { Some(m) => self.play(m, None), None => { s.on = false; self.shelf.note = tr!("The demo used in this frag movie was not found. Check under Folders that the folder with the demo is there.", "이 프랙무비에 쓰인 데모를 찾을 수 없습니다. 폴더 탭에서 데모가 있는 폴더를 확인해 주세요.").into(); } }
    }

    fn film_keys(&mut self, ctx: &egui::Context, dt: f32) {
        let (Some(s), Mode::Watching(w)) = (&mut self.studio, &mut self.mode) else { return }; let mut close = false;
        ctx.input(|i| {
            if i.key_pressed(Key::Space) { s.playing = !s.playing; s.fly = false; }
            if i.key_pressed(Key::Escape) { if s.fly { s.fly = false; } else if w.closet.is_some() { w.closet = None; } else { close = true; } }
            if i.key_pressed(Key::K) { if s.fly { s.set_key(w); } else { w.closet = if w.closet.is_some() { None } else { Some(Default::default()) }; } }
            if i.key_pressed(Key::Delete) && s.pick < s.movie.clips.len() { s.movie.clips.remove(s.pick); s.touch(); }
            let step = 1.0 / s.movie.fps.max(1) as f64; for (k, by) in [(Key::ArrowLeft, -1.0), (Key::ArrowRight, 1.0), (Key::Comma, -step), (Key::Period, step)] { if i.key_pressed(k) { let at = s.at + by; s.playing = false; s.go(at); } }
            if s.fly {
                let down = |a: Key, b: Key| i.key_down(a) as i32 as f32 - i.key_down(b) as i32 as f32; let (go, aside, up, v) = (down(Key::W, Key::S), down(Key::A, Key::D), down(Key::E, Key::Q), if i.modifiers.shift { 16.0 } else { 4.5 } * dt);
                let (a, c) = w.free.yaw.to_radians().sin_cos(); w.free.pos += look_dir(w.free.yaw, w.free.pitch) * go * v + Vec3::new(c * aside, up, -a * aside) * v; w.dirty = true;
            }
        });
        if close && s.film.is_none() { self.studio(Do::Close); }
    }

    /// Draws one moment of a movie, up to the last step. Returns nothing while its demo has to be loaded first.
    fn moment(&mut self, m: &Movie, tables: &[Vec<f64>], at: f64, (w_, h_): (i32, i32), name: &'static str, fly: bool) -> Result<Option<(usize, f64, f32)>> {
        let Some((i, t)) = Movie::at(tables, at) else { return Ok(None) }; let c = &m.clips[i];
        let Mode::Watching(w) = &mut self.mode else { return Ok(None) };
        if c.demo != w.demo.meta.id {
            let meta = self.shelf.demos.iter().find(|d| d.id == c.demo).cloned(); let Some(meta) = meta else { anyhow::bail!(trf!("The demo of the scene \"{}\" was not found.", "\"{}\" 장면의 데모를 찾을 수 없습니다.", c.title)) }; self.play(meta, None); return Ok(None);
        }
        let Some(stage) = self.stage.as_mut() else { return Ok(None) }; let d = w.demo.clone(); let k = c.tick(&tables[i], t); w.tick = k; w.playing = false;
        let aspect = w_ as f32 / h_ as f32;
        // The film has its own way with these; what is set for watching is put back as soon as the picture is drawn.
        let v = m.ways(i, w); let theirs = (std::mem::replace(&mut stage.lean, v.lean), std::mem::replace(&mut stage.xray, v.xray));
        let free = Camera { eye: w.free.pos, dir: look_dir(w.free.yaw, w.free.pitch), fov: crate::stage::vertical(if c.fov > 0.0 { c.fov } else { 90.0 }), aspect, near: 0.05, far: 1200.0, hands: crate::world::HANDS, roll: 0.0 };
        let (camera, slot, eyes) = if fly { (free, c.slot(&d), false) } else { c.camera(&d, stage, k, t, aspect).unwrap_or((free, c.slot(&d), false)) };
        w.focus = slot; self.camera = camera; self.film_eyes = eyes;
        if !fly && c.shot != Shot::Path { w.free.pos = camera.eye; let f = camera.dir; w.free.yaw = f.x.atan2(f.z).to_degrees(); w.free.pitch = (-f.y).asin().to_degrees(); }
        stage.weather = c.weather.unwrap_or(m.weather); let l = &m.look; stage.post.look = [l.contrast, l.colour, l.warm, l.corners, l.grain, (at * 24.0).floor() as f32 % 977.0];
        // The focus follows as time goes by in the film; after a cut it is there at once.
        let kind = match c.shot { _ if fly => Cam::Free, Shot::Eyes => Cam::Eyes, Shot::Head => Cam::Head, Shot::Body => Cam::Body, Shot::Chase | Shot::Around => Cam::Chase, _ => Cam::Free }; let past = at - self.focused.1; if self.focused.0 != i || !(0.0..0.5).contains(&past) { self.focused.2 = None; } self.focused = (i, at, self.focused.2);
        let from = if matches!(kind, Cam::Head | Cam::Body) { stage.seen_from.unwrap_or(camera) } else { camera }; stage.focus_hands = false; stage.actors.whose = v.arms; c.lens.unwrap_or(m.lens).set(stage, &d, k, slot, kind, &from, &mut self.focused.2, past as f32); if let Some(s) = &mut self.studio { s.sharp = stage.focus.map(|f| f.0); }
        stage.actors.whose = v.arms; stage.actors.loose = v.loose; stage.aiming = v.aims; stage.unsteady = v.shake; stage.flip = v.flip; stage.star = v.star; stage.glare_outside = 0.0; stage.in_head = !fly && c.shot == Shot::Head; stage.on_chest = !fly && c.shot == Shot::Body; stage.kick = c.kick.unwrap_or(w.kick); stage.push = c.push.unwrap_or(w.push); stage.third = c.push.filter(|_| !fly && matches!(c.shot, Shot::Chase | Shot::Around)).unwrap_or(w.third);
        // Seconds of the film since a tick: a scene can be slow just where somebody dies.
        let table = &tables[i]; let since = |at: f64| { let u = (at - c.from) / (c.to - c.from).max(1.0) * (table.len().max(1) - 1) as f64; (if u < 0.0 { t + (c.from - at) / c.rate } else { let i = (u as usize).min(table.len() - 1); let next = table[(i + 1).min(table.len() - 1)]; t - (table[i] + (next - table[i]) * u.fract()) }) as f32 };
        stage.mark = (!fly && matches!(c.shot, Shot::Eyes | Shot::Head | Shot::Body | Shot::Chase | Shot::Around)).then(|| crate::marks::Mark::of(&d, slot, k, (m.marks, m.mark_size.unwrap_or(w.mark_size), m.mark_open.unwrap_or(w.mark_open)), &since)).flatten(); let mut scope = stage.draw_view(&d, k, camera, slot, eyes, Pane { name, w: w_, h: h_ });
        // The other side of the fight in a corner.
        self.rival = None; if let (Ok(_), Some(s)) = (&scope, w.opponent().filter(|s| v.rival && !fly && d.sample(k, *s).is_some())) {
            let q = studio::corner(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(w_ as f32, h_ as f32)), m); let (pw, ph) = ((q.width().round() as i32).max(16), (q.height().round() as i32).max(16)); let seen = std::mem::take(&mut stage.actors.seen); let focus = stage.focus.take(); stage.mark = None;
            if let Some((c, _, dead)) = stage.look_through(&d, k, s, Cam::Eyes, Orbit { yaw: 20.0, pitch: 24.0, dist: 2.6 }, pw as f32 / ph as f32) { match stage.draw_view(&d, k, c, s, dead.is_none(), Pane { name: "pip", w: pw, h: ph }) { Ok(x) => self.rival = Some((s, x)), Err(e) => scope = Err(e) } }
            stage.actors.seen = seen; stage.focus = focus;
        }
        (stage.lean, stage.xray) = theirs; Ok(Some((i, t, scope?)))
    }

    /// The page of a movie: moves it on and draws the picture where the page has room for it, or goes on writing the film.
    fn film(&mut self, dt: f32, size: (i32, i32), points: f32) -> Result<()> {
        if let Some(f) = self.tune.as_ref().and_then(|t| t.try_recv().ok()) { self.tune = None; if let (Some(f), Some(s)) = (f, &mut self.studio) { s.movie.music = Some(f); s.movie.music_from = 0.0; s.touch(); } }
        let (dark, writing) = self.studio.as_ref().map_or((false, false), |s| s.film.as_ref().map_or((s.movie.dark(), false), |f| (f.movie.dark(), true)));
        if let Some(g) = &mut self.stage { g.movie = Some(dark); }
        if writing { return self.write_film(size); }
        if let Some(t) = self.stage.as_mut().and_then(|g| g.dress_up(Some(Duration::from_millis(3)))) { self.note = Some((trf!("{t}. It appears in the map when it is done.", "{t}입니다. 끝나면 맵에 나타납니다."), Instant::now())); }
        let full = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(size.0 as f32 / points, size.1 as f32 / points));
        let s = self.studio.as_mut().unwrap(); let r = studio::screen(full, &s.movie); let (w, h) = (((r.width() * points) as i32).max(16), ((r.height() * points) as i32).max(16)); let (x, y) = ((r.left() * points) as i32, size.1 - (r.top() * points) as i32 - h);
        let was = s.at; let started = s.playing && s.held != Some(usize::MAX) && !self.film_on;
        if s.playing { s.at += dt as f64; if s.at >= s.length() { s.at = s.length(); s.playing = false; } }
        let (playing, at, fly, movie, tables) = (s.playing, s.at, s.fly, s.movie.clone(), s.tables.clone());
        if started || (playing && self.film_on && (was - at).abs() > 0.5) { if let Some(t) = &s.tune { self.sound.music(Some((t.clip.clone(), movie.music_from + at, movie.music_gain * self.volume))); } }
        if !playing && self.film_on { self.sound.music(None); self.sound.pace(1.0); } self.film_on = playing;
        unsafe { gl::BindFramebuffer(gl::FRAMEBUFFER, 0); gl::Disable(gl::SCISSOR_TEST); gl::ColorMask(1, 1, 1, 1); gl::ClearColor(0.066, 0.086, 0.078, 1.0); gl::Clear(gl::COLOR_BUFFER_BIT); }
        if movie.clips.is_empty() { return Ok(()); }
        // While it stands still there is nothing to draw: the last picture is still there.
        { let ready = self.dressed.is_none() && self.stage.as_ref().is_some_and(|g| !g.actors.waiting && !g.shots.pending && !g.things.pending); let dressed = self.stage.as_ref().and_then(|g| g.world.as_ref()).is_some_and(|w| w.dressed); let fresh = self.studio.as_ref().is_some_and(|s| s.was == usize::MAX);
          let (dirty, pose) = if let Mode::Watching(q) = &mut self.mode { (std::mem::take(&mut q.dirty), fly.then(|| [q.free.pos.x, q.free.pos.y, q.free.pos.z, q.free.yaw, q.free.pitch])) } else { (true, None) };
          let same = !playing && !dirty && !fresh && self.still.as_ref().is_some_and(|x| x.at == at && x.size == (w, h) && x.fly == pose && x.dressed == dressed && x.movie == movie);
          if same { let n = { let x = self.still.as_mut().unwrap(); if ready && x.n < SETTLED { x.n += 1; } x.n };
              if let (true, Some(melt)) = (n >= SETTLED, self.melt.as_ref().filter(|m| m.now.w == w && m.now.h == h)) { self.scene = true; unsafe { gl::BlitNamedFramebuffer(melt.now.id, 0, 0, 0, w, h, x, y, x + w, y + h, gl::COLOR_BUFFER_BIT, gl::NEAREST); } return Ok(()); } }
          else { let just = !dirty && self.still.as_ref().is_some_and(|x| x.movie == movie && x.fly == pose && (at - x.at).abs() < 0.1); if !playing && !just { if let Some(g) = &mut self.stage { g.look_anew(); } } // it has not only stopped here
            self.still = Some(Still { movie: movie.clone(), at, size: (w, h), fly: pose, dressed, n: 0 }); } }
        if std::env::var_os("DRAWN").is_some() { println!("drawn"); } // for tests
        let Some((i, t, scope)) = (match self.moment(&movie, &tables, at, (w, h), "main", fly) { Ok(x) => x, Err(e) => { if let Some(s) = &mut self.studio { s.note = format!("{e:#}"); s.playing = false; } return Ok(()); } }) else { return Ok(()) };
        self.scene = true; if self.melt.is_none() { self.melt = Some(Melt::new(&mut self.stage.as_mut().unwrap().programs)?); }
        let (stage, melt) = (self.stage.as_mut().unwrap(), self.melt.as_mut().unwrap()); melt.fit(w, h); let s = self.studio.as_mut().unwrap();
        // The last picture of a scene stays for the next one to grow out of.
        if s.was != i { s.held = (playing && s.was != usize::MAX && s.was + 1 == i).then_some(i); if s.held.is_some() { melt.keep(); } if playing { let k = movie.clips[i].tick(&tables[i], t); self.sound.at(k); } s.was = i; s.pick = i; if self.ahead.is_none() { self.tidy = 2; } }
        melt.now.bind(); stage.post.finish(&mut stage.stream, "main", stage.world.as_ref().unwrap(), scope, w as f32 / h as f32, h as f32); in_corner(stage, &movie, self.rival, (w, h));
        if s.held == Some(i) { melt.over(&mut stage.stream, movie.cover(i, t)[2]); }
        unsafe { gl::BlitNamedFramebuffer(melt.now.id, 0, 0, 0, w, h, x, y, x + w, y + h, gl::COLOR_BUFFER_BIT, gl::NEAREST); }
        if let Mode::Watching(q) = &self.mode {
            let (d, k, pace) = (q.demo.clone(), q.tick, movie.clips[i].pace(q.tick)); self.sound.pace(pace.min(1.0) as f32); let (ears, along) = if fly { (false, false) } else { movie.clips[i].shot.hears() }; let there = d.sample(k, q.focus).is_some_and(|o| o.alive);
            self.sound.with_rays(movie.rays.unwrap_or(q.rays)); self.sound.place(&d.map, stage.collision.as_ref()); self.sound.update(&d, k, playing, pace, &self.camera, (ears && there).then_some(q.focus), along.then_some(q.focus), stage.ground.as_ref(), &mut stage.actors, &stage.things); let open = if stage.weather.on { stage.open_sky(self.camera.eye) } else { 0.0 }; if stage.weather.on { self.sound.weather(&self.home); } self.sound.air(&stage.weather.clone(), open, k / d.rate, playing);
        }
        Ok(())
    }

    /// Goes on with the film for a moment: as many pictures as fit, then the window gets its turn.
    fn write_film(&mut self, size: (i32, i32)) -> Result<()> {
        let mut s = self.studio.take().unwrap(); let mut f = s.film.take().unwrap(); let until = Instant::now() + Duration::from_millis(45); let mut bad = None;
        // The best quality draws everything as fine as it gets, as large as the graphics card has room for.
        if let (Some(g), 2) = (&mut self.stage, f.movie.quality) { if g.film.is_none() && g.world.is_some() {
            let (room, [w, h]) = (gfx::free().unwrap_or(4 << 30).saturating_sub(500 << 20) as f32, f.movie.size); let most = if f.movie.look.blur > 0.0 { 1.0 } else { 2.0 }; // several pictures laid over each other are fine enough by themselves
            g.dress_up(None); g.film = Some([2.0f32, 1.5, 1.25].into_iter().find(|s| *s <= most && w as f32 * h as f32 * s * s * 120.0 < room).unwrap_or(1.0)); if let Some(k) = crate::blur::told("FILM_SCALE") { g.film = Some(k); } if std::env::var_os("SCALES").is_some() { println!("film at {:?}", g.film); }
        } }
        // Every map gets its lamps and plants before the first picture of it.
        while !f.drawn() && f.over().is_none() && Instant::now() < until {
            if self.stage.as_mut().is_some_and(|g| g.dress_up(None).is_some()) { std::thread::sleep(Duration::from_millis(10)); break; }
            match self.one_picture(&mut s, &mut f) { Ok(true) => {} Ok(false) => break, Err(e) => { bad = Some(format!("{e:#}")); break; } } }
        if f.drawn() { if let Err(e) = f.close() { bad = Some(format!("{e:#}")); } }
        if let Some(e) = bad { s.note = e; f.cancel(); }
        // The picture that was made last, behind the words about how far it is.
        let [w, h] = f.movie.size.map(|v| v as i32); let k = (size.0 as f32 / w as f32).min(size.1 as f32 / h as f32); let (vw, vh) = ((w as f32 * k) as i32, (h as f32 * k) as i32); let (x, y) = ((size.0 - vw) / 2, (size.1 - vh) / 2);
        unsafe { gl::BindFramebuffer(gl::FRAMEBUFFER, 0); gl::Disable(gl::SCISSOR_TEST); gl::ClearColor(0.0, 0.0, 0.0, 1.0); gl::Clear(gl::COLOR_BUFFER_BIT); gl::BlitNamedFramebuffer(f.one.id, 0, 0, 0, w, h, x, y, x + vw, y + vh, gl::COLOR_BUFFER_BIT, gl::LINEAR); }
        if let Some(r) = f.over() { match r { Ok(()) => { s.done = Some(f.out.clone()); println!("film: {} ({} pictures out of {} moments in {:.1}s, drawn {:?} as large)", f.out.display(), f.n, f.moments, f.took(), self.stage.as_ref().and_then(|g| g.film)); crate::lap("report"); gfx::times(); } Err(e) => s.note = e } s.was = usize::MAX; s.held = None; if let Some(g) = &mut self.stage { g.film = None; } } else { s.film = Some(f); }
        self.studio = Some(s); self.scene = true; if let Mode::Watching(w) = &mut self.mode { w.dirty = true; }
        Ok(())
    }
    /// One picture of the film with its sound. Returns whether it is done: another demo may have to be loaded first.
    fn one_picture(&mut self, s: &mut Studio, f: &mut crate::film::Film) -> Result<bool> {
        let (movie, tables) = (f.movie.clone(), f.tables.clone()); let at = f.n as f64 / movie.fps as f64; let [w, h] = movie.size.map(|v| v as i32);
        // Several moments within the time the shutter is open, for the blur of whatever moves.
        let most = crate::blur::most(movie.look.blur); let open = movie.look.blur as f64 / movie.fps as f64;
        if let Mode::Watching(q) = &self.mode { let demo = &movie.clips[Movie::at(&tables, at).context("no scene")?.0].demo; if *demo == q.demo.meta.id && !f.listen(&q.demo) { std::thread::sleep(Duration::from_millis(4)); return Ok(false); } }
        if self.melt.is_none() { self.melt = Some(Melt::new(&mut self.stage.as_mut().context("no stage")?.programs)?); }
        if f.blur.is_none() { f.blur = Some(crate::blur::Blur::new(&mut self.stage.as_mut().unwrap().programs)?); }
        let mut last = None; let (begin, into) = Movie::at(&tables, at).context("no scene")?;
        // As many of them as the movement needs; right after a cut nothing is known about it yet.
        let some = if let Some(n) = crate::blur::told("FILM_N") { n as usize } else if let (true, true, Mode::Watching(q)) = (most > 1, f.blur.as_ref().unwrap().follows(begin, at), &self.mode) { let c = &movie.clips[begin]; let table = &tables[begin];
            let lens = self.stage.as_ref().unwrap().post.lens_of("film", 1.0); let wide = h as f32 * if lens[0] > 0.0 { 0.5 / lens[0] } else { 0.5 / (self.camera.fov.to_radians() * 0.5).tan() };
            crate::blur::count(most, &q.demo, q.focus, (c.tick(table, into), c.tick(table, into + open)), &self.camera, wide, h as f32, matches!(c.shot, Shot::Head | Shot::Body | Shot::Eyes | Shot::Rival)) } else { most };
        if crate::blur::told("FILM_TELL").is_some() { println!("picture {} {some}", f.n); } f.moments += some as u64; let stage = self.stage.as_mut().unwrap(); stage.post.calm = (most > 1).then_some((1.0 / (most as f32).sqrt(), (at * 24.0).floor() as f32 % 977.0));
        for j in 0..some {
            { let g = self.stage.as_mut().unwrap(); g.within = (some > 1).then(|| crate::blur::within(j)); g.post.many = if some > 1 { [j as f32 * 4.5848, (some as f32 * 0.5).clamp(1.0, crate::blur::told("FILM_LESS").unwrap_or(4.0))] } else { [0.0, 1.0] }; }
            let u = at + if some > 1 { open * ((j as f64 + 0.5) / some as f64) } else { 0.0 }; let u = if Movie::at(&tables, u).is_some_and(|x| x.0 != begin) { at } else { u };
            let Some((i, t, scope)) = self.moment(&movie, &tables, u, (w, h), "film", false)? else { self.stage.as_mut().map(|s| (s.within, s.post.calm, s.post.many) = (None, None, [0.0, 1.0])); return Ok(false) };
            if s.was != i { s.held = (s.was != usize::MAX && s.was + 1 == i).then_some(i); if s.held.is_some() { unsafe { gl::CopyImageSubData(f.one.color, gl::TEXTURE_2D, 0, 0, 0, 0, f.held.color, gl::TEXTURE_2D, 0, 0, 0, 0, w, h, 1); } } s.was = i; let k = movie.clips[i].tick(&tables[i], t); f.sound.at(k); self.read_ahead_film(f); }
            crate::lap("moment"); let stage_ = self.stage.as_mut().unwrap(); f.one.bind(); stage_.post.finish(&mut stage_.stream, "film", stage_.world.as_ref().unwrap(), scope, w as f32 / h as f32, h as f32); let c = stage_.seen_from.unwrap_or(self.camera); let (lens, depth) = (stage_.post.lens_of("film", w as f32 / h as f32), stage_.post.scene("film").depth);
            let filled = some > 1 && crate::blur::told("FILM_FILL") != Some(0.0) && f.blur.as_mut().unwrap().fill(&mut stage_.stream, (i, u, open / some as f64), &c, lens, f.one.color, depth, &f.mid); let done = if filled { &f.mid } else { &f.one };
            done.bind(); in_corner(stage_, &movie, self.rival, (w, h));
            if some > 1 { self.melt.as_ref().unwrap().add(&mut stage_.stream, &f.sum, done.color, 1.0 / some as f32, j == 0); }
            if last.is_none() { last = Some((i, t)); } gfx::mark("laid over"); crate::lap("laid over"); stage_.stream.next(); crate::lap("stream"); stage_.pump(None); crate::lap("pump");
        }
        let noise = { let g = self.stage.as_mut().unwrap(); let n = g.post.noise("film"); g.within = None; g.post.calm = None; g.post.many = [0.0, 1.0]; n }; let (i, t) = if some > 1 { (begin, into) } else { last.unwrap() }; let (stage, melt) = (self.stage.as_mut().unwrap(), self.melt.as_ref().unwrap());
        if some > 1 { f.blur.as_ref().unwrap().done(&mut stage.stream, f.sum.color, &f.one, noise); }
        if s.held == Some(i) { let k = movie.cover(i, t)[2]; if k > 0.0 { melt.put(&mut stage.stream, &f.one, f.held.color, k); } }
        // Words, kills and crosshair with a set of tools of their own: they are as large as the film, not as the window.
        if self.second.is_none() {
            let display = self.screen.as_ref().unwrap().context.display(); let glow = Arc::new(unsafe { egui_glow::glow::Context::from_loader_function(|n| display.get_proc_address(&std::ffi::CString::new(n).unwrap()) as *const _) });
            let ctx = egui::Context::default(); ctx.set_fonts(ui::fonts()); ui::style(&ctx); self.second = Some((ctx, egui_glow::Painter::new(glow, "", None, false).map_err(|e| anyhow!("{e}"))?));
        }
        let (ctx, painter) = self.second.as_mut().unwrap(); let r = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(w as f32, h as f32));
        if let Mode::Watching(q) = &self.mode {
            let input = egui::RawInput { screen_rect: Some(r), time: Some(at), ..Default::default() }; let (eyes, rival) = (self.film_eyes, self.rival.map(|r| r.0));
            let mut out = ctx.run_ui(input, |ui| studio::overlay(ui.painter(), r, &movie, i, t, &tables[i], q, (eyes, rival), false)); let shapes = ctx.tessellate(out.shapes, 1.0);
            f.one.bind(); unsafe { gl::Disable(gl::DEPTH_TEST); gl::BindVertexArray(0); gl::ColorMask(1, 1, 1, 1); } painter.paint_and_update_textures([w as u32, h as u32], 1.0, &shapes, &mut out.textures_delta); unsafe { gl::Disable(gl::SCISSOR_TEST); gl::Disable(gl::BLEND); }
            let (d, k, pace) = (q.demo.clone(), movie.clips[i].tick(&tables[i], t), movie.clips[i].pace(q.tick)); let stage = self.stage.as_mut().unwrap(); f.sound.pace(pace.min(1.0) as f32);
            f.sound.place(&d.map, stage.collision.as_ref()); let (ears, along) = movie.clips[i].shot.hears(); let there = d.sample(k, q.focus).is_some_and(|o| o.alive); f.sound.update(&d, k, true, pace.min(2.0), &self.camera, (ears && there).then_some(q.focus), along.then_some(q.focus), stage.ground.as_ref(), &mut stage.actors, &stage.things); let open = if stage.weather.on { stage.open_sky(self.camera.eye) } else { 0.0 }; f.sound.air(&stage.weather.clone(), open, k / d.rate, true);
        }
        // `FILM_KEEP=<folder>,<number>,...` keeps some of the pictures as they are, for tests.
        if let Ok(l) = std::env::var("FILM_KEEP") { let mut l = l.split(','); let to = l.next().unwrap_or(""); if l.any(|n| n.parse() == Ok(f.n)) { crate::save(&f.one, &format!("{to}/{:04}.png", f.n))?; } }
        f.hear()?; f.pass(&mut self.stage.as_mut().unwrap().stream)?; Ok(true)
    }
    fn read_ahead_film(&mut self, f: &crate::film::Film) {
        let Mode::Watching(w) = &self.mode else { return }; let i = Movie::at(&f.tables, f.n as f64 / f.movie.fps as f64).map_or(0, |x| x.0);
        let Some(next) = f.movie.clips.iter().skip(i + 1).find(|c| c.demo != w.demo.meta.id).and_then(|c| self.shelf.demos.iter().find(|d| d.id == c.demo).cloned()) else { return };
        if self.ahead.as_ref().is_some_and(|a| a.id == next.id) { return; } let (got, progress) = read(&self.home, next.clone()); self.ahead = Some(Ahead { id: next.id.clone(), got, progress, demo: None, at: 0, work: self.needs(&next.map), ready: false, placed: false, tries: 0 });
    }

    fn radar(&self) -> Option<Radar> { let world = self.stage.as_ref()?.world.as_ref()?; radar_of(self.egui.as_ref()?.0.egui_ctx(), &self.home.join("cache/maps").join(&world.name), &world.info) }

    /// Moves the demo on and draws it, if anything in it has moved.
    fn show(&mut self, dt: f32, size: (i32, i32), points: f32) -> Result<()> {
        if self.studio.as_ref().is_some_and(|s| s.on) && matches!(self.mode, Mode::Watching(_)) { return self.film(dt, size, points); } self.still = None; if let Some(g) = &mut self.stage { g.movie = None; }
        let (Mode::Watching(w), Some(stage)) = (&mut self.mode, self.stage.as_mut()) else { return Ok(()) };
        if let Some(y) = &mut self.play { y.hand(); let y = &mut y.s;
            if let (Some(walls), Some(demo)) = (&stage.collision, Rc::get_mut(&mut w.demo)) { let a = &stage.actors; let m = y.moves.clone(); y.run(dt.min(0.1), demo, &crate::play::Way { walls, more: m.as_deref() }, &|s| a.joints(s)); if std::mem::take(&mut y.put_out) { stage.fire.clear(); } }
            w.tick = y.shown(); w.playing = !y.paused; w.dirty = true; stage.looks = Some((y.me, y.look.0, y.look.1)); stage.aimed = (0..y.men.len()).filter(|s| *s != y.me && y.men[*s].alive).collect();
        }
        let d = w.demo.clone();
        let mut next = None;
        if w.playing && self.play.is_none() {
            w.tick = (w.tick + dt as f64 * w.speed * d.rate).min(d.last);
            if let (Some(a), Some(b)) = w.again { if w.tick >= b { w.tick = a; } }
            // Moves on when the end of a cut is reached.
            if let Some(r) = w.reel.as_mut().filter(|r| !r.loose) {
                let m = r.moment().clone();
                if w.tick >= m.parts[r.part][1] || w.tick >= d.last - 1.0 {
                    if r.part + 1 < m.parts.len() { r.part += 1; w.cut(); } else if r.i + 1 < r.tape[r.d].moments.len() { let i = r.i + 1; w.go(i); } else { r.loose = true; if r.d + 1 < r.tape.len() { next = Some(Act::Roll(r.tape.clone(), r.d + 1, 0)); } else { w.playing = false; } }
                }
            }
            if w.tick >= d.last && w.reel.is_none() { w.playing = false; }
            w.dirty = true;
        }
        if let Some(a) = next { self.act(a); return Ok(()); }
        if stage.actors.waiting || stage.shots.pending { w.dirty = true; }
        let aspect = size.0 as f32 / size.1 as f32;
        let mut seen = None;
        if w.cam != Cam::Free {
            if let Some((c, o, dead)) = stage.look_through(&d, w.tick, w.focus, w.cam, w.orbit, aspect) {
                // On to somebody who lives, team mates first.
                if dead.is_some_and(|k| w.playing && w.reel.is_none() && w.tick - k > d.rate * 2.5) { let mut l = ui::players(&d, w.tick); l.retain(|p| p.1.alive); l.sort_by_key(|p| p.1.team != o.team); if let Some(p) = l.first() { w.focus = p.0; w.dirty = true; } }
                seen = Some((c, dead.is_none()));
            }
        }
        let (camera, alive) = seen.unwrap_or((Camera { eye: w.free.pos, dir: look_dir(w.free.yaw, w.free.pitch), fov: 73.74, aspect, near: 0.05, far: 1200.0, hands: crate::world::HANDS, roll: 0.0 }, true));
        self.camera = camera;
        let pov = w.cam == Cam::Eyes && alive && seen.is_some();
        let rival = if w.rival && w.cam != Cam::Free { w.opponent().filter(|s| d.sample(w.tick, *s).is_some()) } else { None };
        let full = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(size.0 as f32 / points, size.1 as f32 / points));
        let small = ui::pip(full); let corner = [small.left(), full.height() - small.bottom(), small.width(), small.height()].map(|v| (v * points).round() as i32);
        stage.adapt(size.0, size.1); { let was = stage.world.as_ref().is_some_and(|w| w.dressed); let words = stage.dress_up(Some(Duration::from_millis(3))); if stage.world.as_ref().is_some_and(|w| w.dressed) != was { w.dirty = true; } if let Some(t) = words { self.note = Some((trf!("{t}. It appears in the map when it is done.", "{t}입니다. 끝나면 맵에 나타납니다."), Instant::now())); } }
        if w.dirty || rival != self.rival.map(|r| r.0) || !self.scene {
            w.dirty = false; self.scene = true;
            stage.glare_outside = if w.cam == Cam::Free { 0.0 } else { crate::stage::OUTSIDE };
            let worn = w.cam == Cam::Body && seen.is_some(); let head = w.cam == Cam::Head && seen.is_some() || worn; stage.in_head = head && !worn; stage.on_chest = worn; stage.kick = w.kick; stage.push = w.push; stage.third = w.third; stage.actors.whose = w.arms; stage.actors.loose = w.loose; stage.aiming = w.aims; stage.unsteady = w.shake; stage.flip = w.flip; stage.star = w.star;
            // The focus moves on while the picture stands still, too.
            if w.lens.set(stage, &d, w.tick, w.focus, w.cam, &if head { stage.seen_from.unwrap_or(camera) } else { camera }, &mut w.sharp, dt) { w.dirty = true; } w.shown = stage.focus.map(|f| f.0);
            let (tick, slow) = (w.tick, w.speed.min(1.0) as f32); let since = |k: f64| ((tick - k) / d.rate) as f32 / slow.max(0.01); let told = |s: usize| if w.cam == Cam::Free { None } else { crate::marks::Mark::of(&d, s, tick, (w.marks, w.mark_size, w.mark_open), &since) };
            stage.mark = told(w.focus);
            self.scope = stage.draw_view(&d, w.tick, camera, w.focus, pov, Pane { name: "main", w: size.0, h: size.1 })?;
            self.sound.with_rays(w.rays); self.sound.place(&d.map, stage.collision.as_ref()); let camera = stage.seen_from.unwrap_or(camera); self.camera = camera; self.sound.update(&d, w.tick, w.playing, w.speed, &camera, (pov || head && alive).then_some(w.focus), (w.cam != Cam::Free).then_some(w.focus), stage.ground.as_ref(), &mut stage.actors, &stage.things); let open = if self.weather.on { stage.open_sky(camera.eye) } else { 0.0 }; self.sound.air(&self.weather, open, w.tick / d.rate, w.playing); crate::lap("sound");
            let tags = std::mem::take(&mut stage.actors.seen);
            self.rival = None; stage.focus = None; // the small picture is sharp all over
            if let Some(s) = rival { if let Some((c, _, dead)) = stage.look_through(&d, w.tick, s, Cam::Eyes, Orbit { yaw: 20.0, pitch: 24.0, dist: 2.6 }, corner[2] as f32 / corner[3] as f32) { stage.mark = told(s); let scope = stage.draw_view(&d, w.tick, c, s, dead.is_none(), Pane { name: "pip", w: corner[2], h: corner[3] })?; self.rival = Some((s, scope)); } }
            stage.actors.seen = tags;
        }
        // The last picture stands until something moves; only the last step, from light to screen, is done every time.
        let Some(world) = &stage.world else { return Ok(()) };
        unsafe { gl::BindFramebuffer(gl::FRAMEBUFFER, 0); gl::Viewport(0, 0, size.0, size.1); }
        stage.post.finish(&mut stage.stream, "main", world, self.scope, aspect, size.1 as f32);
        if let Some((_, scope)) = self.rival { unsafe { gl::Viewport(corner[0], corner[1], corner[2], corner[3]); } stage.post.finish(&mut stage.stream, "pip", world, scope, corner[2] as f32 / corner[3] as f32, corner[3] as f32); unsafe { gl::Viewport(0, 0, size.0, size.1); } }
        Ok(())
    }

    fn keys(&mut self, dt: f32) {
        let Some((state, _)) = &self.egui else { return };
        let ctx = state.egui_ctx().clone();
        if ctx.egui_wants_keyboard_input() { return; }
        if self.studio.as_ref().is_some_and(|s| s.on) { self.film_keys(&ctx, dt); return; } if self.play.is_some() { return; }
        let mut acts = vec![];
        let eye = self.camera.eye;
        let Mode::Watching(w) = &mut self.mode else { return };
        let rate = w.demo.rate;
        ctx.input(|i| {
            if i.modifiers.ctrl || i.modifiers.command { return; }
            let long = if i.modifiers.shift { 1.0 } else { 5.0 };
            for (k, a) in [(Key::Space, Act::Toggle), (Key::ArrowLeft, Act::Seek(w.tick - rate * long)), (Key::ArrowRight, Act::Seek(w.tick + rate * long)), (Key::N, Act::Round(1)), (Key::P, Act::Round(-1)), (Key::V, Act::Cam(Cam::Eyes)), (Key::B, Act::Cam(Cam::Head)), (Key::J, Act::Cam(Cam::Body)), (Key::C, Act::Cam(Cam::Chase)), (Key::F, Act::Cam(Cam::Free)), (Key::X, Act::Xray), (Key::G, Act::Quality(QUALITIES[(w.quality as usize + 1) % QUALITIES.len()].0)), (Key::OpenBracket, Act::Step(-1)), (Key::CloseBracket, Act::Step(1)), (Key::Escape, Act::Back)] { if i.key_pressed(k) { acts.push(a); } }
            for (k, by) in [(Key::Comma, -1.0), (Key::Period, 1.0)] { if i.key_pressed(k) { w.playing = false; acts.push(Act::Seek(w.tick.floor() + by)); } }
            if i.key_pressed(Key::R) { w.rival = !w.rival; w.dirty = true; }
            if i.key_pressed(Key::H) { w.bare = !w.bare; } if i.key_pressed(Key::Z) && w.cam == Cam::Body { w.aims = w.aims.next(); w.dirty = true; }
            if i.key_pressed(Key::T) { w.sky = !w.sky; } if i.key_pressed(Key::Y) { acts.push(Act::Rays(!w.rays)); } if i.key_pressed(Key::K) { acts.push(Act::Closet); } if i.key_pressed(Key::O) { w.lenses = !w.lenses; } if i.key_pressed(Key::U) { w.kicks = !w.kicks; } if i.key_pressed(Key::L) { acts.push(Act::Lean(!w.lean)); }
            if i.key_pressed(Key::M) { acts.push(Act::Studio(Do::New)); }
            // From here, up to there, and no more.
            if i.key_pressed(Key::I) { w.again = match w.again { (None, _) => (Some(w.tick), None), (Some(a), None) if (w.tick - a).abs() > rate * 0.2 => (Some(a.min(w.tick)), Some(a.max(w.tick))), _ => (None, None) }; if w.again.1.is_some() { w.playing = true; } w.dirty = true; }
            if i.key_pressed(Key::Enter) { w.goto = Some(String::new()); }
            for (n, k) in [Key::Num1, Key::Num2, Key::Num3, Key::Num4, Key::Num5, Key::Num6, Key::Num7, Key::Num8, Key::Num9, Key::Num0].into_iter().enumerate() { if i.key_pressed(k) { if let Some(s) = w.order.get(n) { acts.push(Act::Follow(*s)); } } }
            if w.cam == Cam::Free {
                let down = |a: Key, b: Key| i.key_down(a) as i32 as f32 - i.key_down(b) as i32 as f32;
                let (go, aside, up, v) = (down(Key::W, Key::S), down(Key::A, Key::D), down(Key::E, Key::Q), if i.modifiers.shift { 22.0 } else { 8.0 } * dt);
                if go != 0.0 || aside != 0.0 || up != 0.0 { let (s, c) = w.free.yaw.to_radians().sin_cos(); w.free.pos += look_dir(w.free.yaw, w.free.pitch) * go * v + Vec3::new(c * aside, up, -s * aside) * v; w.dirty = true; }
            }
        });
        let _ = eye;
        for a in acts { self.act(a); }
    }

    /// For checks: `--script "watch;wait 60;click 500,300;key C;grab picture.png;quit"` does what a user would. Returns whether to end.
    fn scripted(script: &mut std::collections::VecDeque<String>, stats: &str, mode: &Mode, (state, _): &mut (egui_winit::State, egui_glow::Painter), size: (i32, i32), points: f32) -> Result<bool> {
        let Some(step) = script.pop_front() else { return Ok(false) };
        let (what, with) = step.split_once(' ').unwrap_or((&step, ""));
        let events = &mut state.egui_input_mut().events;
        let at = || { let (x, y) = with.split_once(',').unwrap_or(("0", "0")); egui::pos2(x.parse().unwrap_or(0.0), y.parse().unwrap_or(0.0)) / points };
        let none = egui::Modifiers::NONE;
        match what {
            "watch" if !matches!(mode, Mode::Watching(_)) => script.push_front(step),
            "shelf" if !matches!(mode, Mode::Shelf) => script.push_front(step),
            "end" if !matches!(mode, Mode::Watching(w) if !w.playing) => script.push_front(step),
            "until" => script.push_front(step), // see below, where the demo is
            "wait" => { let n: i32 = with.parse().unwrap_or(1); if n > 1 { script.push_front(format!("wait {}", n - 1)); } }
            "move" => events.push(egui::Event::PointerMoved(at())),
            "click" => { events.push(egui::Event::PointerMoved(at())); script.push_front(format!("up {with}")); script.push_front(format!("down {with}")); }
            "right" => for pressed in [true, false] { events.push(egui::Event::PointerMoved(at())); events.push(egui::Event::PointerButton { pos: at(), button: egui::PointerButton::Secondary, pressed, modifiers: none }); },
            "down" | "up" => events.push(egui::Event::PointerButton { pos: at(), button: egui::PointerButton::Primary, pressed: what == "down", modifiers: none }),
            "wheel" => events.push(egui::Event::MouseWheel { unit: egui::MouseWheelUnit::Line, source: egui::MouseWheelSource::Wheel, delta: egui::vec2(0.0, with.parse().unwrap_or(0.0)), phase: egui::TouchPhase::Move, modifiers: none }),
            "text" => events.push(egui::Event::Text(with.into())),
            "key" | "hold" => if let Some(key) = Key::from_name(with) { events.push(egui::Event::Key { key, physical_key: None, pressed: true, repeat: false, modifiers: none }); if what == "key" { events.push(egui::Event::Key { key, physical_key: None, pressed: false, repeat: false, modifiers: none }); } },
            "grab" => crate::grab(size, with)?,
            "say" => if let Mode::Watching(w) = mode { println!("{with} {} tick {:.0} focus {} demo {} {}", stats, w.tick, w.focus, w.demo.meta.id, w.reel.as_ref().map_or(String::new(), |r| format!("reel {}/{}", r.d, r.i))); } else { println!("{with} not watching"); },
            "quit" => return Ok(true),
            _ => {}
        }
        Ok(false)
    }

    /// Takes less memory while the computer has little of it left, and says so.
    fn relieve(&mut self) {
        use crate::short; self.saving = self.saving.wrapping_add(1); let refused = short::refused(); if !refused && self.saving % 20 != 0 { return; }
        let left = short::left(); if !refused && left > short::LOW { short::settle(true); return; }
        let some = self.stage.as_mut().is_some_and(|s| s.relieve(refused || left < short::LAST)); if std::env::var_os("HELD").is_some() { eprintln!("  {} MB left, refused {refused}: made room {some}, now {} MB", left >> 20, short::left() >> 20); }
        short::settle(some); if let (true, Mode::Watching(w)) = (some, &mut self.mode) { w.dirty = true; self.note = Some((tr!("The computer is short of memory, so the picture quality was lowered. It comes back when you close other programs.", "컴퓨터의 메모리가 부족해 화질을 낮췄습니다. 다른 프로그램을 닫으면 원래대로 돌아옵니다.").into(), Instant::now())); }
    }

    /// Notes how the demo is being watched, and writes it down once it has stayed the same for a moment, or at once.
    fn remember(&mut self, at_once: bool) {
        if let (Mode::Watching(w), false) = (&self.mode, self.studio.as_ref().is_some_and(|s| s.on)) {
            let now = Habit { cam: w.cam, orbit: [w.orbit.yaw, w.orbit.pitch, w.orbit.dist], rival: w.rival, bare: w.bare, xray: self.stage.as_ref().map_or(self.habit.xray, |s| s.xray), kick: w.kick, push: w.push, third: w.third, press: w.press, arms: w.arms, loose: w.loose, aims: w.aims, shake: w.shake, flip: w.flip, star: w.star, marks: w.marks, mark_size: w.mark_size, mark_open: w.mark_open };
            if now != self.habit { self.habit = now; self.unsaved = Some(Instant::now()); }
        }
        if self.unsaved.is_some_and(|t| at_once || t.elapsed() > Duration::from_millis(700)) { self.habit.write(&self.home); self.unsaved = None; }
    }

    fn frame(&mut self, events: &ActiveEventLoop) -> Result<()> {
        let size = { let s = self.screen.as_ref().unwrap().window.inner_size(); (s.width as i32, s.height as i32) };
        if size.0 < 8 || size.1 < 8 { events.set_control_flow(ControlFlow::WaitUntil(Instant::now() + Duration::from_millis(200))); return Ok(()); }
        let dt = self.last.elapsed().as_secs_f32().min(0.1); self.last = Instant::now();
        let start = Instant::now();
        self.relieve(); self.listed(); self.remember(false);
        if let Some((w, d)) = self.wanted.as_ref().and_then(|(w, p)| Some((*w, p.try_recv().ok()?))) { self.wanted = None; if d.is_some() { self.folder(w, d); } }
        self.look();
        if let Some(f) = self.picked.as_ref().and_then(|p| p.try_recv().ok()) { self.picked = None; if let Some(f) = f { self.open_file(f); } }
        if let Mode::Preparing(w) = &self.mode { match w.result() {
            Some(Ok(())) if self.stage.is_none() => { self.mode = Mode::Shelf; self.sound.learn(); match Stage::new(&self.home) { Ok(s) => self.stage = Some(s), Err(e) => self.shelf.note = format!("{e:#}") } if let Some(s) = &mut self.stage { s.weather = self.weather; s.quality = self.quality; } if self.weather.on { self.sound.weather(&self.home); } self.listed(); }
            Some(Ok(())) => self.mode = Mode::Shelf, Some(Err(e)) => { self.shelf.note = e; self.mode = Mode::Shelf; } None => {}
        } }
        let page = self.load();
        if self.tidy > 0 && matches!(self.mode, Mode::Watching(_)) {
            self.tidy -= 1;
            let demo = if let Mode::Watching(w) = &self.mode { Some(w.demo.clone()) } else { None };
            if self.tidy == 5 { if let (Some(d), Some(s)) = (&demo, &mut self.stage) { s.actors.only(Some(d)); } }
            if self.tidy == 3 { if let Some(d) = &demo { self.sound.preload(d); } }
            if self.tidy == 0 { self.read_ahead(); }
        }
        gfx::empty(6);
        // Pictures of the map that had to come small get their full size, one at a time, once nothing else is on its way.
        if let (Mode::Watching(_), Some(s)) = (&self.mode, &mut self.stage) { if s.world.as_ref().is_some_and(|w| w.short_anywhere()) {
            self.sharp = self.sharp.wrapping_add(1);
            if self.sharp % 24 == 0 { self.room = gfx::free().unwrap_or(0); }
            let before = self.room;
            if self.room > 0 && !s.busy() { if let Some(w) = &mut s.world { let n = w.sharpen(self.room); if n { self.room = before.saturating_sub(6 << 20); } } }
            if self.sharp == 1500 { self.note = Some((tr!("There is too little graphics memory, so some textures of the map are shown smaller. They come back when you close other programs.", "그래픽 메모리가 부족해 맵 텍스처 일부를 작은 크기로 보여줍니다. 다른 프로그램을 닫으면 원래대로 돌아옵니다.").into(), Instant::now())); }
        } else { if self.sharp > 0 && self.args.iter().any(|a| a == "--times") { println!("all pictures of the map sharp after {} pictures", self.sharp); } self.sharp = 0; } }
        // The next demo of a reel gets ready in small steps.
        let paged = matches!(self.mode, Mode::Shelf) && self.shelf.board.is_some();
        if let (true, Some(a), Some(s)) = (paged || matches!(self.mode, Mode::Watching(_)), &mut self.ahead, &mut self.stage) {
            if a.demo.is_none() { match a.got.try_recv() { Ok(Ok(d)) => { self.sound.also(&d); crate::things::Things::ahead(&self.home, &d); a.demo = Some(Rc::new(d)); } Ok(Err(e)) => if let (true, Some(b)) = (paged, &mut self.shelf.board) { b.failed = Some(format!("{e:#}")); }, _ => {} } }
            if let (true, Some(b)) = (paged, &mut self.shelf.board) { b.rounds = a.progress.rounds.load(Ordering::Relaxed) as usize; if let (None, Some(d)) = (&b.sum, &a.demo) { b.sum = Some(crate::board::Sum::new(d)); } }
            if let Some(d) = &a.demo {
                a.ready = s.actors.ahead(d, &mut a.at, &mut s.programs, Instant::now() + Duration::from_micros(700));
                // The map after this one goes to the graphics card in between as well.
                let settled = s.world.as_ref().is_none_or(|w| !w.short_anywhere()) || self.sharp > 900; // this map gets the room first
if !a.placed && settled && gfx::clean() && matches!(a.work.result(), Some(Ok(()))) {
                    // Without enough room it is tried again now and then: what the last map took is given back little by little.
                    if a.tries % 60 == 0 { a.placed = s.prepare(&d.map); if !a.placed && a.tries == 0 { s.fetch(&d.map); } }
                    a.tries += 1;
                }
                s.step(Duration::from_micros(1200));
            }
        }
        // A demo that is ready takes a few hundredths of a second: the last picture stays for so long, instead of a page that only flashes up.
        if matches!(&self.mode, Mode::Loading(l) if l.failed.is_none() && l.work.result().is_some()) && self.scene && self.change.as_ref().is_some_and(|c| c.0.elapsed().as_millis() < 400) { self.counted.0 = Instant::now(); events.set_control_flow(ControlFlow::Poll); self.screen.as_ref().unwrap().window.request_redraw(); return Ok(()); }
        self.keys(dt);
        let points = self.screen.as_ref().unwrap().window.scale_factor() as f32;
        if let Some(s) = &mut self.stage { s.stream.next(); if let Mode::Watching(w) = &mut self.mode {
            // While the demo stands still, what has arrived shows only if the picture is drawn again.
            if s.pump(Some(Instant::now() + Duration::from_millis(2))) { w.dirty = true; }
            if let Some(t) = self.dressed { w.dirty |= t.elapsed().as_millis() < 1500; if t.elapsed().as_secs_f32() > 4.0 && s.actors.skins_idle() { self.dressed = None; s.actors.only(Some(&w.demo)); w.dirty = true; } } // what was tried on and put back takes room
            if let (true, Some((_, painter))) = (w.closet.is_some(), &mut self.egui) { if let Err(e) = self.icons.work(&s.actors.store, &mut s.programs, painter) { eprintln!("{e:#}"); } }
        } }
        crate::lap("before"); self.show(dt, size, points)?; crate::lap("show rest");
        let mut acts = vec![];
        let (screen, egui) = (self.screen.as_ref().unwrap(), self.egui.as_mut().unwrap());
        self.shelf.search();
        if self.saved.is_some_and(|t| t.elapsed().as_millis() > 700) { self.saved = None; self.weather.write(&self.home); }
        if self.note.as_ref().is_some_and(|n| n.1.elapsed().as_secs() > 6) { self.note = None; }
        let kits = self.stage.as_ref().map(|s| s.actors.store.assets.clone()); let assets = kits.clone();
        let skin = move |k: i32| kits.as_ref().and_then(|a| a.index.kits.get(&k)).map_or(String::new(), |k| k.label.to_string());
        let extras = Extras { camera: self.camera, seen: self.stage.as_ref().map_or(&[], |s| &s.actors.seen), rival: self.rival.map(|r| r.0), aim: self.stage.as_ref().and_then(|s| s.aim), stats: self.stats.clone(), xray: self.stage.as_ref().is_some_and(|s| s.xray), skin: &skin, shop: assets.as_ref().map(|a| crate::wardrobe::Shop { index: &a.index, icons: &self.icons }) };
        let (mode, shelf, note, dropping, studio, film_eyes, play) = (&mut self.mode, &mut self.shelf, &self.note, self.dropping, &mut self.studio, self.film_eyes, &self.play);
        let delay = App::paint(screen, egui, &mut |ui| {
            match mode {
                Mode::Preparing(w) => { let t = w.text.lock().unwrap().clone(); ui::wait(ui, &Wait { which: "", text: tr!("Preparing the models of players and weapons", "선수와 무기 모델을 준비하는 중"), note: if t.is_empty() { tr!("This is done only once.", "처음 한 번만 하는 일입니다.") } else { &t }, share: None, skip: false, out: false }, &mut acts); }
                Mode::Shelf => ui::shelf(ui, shelf, &mut acts),
                Mode::Loading(l) => {
                    let which = l.show.as_ref().filter(|s| s.0.len() > 1).map_or(String::new(), |(t, d, _)| trf!("Highlights {} / {}", "이어 보기 {} / {}", d + 1, t.len()));
                    let (text, note, share) = page.clone().unwrap_or((tr!("Opening the demo", "데모를 여는 중").into(), l.meta.name.clone(), None));
                    ui::wait(ui, &Wait { which: &which, text: &text, note: &note, share, skip: l.show.as_ref().is_some_and(|(t, d, _)| d + 1 < t.len()), out: true }, &mut acts);
                }
                Mode::Watching(w) => match studio.as_mut().filter(|s| s.on) {
                    Some(s) => {
                        let r = studio::screen(ui.max_rect(), &s.movie); let p = ui.painter().with_clip_rect(r);
                        if let (Some((i, t)), None) = (Movie::at(&s.tables, s.at), &s.film) { if s.movie.clips[i].demo == w.demo.meta.id { studio::overlay(&p, r, &s.movie, i, t, &s.tables[i], w, (film_eyes, extras.rival), s.fly); } }
                        studio::page(ui, s, w, &mut acts); let full = ui.max_rect();
                        if let Some(shop) = extras.shop.as_ref().filter(|_| w.closet.is_some() && s.film.is_none()) { crate::wardrobe::page(ui, full, full.bottom() - 224.0, w, shop, true, &mut acts); }
                    }
                    None => match play { Some(y) => crate::play::page(ui, w, y, &mut acts), None => ui::hud(ui, w, &extras, &mut acts) },
                },
            }
            if let Some(n) = note { ui::note(ui, &n.0); }
            if dropping { ui::drop_here(ui); }
        });
        crate::lap("interface"); let cpu = start.elapsed().as_secs_f32() * 1000.0;
        // `reel <map> <demos>`: the best moment of each of so many demos that have been read before, one after the other.
        if let (Some(r), Mode::Shelf, Some(h)) = (self.script.front().and_then(|s| s.strip_prefix("reel ")), &self.mode, &self.shelf.highlights) { if h.done.load(Ordering::Relaxed) + h.failed.load(Ordering::Relaxed) >= self.shelf.demos.len() && self.stage.is_some() {
            let (map, n) = r.split_once(' ').unwrap_or((r, "8"));
            let tape: Vec<Match> = h.search(&self.shelf.demos, &Query { map: map.into(), ..Default::default() }).0.into_iter().filter(|m| library::parsed(&self.home, &m.meta.id).is_some()).take(n.parse().unwrap_or(8)).map(|mut m| { let best = m.moments.iter().max_by(|a, b| a.score.total_cmp(&b.score)).cloned().unwrap(); m.moments = std::sync::Arc::new(vec![best]); m }).collect();
            println!("reel over {} demos", tape.len()); acts.push(Act::Roll(tape, 0, 0)); self.script.pop_front();
        } else { self.script.push_front("wait 2".into()); } }
        // `drop <path>` lets go of a file or a folder over the window, `keep <folder>` chooses where parsed demos are kept.
        if let Some(d) = self.script.front().and_then(|s| s.strip_prefix("drop ")).map(PathBuf::from) { acts.push(Act::Open(d)); self.script.pop_front(); }
        if let Some(d) = self.script.front().and_then(|s| s.strip_prefix("keep ")).map(PathBuf::from) { acts.push(Act::Folder(Want::Keep, Some(d))); self.script.pop_front(); }
        // `film <file>` opens a movie, `export` writes it to a file and waits for the end, `at <second>` goes there.
        if let Some(d) = self.script.front().and_then(|s| s.strip_prefix("film ")).map(PathBuf::from) { if matches!(self.mode, Mode::Shelf) && !self.shelf.scanning && self.stage.is_some() { acts.push(Act::Studio(Do::Open(d))); self.script.pop_front(); } else { self.script.push_front("wait 2".into()); } }
        if let Some(n) = self.script.front().and_then(|s| s.strip_prefix("push ")).and_then(|s| s.parse::<f32>().ok()) { if let Mode::Watching(w) = &mut self.mode { w.push = n; w.dirty = true; } self.script.pop_front(); }
        if let Some(n) = self.script.front().and_then(|s| s.strip_prefix("seek ")).and_then(|s| s.parse::<f64>().ok()) { if let Mode::Watching(w) = &mut self.mode { w.playing = false; w.tick = n; w.dirty = true; } self.script.pop_front(); }
        if self.script.front().is_some_and(|s| s == "files") { if let Some(b) = &self.shelf.board { if let Some(s) = &b.sum { println!("files: {:?}", crate::tabs::write(s, &self.home.join("exports/test"))); } } self.script.pop_front(); }
        // `until <tick>`: goes on until then, and says how many pictures there were and how long the slowest took.
        if let Some(n) = self.script.front().and_then(|s| s.strip_prefix("until ")).and_then(|s| s.parse::<f64>().ok()) { if let Mode::Watching(w) = &self.mode {
            let now = Instant::now(); let b = self.bench.get_or_insert((now, now, vec![])); if now > b.1 { b.2.push((now - b.1).as_secs_f32() * 1000.0); } b.1 = now;
            if w.tick >= n || !w.playing { let (begun, _, mut l) = self.bench.take().unwrap(); l.sort_by(f32::total_cmp); let t = begun.elapsed().as_secs_f32(); println!("until {n}: {} pictures in {t:.1} s, {:.0} a second, 1% take longer than {:.1} ms, longest {:.0} ms", l.len(), l.len() as f32 / t, l.get(l.len() * 99 / 100).unwrap_or(&0.0), l.last().unwrap_or(&0.0)); self.script.pop_front(); }
        } }
        if let Some(n) = self.script.front().and_then(|s| s.strip_prefix("goto ")).map(str::to_string) { if let Mode::Watching(w) = &mut self.mode { println!("goto {n}: {:?}, keys shown from now on", ui::moment(&w.demo, &n)); w.press = true; } self.script.pop_front(); }
        if let Some(n) = self.script.front().and_then(|s| s.strip_prefix("page ")).map(str::to_string) { if let Some(b) = self.shelf.board.as_mut().filter(|b| b.sum.is_some()) { b.more.tab = crate::tabs::TABS[n.parse::<usize>().unwrap_or(0).min(7)].0; self.script.pop_front(); } else { self.script.push_front("wait 2".into()); } }
        if let Some(n) = self.script.front().and_then(|s| s.strip_prefix("bare ")).map(str::to_string) { if self.stage.is_some() && matches!(self.mode, Mode::Shelf) { let (m, t) = n.split_once(',').unwrap_or((&n, "2")); acts.push(Act::Bare(m.into(), t.parse().unwrap_or(2))); self.script.pop_front(); } else { self.script.push_front("wait 2".into()); } }
        if let Some(n) = self.script.front().and_then(|s| s.strip_prefix("board ")).map(str::to_string) { if let Some(d) = self.shelf.demos.iter().find(|d| d.id == n).cloned() { if self.stage.is_some() { acts.push(Act::Board(d)); self.script.pop_front(); } else { self.script.push_front("wait 2".into()); } } else { self.script.push_front("wait 2".into()); } }
        // `play start|pause|again|keep|film|drop`, `play down KeyW`, `play up KeyW`, `play look 10,2`, `play mouse 0,1`, `play tell`: a scene played by a script.
        if let Some(l) = self.script.front().and_then(|s| s.strip_prefix("play ")).map(str::to_string) {
            use crate::play::{Ask, Cut}; self.script.pop_front(); let (what, with) = l.split_once(' ').unwrap_or((&l, "")); let two = || { let (a, b) = with.split_once(',').unwrap_or(("0", "0")); (a.parse::<f64>().unwrap_or(0.0), b.parse::<f64>().unwrap_or(0.0)) }; let key = |n: &str| { use winit::keyboard::KeyCode as K; match n { "KeyW" => K::KeyW, "KeyA" => K::KeyA, "KeyS" => K::KeyS, "KeyD" => K::KeyD, "Space" => K::Space, "Ctrl" => K::ControlLeft, "Shift" => K::ShiftLeft, _ => K::F24 } };
            match what { "start" => acts.push(Act::Shot(Cut::Start)), "pause" => acts.push(Act::Shot(Cut::Go)), "again" => acts.push(Act::Shot(Cut::Again)), "keep" => acts.push(Act::Shot(Cut::Keep)), "film" => acts.push(Act::Shot(Cut::Film)), "drop" => acts.push(Act::Shot(Cut::Drop)), "begin" => acts.push(Act::Shot(Cut::Begin)), "shoots" => acts.push(Act::Shot(Cut::Shoots(with == "1"))), "gun" => acts.push(Act::Shot(Cut::Ask(Ask::Gun(with.parse().unwrap_or(303))))), "nade" => acts.push(Act::Shot(Cut::Ask(Ask::Nade(with.parse().unwrap_or(506))))), "fly" => acts.push(Act::Shot(Cut::Ask(Ask::Fly))), "place" => acts.push(Act::Shot(Cut::Ask(Ask::Place))), "change" => acts.push(Act::Shot(Cut::Ask(Ask::Change))), "reload" => acts.push(Act::Shot(Cut::Ask(Ask::Reload))), "all" => acts.push(Act::Shot(Cut::Ask(Ask::All))), "slot" => acts.push(Act::Shot(Cut::Ask(Ask::Slot(with.parse().unwrap_or(0))))),
                _ => if let Some(p) = &mut self.play { match what { "down" => { p.keys.insert(key(with)); } "up" => { p.keys.remove(&key(with)); } "look" => { let (x, y) = two(); p.turn(x / 0.022, y / 0.022); } "aim" => { let me = p.s.me; let up: f32 = with.parse().unwrap_or(1.2); let (eye, team) = (p.s.men[me].eye(), p.s.men[me].team); if let Some(t) = p.s.men.iter().filter(|m| m.alive && m.there && m.team != team).min_by(|a, b| a.at.distance(eye).total_cmp(&b.at.distance(eye))).map(|m| m.at) { let mut m = p.s.men[me].clone(); m.aim(t + Vec3::Y * up); p.s.look = (m.yaw.rem_euclid(360.0), m.pitch); println!("aims at {:.1} m, {} hp", t.distance(eye), p.s.men.iter().filter(|m| m.alive && m.team != team).map(|m| m.hp.to_string()).collect::<Vec<_>>().join(" ")); } } "mouse" => { let (b, on) = two(); p.buttons[b as usize & 1] = on > 0.5; }
                    _ => { let m = &p.s.men[p.s.me]; println!("t {:.2} at {:.1} {:.1} {:.1} speed {:.0} up {:.0} ground {} duck {:.2} look {:.1} {:.1} ammo {:?} alive {}", p.s.seconds(), m.at.z / crate::world::UNIT, m.at.x / crate::world::UNIT, m.at.y / crate::world::UNIT, glam::vec2(m.v.x, m.v.z).length() / crate::world::UNIT, m.v.y / crate::world::UNIT, m.ground, m.duck, m.yaw, m.pitch, m.arm().map(|a| (a.eq, a.ammo)), p.s.men.iter().filter(|m| m.alive).count()); } } } }
        }
        if let Some(n) = self.script.front().and_then(|s| s.strip_prefix("who ")).and_then(|s| s.parse::<usize>().ok()) { if let Mode::Watching(w) = &mut self.mode { w.focus = n; w.dirty = true; } self.script.pop_front(); }
        if let Some(d) = self.script.front().and_then(|s| s.strip_prefix("at ")).and_then(|s| s.parse::<f64>().ok()) { if let Some(s) = &mut self.studio { s.go(d); } self.script.pop_front(); }
        if self.script.front().is_some_and(|s| s == "export") { acts.push(Act::Studio(Do::Export)); self.script.pop_front(); self.script.push_front("exported".into()); self.script.push_front("wait 3".into()); }
        else if self.script.front().is_some_and(|s| s == "exported") { if self.studio.as_ref().is_some_and(|s| s.film.is_none()) { println!("exported: {}", self.studio.as_ref().map_or("", |s| s.note.as_str())); self.script.pop_front(); } else { self.script.push_front("wait 1".into()); } }
        let quit = App::scripted(&mut self.script, &self.stats, &self.mode, egui, size, points)?;
        screen.surface.swap_buffers(&screen.context)?; crate::lap("swap");
        if quit { self.remember(true); crate::lap("report"); events.exit(); }
        if matches!(self.mode, Mode::Watching(_)) && self.scene { if let Some((t, l)) = self.change.take() { if self.args.iter().any(|a| a == "--times") { println!("change of demo, {}{}: seen after {:.0} ms ({})", if let Mode::Watching(w) = &self.mode { w.demo.map.as_str() } else { "" }, self.stage.as_ref().and_then(|s| s.world.as_ref()).filter(|w| w.short_anywhere()).map_or(String::new(), |w| format!(", {} pictures small at first", w.short)), t.elapsed().as_secs_f32() * 1000.0, l.iter().map(|x| format!("{} {:.0}", x.0, x.1)).collect::<Vec<_>>().join(", ")); } } }
        self.counted.1 += 1; self.counted.2 += cpu;
        if self.args.iter().any(|a| a == "--times") { if let Mode::Watching(_) = &self.mode { unsafe { gl::Finish(); } self.slowest.push(start.elapsed().as_secs_f32() * 1000.0); if quit { let l = &mut self.slowest; let worst: Vec<(usize, i32)> = l.iter().enumerate().filter(|x| *x.1 > 16.7).map(|x| (x.0, *x.1 as i32)).take(12).collect(); l.sort_by(f32::total_cmp); println!("{} pictures: middle {:.1} ms, 99% {:.1} ms, longest {:.1} ms, above 16.7: {worst:?}; memory {:?} MB", l.len(), l[l.len() / 2], l[l.len() * 99 / 100], l[l.len() - 1], memory()); } } }
        let since = self.counted.0.elapsed().as_secs_f32();
        if since > 1.0 { crate::held("second"); self.stats = format!("{:.0}fps · CPU {:.1}ms · {}MB", self.counted.1 as f32 / since, self.counted.2 / self.counted.1 as f32, memory().1); self.counted = (Instant::now(), 0, 0.0); }
        let any = !acts.is_empty();
        for a in acts { self.act(a); }
        // While nothing moves there is nothing to draw.
        if let Some(s) = &mut self.studio { s.save(false); }
        let busy = !self.script.is_empty() || self.tune.is_some() || self.studio.as_ref().is_some_and(|s| s.on && (s.playing || s.fly || s.film.is_some())) || match &self.mode { Mode::Watching(w) if self.studio.as_ref().is_some_and(|s| s.on) => w.dirty || self.studio.as_ref().is_some_and(|s| !s.movie.clips.is_empty()) && self.still.as_ref().is_none_or(|s| s.n < SETTLED), Mode::Watching(w) => w.playing || w.dirty || w.cam == Cam::Free, Mode::Shelf => self.shelf.board.as_ref().is_some_and(|b| b.sum.is_none() && b.failed.is_none() || b.more.playing) || self.ahead.as_ref().is_some_and(|a| a.demo.is_some() && !a.ready) || self.stage.as_ref().is_some_and(|s| self.shelf.board.is_some() && s.busy() && !self.ahead.as_ref().is_some_and(|a| a.demo.as_ref().is_some_and(|d| s.at_hand(&d.map)))) || self.scan.is_some() || self.picked.is_some() || self.wanted.is_some() || self.changed.is_some() || self.looked.1.is_some() || self.shelf.folders.waiting > 0 && self.shelf.tab == Tab::Folders, _ => true };
        let window = &self.screen.as_ref().unwrap().window;
        if busy || any || delay.is_zero() { events.set_control_flow(ControlFlow::Poll); window.request_redraw(); } else { events.set_control_flow(ControlFlow::WaitUntil(Instant::now() + delay.min(Duration::from_millis(if self.stage.as_ref().is_some_and(|s| !s.actors.store.idle()) { 30 } else { 500 })))); }
        Ok(())
    }
}

impl ApplicationHandler for App {
    fn resumed(&mut self, events: &ActiveEventLoop) { if self.screen.is_none() { if let Err(e) = self.setup(events) { self.result = Err(e); events.exit(); } else { self.screen.as_ref().unwrap().window.request_redraw(); } } }

    fn new_events(&mut self, _: &ActiveEventLoop, cause: winit::event::StartCause) { if let (winit::event::StartCause::ResumeTimeReached { .. }, Some(s)) = (cause, &self.screen) { s.window.request_redraw(); } }

    fn device_event(&mut self, _: &ActiveEventLoop, _: winit::event::DeviceId, event: winit::event::DeviceEvent) { if let (winit::event::DeviceEvent::MouseMotion { delta: (x, y) }, Some(p)) = (event, &mut self.play) { if !p.s.paused && p.caught { p.turn(x, y); } } }

    fn window_event(&mut self, events: &ActiveEventLoop, _: WindowId, event: WindowEvent) {
        let (Some(s), Some((state, _))) = (&self.screen, &mut self.egui) else { return };
        if matches!(event, WindowEvent::RedrawRequested) { if let Err(e) = self.frame(events) { self.result = Err(e); events.exit(); } return; }
        // While a scene is played all keys belong to it.
        if self.scripted_play && matches!(event, WindowEvent::KeyboardInput { .. } | WindowEvent::MouseInput { .. } | WindowEvent::MouseWheel { .. } | WindowEvent::Focused(_)) { return; }
        if let Some(y) = self.play.as_mut().filter(|_| !self.scripted_play) {
            use winit::event::{ElementState, MouseButton}; use winit::keyboard::{KeyCode, PhysicalKey}; let going = !y.s.paused;
            match &event {
                WindowEvent::KeyboardInput { event: k, .. } => if let PhysicalKey::Code(c) = k.physical_key { let down = k.state == ElementState::Pressed; if c == KeyCode::Escape && down && !k.repeat { self.act(Act::Shot(crate::play::Cut::Go)); return; } if going && c != KeyCode::F11 { if down { if !y.keys.contains(&c) { y.keys.insert(c); if let Some(a) = y.press(c) { self.act(a); } } } else { y.keys.remove(&c); } return; } if !down { y.keys.remove(&c); } },
                WindowEvent::MouseInput { state: b, button, .. } if going => { let on = *b == ElementState::Pressed; match button { MouseButton::Left => y.buttons[0] = on, MouseButton::Right => y.buttons[1] = on, _ => {} } return; }
                WindowEvent::MouseWheel { .. } if going => { self.act(Act::Shot(crate::play::Cut::Ask(crate::play::Ask::Last))); return; }
                WindowEvent::CursorMoved { .. } if going => return,
                WindowEvent::Focused(false) if going => { self.act(Act::Shot(crate::play::Cut::Go)); return; }
                _ => {}
            }
        }
        if state.on_window_event(&s.window, &event).repaint { s.window.request_redraw(); }
        match event {
            WindowEvent::CloseRequested => { self.remember(true); if let Some(s) = &mut self.studio { s.save(true); } events.exit(); }
            WindowEvent::Resized(z) => { if let (Some(w), Some(h)) = (NonZeroU32::new(z.width), NonZeroU32::new(z.height)) { s.surface.resize(&s.context, w, h); } if let Mode::Watching(w) = &mut self.mode { w.dirty = true; } }
            WindowEvent::KeyboardInput { event: k, .. } if k.state.is_pressed() && !k.repeat && k.physical_key == winit::keyboard::PhysicalKey::Code(winit::keyboard::KeyCode::F11) => s.window.set_fullscreen(if s.window.fullscreen().is_some() { None } else { Some(Fullscreen::Borderless(None)) }),
            WindowEvent::HoveredFile(_) => { self.dropping = true; s.window.request_redraw(); }
            WindowEvent::HoveredFileCancelled => { self.dropping = false; s.window.request_redraw(); }
            WindowEvent::DroppedFile(f) => { self.dropping = false; self.act(Act::Open(f)); }
            _ => {}
        }
    }
}
