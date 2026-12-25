//! Everything a shot or an explosion leaves behind: flash, tracer, hole, dust, sparks, blood and the spent case;
//! and grenades in flight and the planted bomb. All of it is worked out from the time that has passed, so it looks the same however the demo is wound.
use crate::actors::Actors;
use crate::collide::Collision;
use crate::demo::{Demo, Event, Shot, after, flag};
use crate::gfx::{Cards, Defines, Over, Programs, Screen, Stream, see_through};
use crate::probes::Probes;
use crate::recoil::{SCALE, punch_at};
use crate::sprites::{Decals, Info, Kind, Look, Mark, Sprites, hash};
use crate::store::Store;
use crate::things::{Struck, Things};
use crate::world::{Camera, Drawing, Light, UNIT, look_dir, to_world};
use anyhow::Result;
use glam::{Mat4, Vec3, Vec4, vec3};
use std::cell::OnceCell;
use std::collections::HashMap;
use std::rc::Rc;
use std::time::{Duration, Instant};

const FAST: f32 = 762.0; // metres per second of a tracer
const QUIET: [i32; 3] = [9, 107, 305];
pub fn pellets(eq: i32) -> (usize, f32) { match eq { 201 => (8, 0.062), 202 => (9, 0.04), 203 => (8, 0.045), 204 => (6, 0.04), _ => (1, 0.003) } }
fn case(eq: i32) -> &'static str { match eq { 201 | 203 => "mag7", 202 => "nova", 204 => "xm1014", 309 => "awp", 4 => "deagle", 106 => "p90", e if e < 200 => "glock", _ => "ak47" } }
pub const CASES: [&str; 8] = ["ak47", "glock", "awp", "deagle", "p90", "mag7", "nova", "xm1014"];
fn height(part: usize) -> f32 { match part { 1 => 63.0, 2 => 52.0, 3 => 42.0, 4 | 5 => 46.0, 6 | 7 => 20.0, 8 => 60.0, _ => 48.0 } }
pub fn nade(kind: &str) -> i32 { match kind { "Smoke Grenade" => 505, "Flashbang" => 504, "HE Grenade" => 506, "Molotov" => 502, "Incendiary Grenade" => 503, "Decoy Grenade" => 501, _ => 506 } }

/// What a surface throws up when it is hit: colour of the dust, how much of it, whether it sparks, how dark the hole is, and its pictures.
#[derive(Clone, Copy)]
struct Surface { c: [f32; 3], much: f32, sparks: bool, base: f32, group: &'static str }
fn surface(name: &str) -> Surface {
    let has = |l: &[&str]| l.iter().any(|w| name.contains(w));
    let (kind, group) = if has(&["wood", "branch", "furniture", "crate", "basket"]) { ("wood", "Impact.Wood") } else if has(&["vent"]) { ("metal", "Impact.Vent") } else if has(&["metal", "chain", "barrel", "dumpster", "vehicle", "grate", "steel", "weapon"]) { ("metal", "Impact.Metal") }
        else if has(&["sand"]) { ("sand", "Impact.Sand") } else if has(&["dirt", "mud", "gravel", "grass", "soil", "snow"]) { ("dirt", "Impact.Dirt") } else if has(&["glass", "window"]) { ("glass", "Impact.Glass") } else if has(&["plaster", "sheetrock", "wall"]) { ("stone", "Impact.Plaster") } else if has(&["tile", "ceramic", "pottery", "marble"]) { ("stone", "Impact.Tile") }
        else if has(&["brick"]) { ("stone", "Impact.Brick") } else if has(&["rock", "boulder", "stone"]) { ("stone", "Impact.Rock") } else if has(&["asphalt"]) { ("stone", "Impact.Asphalt") } else if has(&["carpet", "cloth", "upholstery", "mattress"]) { ("soft", "Impact.Upholstery") } else if has(&["cardboard", "paper", "foliage", "leaves"]) { ("soft", "Impact.Cardboard") } else if has(&["plastic", "rubber", "tire", "computer", "electr"]) { ("soft", "Impact.Plastic") } else { ("stone", "Impact.Concrete") };
    let (c, much) = match kind { "wood" => ([0.42, 0.3, 0.19], 0.8), "metal" => ([0.42; 3], 0.45), "dirt" => ([0.3, 0.23, 0.16], 1.3), "sand" => ([0.62, 0.5, 0.35], 1.4), "glass" => ([0.7, 0.75, 0.78], 0.6), "soft" => ([0.5, 0.47, 0.42], 0.7), _ => ([0.6, 0.57, 0.52], 1.0) };
    Surface { c, much, sparks: kind == "metal", base: match kind { "metal" => 0.22, "wood" => 0.2, _ => 0.32 }, group }
}

struct Body { at: Vec3, dir: Vec3, head: bool, helmet: bool }
struct Wall { at: Vec3, n: Vec3, dist: f32, kind: Surface, room: OnceCell<f32>, /// The thing it belongs to, and how far that had been moved by then.
    on: Option<(usize, u32, Mat4)> }
/// Way of one bullet: where it starts, where it ends and what it hits.
struct Path { from: Vec3, dir: Vec3, end: Vec3, dist: f32, body: Option<Body>, wall: Option<Wall>, blood: Option<Wall>, /// Things on its way that it went through.
    struck: Vec<(Struck, Wall)> }
struct Case { from: Vec3, v: Vec3, floor: f32, land: f32, stop: f32 }

pub struct Shots { era: u64, zeus: crate::zeus::Zeus, sprites: Sprites, decals: Decals, glow: Cards, paths: HashMap<usize, Rc<Vec<Path>>>, cases: HashMap<usize, Option<Case>>, ground: HashMap<(i64, bool), Option<(Vec3, Vec3)>>, beacon: Vec<[f32; 11]>, screen: Screen, pub pending: bool, /// Flashbangs that have just gone off.
    pub bangs: Vec<crate::bangs::Bang> }

fn wall(h: crate::collide::Hit) -> Wall { Wall { at: h.at, n: h.n, dist: h.dist, kind: surface(h.kind), room: OnceCell::new(), on: None } }
fn glowing(kind: Kind, s: &mut Sprites, p: Vec3, w: f32, c: [f32; 3], a: f32) { s.add(kind, p, w, w, 0.0, c, a, Look::default()); }

impl Shots {
    pub fn new(info: &Info, store: &Store, programs: &mut Programs) -> Result<Shots> {
        Ok(Shots { era: 0, zeus: crate::zeus::Zeus::new(info.zap.clone(), store, programs)?, bangs: vec![], sprites: Sprites::new(info, store, programs)?, decals: Decals::new(info, store, programs)?, glow: Cards::new(programs, include_str!("../shaders/glow.vert"), include_str!("../shaders/glow.frag"), &Defines::new(), &[("iPos", 3), ("iColor", 4), ("iShape", 4)])?, paths: HashMap::new(), cases: HashMap::new(), ground: HashMap::new(), beacon: vec![], screen: Screen::new(), pending: false })
    }
    pub fn clear(&mut self) { self.paths.clear(); self.cases.clear(); self.ground.clear(); }
    pub fn picture(&self, k: Kind) -> Option<crate::store::Tex> { self.sprites.picture(k) }
    pub fn pump(&mut self, stream: &mut Stream) { self.decals.pump(stream, &self.screen); }

    /// Forgets where bullets went, after something they could have met has turned out to be elsewhere.
    pub fn forget(&mut self) { self.paths.clear(); self.era += 1; }
    /// The directions of the bullets of one shot, and the things each of them met.
    pub fn ways(&mut self, demo: &Demo, i: usize, hit: &Collision, things: &Things) -> Vec<(Vec3, Vec<Struck>)> { self.paths(demo, i, hit, things).iter().map(|p| (p.dir, p.struck.iter().map(|s| s.0).collect())).collect() }

    fn paths(&mut self, demo: &Demo, i: usize, hit: &Collision, things: &Things) -> Rc<Vec<Path>> {
        if let Some(p) = self.paths.get(&i) { return p.clone(); }
        let (e, mut out) = (&demo.fire[i], vec![]);
        let eq = demo.eq(e.w);
        if let Some(s) = demo.sample(e.k, e.p).filter(|_| eq < 400 && eq > 0) {
            let (k, from, (n, wide)) = (punch_at(demo, e.p, e.k - 0.01), to_world(s.x, s.y, s.z + 64.0 - 18.0 * s.duck), pellets(eq));
            let (yaw, pitch) = (s.yaw + k.ay * SCALE + e.off[0], s.pitch + k.ax * SCALE + e.off[1]);
            let hits: Vec<_> = demo.hurts.iter().flat_map(|l| l[..after(l, e.k + 1.5)].iter().rev().take_while(|h| h.k >= e.k - 0.5)).filter(|h| h.a == e.p as i32 && h.v != h.a && demo.eq(h.w) < 400).copied().collect();
            for j in 0..n {
                let (a, r) = (hash(e.k, e.p as f64, j as f64) * std::f32::consts::TAU, wide * hash(e.k, j as f64, 5.0).sqrt().to_degrees());
                let mut p = Path { from, dir: look_dir(yaw + a.cos() * r, pitch + a.sin() * r), body: None, wall: None, blood: None, end: from, dist: 80.0, struck: vec![] };
                if let Some(h) = hits.get(j % hits.len().max(1)).filter(|_| n == 1 || j < hits.len() * 3) { if let Some(t) = demo.sample(h.k - 1.0, h.v.max(0) as usize) {
                    let at = to_world(t.x, t.y, t.z + height(h.g) * (1.0 - 0.28 * t.duck)); let along = (at - from).dot(p.dir);
                    // The recorded view is a tick old at times: the bullet went through the part that was hit.
                    if along > 0.2 { let near = from + p.dir * along; let d = near.distance(at); let near = near.lerp(at, if d > 0.16 { 1.0 - 0.16 / d } else { 0.0 }); p.dir = (near - from).normalize_or_zero(); p.body = Some(Body { at: near, dir: p.dir, head: h.g == 1, helmet: h.g == 1 && t.has(flag::HELMET) }); }
                } }
                if let Some(b) = &p.body { p.dist = b.at.distance(from); p.end = b.at; p.blood = hit.ray(b.at, b.dir, 4.4).map(wall); }
                else if let Some(h) = hit.ray(from, p.dir, 120.0) { p.dist = h.dist; p.end = h.at; p.wall = Some(wall(h)); } else { p.end = from + p.dir * 80.0; }
                for (stops, s, kind) in things.struck(from, p.dir, p.dist, e.k) {
                    let on = things.moved(s.part, s.object, e.k).map(|m| (s.part, s.object, m)); let w = || Wall { at: s.at, n: s.n, dist: s.dist, kind: surface(match kind { "pottery" => "tile", "food" => "dirt", "stone" => "concrete", k => k }), room: OnceCell::new(), on };
                    p.struck.push((s, w())); if stops && p.body.is_none() { p.dist = s.dist; p.end = s.at; p.wall = Some(w()); break; }
                }
                out.push(p);
            }
        }
        let r = Rc::new(out);
        self.paths.insert(i, r.clone());
        r
    }

    /// Sets up what is to be seen at a tick, and returns the flashes that light their surroundings, strongest first.
    #[allow(clippy::too_many_arguments)]
    pub fn update(&mut self, demo: &Demo, tick: f64, camera: &Camera, actors: &mut Actors, eyes: Option<usize>, probes: &Probes, hit: Option<&Collision>, things: &Things) -> [Vec4; 3] {
        let (rate, mut lights) = (demo.rate, Vec::<Vec4>::new());
        self.sprites.begin(); self.bangs.clear();
        let since = |k: f64| ((tick - k) / rate) as f32;
        if let Some(hit) = hit {
            for i in (0..after(&demo.fire, tick)).rev() {
                let e = demo.fire[i]; let t = since(e.k);
                if t >= 3.2 { break; }
                let eq = demo.eq(e.w);
                if eq >= 400 { continue; }
                let paths = self.paths(demo, i, hit, things);
                let Some(first) = paths.first() else { continue };
                let (own, quiet) = (Some(e.p) == eyes, QUIET.contains(&eq));
                let tip = if own { actors.tip } else { actors.muzzles.get(&e.p).copied() }.unwrap_or(first.from + first.dir * 0.8 - vec3(0.0, 0.12, 0.0));
                let h = |c: f64| hash(e.k, c, 0.0);
                if t < 0.045 {
                    let (a, w) = (1.0 - t / 0.045, crate::actors::flash_size(eq, quiet) * (0.9 + 0.35 * h(3.0)));
                    if !own { self.sprites.add(Kind::Flash, tip, w, w, h(0.0) * 6.3, [4.0, 2.0, 1.1], a * 0.85, Look::default()); if !quiet { glowing(Kind::Flare, &mut self.sprites, tip, w * 1.6, [3.0, 1.4, 0.6], a * 0.35); } }
                    if !quiet { lights.push(tip.extend(0.45 * a)); }
                }
                // A wisp of smoke at the muzzle.
                if !own && t < 0.5 && t > 0.02 { let (u, d) = (t / 0.5, first.dir); let r = 0.05 + 0.17 * u; self.sprites.add(Kind::Steam, tip + vec3(d.x * 0.25 * u, d.y * 0.2 * u + 0.12 * u, d.z * 0.25 * u), r, r, h(2.0) * 6.0, [0.8; 3], 0.16 * (1.0 - u), Look { seq: (h(9.0) * 4.0) as usize, play: u, ..Default::default() }); }
                for (j, p) in paths.iter().enumerate() { bullet(&mut self.sprites, &e, p, j, t, tip, camera, quiet, paths.len() > 1); }
                self.shell(demo, i, eq, t, first, actors, probes, own, hit);
            }
        }
        self.zeus.update(demo, tick, camera, actors, eyes, hit, &mut self.sprites, &mut lights);
        let recent = |kind: &str, seconds: f32| -> Vec<&Event> { let l = demo.events(kind); l[..after(l, tick)].iter().rev().take_while(|e| since(e.k) < seconds).collect() };
        for e in recent("he", 4.0) { self.blast(e.k, since(e.k), to_world(e.pos[0], e.pos[1], e.pos[2]), false, &mut lights); }
        for e in recent("exploded", 6.0) { if let Some(p) = bomb_at(demo, e.k) { self.blast(e.k, since(e.k), p, true, &mut lights); } }
        for e in recent("flash", 1.0) {
            let (p, t) = (to_world(e.pos[0], e.pos[1], e.pos[2]), since(e.k));
            // The game shows one soft picture of light, 256 units wide to each side, for a quarter of a second.
            if t < 0.25 { let a = 1.0 - t / 0.25; self.sprites.add(Kind::Blue, p, 6.5, 6.5, 0.0, [0.89, 0.81, 0.77], a, Look { lit: 0.0, ..Default::default() }); glowing(Kind::Flare, &mut self.sprites, p, 0.45, [5.0, 4.9, 4.6], a); }
            if t < crate::bangs::LASTS { self.bangs.push(crate::bangs::Bang { k: e.k, at: crate::bangs::source(p), since: t }); }
            for i in 0..5 { let (a, r) = (i as f32 * 2.4, 0.25 + t * 0.5); self.sprites.add(Kind::Puff, p + vec3(a.cos() * t * 0.5, t * 0.3, a.sin() * t * 0.5), r, r, a, [0.75, 0.75, 0.78], 0.22 * (1.0 - t), Look { play: hash(i as f64, 0.0, 0.0), ..Default::default() }); }
        }
        self.thrown(demo, tick, actors, probes);
        if let Some(hit) = hit { self.holes(demo, tick, hit, things); }
        things.dust(tick, rate, &mut self.sprites);
        let much = |v: &Vec4| if v.w > 100.0 { v.w - 100.0 } else { v.w }; lights.sort_by(|a, b| much(b).total_cmp(&much(a)));
        std::array::from_fn(|i| lights.get(i).copied().unwrap_or(Vec4::ZERO))
    }

    /// The empty case flies out to the right, drops and lies about for a moment.
    #[allow(clippy::too_many_arguments)]
    fn shell(&mut self, demo: &Demo, i: usize, eq: i32, t: f32, p: &Path, actors: &mut Actors, probes: &Probes, own: bool, hit: &Collision) {
        let late = matches!(eq, 309 | 306 | 202);
        if eq == 10 || t < 0.04 || late && t < 0.45 { return; }
        let (t, e) = (if late { t - 0.42 } else { t }, demo.fire[i]);
        let r = |n: i32| hash(e.k, e.p as f64, n as f64 + 100.0);
        let c = self.cases.entry(i).or_insert_with(|| {
            let (s, d) = (demo.sample(e.k, e.p)?, p.dir);
            let right = vec3(-d.z, 0.0, d.x).normalize_or_zero();
            let from = p.from + d * if own { 0.34 } else { 0.42 } + right * if own { 0.13 } else { 0.16 } - vec3(0.0, if own { 0.1 } else { 0.16 }, 0.0);
            let v = right * (4.4 + 1.3 * r(1)) + d * ((r(2) - 0.4) * 0.6) + vec3(0.0, 1.3 + 0.6 * r(3), 0.0) + demo.velocity(e.p, e.k) * 0.9;
            // Until the first wall, then straight down from there.
            let flat = v.x.hypot(v.z).max(1e-6);
            let reach = hit.ray(from, vec3(v.x, 0.0, v.z) / flat, 4.0).map_or(99.0, |w| (w.dist - 0.03).max(0.05));
            let fall = |f: f32| (v.y + (v.y * v.y + 2.0 * 15.24 * (from.y - f).max(0.0)).sqrt()) / 15.24;
            let mut floor = s.z * UNIT;
            let along = reach.min(flat * fall(floor)) / flat;
            floor = hit.below(vec3(from.x + v.x * along, from.y + 0.1, from.z + v.z * along), 12.0).unwrap_or(floor);
            Some(Case { from, v, floor, land: fall(floor), stop: reach / flat })
        });
        let Some(c) = c else { return };
        let (f, on) = (t.min(c.land), t - c.land);
        let slide = f.min(c.stop) + if on > 0.0 { 0.12 * (1.0 - (-on * 6.0).exp()) } else { 0.0 };
        let y = if on > 0.0 { c.floor + 0.012 + (0.9 * on - 7.6 * on * on).max(0.0) } else { c.from.y + c.v.y * f - 7.62 * f * f };
        let (still, spin) = (on > 0.35, t * (9.0 + 16.0 * r(4)));
        actors.shell(probes, case(eq), vec3(c.from.x + c.v.x * slide, y, c.from.z + c.v.z * slide), if still { r(5) * 6.3 } else { spin }, if still { 0.0 } else { spin * 0.7 });
    }

    /// An explosion: flash, fire that turns to smoke, sparks and thrown up dirt. The bomb's is much larger than a grenade's.
    fn blast(&mut self, k: f64, t: f32, p: Vec3, bomb: bool, lights: &mut Vec<Vec4>) {
        let (s, r, size, long) = (&mut self.sprites, |n: i32| hash(k, n as f64, 0.0), if bomb { 6.0f32 } else { 1.0 }, if bomb { 2.6f32 } else { 1.0 });
        let up = |y: f32| vec3(0.0, y, 0.0);
        if t < 0.2 * long { let u = t / (0.2 * long); let w = (1.6 + 1.9 * u) * size * 1.3; glowing(Kind::Flare, s, p + up(0.4 * size), w, [16.0, 8.5, 4.2], (1.0 - u).powf(1.2)); s.add(Kind::Flash, p + up(0.4 * size), w * 0.7, w * 0.7, r(1) * 6.0, [7.0, 3.6, 1.6], 1.0 - u, Look::default()); }
        if t < 0.45 * long { lights.push((p + up(0.6 * size)).extend(if bomb { 14.0 } else { 5.0 } * (1.0 - t / (0.45 * long)).powi(2))); }
        for i in 0..if bomb { 70 } else { 16 } {
            let u = t / ((1.4 + 1.6 * r(i * 7 + 2)) * long);
            if u >= 1.0 { continue; }
            let (a, rise, far) = (r(i * 7 + 3) * 6.283, if i % 3 == 0 { 1.4 + r(i * 7 + 4) * 1.6 } else { 0.15 + 0.5 * r(i * 7 + 4) }, (1.0 - (-t * (5.0 / long)).exp()) * (0.5 + 1.5 * r(i * 7 + 5)) * size);
            let (w, hot, g) = ((0.35 + 0.35 * r(i * 7 + 6)) * (1.0 + 2.1 * (1.0 - (-u * 3.0).exp())) * size, (1.0 - t / (0.32 * long)).max(0.0), 0.2 + 0.12 * r(i * 7 + 7));
            s.add(Kind::Puff, p + vec3(a.cos() * far, 0.2 * size + rise * (1.0 - (-t * 3.2).exp()) * size * 0.8 + 0.15 * t, a.sin() * far), w, w, a + t * 0.2, [g + hot * 7.0, g * 0.93 + hot * 2.6, g * 0.86 + hot * 0.6], 0.62 * (t * 30.0 + 0.3).min(1.0) * (1.0 - u).powf(1.3), Look { play: r(i), lit: if hot > 0.4 { 0.0 } else { 1.0 }, ..Default::default() });
        }
        if t < 0.6 * long { for i in 0..9 { let (a, rise, u) = (i as f32 * 0.698 + r(i), 0.5 + 1.1 * r(i + 60), t / (0.6 * long)); let (len, d) = ((0.7 + 2.3 * (1.0 - (-u * 4.0).exp())) * size * (0.7 + 0.6 * r(i + 70)), vec3(a.cos(), rise, a.sin()) / 1f32.hypot(rise)); s.add(Kind::Burst, p + d * len * 0.55, len * 0.32, len * 0.6, 0.0, [0.2, 0.17, 0.14], 0.9 * (1.0 - u), Look { axis: -d, ..Default::default() }); } }
        for i in 0..26 {
            let u = t / ((0.15 + 0.55 * r(i + 90)) * long);
            if u >= 1.0 { continue; }
            let (a, rise, v, q) = (r(i + 120) * 6.283, r(i + 150) * 1.1, (6.0 + 15.0 * r(i + 180)) * size.sqrt(), (1.0 - (-2.2 * t).exp()) / 2.2);
            let d = vec3(a.cos(), rise, a.sin()) / 1f32.hypot(rise);
            s.add(Kind::Beam, p + d * v * q + up(0.2 - 4.9 * t * t), 0.012 * size.sqrt(), 0.16 * (1.0 - u * 0.6) * size.sqrt(), 0.0, [12.0, 6.5, 2.0], 1.0 - u, Look { axis: d - up(9.8 * t / v), ..Default::default() });
        }
    }

    /// Grenades in flight, and the planted bomb with its light.
    fn thrown(&mut self, demo: &Demo, tick: f64, actors: &mut Actors, probes: &Probes) {
        let (rate, now, l) = (demo.rate, tick / demo.rate, demo.events("nade"));
        self.beacon.clear();
        for e in l[..after(l, tick)].iter().rev().take_while(|e| tick - e.k < 30.0 * rate) {
            let p = &e.path;
            if p.len() < 2 || (p[p.len() - 1][0] as f64) < tick { continue; }
            let j = p.partition_point(|x| (x[0] as f64) < tick).clamp(1, p.len() - 1);
            let (a, b) = (p[j - 1], p[j]);
            let u = if b[0] > a[0] { ((tick - a[0] as f64) / (b[0] - a[0]) as f64).clamp(0.0, 1.0) as f32 } else { 0.0 };
            let (from, to) = (vec3(a[1], a[2], a[3]), vec3(b[1], b[2], b[3]));
            actors.drop(probes, nade(&e.kind), from.lerp(to, u).to_array(), if from.distance(to) < 0.2 { 1.2 } else { (now * 9.0 % std::f64::consts::TAU) as f32 });
        }
        let Some((r, planted)) = demo.round_at(tick).and_then(|r| Some((r, r.planted.filter(|p| *p <= tick)?))) else { return };
        if demo.events("exploded").iter().any(|e| e.k >= r.k && e.k <= tick) { return; }
        let b = demo.events("bomb");
        let Some(p) = b[..after(b, tick)].last().map(|b| b.pos).filter(|p| p[0] != 0.0 || p[1] != 0.0) else { return };
        actors.drop(probes, 404, [p[0], p[1], p[2] + 1.0], 0.0);
        let (left, p) = (40.0 - (tick - planted) / rate, to_world(p[0], p[1], p[2]));
        if (now / (left / 40.0).max(0.15)).fract() < 0.25 { self.beacon.push([p.x, p.y + 0.2, p.z, 1.0, 0.12, 0.06, 0.9, 0.5, 1.0, 0.0, 0.0]); }
    }

    /// Every hole and stain of the round so far. Working out where bullets went is spread over several pictures.
    fn holes(&mut self, demo: &Demo, tick: f64, hit: &Collision, things: &Things) {
        let (rate, start, last) = (demo.rate, demo.round_at(tick).map_or(0.0, |r| r.k), after(&demo.fire, tick));
        let (stop, mut missing, mut fresh) = (Instant::now() + Duration::from_millis(3), 0usize, false);
        let mut first = last;
        while first > 0 && demo.fire[first - 1].k >= start && last - first < 480 { first -= 1; }
        for i in (first..last).rev() {
            if !self.paths.contains_key(&i) { if Instant::now() > stop { missing += 1; continue; } self.paths(demo, i, hit, things); }
            fresh |= tick - demo.fire[i].k < rate * 1.5; // still in the air, or running down a wall
        }
        self.pending = missing > 0;
        let mut late = vec![];
        for (kind, big) in [("he", false), ("exploded", true)] { let h = demo.events(kind); for e in h[..after(h, tick)].iter().rev().take_while(|e| e.k >= start) {
            let g = *self.ground.entry((e.k as i64, big)).or_insert_with(|| { let p = if big { bomb_at(demo, e.k)? } else { to_world(e.pos[0], e.pos[1], e.pos[2]) }; hit.ray(p + vec3(0.0, 8.0 * UNIT, 0.0), Vec3::NEG_Y, 2.0).map(|h| (h.at, h.n)) });
            if let Some((at, n)) = g { late.push(Mark { at, n, roll: hash(e.k, 0.0, 0.0) * 6.0, group: "Scorch", pick: 0.0, fade: 0.85, scale: if big { 3.0 } else { 1.0 }, base: 0.3 }); }
        } }
        let key = { use std::hash::{Hash, Hasher}; let mut h = std::hash::DefaultHasher::new(); (demo.meta.id.as_str(), things.stamp, self.era, last, start as i64, missing, late.len(), if fresh { (tick * 8.0) as i64 } else { 0 }).hash(&mut h); h.finish() | 1 };
        let (paths, decals) = (&self.paths, &mut self.decals);
        let concrete = |g: &'static str, has: bool| if has { g } else { "Impact.Concrete" };
        let groups: HashMap<&'static str, bool> = GROUPS.iter().map(|g| (*g, decals.has(g))).collect();
        decals.set(key, &mut || {
            let mut list = vec![];
            for i in (first..last).rev() {
                let e = demo.fire[i];
                for (j, p) in paths.get(&i).into_iter().flat_map(|p| p.iter()).enumerate() {
                    let (t, r) = (((tick - e.k) / rate) as f32 - p.dist / FAST, |n: f64| hash(e.k + j as f64 * 3.0, e.p as f64, n + 200.0));
                    if let Some((w, m)) = p.wall.as_ref().filter(|_| t >= 0.0).and_then(|w| Some((w, match &w.on { None => Mat4::IDENTITY, Some((part, object, then)) => things.moved(*part, *object, tick)? * then.inverse() }))) { list.push(Mark { at: m.transform_point3(w.at), n: m.transform_vector3(w.n), roll: r(1.0) * 6.3, group: concrete(w.kind.group, groups.get(w.kind.group).copied().unwrap_or(false)), pick: r(2.0), fade: 1.0, scale: 1.0, base: w.kind.base }); }
                    if let Some(b) = &p.blood { let since = t - b.dist / 9.0; if since > 0.0 { list.push(Mark { at: b.at, n: b.n, roll: r(3.0) * 6.3, group: "Blood", pick: r(4.0), fade: (since * 8.0 + 0.3).min(1.0) * 0.95, scale: room(b, hit) * (1.0 - b.dist * 0.12).max(0.45), base: 0.3 }); } }
                }
            }
            list.append(&mut late);
            // For checks: marks that reach past the edge of what they are on, and a place to look at them from.
            if std::env::var_os("EDGES").is_some() { for m in list.iter().filter(|m| m.n.y.abs() < 0.3) { let (u, v) = (m.n.cross(Vec3::Y).normalize_or(Vec3::X), Vec3::Y); let r = 0.06 * m.scale; if [u, -u, v, -v].iter().any(|d| hit.ray(m.at + m.n * 0.05 + *d * r, -m.n, 0.12).is_none()) { let e = m.at + m.n * 0.55 + u * 0.3 + v * 0.1; let d = (m.at - e).normalize(); println!("edge {} {:.0},{:.0},{:.0},{:.0},{:.0}", m.group, e.z / UNIT, e.x / UNIT, e.y / UNIT, d.x.atan2(d.z).to_degrees(), -d.y.asin().to_degrees()); } } }
            // With "all": every mark on a wall, and a place in front of it.
            if std::env::var("EDGES").is_ok_and(|e| e == "all") { for m in list.iter().filter(|m| m.n.y.abs() < 0.3) { let e = m.at + m.n * 0.7 + m.n.cross(Vec3::Y).normalize_or(Vec3::X) * 0.45 + Vec3::Y * 0.1; let d = (m.at - e).normalize(); println!("mark {} {:.0},{:.0},{:.0},{:.0},{:.0}", m.group, e.z / UNIT, e.x / UNIT, e.y / UNIT, d.x.atan2(d.z).to_degrees(), -d.y.asin().to_degrees()); } }
            // The same on floors and roofs: seen from beyond the edge, a little above.
            if std::env::var_os("EDGES").is_some() { for m in list.iter().filter(|m| m.n.y > 0.7) { let r = 0.35 * m.scale.min(1.6); for d in [Vec3::X, Vec3::NEG_X, Vec3::Z, Vec3::NEG_Z] { if hit.ray(m.at + vec3(0.0, 0.1, 0.0) + d * r, Vec3::NEG_Y, 0.5).is_none() && hit.ray(m.at + vec3(0.0, 0.1, 0.0), d, 1.6).is_none() { let e = m.at + d * 1.5 + vec3(0.0, 0.9, 0.0) + d.cross(Vec3::Y) * 0.5; let k = (m.at - e).normalize(); println!("ledge {} {:.0},{:.0},{:.0},{:.0},{:.0}", m.group, e.z / UNIT, e.x / UNIT, e.y / UNIT, k.x.atan2(k.z).to_degrees(), -k.y.asin().to_degrees()); break; } } } }
            list
        });
    }

    pub fn draw_marks(&self, d: &mut Drawing) { self.decals.draw(d); }
    pub fn draw_sprites(&mut self, d: &mut Drawing, light: &Light) { self.sprites.draw(d, light); self.zeus.draw(d.stream); }
    pub fn draw_glow(&self, d: &mut Drawing) { if self.beacon.is_empty() { return; } see_through(Over::Add); self.glow.draw(d.stream, self.beacon.as_flattened(), &|_| 0); }
}
const GROUPS: [&str; 15] = ["Impact.Wood", "Impact.Vent", "Impact.Metal", "Impact.Sand", "Impact.Dirt", "Impact.Glass", "Impact.Plaster", "Impact.Tile", "Impact.Brick", "Impact.Rock", "Impact.Asphalt", "Impact.Upholstery", "Impact.Cardboard", "Impact.Plastic", "Impact.Concrete"];

fn bomb_at(demo: &Demo, k: f64) -> Option<Vec3> { let b = demo.events("bomb"); let p = b[..after(b, k)].last()?.pos; Some(to_world(p[0], p[1], p[2])) }

/// How much of a large stain fits on the surface it is on.
fn room(h: &Wall, hit: &Collision) -> f32 {
    *h.room.get_or_init(|| {
        let a = if h.n.y.abs() > 0.9 { Vec3::X } else { Vec3::Y }.cross(h.n).normalize(); let b = h.n.cross(a);
        [1.0f32, 0.75, 0.5, 0.3].into_iter().find(|s| (0..4).all(|i| hit.ray(h.at + h.n * 0.06 + a * if i & 1 != 0 { 0.3 * s } else { -0.3 * s } + b * if i & 2 != 0 { 0.3 * s } else { -0.3 * s }, -h.n, 0.14).is_some())).unwrap_or(0.2)
    })
}

#[allow(clippy::too_many_arguments)]
fn bullet(s: &mut Sprites, e: &Shot, p: &Path, i: usize, t: f32, tip: Vec3, camera: &Camera, quiet: bool, many: bool) {
    let (th, r) = (p.dist / FAST, |n: i32| hash(e.k + i as f64 * 17.0, e.p as f64, n as f64));
    // The tracer: a streak that races along the path and fades in after the muzzle.
    if !quiet && t < th + 0.012 && p.dist > 2.5 {
        let head = p.dist.min(t * FAST + 4.0); let long = head.min(if many { 5.0 } else { 16.0 });
        let (full, k) = ((p.end - tip).length().max(1e-6), (p.end - tip).normalize_or_zero());
        // Both ends lie on the way from the muzzle, which is shorter than the one from the eye: measured along that one, the streak would begin behind the muzzle.
        let (near, far) = (full * ((head - long) / p.dist).max(0.0), full * (head / p.dist)); let long = far - near;
        let (u, x) = (head / p.dist, tip + k * (near + far) * 0.5);
        let (a, thick, look) = (((u - 0.05) * 5.0).clamp(0.15, 1.0) * if many { 0.5 } else { 0.9 }, (x.distance(camera.eye) * 0.0011).max(0.011), Look { axis: k, ..Default::default() });
        s.add(Kind::Beam, x, thick * 1.8, long / 2.0, 0.0, [3.4, 2.4, 1.1], a * 0.5, look);
        s.add(Kind::Beam, x, thick * 0.7, long / 2.0, 0.0, [6.0, 5.0, 3.2], a * 0.8, look);
    }
    let h = t - th;
    if h < 0.0 { return; }
    if let Some(b) = &p.body { blood(s, b, h, &r); }
    if h > 1.6 { return; }
    if let Some(w) = &p.wall { impact(s, w, h, &r, if many { 0.45 } else { 1.0 }, many); }
    for (x, w) in p.struck.iter().filter(|x| p.wall.as_ref().is_none_or(|w| w.dist > x.0.dist + 1e-3)) { let h = t - x.dist / FAST; if h >= 0.0 { impact(s, w, h, &r, if many { 0.35 } else { 0.6 }, many); } }
}

/// What comes out of a surface that has been hit.
fn impact(s: &mut Sprites, w: &Wall, h: f32, r: &dyn Fn(i32) -> f32, part: f32, many: bool) {
    let (at, n, Surface { c, much, sparks, .. }) = (w.at, w.n, w.kind);
    let slow = |v: f32, drag: f32, x: f32| v * (1.0 - (-drag * x).exp()) / drag;
    // Dust that shoots straight out of the hole, then a cloud that hangs in front of it.
    if h < 0.42 { let u = h / 0.42; let (len, w) = (UNIT * (9.0 + 38.0 * (1.0 - (-u * 4.0).exp())) * part * (0.8 + 0.4 * r(1)), UNIT * (3.0 + 9.0 * u) * part); s.add(Kind::Burst, at + n * len * 0.5, w, len * 0.55, 0.0, c, 0.75 * much * (1.0 - u) * (1.0 - u), Look { axis: -n, ..Default::default() }); }
    if h < 0.8 { let u = h / 0.8; let (out, w) = (slow(3.2, 5.0, h) * 0.55, UNIT * (4.5 + 10.0 * (1.0 - (-u * 3.0).exp())) * part); s.add(Kind::Steam, at + n * out + vec3(0.0, w * 0.35, 0.0), w, w, (r(2) - 0.5) * 1.5, c.map(|x| x * 1.15), 0.5 * much * (1.0 - u), Look { seq: (r(3) * 4.0) as usize, play: u, ..Default::default() }); }
    for j in 0..if many { 1 } else { 3 } {
        let u = h / (0.8 + 0.7 * r(j * 5 + 4));
        if u >= 1.0 { continue; }
        let v = n * 2.2 + vec3((r(j * 5 + 5) - 0.5) * 1.7, (r(j * 5 + 6) - 0.2) * 1.2, (r(j * 5 + 7) - 0.5) * 1.7);
        let w = UNIT * (3.0 + 3.0 * r(j * 5 + 8)) * (1.0 + 2.6 * u) * part;
        s.add(Kind::Puff, at + vec3(slow(v.x, 4.0, h), slow(v.y, 4.0, h) - 0.12 * h * h, slow(v.z, 4.0, h)), w, w, r(j * 5 + 8) * 6.3, c, 0.32 * much * (h * 25.0).min(1.0) * (1.0 - u).powf(1.5), Look { play: r(j), ..Default::default() });
    }
    if sparks && h < 0.22 {
        let a = 1.0 - h / 0.1; if a > 0.0 { glowing(Kind::Flare, s, at + n * 0.02, 0.13 * a + 0.03, [9.0, 7.0, 3.4], a); }
        for j in 0..8 { let u = h / (0.06 + 0.16 * r(30 + j)); if u >= 1.0 { continue; } let v = n * 4.0 + vec3((r(40 + j) - 0.5) * 13.0, (r(50 + j) - 0.35) * 11.0, (r(60 + j) - 0.5) * 13.0); s.add(Kind::Beam, at + v * h - vec3(0.0, 4.9 * h * h, 0.0), 0.006, 0.07 * (1.0 - u * 0.5), 0.0, [9.0, 6.5, 2.6], 1.0 - u, Look { axis: v.normalize_or_zero(), ..Default::default() }); }
    }
}

fn blood(s: &mut Sprites, b: &Body, h: f32, r: &dyn Fn(i32) -> f32) {
    let (d, big) = (b.dir, if b.head { 1.35 } else { 1.0 });
    if b.helmet && h < 0.12 {
        let a = 1.0 - h / 0.12;
        glowing(Kind::Flare, s, b.at - vec3(d.x, 0.0, d.z) * 0.1, 0.16 * a, [8.0, 6.5, 3.6], a);
        for j in 0..7 { let v = vec3(-d.x * 4.0 + (r(70 + j) - 0.5) * 9.0, (r(80 + j) - 0.2) * 7.0, -d.z * 4.0 + (r(90 + j) - 0.5) * 9.0); s.add(Kind::Beam, b.at + v * h, 0.006, 0.06, 0.0, [9.0, 6.5, 2.6], a, Look { axis: v.normalize_or_zero(), ..Default::default() }); }
    }
    for j in 0..3 {
        let u = h / (0.5 + 0.2 * r(10 + j));
        if u >= 1.0 { continue; }
        let (v, w, side) = ((1.3 + 1.8 * r(11 + j)) * h, UNIT * (11.0 + 5.0 * r(12 + j)) * (0.12 + 1.5 * u.powf(0.55)) * big, (r(13 + j) - 0.5) * 0.4 * h);
        s.add(Kind::Spray, b.at + d * v + vec3(side, 0.2 * h - 3.2 * h * h, -side), if r(14 + j) < 0.5 { -w } else { w }, w, (r(15 + j) - 0.5) * 2.4, [1.0; 3], 0.85 * (1.0 - (u - 0.45).max(0.0) / 0.55), Look { seq: j as usize, play: u.powf(0.8), ..Default::default() });
    }
    for j in 0..if b.head { 5 } else { 3 } {
        let u = h / (0.45 + 0.45 * r(20 + j));
        if u >= 1.0 { continue; }
        let (v, w) = ((1.0 - (-h * 5.0).exp()) * (0.35 + 0.5 * r(21 + j)), UNIT * (9.0 + 3.0 * r(22 + j)) * (0.25 + 1.5 * u.powf(0.7)) * big);
        s.add(Kind::Mist, b.at + d * v + vec3((r(23 + j) - 0.5) * 0.3 * u, 0.12 * u - 0.6 * h * h - d.y * v, (r(24 + j) - 0.5) * 0.3 * u), w, w, r(25 + j) * 6.3, [0.17, 0.004, 0.004], 0.75 * (1.0 - u), Look { seq: (r(26 + j) * 4.0) as usize, play: u, ..Default::default() });
    }
}
