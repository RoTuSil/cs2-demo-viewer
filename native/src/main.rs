//! 데모 상영실: plays CS2 and CS:GO demos with the assets of the installed game.
#[macro_use]
mod lang;
mod acoustics;
mod action;
mod actors;
mod anim;
mod bangs;
mod blur;
mod board;
mod bodycam;
mod carry;
mod app;
mod collide;
mod convert;
mod cuffs;
mod demo;
mod files;
mod fire;
mod folders;
mod gfx;
mod irons;
mod kv3;
mod lamps;
mod lens;
mod marks;
mod library;
mod movie;
mod nades;
mod own;
mod film;
mod studio;
mod parse_all;
mod play;
mod post;
mod probes;
mod ragdoll;
mod ranks;
mod recoil;
mod shade;
mod short;
mod shots;
mod skins;
mod smoke;
mod scope;
mod sight;
mod sound;
mod sprites;
mod stars;
mod things;
mod stage;
mod swaps;
mod tabs;
mod icons;
mod wardrobe;
mod steps;
mod store;
mod ui;
mod weather;
mod world;
mod zeus;

use anyhow::{Context, Result, anyhow, bail};
use gfx::{Programs, Stream, Target};
use glutin::config::ConfigTemplateBuilder;
use glutin::context::{ContextApi, ContextAttributesBuilder, GlProfile, PossiblyCurrentContext, Version};
use glutin::display::GetGlDisplay;
use glutin::prelude::*;
use glutin::surface::{Surface, WindowSurface};
use glutin_winit::{DisplayBuilder, GlWindow};
use post::Post;
use raw_window_handle::HasWindowHandle;
use std::num::NonZeroU32;
use std::path::{Path, PathBuf};
use std::time::Instant;
use winit::application::ApplicationHandler;
use winit::event::WindowEvent;
use winit::event_loop::{ActiveEventLoop, EventLoop};
use winit::window::{Window, WindowId};
use world::{Camera, Drawing, World, look_dir, to_world};

pub struct Screen { window: Window, surface: Surface<WindowSurface>, context: PossiblyCurrentContext }

/// The folder that holds `cache`, which is made if it is not there yet: the project, or else the folder of the program.
/// A folder called `cache` alone tells nothing, since other programs have one too, in AppData for one.
pub fn home() -> PathBuf {
    static HOME: std::sync::OnceLock<PathBuf> = std::sync::OnceLock::new();
    HOME.get_or_init(|| {
        let exe = std::env::current_exe().unwrap_or_default(); let own = exe.parent().map(PathBuf::from).unwrap_or_default();
        let ours = |p: &PathBuf| p.join("bin/demoview.exe").is_file() || p.join("native/Cargo.toml").is_file();
        let h = std::env::current_dir().into_iter().chain(exe.ancestors().skip(1).map(PathBuf::from)).find(ours).unwrap_or(own); let _ = std::fs::create_dir_all(h.join("cache")); h
    }).clone()
}

/// Draws pictures without showing a window, for checks.
struct Checks { args: Vec<String>, screen: Option<Screen>, result: Result<()> }

extern "system" fn told(_: u32, kind: u32, _: u32, severity: u32, _: i32, text: *const i8, _: *mut std::ffi::c_void) {
    if severity == gl::DEBUG_SEVERITY_NOTIFICATION || (kind == gl::DEBUG_TYPE_PERFORMANCE && severity != gl::DEBUG_SEVERITY_HIGH) { return; }
    eprintln!("GL: {}", unsafe { std::ffi::CStr::from_ptr(text) }.to_string_lossy());
}

fn open(events: &ActiveEventLoop, title: &str, size: (u32, u32), visible: bool, debug: bool) -> Result<Screen> {
    use winit::platform::windows::{IconExtWindows, WindowAttributesExtWindows}; // the icon is in the program itself, see build.rs
    let icon = |n: u32| winit::window::Icon::from_resource(1, Some(winit::dpi::PhysicalSize::new(n, n))).ok();
    let attributes = Window::default_attributes().with_title(title).with_inner_size(winit::dpi::PhysicalSize::new(size.0, size.1)).with_visible(visible).with_window_icon(icon(16)).with_taskbar_icon(icon(48));
    let (window, config) = DisplayBuilder::new().with_window_attributes(Some(attributes)).build(events, ConfigTemplateBuilder::new().with_depth_size(0), |mut c| c.next().unwrap()).map_err(|e| anyhow!("{e}"))?;
    let window = window.context("no window")?;
    let display = config.display();
    let raw = window.window_handle()?.as_raw();
    let wanted = ContextAttributesBuilder::new().with_context_api(ContextApi::OpenGl(Some(Version::new(4, 6)))).with_profile(GlProfile::Core).with_debug(debug).build(Some(raw));
    let context = unsafe { display.create_context(&config, &wanted) }.context(tr!("This graphics card does not support OpenGL 4.6", "이 그래픽카드는 OpenGL 4.6을 지원하지 않습니다"))?;
    let surface = unsafe { display.create_window_surface(&config, &window.build_surface_attributes(Default::default())?)? };
    let context = context.make_current(&surface)?;
    gl::load_with(|n| display.get_proc_address(&std::ffi::CString::new(n).unwrap()));
    if debug { unsafe { gl::Enable(gl::DEBUG_OUTPUT); gl::Enable(gl::DEBUG_OUTPUT_SYNCHRONOUS); gl::DebugMessageCallback(Some(told), std::ptr::null()); } }
    unsafe { gl::Enable(gl::TEXTURE_CUBE_MAP_SEAMLESS); }
    // As many threads for shaders as the driver likes (GL_KHR_parallel_shader_compile).
    if let Ok(n) = std::ffi::CString::new("glMaxShaderCompilerThreadsKHR") { let f = display.get_proc_address(&n); if !f.is_null() { let f: extern "system" fn(u32) = unsafe { std::mem::transmute(f) }; f(u32::MAX); } }
    Ok(Screen { window, surface, context })
}

impl Checks {
    fn has(&self, k: &str) -> bool { self.args.iter().any(|a| a == k) }

    /// `--still <map> <x,y,z,pitch,yaw,roll,fov> <out.png>...`: the empty map from given places, to compare with the game's own pictures.
    fn stills(&mut self) -> Result<()> {
        let at = self.args.iter().position(|a| a == "--still").unwrap();
        let (map, shots) = (self.args.get(at + 1).context("which map?")?.clone(), self.args[at + 2..].iter().filter(|a| !a.starts_with("--")).cloned().collect::<Vec<_>>());
        let (w, h) = (1280, 720);
        let start = Instant::now();
        let mut programs = Programs::default();
        let mut world = World::load(&std::env::var_os("DEMOVIEW_MAPS").map_or_else(|| home().join("cache/maps"), PathBuf::from), &map, &mut programs, &mut |_, _| {})?;
        let loaded = start.elapsed();
        let (mut post, mut stream) = (Post::new(&mut programs)?, Stream::new(8 << 20));
        let picture = Target::new(w, h, gl::RGBA8, true, false);
        for s in shots.chunks(2) {
            let v: Vec<f32> = s[0].split(',').map(|x| x.parse().unwrap_or(0.0)).collect();
            let fov = 2.0 * ((v[6].to_radians() / 2.0).tan() * 0.75).atan();
            let camera = Camera { eye: to_world(v[0], v[1], v[2]), dir: look_dir(v[4], v[3]), fov: fov.to_degrees(), aspect: w as f32 / h as f32, near: 0.05, far: 1200.0, hands: crate::world::HANDS, roll: 0.0 };
            draw(&mut world, &mut post, &mut stream, camera, 0.0, (w, h), -1.0);
            picture.bind(); post.finish(&mut stream, "main", &world, 0.0, camera.aspect, h as f32);
            save(&picture, &s[1])?;
            stream.next();
        }
        // The same place again and again: how long one picture takes, and how much of it the processor.
        if let Some(s) = shots.first() {
            let v: Vec<f32> = s.split(',').map(|x| x.parse().unwrap_or(0.0)).collect();
            let camera = Camera { eye: to_world(v[0], v[1], v[2]), dir: look_dir(v[4], v[3]), fov: 73.74, aspect: 16.0 / 9.0, near: 0.05, far: 1200.0, hands: crate::world::HANDS, roll: 0.0 };
            let big = Target::new(1920, 1080, gl::RGBA8, true, false);
            let (mut cpu, mut all) = (vec![], vec![]);
            for _ in 0..120 {
                let t = Instant::now(); world.drawn = 0;
                draw(&mut world, &mut post, &mut stream, camera, 0.0, (1920, 1080), 0.0); big.bind(); post.finish(&mut stream, "main", &world, 0.0, camera.aspect, 1080.0);
                cpu.push(t.elapsed().as_secs_f32() * 1000.0); unsafe { gl::Finish(); } all.push(t.elapsed().as_secs_f32() * 1000.0); stream.next();
            }
            let mid = |v: &mut Vec<f32>| { v.sort_by(f32::total_cmp); v[v.len() / 2] };
            println!("{map}: load {:.1}s, {} programs, {} materials, {} drawn, cpu {:.2} ms, whole {:.2} ms", loaded.as_secs_f32(), programs.count(), world.materials(), world.drawn, mid(&mut cpu), mid(&mut all));
        }
        if self.has("--names") { for n in world.names() { println!("{n}"); } }
        Ok(())
    }
}

impl Checks {
    /// `--shots <demo id> <w>x<h> <tick,slot,eyes|chase[,yaw,pitch,dist]> <out.png>...`: moments of a demo as pictures.
    fn shots(&mut self) -> Result<()> {
        use stage::{Cam, Orbit, Pane, Stage};
        let at = self.args.iter().position(|a| a == "--shots").unwrap();
        let (id, size) = (&self.args[at + 1], &self.args[at + 2]);
        let (w, h) = size.split_once('x').and_then(|(a, b)| Some((a.parse::<i32>().ok()?, b.parse::<i32>().ok()?))).context("size?")?;
        let list: Vec<String> = self.args[at + 3..].iter().take_while(|a| !a.starts_with("--")).cloned().collect();
        let mut held = vec![("start", memory())];
        let t = Instant::now();
        let demo = demo::Demo::load(&home(), demo::Meta { id: id.clone(), ..Default::default() }, &Default::default())?;
        let t_demo = t.elapsed(); held.push(("demo", memory()));
        let mut stage = Stage::new(&home())?;
        // `--weather <number of a preset>[,rain=0.5,...]`
        if let Some(q) = self.args.iter().position(|a| a == "--quality").and_then(|i| self.args.get(i + 1)?.parse::<usize>().ok()) { stage.quality = stage::QUALITIES[q.min(3)].0; stage.scale = std::env::var("SCALE").ok().and_then(|s| s.parse().ok()).unwrap_or(2.0); }
        if let Some(w) = self.args.iter().position(|a| a == "--weather").and_then(|i| self.args.get(i + 1)) { stage.weather = weather::Weather::parse(w); }
        unsafe { gl::Finish(); }
        let t_models = t.elapsed(); held.push(("models", memory()));
        stage.patient = true; stage.aiming = match std::env::var("AIM").as_deref() { Ok("always") => irons::Aim::Always, Ok("shots") => irons::Aim::Shots, _ => irons::Aim::Off }; if let Ok(a) = std::env::var("ARMS") { stage.actors.whose = match a.as_str() { "first" => actors::Arms::First, "third" => actors::Arms::Third, _ => actors::Arms::Some }; } if let Some(k) = std::env::var("STAR").ok().and_then(|k| k.parse().ok()) { stage.star = k; } if let Some(k) = std::env::var("GLARE").ok().and_then(|k| k.parse().ok()) { stage.glare_outside = k; } if let Some(k) = std::env::var("FLIP").ok().and_then(|k| k.parse().ok()) { stage.flip = k; } if let Some(k) = std::env::var("SHAKE").ok().and_then(|k| k.parse().ok()) { stage.unsteady = k; } if let Some(k) = std::env::var("LOOSE").ok().and_then(|k| k.parse().ok()) { stage.actors.loose = k; } if let Some(k) = std::env::var("KICK").ok().and_then(|k| k.parse().ok()) { stage.kick = k; } if let Some(k) = std::env::var("PUSH").ok().and_then(|k| k.parse().ok()) { stage.push = k; } if let Some(k) = std::env::var("THIRD").ok().and_then(|k| k.parse().ok()) { stage.third = k; } if std::env::var_os("BREAKS").is_some() { stage.things.told = collide::Collision::load(&home().join("cache/maps").join(&demo.map)).ok().map(std::rc::Rc::new); } stage.load_map(&demo.map, &mut |_, _| {})?;
        unsafe { gl::Finish(); }
        let t_map = t.elapsed(); held.push(("map", memory()));
        loop { let done = stage.actors.ask(&demo); if done && !stage.pump(None) { break; } stage.pump(None); stage.stream.next(); std::thread::sleep(std::time::Duration::from_millis(5)); if t.elapsed().as_secs() > 90 { println!("still open: {}", stage.actors.store.open.get()); break; } }
        println!("{}: demo {:.2}s, models {:.2}s, map {:.2}s, skins {:.2}s, {} textures and models, sets and skins {:?}, memory {:?} MB", demo.map, t_demo.as_secs_f32(), (t_models - t_demo).as_secs_f32(), (t_map - t_models).as_secs_f32(), (t.elapsed() - t_map).as_secs_f32(), stage.actors.store.asked.get(), stage.actors.sizes(), memory());
        held.push(("skins", memory())); println!("held (promised, in memory): {held:?}");
        if stage.quality.top() && std::env::var_os("BARE").is_none() { let t = Instant::now(); while stage.world.as_ref().is_some_and(|w| w.dress.is_none()) && t.elapsed().as_secs() < 60 { stage.dress_up(None); std::thread::sleep(std::time::Duration::from_millis(1)); } println!("dressed in {:.2}s", t.elapsed().as_secs_f32()); }
        // With DRY=<slot> in the environment: how wet that player is every four seconds, and whether they stand in the rain.
        if let Some(slot) = std::env::var("DRY").ok().and_then(|s| s.parse::<usize>().ok()) { let mut k = demo.first; while k < demo.last { if let Some(d) = stage.wet(&demo, k).get(slot) { println!("{k:.0} {} wet {:.2} sky {:024b}{}", if d.sky & 1 == 1 { "rain" } else { "roof" }, d.wet, d.sky, if demo.sample(k, slot).is_some_and(|o| o.alive) { "" } else { " dead" }); } k += demo.rate * 4.0; } }
        // With LIT in the environment: when somebody looks at a lamp of the dress from near.
        if std::env::var_os("LIT").is_some() && let Some(d) = stage.world.as_ref().and_then(|w| w.dress.as_ref()) { let mut k = demo.first; let mut n = 0; while k < demo.last && n < 60 { for slot in 0..demo.players.len() { let Some(o) = demo.sample(k, slot).filter(|o| o.alive) else { continue }; let Some((p, yaw, pitch)) = demo.smooth(k, slot) else { continue }; let eye = world::to_world(p[0], p[1], p[2]) + glam::Vec3::Y * 1.6; for (i, b) in d.bulbs.iter().enumerate() { let to = b.at - eye; let far = to.length(); if d.hung[i][10] < 1.5 && far > 1.5 && far < 9.0 && to.normalize().dot(world::look_dir(yaw, pitch)) > 0.93 { println!("{k:.0},{slot}: lamp {i} {far:.1} m, weapon {}", demo.eq(o.weapon)); n += 1; } } } k += demo.rate * 1.5; } }
        // With DAMP in the environment: when somebody has waded through water.
        if std::env::var_os("DAMP").is_some() { let mut k = demo.first; let mut n = 0; while k < demo.last && n < 12 { for (slot, d) in stage.wet(&demo, k).iter().enumerate() { if d.legs > 0.1 && demo.sample(k, slot).is_some_and(|o| o.alive) { println!("{k:.0},{slot}: wet {:.2} legs {:.2}", d.wet, d.legs); n += 1; } } k += demo.rate * 5.0; } }
        let picture = Target::new(w, h, gl::RGBA8, true, false);
        let mut costs = vec![];
        for s in list.chunks(2) {
            // `<moment>@<weather>` for one of them alone.
            let (spot, sky) = s[0].split_once('@').map_or((s[0].as_str(), None), |(a, b)| (a, Some(b))); if let Some(w) = sky { stage.weather = weather::Weather::parse(&w.replace('+', ",")); }
            let v: Vec<&str> = spot.split(',').collect();
            let n = |i: usize, d: f32| v.get(i).and_then(|x| x.parse().ok()).unwrap_or(d);
            let (tick, slot, cam) = (v[0].parse::<f64>()?, v[1].parse::<usize>()?, match v[2] { "eyes" => Cam::Eyes, "head" => Cam::Head, "body" => Cam::Body, _ => Cam::Chase });
            let orbit = Orbit { yaw: n(3, 0.0), pitch: n(4, 12.0), dist: n(5, 3.2) };
            let pane = Pane { name: "main", w, h };
            let mut scope = 0.0;
            let run = std::env::var("RUN").ok().and_then(|r| r.parse().ok()).unwrap_or(40); // a run-up, so that everybody is in stride
            for i in 0..=run {
                let now = tick - (run - i) as f64;
                let t = Instant::now();
                let Some((mut camera, _, dead)) = stage.look_through(&demo, now, slot, cam, orbit, w as f32 / h as f32) else { continue };
                // `<tick>,<slot>,at,x,y,z,yaw,pitch`: from a fixed place, in the game's units.
                if v[2] == "at" { camera = world::Camera { eye: world::to_world(n(3, 0.0), n(4, 0.0), n(5, 0.0)), dir: world::look_dir(n(6, 0.0), n(7, 0.0)), fov: 73.74, aspect: w as f32 / h as f32, near: 0.05, far: 1200.0, hands: crate::world::HANDS, roll: 0.0 }; }
                if std::env::var_os("STAR").is_some() { stage.starry = -1.0; } stage.in_head = cam == Cam::Head; stage.on_chest = cam == Cam::Body; scope = stage.draw_view(&demo, now, camera, slot, cam == Cam::Eyes && dead.is_none(), pane)?;
                if std::env::var_os("LEAN").is_some() { let c = stage.seen_from.unwrap_or(camera); println!("{now:.0} {slot} weapon {} speed {:.1} m/s: leans {:.2}, looks {:.1} degrees aside", demo.sample(now, slot).map_or(0, |o| demo.eq(o.weapon)), demo.velocity(slot, now).length(), c.roll, c.dir.angle_between(camera.dir).to_degrees()); }
                picture.bind(); stage.post.finish(&mut stage.stream, "main", stage.world.as_ref().unwrap(), scope, camera.aspect, h as f32);
                let cpu = t.elapsed().as_secs_f32() * 1000.0;
                unsafe { gl::Finish(); }
                costs.push((cpu, t.elapsed().as_secs_f32() * 1000.0));
                stage.stream.next(); stage.pump(None);
            }
            let _ = scope;
            save(&picture, &s[1])?; gfx::times();
            // With DEPTH in the environment: how deep every spot of the picture lies, too, as plain numbers.
            if std::env::var_os("DEPTH").is_some() { let d = stage.post.scene("main").depth; let mut b = vec![0u8; (w * h * 4) as usize]; unsafe { gl::GetTextureImage(d, 0, gl::DEPTH_COMPONENT, gl::FLOAT, b.len() as i32, b.as_mut_ptr() as *mut _); } std::fs::write(format!("{}.depth", s[1]), b)?; }
        }
        // `--pictures <name>,<name>... <folder>`: pictures of the game as they are, colour on the left and alpha on the right.
        if let Some(v) = self.args.iter().position(|a| a == "--pictures").map(|i| (self.args[i + 1].clone(), self.args[i + 2].clone())) {
            let mut programs = gfx::Programs::default(); let p = programs.get(include_str!("../shaders/post.vert"), "in vec2 vUv; out vec4 outColor; uniform sampler2D tFrom; void main() { vec4 c = texture(tFrom, vec2(fract(vUv.x * 2.0), 1.0 - vUv.y)); outColor = vec4(vUv.x < 0.5 ? c.rgb : vec3(c.a), 1.0); }", &gfx::Defines::new())?;
            for name in v.0.split(',') {
                let t = stage.actors.store.texture(name, false, 4096); while !t.settled() { stage.pump(None); std::thread::sleep(std::time::Duration::from_millis(3)); }
                let (mut w, mut h) = (0, 0); unsafe { gl::GetTextureLevelParameteriv(t.or(0), 0, gl::TEXTURE_WIDTH, &mut w); gl::GetTextureLevelParameteriv(t.or(0), 0, gl::TEXTURE_HEIGHT, &mut h); }
                println!("{name}: {w}x{h}"); if w == 0 { continue; } let to = Target::new(1024, 512, gl::RGBA8, true, false); to.bind();
                unsafe { gl::Disable(gl::DEPTH_TEST); gl::Disable(gl::BLEND); gl::Disable(gl::CULL_FACE); gl::UseProgram(p.id); gl::BindTextureUnit(p.unit("tFrom").unwrap_or(0) as u32, t.or(0)); } gfx::Screen::new().draw(); save(&to, &format!("{}/{name}.png", v.1))?;
            }
        }
        // With DOORS in the environment: what the doors of the map let hear, and who stands nearest to it.
        if std::env::var_os("DOORS").is_some() { for c in &stage.things.creaks { let near = (0..demo.players.len()).filter_map(|s| demo.sample(c.k, s).filter(|o| o.alive).map(|o| (world::to_world(o.x, o.y, o.z + 40.0).distance(c.at), s))).min_by(|a, b| a.0.total_cmp(&b.0)); println!("door {:.0} {} at {:.1?}, nearest {:?}", c.k, c.event, c.at.to_array(), near); } }
        // `--hear <from tick>,<seconds>,<slot>,<out.wav>[,chase|body|left]`: what is to be heard, mixed without loudspeakers. From behind the player or from their chest; `left`: from the chest, with every shot left where it was fired.
        if let Some(v) = self.args.iter().position(|a| a == "--hear").and_then(|i| self.args.get(i + 1)).map(|a| a.split(',').map(String::from).collect::<Vec<_>>()) {
            let (from, seconds, slot) = (v[0].parse::<f64>()?, v[1].parse::<f64>()?, v[2].parse::<usize>()?);
            // Without a tick: where most is fired within that time.
            let from = if from > 0.0 { from } else { let w = seconds * demo.rate; let l = &demo.fire; let k = (0..l.len()).max_by_key(|i| l[*i..].iter().take_while(|e| e.k < l[*i].k + w).count()).map_or(0.0, |i| l[i].k - 0.2 * demo.rate); println!("busiest at {k:.0}: {} shots", l.iter().filter(|e| e.k >= k && e.k < k + w).count()); k };
            let slot = if demo.sample(from, slot).is_some_and(|o| o.alive) { slot } else { (0..demo.players.len()).find(|s| demo.sample(from + seconds * demo.rate, *s).is_some_and(|o| o.alive)).unwrap_or(slot) }; let mut worst = (0.0f32, 0usize, 0.0f32);
            let mut sound = sound::Sound::new(&home());
            let mut mixer = sound.by_hand().unwrap();
            let t = Instant::now();
            sound.preload(&demo);
            while !sound.ready() { std::thread::sleep(std::time::Duration::from_millis(2)); }
            if stage.weather.on { sound.weather(&home()); std::thread::sleep(std::time::Duration::from_secs(3)); }
            let read = t.elapsed();
            let (mut out, mut part, n) = (vec![], vec![[0f32; 2]; 750], (seconds * 64.0) as usize);
            sound.at(from); if let Ok(r) = std::env::var("RAYS") { sound.rays = r != "0"; } let t = Instant::now(); sound.place(&demo.map, stage.collision.as_ref()); println!("shape of the map sorted in {:.2}s", t.elapsed().as_secs_f32());
            let t = Instant::now();
            for i in 0..n {
                let tick = from + (i + 1) as f64 * demo.rate / 64.0;
                let view = v.get(4).map_or("", |s| s.as_str()); let Some((camera, _, dead)) = stage.look_through(&demo, tick, slot, match view { "chase" => Cam::Chase, "body" | "left" => Cam::Body, _ => Cam::Eyes }, Orbit { yaw: 0.0, pitch: 12.0, dist: 3.0 }, 16.0 / 9.0) else { break };
                let hide = (dead.is_none() && !matches!(view, "chase" | "left")).then_some(slot);
                stage.pose(&demo, tick, slot, &camera, hide.is_some());
                sound.update(&demo, tick, true, 1.0, &camera, hide, (view != "left").then_some(slot), stage.ground.as_ref(), &mut stage.actors, &stage.things); sound.air(&stage.weather, stage.open_sky(camera.eye), tick / demo.rate, true);
                let t = Instant::now(); mixer.render(&mut part); let ms = t.elapsed().as_secs_f32() * 1000.0; worst = (worst.0.max(ms), worst.1.max(mixer.busy()), worst.2 + ms); out.extend_from_slice(&part);
            }
            println!("player {slot}; {} refused; most at once {}; a block of {:.1} ms takes {:.2} ms, {:.2} at most", sound.refused, worst.1, 750.0 / 48.0, worst.2 / n as f32, worst.0); println!("{} sounds in {seconds}s, read in {:.2}s, mixed in {:.2}s", sound.played, read.as_secs_f32(), t.elapsed().as_secs_f32());
            let data: Vec<u8> = out.iter().flatten().flat_map(|s| ((s * 32767.0) as i16).to_le_bytes()).collect();
            let mut w = b"RIFF".to_vec();
            w.extend((36 + data.len() as u32).to_le_bytes()); w.extend(b"WAVEfmt "); w.extend(16u32.to_le_bytes()); w.extend(1u16.to_le_bytes()); w.extend(2u16.to_le_bytes()); w.extend(48000u32.to_le_bytes()); w.extend(192000u32.to_le_bytes()); w.extend(4u16.to_le_bytes()); w.extend(16u16.to_le_bytes()); w.extend(b"data"); w.extend((data.len() as u32).to_le_bytes()); w.extend(data);
            std::fs::write(&v[3], w)?;
        }
        if costs.is_empty() { return Ok(()); }
        let mid = |mut v: Vec<f32>| { v.sort_by(f32::total_cmp); (v[v.len() / 2], v[v.len() * 99 / 100]) };
        println!("cpu {:.2?} ms, whole {:.2?} ms (middle, 99%), {} player draws, memory {:?} MB", mid(costs.iter().map(|c| c.0).collect()), mid(costs.iter().map(|c| c.1).collect()), stage.actors.drawn, memory());
        Ok(())
    }
}

/// Megabytes this program holds: all it was promised (the graphics card's share included), and what is its own in the computer's memory, as the Task Manager shows it.
#[cfg(feature = "count")]
mod count {
    use crate::short::Patient;
    use std::alloc::{GlobalAlloc, Layout};
    use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};
    pub static NOW: AtomicUsize = AtomicUsize::new(0);
    pub struct Counting;
    unsafe impl GlobalAlloc for Counting {
        unsafe fn alloc(&self, l: Layout) -> *mut u8 { NOW.fetch_add(l.size(), Relaxed); unsafe { Patient.alloc(l) } }
        unsafe fn alloc_zeroed(&self, l: Layout) -> *mut u8 { NOW.fetch_add(l.size(), Relaxed); unsafe { Patient.alloc_zeroed(l) } }
        unsafe fn dealloc(&self, p: *mut u8, l: Layout) { NOW.fetch_sub(l.size(), Relaxed); unsafe { Patient.dealloc(p, l) } }
        unsafe fn realloc(&self, p: *mut u8, l: Layout, n: usize) -> *mut u8 { NOW.fetch_add(n, Relaxed); NOW.fetch_sub(l.size(), Relaxed); unsafe { Patient.realloc(p, l, n) } }
    }
    #[global_allocator] static ALL: Counting = Counting;
}
#[cfg(feature = "count")] fn counted() -> usize { count::NOW.load(std::sync::atomic::Ordering::Relaxed) >> 20 }
#[cfg(not(feature = "count"))] fn counted() -> usize { 0 }
#[cfg(not(feature = "count"))] #[global_allocator] static ALL: short::Patient = short::Patient;

/// The window has no place to say why it went down, so that is written to a file.
fn note_crash(text: &str) { if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(home().join("cache/crash.txt")) { let _ = std::io::Write::write_all(&mut f, text.as_bytes()); } }

/// With LAPS in the environment: says what took longer than three thousandths of a second since the last call.
fn lap(k: &'static str) {
    thread_local!(static ALL: std::cell::RefCell<(Option<Instant>, Vec<(&'static str, f64, u32)>)> = const { std::cell::RefCell::new((None, vec![])) }); static SUM: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    // With CPU in the environment: how long each part takes on average; `report` prints it.
    if *SUM.get_or_init(|| std::env::var_os("CPU").is_some()) { let now = Instant::now(); ALL.with_borrow_mut(|(last, l)| {
        if k == "report" { let mut l = std::mem::take(l); l.sort_by(|a, b| b.1.total_cmp(&a.1)); for (n, ms, c) in l { println!("  {n:<22} {:.3} ms x {c}", ms / c as f64); } return; }
        if let (Some(t), false) = (*last, k.is_empty()) { let ms = (now - t).as_secs_f64() * 1000.0; match l.iter_mut().find(|x| x.0 == k) { Some(x) => { x.1 += ms; x.2 += 1; } None => l.push((k, ms, 1)) } } *last = Some(Instant::now());
    }); }
    thread_local!(static LAST: std::cell::Cell<Option<Instant>> = const { std::cell::Cell::new(None) }); static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    if *ON.get_or_init(|| std::env::var_os("LAPS").is_some()) { let now = Instant::now(); if let Some(t) = LAST.replace(Some(now)) { let ms = (now - t).as_secs_f32() * 1000.0; if ms > 3.0 && !k.is_empty() { eprintln!("  {k}: {ms:.1} ms"); } } }
}
/// With HELD in the environment: says how much memory is in use at a point of the program.
fn held(k: &str) { static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new(); if *ON.get_or_init(|| std::env::var_os("HELD").is_some()) { let gpu = [0x9049, 0x904A, 0x904B].map(|n| { let mut v = 0; if gl::GetIntegerv::is_loaded() { unsafe { gl::GetIntegerv(n, &mut v); while gl::GetError() != 0 {} } } v }); eprintln!("  {k}: {:?}, of it allocated here {}; graphics memory allowed and used {:?}, free {}, pushed out {} times {} MB", memory(), counted(), gfx::room().map(|r| (r.0 >> 20, r.1 >> 20)), gpu[0] >> 10, gpu[1], gpu[2] >> 10); } }
fn memory() -> (u64, u64) {
    #[repr(C)] #[derive(Default)]
    struct Counters { size: u32, faults: u32, peak: usize, working: usize, a: usize, b: usize, c: usize, d: usize, page: usize, peak_page: usize, private: usize, own: usize, shared: u64 }
    #[link(name = "psapi")] unsafe extern "system" { fn GetProcessMemoryInfo(p: isize, c: *mut Counters, n: u32) -> i32; }
    let mut c = Counters { size: size_of::<Counters>() as u32, ..Default::default() };
    unsafe { GetProcessMemoryInfo(-1, &mut c, c.size); }
    (c.private as u64 >> 20, if c.own > 0 { c.own } else { c.working } as u64 >> 20)
}

/// From the scene as it stands to light and bloom; `Post::finish` then puts it on the screen.
fn draw(world: &mut World, post: &mut Post, stream: &mut Stream, camera: Camera, time: f32, (w, h): (i32, i32), step: f32) {
    let target = post.pane("main", w, h);
    target.bind();
    unsafe { gl::ClearColor(0.0, 0.0, 0.0, 1.0); gl::DepthMask(1); gl::Clear(gl::COLOR_BUFFER_BIT | gl::DEPTH_BUFFER_BIT); gl::Enable(gl::DEPTH_TEST); gl::DepthFunc(gl::LEQUAL); }
    {
        let mut d = Drawing { stream, camera, time, target };
        world.draw_behind(&mut d);
        unsafe { gl::DepthMask(1); gl::Clear(gl::DEPTH_BUFFER_BIT); }
        world.draw(&mut d, 0.0, 99.0);
    }
    target.resolve(target);
    post.prepare(stream, "main", None, world, step, &mut |_, _| ());
}

/// Writes what is on the window's back page to a picture.
fn grab((w, h): (i32, i32), file: &str) -> Result<()> {
    let mut b = vec![0u8; (w * h * 3) as usize];
    unsafe { gl::BindFramebuffer(gl::READ_FRAMEBUFFER, 0); gl::PixelStorei(gl::PACK_ALIGNMENT, 1); gl::ReadPixels(0, 0, w, h, gl::RGB, gl::UNSIGNED_BYTE, b.as_mut_ptr() as *mut _); }
    write(&b, w, h, file)
}

fn save(t: &Target, file: &str) -> Result<()> {
    let mut b = vec![0u8; (t.w * t.h * 3) as usize];
    unsafe { gl::PixelStorei(gl::PACK_ALIGNMENT, 1); gl::GetTextureImage(t.color, 0, gl::RGB, gl::UNSIGNED_BYTE, b.len() as i32, b.as_mut_ptr() as *mut _); }
    write(&b, t.w, t.h, file)
}

fn write(b: &[u8], w: i32, h: i32, file: &str) -> Result<()> {
    let up: Vec<u8> = b.chunks((w * 3) as usize).rev().flatten().copied().collect();
    let mut e = png::Encoder::new(std::io::BufWriter::new(std::fs::File::create(file)?), w as u32, h as u32);
    e.set_color(png::ColorType::Rgb); e.set_depth(png::BitDepth::Eight);
    e.write_header()?.write_image_data(&up)?;
    Ok(())
}

impl ApplicationHandler for Checks {
    fn resumed(&mut self, events: &ActiveEventLoop) {
        if self.screen.is_some() { return; }
        let hidden = self.has("--still") || self.has("--shots");
        let r = open(events, tr!("Demo Viewer", "데모 상영실"), (1280, 720), !hidden, self.has("--debug")).map(|s| self.screen = Some(s));
        if r.is_err() || hidden { self.result = r.and_then(|_| if self.has("--shots") { self.shots() } else { self.stills() }); events.exit(); }
    }

    fn window_event(&mut self, events: &ActiveEventLoop, _: WindowId, event: WindowEvent) {
        let Some(s) = &self.screen else { return };
        match event {
            WindowEvent::CloseRequested => events.exit(),
            WindowEvent::Resized(z) => if let (Some(w), Some(h)) = (NonZeroU32::new(z.width), NonZeroU32::new(z.height)) { s.surface.resize(&s.context, w, h); },
            WindowEvent::RedrawRequested => { unsafe { gl::ClearColor(0.07, 0.09, 0.08, 1.0); gl::Clear(gl::COLOR_BUFFER_BIT); } let _ = s.surface.swap_buffers(&s.context); s.window.request_redraw(); }
            _ => {}
        }
    }
}

/// `--check-files`: reads every material, model and texture header of the game, to see that nothing is misread.
fn check_files() -> Result<()> {
    use rayon::prelude::*;
    let (t, game) = (Instant::now(), files::find_game()?);
    let f = files::GameFiles::open(&game, &[])?;
    println!("{} files in {:.0} ms, version {}", f.packs.iter().map(|p| p.entries.len()).sum::<usize>(), t.elapsed().as_secs_f32() * 1000.0, files::game_version(&game));
    for ext in [".vmat_c", ".vmdl_c", ".vmesh_c", ".vcompmat_c", ".vtex_c"] {
        let t = Instant::now();
        let names: Vec<&String> = f.names().filter(|n| n.ends_with(ext) && !n.starts_with("panorama/")).step_by(if ext == ".vtex_c" { 23 } else { 1 }).collect(); // every texture would take most of a minute
        let bad: Vec<String> = names.par_iter().filter_map(|n| {
            let b = f.read(n)?;
            if ext == ".vtex_c" { return files::Texture::read(&b).and_then(|x| x.mip(x.mips - 1).map(|_| ())).err().map(|e| format!("{n}: {e:#}")); }
            files::blocks(&b).into_iter().filter(|x| b.get(x.1..x.1 + 4).is_some_and(|m| m[1..] == [0x33, 0x56, 0x4B])).find_map(|x| kv3::parse(&b[x.1..x.1 + x.2]).err().map(|e| format!("{n} {} v{}: {e:#}", String::from_utf8_lossy(&x.0), b[x.1])))
        }).collect();
        println!("{ext}: {} read, {} not, {:.0} ms", names.len(), bad.len(), t.elapsed().as_secs_f32() * 1000.0);
        for b in bad.iter().take(6) { println!("  {b}"); }
    }
    Ok(())
}

fn main() -> Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect(); lang::read(&home());
    std::panic::set_hook(Box::new(|why| {
        let when = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |t| t.as_secs()); let text = format!("{when} {why}\n{}\n", std::backtrace::Backtrace::force_capture()); eprintln!("{why}");
        note_crash(&text);
    }));
    if args.first().is_some_and(|a| a == "--check-files") { return check_files(); }
    if args.first().is_some_and(|a| a == "--map-items") { let game = files::find_game()?; let f = files::GameFiles::open(&game, &[game.join("csgo/maps").join(format!("{}.vpk", args[1]))])?; return convert::map::list(&f, &args[1]); }
    // `--lies <map>...`: things whose bones put them elsewhere than their corners say.
    if args.first().is_some_and(|a| a == "--lies") { let game = files::find_game()?; for m in &args[1..] { let f = files::GameFiles::open(&game, &[game.join("csgo/maps").join(format!("{m}.vpk"))])?; if let Err(e) = convert::map::lies(&f, m) { println!("{m}: {e:#}"); } } return Ok(()); }
    // `--ents <map>`: every entity of a map.
    // `--ladders <id>...`: whether those who climb in demos are at a ladder of ours, and how fast they climb.
    if args.first().is_some_and(|a| a == "--ladders") { for id in &args[1..] {
        let d = demo::Demo::load(&home(), demo::Meta { id: id.clone(), ..Default::default() }, &Default::default())?; let walls = collide::Collision::load(&home().join("cache/maps").join(&d.map))?; let m = collide::Moves::load(&home(), &d.map, &walls)?;
        let (mut all, mut at, mut speeds, mut shown) = (0, 0, vec![], 0); for s in 0..d.players.len() { let mut k = d.first; while k < d.last { if let Some(o) = d.sample(k, s).filter(|o| o.alive && o.also(demo::extra::LADDER)) { all += 1; let p = world::to_world(o.x, o.y, o.z); let mut l = vec![]; m.ladders.near(p - glam::vec3(0.5, 0.1, 0.5), p + glam::vec3(0.5, 1.9, 0.5), &mut l); if !l.is_empty() { at += 1; } else if shown < 5 { shown += 1; println!("  none at {:.0} {:.0} {:.0}, tick {k:.0}, player {s}", o.x, o.y, o.z); }
            if let Some(q) = d.sample(k + 1.0, s).filter(|q| q.also(demo::extra::LADDER)) { speeds.push((q.z - o.z) * d.rate as f32); } } k += 1.0; } }
        speeds.sort_by(f32::total_cmp); let q = |x: f32| speeds.get((speeds.len() as f32 * x) as usize).copied().unwrap_or(0.0); play::climbing(&d, &play::Way { walls: &walls, more: Some(&m) }); println!("{id} {}: {} ladder triangles, {} for players, {} for grenades, {} of the map free, {} starts; climbing {all} ticks, {at} of them at a ladder; up and down {:.0} {:.0} {:.0} {:.0} {:.0}", d.map, m.ladders.tri.len(), m.players.tri.len(), m.grenades.tri.len(), m.free.iter().filter(|f| **f).count(), m.starts.len(), q(0.02), q(0.25), q(0.5), q(0.75), q(0.98)); }
        return Ok(()); }
    // `--corners <weapon> <part of a material's name>`: the corners of a mesh.
    if args.first().is_some_and(|a| a == "--corners") { return store::corners(&home(), &args[1], &args[2]); }
    // `--sights <id>...`: for every kill with a gun, when the victim came into view, who came out, and when the first shot fell.
    if args.first().is_some_and(|a| a == "--sights") {
        use rayon::prelude::*;
        let l: Vec<String> = args[1..].par_iter().map(|id| { let mut out = String::new(); use std::fmt::Write; let Ok(d) = demo::Demo::load(&home(), demo::Meta { id: id.clone(), ..Default::default() }, &Default::default()) else { return out };
            let Ok(walls) = collide::Collision::load(&home().join("cache/maps").join(&d.map)) else { return out };
            let _ = writeln!(out, "demo {id} {} rate {} {}", d.map, d.rate, d.meta.game);
            for x in &d.kills { if x.a < 0 || x.a == x.v || !(1..400).contains(&d.eq(x.w)) { continue; } let (a, v) = (x.a as usize, x.v as usize); let w = sight::Approach::of(&d, a, v, x.k);
                match sight::look(&walls, &w, x.k, d.rate) { Ok(s) => { let _ = writeln!(out, "kill {} {} {} eq {} wall {} smoke {} seen {:.3} shot {:.3} hidden {:.2} own {} speed {:.0} off {:.1} other {} shots {}", x.k, a, v, d.eq(x.w), x.wall as u8, x.smoke as u8, s.seen, s.shot, s.hidden, s.own as u8, s.speed, s.off, s.other as u8, w.s.len()); } Err(y) => { let _ = writeln!(out, "none {} {} {} why {} eq {} wall {} smoke {} shots {}", x.k, a, v, y as u8, d.eq(x.w), x.wall as u8, x.smoke as u8, w.s.len()); } }
            } out }).collect(); for t in l { print!("{t}"); }
        return Ok(());
    }
    // `--takes <id>`: into how many scenes the highlights of a demo go, cut and whole, and whether joining the pieces gives the whole again.
    if args.first().is_some_and(|a| a == "--takes") {
        let l = library::scan(&home()); let l: Vec<_> = l.into_iter().filter(|m| m.id == args[1]).collect(); let h = library::Highlights::start(&home(), &l); let t = Instant::now(); while h.done.load(std::sync::atomic::Ordering::Relaxed) == 0 && t.elapsed().as_secs() < 20 { std::thread::sleep(std::time::Duration::from_millis(50)); }
        let (found, _) = h.search(&l, &library::Query { kinds: vec!["ace", "multi", "clutch"], ..Default::default() }); let long = |m: &movie::Movie| m.clips.iter().map(|c| (c.to - c.from) / c.rate).sum::<f64>();
        for m in &found { let (mut a, mut b) = (movie::Movie::default(), movie::Movie::default()); a.take(m, None, m.rate, false); b.take(m, None, m.rate, true); println!("{} highlights: cut into {} scenes of {:.0} s in all, whole {} scenes of {:.0} s", m.moments.len(), a.clips.len(), long(&a), b.clips.len(), long(&b)); let mut bad = 0; let mut parted = 0;
            for i in 0..m.moments.len() { let (mut a, mut b) = (movie::Movie::default(), movie::Movie::default()); a.take(m, Some(i), m.rate, false); b.take(m, Some(i), m.rate, true); parted += (a.clips.len() > 1) as usize; while a.goes_on(0) { a.bridge(0); } let (x, y) = (&a.clips[0], &b.clips[0]); if a.clips.len() != 1 || b.clips.len() != 1 || x.from != y.from || x.to != y.to || x.kills != y.kills { bad += 1; } } println!("one at a time: {parted} of them had been cut, after joining {bad} differ from the whole"); }
        return Ok(());
    }
    // `--moves <map>...`: ladders, walls nobody sees and places to begin.
    if args.first().is_some_and(|a| a == "--moves") { for m in &args[1..] { let t = Instant::now(); let (n, l) = convert::parts::moves_of(m, &home().join("cache/maps").join(m))?; println!("{m}: {n} triangles, {l} of ladders, {:.1} s", t.elapsed().as_secs_f32()); } return Ok(()); }
    if args.first().is_some_and(|a| a == "--ents") { let game = files::find_game()?; let f = files::GameFiles::open(&game, &[game.join("csgo/maps").join(format!("{}.vpk", args[1]))])?; return convert::map::list_entities(&f, &args[1]); }
    // `--sizes <word>...`: how large models of the game are; `a+b` asks for both words.
    // `--names <word>...`: files of the game whose names hold all these words.
    if args.first().is_some_and(|a| a == "--names") { let game = files::find_game()?; let f = files::GameFiles::open(&game, &[])?; let mut l: Vec<&String> = f.names().filter(|n| args[1..].iter().all(|w| n.contains(w.as_str()))).collect(); l.sort(); l.dedup(); for n in l { println!("{n}"); } return Ok(()); }
    // `--data <folder> <file>...`: the data part of files of the game, as it is.
    if args.first().is_some_and(|a| a == "--data") { let game = files::find_game()?; let f = files::GameFiles::open(&game, &[])?; std::fs::create_dir_all(&args[1])?; for n in &args[2..] { let Some(b) = f.read(n) else { println!("{n}: not there"); continue }; std::fs::write(PathBuf::from(&args[1]).join(n.replace('/', "~")), files::block(&b, b"DATA").unwrap_or(&b))?; } return Ok(()); }
    // `--draw <picture.png> <side> <file.vsvg>`: one of the game's drawn pictures.
    if args.first().is_some_and(|a| a == "--draw") { let game = files::find_game()?; let f = files::GameFiles::open(&game, &[])?; let side: usize = args[2].parse()?; for n in &args[3..] { let Some(b) = f.read(&format!("{n}_c")) else { println!("{n}: not there"); continue }; let p = convert::svg::picture(files::block(&b, b"DATA").unwrap_or(&b), side); let mut e = png::Encoder::new(std::fs::File::create(args[1].replace("%", n.rsplit('/').next().unwrap_or("").trim_end_matches(".vsvg")))?, side as u32, side as u32); e.set_color(png::ColorType::Grayscale); e.write_header()?.write_image_data(&p)?; } return Ok(()); }
    // `--told <model>...`: what models say about themselves, such as into which pieces they break.
    if args.first().is_some_and(|a| a == "--told") { let game = files::find_game()?; let f = files::GameFiles::open(&game, &[])?; for m in &args[1..] { match f.read(&format!("{m}_c")).and_then(|b| convert::kv_data(&b)) { Some(d) => println!("== {m}\n{}", d["m_modelInfo"]["m_keyValueText"].text()), None => println!("== {m}: not there") } } return Ok(()); }
    if args.first().is_some_and(|a| a == "--sizes") { let game = files::find_game()?; convert::dress::list(&files::GameFiles::open(&game, &[])?, &args[1..]); return Ok(()); }
    // `--looks <model>,<model>`: single models, such as agents, knives and gloves.
    if args.first().is_some_and(|a| a == "--looks") {
        use rayon::prelude::*;
        let game = files::find_game()?; let (files, version) = (files::GameFiles::open(&game, &[])?, files::game_version(&game));
        args[1].split(',').collect::<Vec<_>>().par_iter().for_each(|m| if let Err(e) = convert::looks::look(&files, &version, m).and_then(|l| convert::looks::write(&home().join("cache/looks").join(m.trim_end_matches(".vmdl").replace('/', "~")), &l)) { eprintln!("Error: {m}: {e:#}"); });
        return Ok(());
    }
    // `--models [<folder>]`: players, weapons, movements, skins, sounds and effects.
    if args.first().is_some_and(|a| a == "--models") { let t = Instant::now(); let out = args.get(1).filter(|a| !a.starts_with("--")).map_or_else(|| home().join("cache"), PathBuf::from); convert::shared(&out, &|m| println!("{}", trf!("{m} ({:.1} s)", "{m} ({:.1}초)", t.elapsed().as_secs_f32())))?; println!("{}", trf!("Done ({:.1} s)", "완료 ({:.1}초)", t.elapsed().as_secs_f32())); return Ok(()); }
    if args.first().is_some_and(|a| a == "--check-clips") { return convert::clips::check(&files::GameFiles::open(&files::find_game()?, &[])?, &home()); }
    if args.first().is_some_and(|a| a == "--check-looks") { let game = files::find_game()?; return convert::looks::check(&files::GameFiles::open(&game, &[])?, &files::game_version(&game), &home()); }
    // `--convert <map> [<folder>]`: into the cache, or somewhere else to compare.
    // `--prepare <map>`: the same, unless it has been done for this version of the game.
    if args.first().is_some_and(|a| a == "--convert" || a == "--prepare") {
        let t = Instant::now(); let (home, name) = (home(), &args[1]);
        if args[0] == "--prepare" && library::map_ready(&home, name, &files::game_version(&files::find_game()?)) { return Ok(()); }
        let out = args.get(2).map_or_else(|| home.join("cache/maps").join(name), |o| PathBuf::from(o).join(name));
        convert::whole(name, &out, &|m| println!("{}", trf!("{m} ({:.1} s)", "{m} ({:.1}초)", t.elapsed().as_secs_f32())))?;
        println!("{}", trf!("Done ({:.1} s)", "완료 ({:.1}초)", t.elapsed().as_secs_f32()));
        return Ok(());
    }
    // `--dress <map>`: what the finest quality puts into a map besides its own things.
    if args.first().is_some_and(|a| a == "--dress") {
        let (t, name, game) = (Instant::now(), &args[1], files::find_game()?); let dir = home().join("cache/maps").join(name); let f = files::GameFiles::open(&game, &convert::map::packages(&game, name))?;
        convert::dress::dress(&f, &files::game_version(&game), name, &dir, &|m| println!("{}", trf!("{m} ({:.1} s)", "{m} ({:.1}초)", t.elapsed().as_secs_f32())))?; println!("{}", trf!("Done ({:.1} s)", "완료 ({:.1}초)", t.elapsed().as_secs_f32())); return Ok(());
    }
    // `--in <package file> <part of a name> [<block>]`: what a package holds, or one file of it.
    if args.first().is_some_and(|a| a == "--in") {
        let game = files::find_game()?; let p = PathBuf::from(&args[1]); let f = files::GameFiles::open(&game, &[if p.is_absolute() { p } else { game.join("csgo/maps").join(p) }])?;
        if let Some(b) = args.get(3) {
            let d = f.read(&args[2]).context("no such file")?;
            if b == "?" { for (n, at, len) in files::blocks(&d) { println!("{} {at} {len}", String::from_utf8_lossy(&n)); } } else { let j = kv3::parse(files::block(&d, &b.as_bytes()[..4].try_into()?).context("no such block")?)?.json(); match args.get(4) { Some(o) => std::fs::write(o, serde_json::to_vec(&j)?)?, None => println!("{j}") } }
        } else { let mut l: Vec<_> = f.names().filter(|n| n.contains(&args[2])).collect(); l.sort(); for n in l { println!("{n}"); } }
        return Ok(());
    }
    if args.first().is_some_and(|a| a == "--text") { use std::io::Write; std::io::stdout().write_all(&files::GameFiles::open(&files::find_game()?, &[])?.read(&args[1]).context("no such file")?)?; return Ok(()); }
    if args.first().is_some_and(|a| a == "--kv3") { let f = files::GameFiles::open(&files::find_game()?, &[])?; let b = f.read(&args[1]).context("no such file")?; if let Some(o) = args.get(3) { let n: [u8; 4] = args[2].as_bytes().try_into()?; std::fs::write(o, files::block(&b, &n).context("no such block")?)?; return Ok(()); } println!("{:#?}", kv3::parse(files::block(&b, b"DATA").context("no DATA")?)?); return Ok(()); }
    if args.first().is_some_and(|a| a == "--library") {
        let t = Instant::now();
        let l = library::scan(&home());
        println!("{} demos in {:.0} ms", l.len(), t.elapsed().as_secs_f32() * 1000.0);
        for d in l.iter().take(3) { println!("{} {} {} {} {}", d.id, d.game, d.map, d.size, library::parsed(&home(), &d.id).is_some()); }
        println!("{}", l.iter().map(|d| d.id.as_str()).collect::<Vec<_>>().join(","));
        let t = Instant::now();
        let h = library::Highlights::start(&home(), &l);
        while h.done.load(std::sync::atomic::Ordering::Relaxed) < l.len() && t.elapsed().as_millis() < 1500 { std::thread::sleep(std::time::Duration::from_millis(5)); }
        println!("{} indexed in {:.0} ms", h.done.load(std::sync::atomic::Ordering::Relaxed), t.elapsed().as_secs_f32() * 1000.0);
        for k in [vec![], vec!["ace"], vec!["noscope", "jump"], vec!["bhop"], vec!["hs"]] {
            let t = Instant::now(); let r = h.search(&l, &library::Query { kinds: k.clone(), ..Default::default() }).0;
            println!("{k:?}: {} demos {} moments {:.1} ms", r.len(), r.iter().map(|m| m.moments.len()).sum::<usize>(), t.elapsed().as_secs_f32() * 1000.0);
        }
        println!("{:?}", h.people("").iter().take(2).map(|p| (p.demos, p.kills)).collect::<Vec<_>>());
        return Ok(());
    }
    // `--find <map> <areas or -> <mine|theirs> <player or -> [kinds or -] [weapons]`: how many moments a search finds. Areas are c:x,y,r and b:x,y,x,y with ; between them, weapons are numbers.
    if args.first().is_some_and(|a| a == "--find") {
        let l = library::scan(&home()); let (h, t) = (library::Highlights::start(&home(), &l), Instant::now());
        while h.done.load(std::sync::atomic::Ordering::Relaxed) < l.len() && t.elapsed().as_secs() < 4 { std::thread::sleep(std::time::Duration::from_millis(20)); }
        for q in args[1..].split(|a| a == "+") {
            let at = |i: usize| q.get(i).filter(|a| *a != "-").cloned().unwrap_or_default();
            let query = library::Query { map: at(0), areas: at(1).split(';').filter_map(|a| { let (k, n) = a.split_once(':')?; let n: Vec<f32> = n.split(',').filter_map(|x| x.parse().ok()).collect(); Some(library::Area { round: k == "c", a: [n[0], n[1]], b: if k == "c" { [n[0] + n[2], n[1]] } else { [n[2], n[3]] }, z: [-1e9, 1e9] }) }).collect(), theirs: at(2) == "theirs", players: at(3).split(',').filter(|p| !p.is_empty()).map(String::from).collect(), kinds: at(4).split(',').filter_map(|k| library::KINDS.iter().find(|x| x.0 == k).map(|x| x.0)).collect(), guns: at(5).split(',').filter_map(|g| g.parse().ok()).collect() };
            let (r, p) = h.search(&l, &query); let n = r.iter().map(|m| m.moments.len()).sum::<usize>();
            println!("{} demos {} moments sum {} dots {}", r.len(), n, r.iter().flat_map(|m| m.moments.iter()).map(|m| m.k as u64).sum::<u64>(), p.len());
        }
        return Ok(());
    }
    // Looks through every demo that has not been yet, as the window does in the background, and says how far it is.
    if args.first().is_some_and(|a| a == "--index") {
        use std::sync::atomic::Ordering::Relaxed;
        let l = library::scan(&home()); let (h, t) = (library::Highlights::start(&home(), &l), Instant::now());
        loop { std::thread::sleep(std::time::Duration::from_secs(5)); let (d, f) = (h.done.load(Relaxed), h.failed.load(Relaxed)); println!("{d} of {} demos, {f} could not be read, {:.0} s", l.len(), t.elapsed().as_secs_f32()); if d + f >= l.len() { return Ok(()); } }
    }
    // `--acts <demo id> [<equipment>]`: what everybody's hands do and when, to find moments worth looking at.
    if args.first().is_some_and(|a| a == "--acts") {
        let d = demo::Demo::load(&home(), demo::Meta { id: args[1].clone(), ..Default::default() }, &Default::default())?; let want = args.get(2).and_then(|a| a.parse::<i32>().ok());
        if args.get(2).is_some_and(|a| a == "compare") { action::compare(&d); return Ok(()); }
        println!("{} frames for {:.0} ticks at {} a second", d.frames, d.last - d.first, d.rate);
        for (slot, l) in d.acts.iter().enumerate() { for a in l { let Some(o) = d.sample(a.k, slot) else { continue }; let eq = d.eq(o.weapon); if want.is_none_or(|w| w == eq) { println!("{:.0} {slot} {eq} {} duck {:.1} speed {:.0}", a.k, a.kind, o.duck, d.sample(a.k - 8.0, slot).map_or(0.0, |p| (o.x - p.x).hypot(o.y - p.y) * d.rate as f32 / 8.0)); } } }
        return Ok(());
    }
    // `--fires <demo id>...`: every molotov: when it began, for how long it burnt, how many spots there were and where the middle of them was.
    if args.first().is_some_and(|a| a == "--fires") {
        for id in &args[1..] { let Ok(d) = demo::Demo::load(&home(), demo::Meta { id: id.clone(), ..Default::default() }, &Default::default()) else { continue }; let hit = collide::Collision::load(&home().join("cache/maps").join(&d.map)).ok();
            let rate = d.rate; for f in &d.blazes { let Some(a) = f.list.first() else { continue }; let most = f.list.iter().max_by_key(|l| l.1.len()).unwrap(); let n = most.1.len().max(1) as f32; let m = [0, 1, 2].map(|i| most.1.iter().map(|p| p[i]).sum::<f32>() / n);
                println!("{id} {} {} {:.0} {:.1} s, {} spots, {:.0},{:.0},{:.0}", d.map, if fire::incendiary(&d, f) { "incendiary" } else { "molotov" }, a.0, (if f.end > 0.0 { f.end } else { f.list.last().unwrap().0 } - a.0) / d.rate, most.1.len(), m[0], m[1], m[2]);
                // Where it reaches the edge of what it burns on, and from where that can be seen.
                if let Some(hit) = &hit { let ledge = most.1.iter().find_map(|p| { let w = world::to_world(p[0], p[1], p[2]) + glam::vec3(0.0, 0.3, 0.0); [glam::Vec3::X, glam::Vec3::NEG_X, glam::Vec3::Z, glam::Vec3::NEG_Z].into_iter().find(|d| hit.ray(w, *d, 2.8).is_none() && hit.ray(w + *d * 0.8, glam::Vec3::NEG_Y, 1.2).is_none()).map(|d| (w, d)) });
                    if let Some((w, d)) = ledge { let e = w + d * 2.4 + glam::vec3(0.0, 1.1, 0.0); let v = (w - e).normalize(); println!("    ledge at {:.0}: at,{:.0},{:.0},{:.0},{:.0},{:.0}", a.0 + rate * 2.0, e.z / world::UNIT, e.x / world::UNIT, e.y / world::UNIT, v.x.atan2(v.z).to_degrees(), -v.y.asin().to_degrees()); } }
                // Who looks at it two seconds later, with nothing in between.
                let (k, at) = (a.0 + d.rate * 2.0, world::to_world(m[0], m[1], m[2]) + glam::vec3(0.0, 0.5, 0.0)); if let Some(hit) = &hit { for slot in 0..d.players.len() { let Some(o) = d.sample(k, slot).filter(|o| o.alive) else { continue }; let eye = world::to_world(o.x, o.y, o.z + 64.0 - 18.0 * o.duck); let v = at - eye; let l = v.length();
                    if l < 30.0 && v.dot(world::look_dir(o.yaw, o.pitch)) > l * 0.9 && hit.ray(eye, v / l, l).is_none() { println!("    seen at {k:.0} by {slot} ({}) from {l:.0} m", d.players[slot].name); } } } } }
        return Ok(());
    }
    // `--breaks <demo id>...`: what breaks or gets pushed in a demo, when, and from where it can be seen. With BREAKS in the environment `--shots` tells of everything else that gets hit.
    if args.first().is_some_and(|a| a == "--breaks") { for id in &args[1..] { let l = library::scan(&home()); let Some(m) = l.into_iter().find(|m| m.id == *id) else { println!("{id}: not there"); continue }; things::Things::list(&home(), &demo::Demo::load(&home(), m, &Default::default())?); } return Ok(()); }
    // `--board [all] <demo id>...`: the numbers of the page of a demo; without `all` only where the score does not add up.
    if args.first().is_some_and(|a| a == "--board") { let all = args.get(1).is_some_and(|a| a == "all"); let meta = library::scan(&home()); for id in args[1..].iter().filter(|a| *a != "all") {
        let Ok(d) = demo::Demo::load(&home(), meta.iter().find(|m| m.id == *id).cloned().unwrap_or(demo::Meta { id: id.clone(), ..Default::default() }), &Default::default()) else { println!("{id}: cannot be read"); continue }; let t = Instant::now(); let s = board::Sum::new(&std::rc::Rc::new(d)); let ms = t.elapsed().as_secs_f32() * 1000.0;
        let odd = s.told.is_some_and(|t| t != s.counted) || s.teams.iter().any(|t| t.is_empty() || t.len() > 10); if !all && !odd { continue; }
        println!("{id} {} {} rounds {}, counted {:?}, told {:?}, players {} and {}, {ms:.1} ms", s.teams.iter().flatten().count(), s.turns.len(), s.parts.iter().map(|p| format!("{}:{}", p[0], p[1])).collect::<Vec<_>>().join(" "), s.counted, s.told, s.teams[0].len(), s.teams[1].len());
        if all { for r in s.teams.iter().flatten() { println!("   {:>2} {:<24} {:>3} {:>3} {:>3}  {:>5.1} {:>3} {:>4.0}% {:.2}", r.slot, r.name, r.kills, r.deaths, r.assists, r.damage, r.heads, r.kast * 100.0, r.rating); } }
    } return Ok(()); }
    // `--tables <folder> <demo id>`: what "Export" writes, into a folder of one's own choice.
    if args.first().is_some_and(|a| a == "--tables") { let m = library::scan(&home()).into_iter().find(|m| m.id == args[2]).ok_or_else(|| anyhow::anyhow!("not there"))?; let ranks = ranks::read(&home(), &m); let mut s = board::Sum::new(&std::rc::Rc::new(demo::Demo::load(&home(), m, &Default::default())?)); s.ranks = ranks; println!("{} files", tabs::write(&s, std::path::Path::new(&args[1]))?); return Ok(()); }
    // `--event <file.vsndevts> <name>...`: sound events of the game as they are written, with what they are based on.
    if args.first().is_some_and(|a| a == "--event") { let game = files::find_game()?; let f = files::GameFiles::open(&game, &[])?; let b = f.read(&format!("{}_c", args[1])).ok_or_else(|| anyhow::anyhow!("not there"))?; let k = kv3::parse(files::block(&b, b"DATA").unwrap_or(&b))?;
        for n in &args[2..] { if n == "list" { if let kv3::Kv::Map(m) = &k { let mut l: Vec<_> = m.keys().collect(); l.sort(); println!("{l:?}"); } continue; } let mut n = n.clone(); while !n.is_empty() { println!("== {n}: {:?}", k[n.as_str()]); n = k[n.as_str()]["base"].text().to_string(); } } return Ok(()); }
    // `--kicks <weapon>...`: how each shot of a burst throws the aim, up and aside.
    if args.first().is_some_and(|a| a == "--kicks") { let g: play::Guns = serde_json::from_slice(&std::fs::read(home().join("cache/fx/guns.json"))?)?; for a in &args[1..] { let Some(x) = a.parse().ok().and_then(|e: i32| g.get(&e)) else { continue }; println!("{a}: {x:?}"); println!("   {}", (0..12).map(|i| { let k = x.throws(i as f32, 0); format!("{:.1},{:.1}", k.x, k.y) }).collect::<Vec<_>>().join("  ")); } return Ok(()); }
    // `--walk <demo id> [how many]`: whether those who are played by hand can get around on a map.
    // `--throws <id>...`: how close our grenades fly to those in demos.
    // `--moments <film.json>`: how many moments are laid over each other for the pictures of a film.
    if args.first().is_some_and(|a| a == "--moments") {
        let m: movie::Movie = serde_json::from_slice(&std::fs::read(&args[1])?)?; let tables = m.tables(); let most = blur::most(m.look.blur); let (mut pictures, mut all, mut by) = (0usize, 0usize, [0usize; 65]);
        for (c, t) in m.clips.iter().zip(&tables) { let d = demo::Demo::load(&home(), demo::Meta { id: c.demo.clone(), ..Default::default() }, &Default::default())?; let slot = c.slot(&d); let long = *t.last().unwrap_or(&0.0); let (n, h) = ((long * m.fps as f64) as usize, m.size[1] as f32); let mut some = 0;
            for i in 0..n { let u = i as f64 / m.fps as f64; let k = (c.tick(t, u), c.tick(t, u + m.look.blur as f64 / m.fps as f64)); let Some((p, yaw, pitch)) = d.smooth(k.0, slot) else { some += most; continue }; let up = bodycam::lens(16.0 / 9.0, 0.0).up;
                let eye = world::Camera { eye: world::to_world(p[0], p[1], p[2] + 60.0), dir: world::look_dir(yaw, pitch), fov: 73.74, aspect: 16.0 / 9.0, near: 0.05, far: 1200.0, hands: world::HANDS, roll: 0.0 }; let x = blur::count(most, &d, slot, k, &eye, h * 0.5 / up, h, true); some += x; by[x] += 1; }
            println!("{} {}: {n} pictures, {:.1} moments each", d.map, c.demo, some as f32 / n.max(1) as f32); pictures += n; all += some; }
        println!("altogether {:.2} instead of {most}; {}", all as f32 / pictures.max(1) as f32, by.iter().enumerate().filter(|b| *b.1 > 0).map(|(i, b)| format!("{i}:{:.0}%", *b as f32 * 100.0 / pictures.max(1) as f32)).collect::<Vec<_>>().join(" ")); return Ok(());
    }
    if args.first().is_some_and(|a| a == "--throws") { for id in &args[1..] { let d = demo::Demo::load(&home(), demo::Meta { id: id.clone(), ..Default::default() }, &Default::default())?; let w = collide::Collision::load(&home().join("cache/maps").join(&d.map))?; let m = collide::Moves::load(&home(), &d.map, &w)?; nades::check(&d, &w, &m); } return Ok(()); }
    if args.first().is_some_and(|a| a == "--walk") { let l = library::scan(&home()); let m = l.into_iter().find(|m| m.id == args[1]).unwrap_or(demo::Meta { id: args[1].clone(), ..Default::default() }); let d = demo::Demo::load(&home(), m, &Default::default())?; let w = collide::Collision::load(&home().join("cache/maps").join(&d.map))?; println!("{}", d.map); let m = collide::Moves::load(&home(), &d.map, &w).map_err(|e| eprintln!("{e:#}")).ok().filter(|_| std::env::var_os("BARE").is_none()); play::check(&d, &w, m.as_ref(), args.get(2).and_then(|n| n.parse().ok()).unwrap_or(200)); return Ok(()); }
    // `--killed <demo id>...`: the first kill with every weapon: map, tick, player, weapon, headshot and how many in the round.
    if args.first().is_some_and(|a| a == "--killed") { for id in &args[1..] { let d = demo::Demo::load(&home(), demo::Meta { id: id.clone(), ..Default::default() }, &Default::default())?; let mut seen = std::collections::HashSet::new(); for k in d.kills.iter().filter(|k| k.a >= 0 && k.a != k.v) { let n = d.kills.iter().filter(|x| x.a == k.a && x.k <= k.k && d.round_at(k.k).is_some_and(|r| x.k >= r.k)).count(); if seen.insert(d.eq(k.w)) || n >= 5 { println!("{id} {} {} player {} {}eq {} {}{} x{n}", d.map, k.k, k.a, if d.lefts.get(k.a as usize) == Some(&true) { "left-handed " } else { "" }, d.eq(k.w), if k.hs { "hs " } else { "" }, if d.sample(k.k, k.a as usize).is_some_and(|o| o.has(demo::flag::SCOPED)) { "scoped" } else { "" }); } } } return Ok(()); }
    // `--walls <demo id> [smoke]`: moments at which somebody with a long gun looks at a wall right in front of them: tick, player, gun and how far it is.
    if args.first().is_some_and(|a| a == "--walls") {
        let d = demo::Demo::load(&home(), demo::Meta { id: args[1].clone(), ..Default::default() }, &Default::default())?; let hit = collide::Collision::load(&home().join("cache/maps").join(&d.map))?; let mut last = vec![0.0; d.players.len()];
        // With `smoke`: at which somebody stands in smoke, and how far from its middle.
        if args.get(2).is_some_and(|a| a == "smoke") { for e in d.events("smoke") { for slot in 0..d.players.len() { for t in [2.0, 5.0, 8.0, 11.0] { let k = e.k + t * d.rate; let Some(o) = d.sample(k, slot).filter(|o| o.alive && d.eq(o.weapon) < 400) else { continue }; let far = world::to_world(o.x, o.y, o.z).distance(world::to_world(e.pos[0], e.pos[1], e.pos[2])); if far < 3.6 { println!("{k:.0} {slot} {} {far:.1}", d.eq(o.weapon)); } } } } return Ok(()); }
        let mut k = d.first; while k < d.last { for slot in 0..d.players.len() { let Some(o) = d.sample(k, slot).filter(|o| o.alive && (300..=311).contains(&d.eq(o.weapon))) else { continue }; if k - last[slot] < 1500.0 { continue; }
            if let Some(h) = hit.ray(world::to_world(o.x, o.y, o.z + 64.0 - 18.0 * o.duck), world::look_dir(o.yaw, o.pitch), 0.62) { last[slot] = k; println!("{k:.0} {slot} {} {:.2}", d.eq(o.weapon), h.dist); } } k += 16.0; }
        return Ok(());
    }
    // `--zaps <demo id>...`: every shot with a Zeus, and whom it killed.
    if args.first().is_some_and(|a| a == "--zaps") {
        for id in &args[1..] { let Ok(d) = demo::Demo::load(&home(), demo::Meta { id: id.clone(), ..Default::default() }, &Default::default()) else { continue }; for (p, l) in d.shots.iter().enumerate() { for s in l.iter().filter(|s| d.eq(s.w) == 401 && !zeus::empty(&d, s)) { let v = d.kills.iter().find(|k| k.a == p as i32 && d.eq(k.w) == 401 && (k.k - s.k).abs() < 8.0); println!("{id} {} {:.0},{p} {}; held after (seconds: ammo, meter) {}", d.map, s.k, v.map_or("missed".into(), |k| format!("killed {} at {:.0}", k.v, k.k)), [-0.1f64, 0.1, 1.0, 3.0, 6.0, 12.0, 20.0, 29.0, 31.0].iter().filter_map(|t| { let k = s.k + t * d.rate; let o = d.sample(k, p).filter(|o| o.alive && d.eq(o.weapon) == 401)?; let m = zeus::meter(&d, p, k); Some(format!("{t}: {}, {:.0}", o.ammo, m[0] * 128.0)) }).collect::<Vec<_>>().join(" | ")); } } }
        return Ok(());
    }
    // `--sway <demo id> <slot> <from tick> <to tick>`: how fast somebody turns, and how far a raised scope trails behind, tick by tick.
    if args.first().is_some_and(|a| a == "--sway") {
        let d = demo::Demo::load(&home(), demo::Meta { id: args[1].clone(), ..Default::default() }, &Default::default())?; let n = |i: usize| args[i].parse::<f64>().unwrap_or(0.0); let (slot, mut k) = (n(2) as usize, n(3));
        while k <= n(4) { let (a, b) = (d.smooth(k - 1.0, slot), d.smooth(k, slot)); if let (Some(a), Some(b)) = (a, b) { let t = scope::trailing(&d, k, slot); println!("{k:.0} raised {:.2} turns {:7.1} {:7.1} degrees/s, trails {:5.2} {:5.2}", scope::raised(&d, k, slot, false, irons::Aim::Off, &|_| 0.0), ((b.1 - a.1 + 540.0).rem_euclid(360.0) - 180.0) * d.rate as f32, (b.2 - a.2) * d.rate as f32, t[0], t[1]); } k += 1.0; }
        return Ok(());
    }
    // `--scoped <demo id>...`: moments at which somebody has been looking through a scope for a while, for every gun and zoom.
    if args.first().is_some_and(|a| a == "--scoped") {
        for id in &args[1..] {
            let d = demo::Demo::load(&home(), demo::Meta { id: id.clone(), ..Default::default() }, &Default::default())?; let mut n = std::collections::HashMap::<(i32, i32), i32>::new();
            for slot in 0..d.players.len() { let (mut k, mut since) = (d.first, 0); while k < d.last { let o = d.sample(k, slot).filter(|o| o.alive && o.has(demo::flag::SCOPED)); since = if o.is_some() { since + 1 } else { 0 }; if let (12, Some(o)) = (since, o) { let c = n.entry((d.eq(o.weapon), d.zoom(slot, k))).or_default(); *c += 1; if *c <= 4 { println!("{id} {} weapon {} zoom {}: {k:.0},{slot} speed {:.1} duck {:.1}", d.map, d.eq(o.weapon), d.zoom(slot, k), d.velocity(slot, k).length(), o.duck); } } k += 4.0; } }
        } return Ok(());
    }
    // `--grips`: how far the gun moves in either hand in every clip of the bodies.
    if args.first().is_some_and(|a| a == "--grips") { return actors::grips(&home()); }
    // `--lenses`: the pieces of glass in the scopes of guns: where they are in the model, how large, and which way they face.
    if args.first().is_some_and(|a| a == "--shapes") { return store::shapes(&home(), Path::new(&args[1])); }
    if args.first().is_some_and(|a| a == "--cuffs") { return cuffs::check(&home(), &args[1..]); }
    if args.first().is_some_and(|a| a == "--wrists") { return store::wrists(&home(), args[1].parse()?, &args[2..]); }
    if args.first().is_some_and(|a| a == "--lenses") { return store::lenses(&home()); }
    // `--blinds <demo id>`: who could not see for how long, with the angle at which the flashbang stood to their view and how far away it was.
    if args.first().is_some_and(|a| a == "--blinds") {
        let d = demo::Demo::load(&home(), demo::Meta { id: args[1].clone(), ..Default::default() }, &Default::default())?; let bangs = d.other.get("flash").map_or(&[][..], |l| l);
        for kind in ["flash", "he", "smoke", "decoy"] { let l = d.other.get(kind).map_or(&[][..], |l| l); eprintln!("{kind}: {} in all, {} of them right after another of the same", l.len(), l.windows(2).filter(|w| w[1].k - w[0].k < 8.0 && w[1].id == w[0].id).count()); if args.len() > 3 { for e in l.iter().take(4) { eprintln!("   {} {:?} {:?} {}", e.k, e.id, e.pos, e.p); } } }
        // `around <map>`: who had a flashbang go off behind a corner before them instead; `seen <map>`: who had it in view from afar.
        if let Some(way) = args.get(2).filter(|a| ["around", "seen"].contains(&a.as_str())) { let hidden = way == "around";
            let hit = collide::Collision::load(&home().join("cache/maps").join(&args[3]))?;
            for e in bangs { let at = world::to_world(e.pos[0], e.pos[1], e.pos[2]) + glam::vec3(0.0, 0.12, 0.0); for slot in 0..d.players.len() { let Some(o) = d.sample(e.k, slot).filter(|o| o.alive) else { continue };
                let v = at - world::to_world(o.x, o.y, o.z + 64.0 - 18.0 * o.duck); let l = v.length(); let a = v.normalize().dot(world::look_dir(o.yaw, o.pitch)).clamp(-1.0, 1.0).acos().to_degrees();
                if (l < 22.0) == hidden && l < 45.0 && a < 38.0 && hit.ray(at - v, v / l, l - 0.1).is_some() == hidden { println!("{:.0},{slot} {l:.1} m, {a:.0} degrees, from {:.0},{:.0},{:.0},{:.0},{:.0}", e.k, o.x, o.y, o.z + 64.0, o.yaw, o.pitch); } } }
            return Ok(());
        }
        for (slot, l) in d.blinds.iter().enumerate() { for b in l { let Some(o) = d.sample(b.k, slot) else { continue }; let eye = world::to_world(o.x, o.y, o.z + 64.0 - 18.0 * o.duck);
            let near = bangs.iter().filter(|e| (e.k - b.k).abs() < 5.0 && e.pos != [0.0; 3]).map(|e| world::to_world(e.pos[0], e.pos[1], e.pos[2]) - eye).min_by(|a, b| a.length().total_cmp(&b.length()));
            let arm = (0..(b.s * d.rate) as usize).map(|i| b.k + i as f64).filter(|k| action::shields(&d, *k, slot, &[]) > 0.98).filter_map(|k| d.sample(k, slot).map(|o| (k, d.eq(o.weapon), o.duck))).collect::<Vec<_>>(); if let Some(a) = arm.get(arm.len() / 2) { print!("arm {:.0},{slot} weapon {} duck {:.1} | ", a.0, a.1, a.2); } println!("{:.0} {slot} {:.2} s, {}, {}", b.k, b.s, near.map_or("?".into(), |v| format!("{:.0} degrees, {:.1} m", v.normalize().dot(world::look_dir(o.yaw, o.pitch)).clamp(-1.0, 1.0).acos().to_degrees(), v.length())), if b.first < b.k { "still blind from the one before" } else { "" }); } }
        return Ok(());
    }
    // `--rays <demo id> <tick,slot>...`: what a player's ears know of the place around them, and how everybody else would be heard there.
    if args.first().is_some_and(|a| a == "--rays") {
        let d = demo::Demo::load(&home(), demo::Meta { id: args[1].clone(), ..Default::default() }, &Default::default())?; let walls = collide::Collision::load(&home().join("cache/maps").join(&d.map))?; let t = Instant::now(); let space = acoustics::Space::new(&d.map, &walls)(); println!("{} triangles in {:.2} s", walls.tri.len(), t.elapsed().as_secs_f32());
        for a in &args[2..] {
            let v: Vec<f64> = a.split(',').filter_map(|x| x.parse().ok()).collect(); let (k, me) = (v[0], v[1] as usize); let at = |s: usize| d.sample(k, s).filter(|o| o.alive).map(|o| to_world(o.x, o.y, o.z + 60.0)); let Some(eye) = at(me) else { println!("{a}: dead"); continue };
            let t = Instant::now(); let e = acoustics::Ears::new(&space, eye); let took = t.elapsed().as_secs_f32() * 1000.0; println!("{a}: rings {:.2?} s, sky {:.2}, {took:.1} ms", e.rings, e.sky);
            let say = |n: String, p: &acoustics::Path, ms: f32| println!("   {n}: open {:.2}, straight {:.2} up to {:.0} Hz, echoes {}, tail {:.3}, {ms:.1} ms", p.open, p.straight, p.cut, p.echoes.iter().map(|e| format!("{:.3}", e.loud)).collect::<Vec<_>>().join(" "), p.rings);
            let t = Instant::now(); let p = acoustics::path(&space, &e, eye - glam::vec3(0.0, 0.25, 0.0), true, true); say("own".into(), &p, t.elapsed().as_secs_f32() * 1000.0);
            for s in (0..d.players.len()).filter(|s| *s != me) { if let Some(q) = at(s) { let t = Instant::now(); let p = acoustics::path(&space, &e, q, false, true); let seen = walls.ray(eye, (q - eye).normalize(), q.distance(eye)).is_none(); say(format!("{s} at {:.0} m{}", q.distance(eye), if seen { "" } else { ", behind something" }), &p, t.elapsed().as_secs_f32() * 1000.0); } }
        }
        return Ok(());
    }
    // `--parse-all [<how many>]`: reads all demos that have not been read yet, and says how far it is.
    if args.first().is_some_and(|a| a == "--parse-all") {
        use std::io::Write; use std::sync::atomic::Ordering::Relaxed;
        library::sweep(&home());
        let a = parse_all::All::start(&home(), &library::scan(&home()), args.get(1).and_then(|n| n.parse().ok()).unwrap_or(usize::MAX));
        let told = a.clone();
        std::thread::spawn(move || for l in std::io::stdin().lines().map_while(Result::ok) { match l.trim() { "stop" => told.stop.store(true, Relaxed), "busy" => told.watching.store(true, Relaxed), "free" => told.watching.store(false, Relaxed), _ => {} } });
        loop {
            let over = a.over.load(Relaxed);
            // Whoever started this has gone when nobody listens any more: then it ends, and the parsers with it.
            if writeln!(std::io::stdout(), "{}", serde_json::json!({ "all": a.all, "done": a.done.load(Relaxed), "failed": a.failed.load(Relaxed), "seconds": a.seconds(), "trouble": *a.trouble.lock().unwrap(), "over": over })).is_err() || over { return Ok(()); }
            std::thread::sleep(std::time::Duration::from_millis(500));
        }
    }
    // `--sweep`: removes unfinished files, as every start of the program does.
    if args.first().is_some_and(|a| a == "--sweep") { let (n, b) = library::sweep(&home()); println!("{n} files, {:.0} MB", b as f64 / 1e6); return Ok(()); }
    // `--folders [add <folder> | remove <folder> | parsed <folder or -> | carry]`: where demos are looked for and parsed ones are kept.
    if args.first().is_some_and(|a| a == "--folders") {
        let (h, dir) = (home(), args.get(2).map(PathBuf::from));
        match (args.get(1).map(String::as_str), dir) {
            (Some("add"), Some(d)) => folders::Folders::add(&h, &d)?, (Some("remove"), Some(d)) => folders::Folders::remove(&h, &d)?,
            (Some("parsed"), Some(d)) => folders::Folders::keep_in(&h, (d != Path::new("-")).then_some(d.as_path()))?,
            (Some("carry"), _) => folders::Folders::carry(&h)?, (None, _) => {} _ => bail!("add, remove, parsed or carry"),
        }
        println!("{}", serde_json::to_string(&folders::Folders::view(&h, &library::scan(&h)))?);
        return Ok(());
    }
    if args.first().is_some_and(|a| a == "--demo-info") {
        for id in &args[1..] {
            let t = Instant::now();
            let d = demo::Demo::load(&home(), demo::Meta { id: id.clone(), ..Default::default() }, &Default::default())?;
            println!("{id}: {} {} Hz, {} frames, {} rounds, {} players, {} kills, {} lying, {} fires, {:.0} ms", d.map, d.rate, d.frames, d.rounds.len(), d.players.len(), d.kills.len(), d.lying.len(), d.blazes.len(), t.elapsed().as_secs_f32() * 1000.0);
            let k = d.rounds.get(3).map_or(d.first, |r| r.k + 1000.5);
            for p in 0..3 { println!("  {:?} acts {} item {:?}", d.sample(k, p), d.acts[p].len(), d.item_at(p, k)); } for p in 0..d.players.len() { println!("  look {p} {:?}", d.look_at(p, k)); }
        }
        return Ok(());
    }
    if args.iter().any(|a| a == "--still" || a == "--shots") { let mut c = Checks { args, screen: None, result: Ok(()) }; EventLoop::new()?.run_app(&mut c)?; return c.result; }
    std::thread::spawn(|| { library::sweep(&home()); let _ = folders::Folders::carry(&home()); });
    short::begin(!args.iter().any(|a| a == "--script"));
    let mut app = app::App::new(args, home());
    EventLoop::new()?.run_app(&mut app)?;
    app.result
}
