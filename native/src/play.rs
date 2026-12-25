//! Scenes that one plays oneself: walking, aiming and shooting on the map of a demo, from a moment of it on. What happens is written down as a demo,
//! so everything that shows, sounds and films demos works for it as well. The numbers of the guns are the game's own; how one moves follows the game's rules.
use crate::lang::Says;
use crate::action::chain;
use crate::collide::{Collision, Moves};
use crate::demo::{Demo, Event, Hurt, Kick, Kill, Mark, RECORD, Shot, State, extra, flag, wrap};
use crate::recoil::{SCALE, punch_at};
use crate::sprites::hash;
use crate::world::{UNIT, look_dir, to_world};
use glam::{Vec3, vec3};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::rc::Rc;

/// What a gun can do, as the game has it. Pairs are for its two ways of firing, such as with and without a scope.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Gun { pub damage: f32, pub armor: f32, pub head: f32, pub range: f32, pub fades: f32, pub cycle: f32, pub auto: bool, pub clip: i32, pub reserve: i32, pub bullets: i32, pub draw: f32, pub reload: f32, pub speed: [f32; 2], pub spread: [f32; 2], pub stand: [f32; 2], pub crouch: [f32; 2], pub moving: [f32; 2], pub fire: [f32; 2], pub jump: [f32; 2], pub calm: [f32; 2], pub kick: [f32; 2], pub kick_var: [f32; 2], pub angle: [f32; 2], pub angle_var: [f32; 2], pub seed: i32, pub zooms: i32, pub unzooms: bool }
/// All guns by the numbers they have in demos, and what the game calls them.
pub const CLASSES: [(i32, &str); 36] = [(1, "hkp2000"), (2, "glock"), (3, "p250"), (4, "deagle"), (5, "fiveseven"), (6, "elite"), (7, "tec9"), (8, "cz75a"), (9, "usp_silencer"), (10, "revolver"), (101, "mp7"), (102, "mp9"), (103, "bizon"), (104, "mac10"), (105, "ump45"), (106, "p90"), (107, "mp5sd"), (201, "sawedoff"), (202, "nova"), (203, "mag7"), (204, "xm1014"), (205, "m249"), (206, "negev"), (301, "galilar"), (302, "famas"), (303, "ak47"), (304, "m4a1"), (305, "m4a1_silencer"), (306, "ssg08"), (307, "sg556"), (308, "aug"), (309, "awp"), (310, "scar20"), (311, "g3sg1"), (401, "taser"), (405, "knife")];
pub type Guns = HashMap<i32, Gun>;

/// The game's own dice, so that recoil is the pattern everybody knows.
struct Dice { a: i64, y: i64, v: [i64; 32] }
impl Dice {
    fn new(seed: i32) -> Dice { Dice { a: -(seed.abs() as i64), y: 0, v: [0; 32] } }
    fn step(&mut self) { let k = self.a / 127773; self.a = 16807 * (self.a - k * 127773) - 2836 * k; if self.a < 0 { self.a += 2147483647; } }
    fn next(&mut self, lo: f32, hi: f32) -> f32 {
        if self.a <= 0 || self.y == 0 { self.a = (-self.a).max(1); for j in (0..40).rev() { self.step(); if j < 32 { self.v[j] = self.a; } } self.y = self.v[0]; }
        self.step(); let j = (self.y / (1 + (2147483647 - 1) / 32)) as usize; self.y = self.v[j]; self.v[j] = self.a; lo + (self.y as f64 / 2147483647.0).min(1.0 - 1.2e-7) as f32 * (hi - lo)
    }
}
impl Gun {
    /// Where each shot of a burst throws the aim: an angle and how hard.
    pub fn pattern(&self, way: usize) -> Vec<(f32, f32)> {
        let mut d = Dice::new(self.seed); let mut out = vec![];
        for w in 0..=way { out.clear(); let (mut a, mut m) = (0.0, 0.0); for j in 0..64 {
            let (x, y) = (self.angle[w] + d.next(-self.angle_var[w], self.angle_var[w]), self.kick[w] + d.next(-self.kick_var[w], self.kick_var[w]));
            if self.auto && j > 0 { a += (x - a) * 0.55; m += (y - m) * 0.55; } else { (a, m) = (x, y); } out.push((a, m)); } }
        out
    }
    pub fn throws(&self, shot: f32, way: usize) -> Kick { let l = self.pattern(way); let i = shot.max(0.0) as usize; let (a, m) = l[i % 64]; let m = if self.auto && i < 5 { m * [0.75, 0.72, 0.77, 0.88, 0.92][i] } else { m }; let a = a.to_radians(); Kick { k: 0.0, x: -a.cos() * m, y: -a.sin() * m, h: false } }
}

// ---- moving --------------------------------------------------------------------------------

const DT: f32 = 1.0 / 64.0; const GRAVITY: f32 = 800.0 * UNIT; const JUMP: f32 = 301.993 * UNIT; const STEP: f32 = 18.0 * UNIT; const SKIN: f32 = 0.03125 * UNIT; const HALF: f32 = 16.0 * UNIT;
fn tall(duck: f32) -> f32 { if duck > 0.5 { 54.0 * UNIT } else { 72.0 * UNIT } }

/// The map as one meets it: what is seen of it, and what only those who play know of.
#[derive(Clone, Copy)]
pub struct Way<'a> { pub walls: &'a Collision, pub more: Option<&'a Moves> }
impl<'a> Way<'a> {
    pub fn ray(&self, from: Vec3, dir: Vec3, reach: f32) -> Option<crate::collide::Hit<'a>> { self.walls.ray(from, dir, reach) }
    pub fn below(&self, at: Vec3, reach: f32) -> Option<f32> { self.walls.below(at, reach) }
}
/// A box that is moved: how far it gets, and the slope that stops it.
pub struct Met { pub t: f32, pub n: Vec3 }
/// `foot`: the middle of the box's lower side.
fn sweep(way: &Way, foot: Vec3, high: f32, d: Vec3) -> Option<Met> {
    let mut best = None; let water: Vec<bool> = way.walls.names.iter().map(|n| n.contains("water")).collect(); let kinds = &way.walls.kinds;
    meet(way.walls, &|i| water[kinds[i as usize] as usize] || way.more.is_some_and(|m| m.free[i as usize]), HALF, foot, high, d, &mut best); if let Some(m) = way.more { meet(&m.players, &|_| false, HALF, foot, high, d, &mut best); }
    best.map(|b: Met| { let back = SKIN / d.dot(b.n).abs().max(1e-6); Met { t: (b.t - back).clamp(0.0, 1.0), n: b.n } })
}
/// Looks through triangles for one that stops a box earlier than what is known.
pub fn meet(walls: &Collision, skip: &dyn Fn(u32) -> bool, half: f32, foot: Vec3, high: f32, d: Vec3, best: &mut Option<Met>) {
    let (e, c) = (vec3(half, high / 2.0, half), foot + vec3(0.0, high / 2.0, 0.0)); let pad = Vec3::splat(0.02); let mut l = vec![]; walls.near(c.min(c + d) - e - pad, c.max(c + d) + e + pad, &mut l);
    let axes = [Vec3::X, Vec3::Y, Vec3::Z];
    for i in l {
        if skip(i) { continue; }
        let v = walls.tri[i as usize].map(|p| p - c); let n = (v[1] - v[0]).cross(v[2] - v[0]); if n.length_squared() < 1e-14 { continue; } let n = n.normalize();
        // The box and the triangle meet as long as no direction keeps them apart.
        let (mut enter, mut exit, mut slope) = (f32::NEG_INFINITY, f32::INFINITY, Vec3::ZERO); let mut apart = false;
        let mut look = |a: Vec3, apart: &mut bool| {
            let r = e.x * a.x.abs() + e.y * a.y.abs() + e.z * a.z.abs(); let (p, q, s) = (v[0].dot(a), v[1].dot(a), v[2].dot(a)); let (lo, hi) = (p.min(q).min(s) - r, p.max(q).max(s) + r); let m = d.dot(a);
            if m.abs() < 1e-9 { if lo > 0.0 || hi < 0.0 { *apart = true; } return; }
            let (t0, t1, side) = if m > 0.0 { (lo / m, hi / m, -1.0) } else { (hi / m, lo / m, 1.0) }; if t0 > enter { enter = t0; slope = a * side; } exit = exit.min(t1); if enter > exit { *apart = true; }
        };
        look(n, &mut apart); for a in axes { if !apart { look(a, &mut apart); } }
        for k in 0..3 { let g = v[(k + 1) % 3] - v[k]; for a in axes { if apart { break; } let x = a.cross(g); if x.length_squared() > 1e-10 { look(x.normalize(), &mut apart); } } }
        if apart || enter > 1.0 || exit < 0.0 { continue; }
        // Already a little inside: only what leads further in is stopped.
        if enter < 0.0 { let deep = -enter * d.length(); if deep > 0.06 || d.dot(slope) >= 0.0 { continue; } enter = 0.0; }
        if best.as_ref().is_none_or(|b| enter < b.t) { *best = Some(Met { t: enter, n: slope }); }
    }
}
/// Slides along whatever is in the way.
fn slide(walls: &Way, at: &mut Vec3, v: &mut Vec3, high: f32, dt: f32) {
    let (mut left, mut met) = (dt, Vec::<Vec3>::new()); let first = *v;
    for _ in 0..4 {
        if v.length_squared() < 1e-9 { return; } let d = *v * left; let Some(m) = sweep(walls, *at, high, d) else { *at += d; return }; *at += d * m.t; left *= 1.0 - m.t; met.push(m.n);
        // Along the wall; between two walls along their edge; in a corner not at all.
        let cut = |v: Vec3, n: Vec3| v - n * v.dot(n); let mut w = None; for i in 0..met.len() { let t = cut(first, met[i]); if met.iter().enumerate().all(|(j, n)| j == i || t.dot(*n) >= -1e-5) { w = Some(t); break; } }
        *v = match w { Some(t) => t, None if met.len() == 2 => { let e = met[0].cross(met[1]).normalize_or_zero(); e * e.dot(*v) } None => { *v = Vec3::ZERO; return; } };
        if v.dot(first) <= 0.0 { *v = Vec3::ZERO; return; }
    }
}

/// What somebody wants to do: forwards and to the right from -1 to 1.
#[derive(Clone, Copy, Debug, Default)]
pub struct Wish { pub ahead: f32, pub right: f32, pub jump: bool, pub duck: bool, pub walk: bool, pub fire: bool, pub second: bool }

/// How fast one moves on a ladder that faces along `n`, as players in demos do: 215 units a second straight into it, up to 312 the further up one looks, and down as soon as one looks down.
fn rungs(n: Vec3, yaw: f32, pitch: f32, ahead: f32, right: f32, slow: bool) -> Vec3 {
    let (look, flat) = (look_dir(yaw, pitch), look_dir(yaw, 0.0)); let side = flat.cross(Vec3::Y); let across = Vec3::Y.cross(n).normalize_or_zero(); let faces = -flat.dot(n); let s = look.y;
    let along = if faces > 0.5 { if pitch < 5.0 { 312.0 * (1.0 - 0.315 * (1.0 - s.max(0.0)).powi(2)) } else { -160.0 + 150.0 * s } } else { (faces * flat.dot(look) * 215.0 + s * 312.0).clamp(-312.0, 312.0) };
    let up = (along * ahead - side.dot(n) * right * 215.0).clamp(-312.0, 312.0); let aside = (flat * ahead * flat.dot(look) * if faces > 0.5 { 0.08 } else { 1.0 } + side * right).dot(across) * 215.0; // looking askance hardly leads aside
    (Vec3::Y * up + across * aside) * UNIT * if slow { 0.34 } else { 1.0 }
}

/// Somebody in the scene. Places and speeds in metres and the viewer's axes.
#[derive(Clone, Debug)]
pub struct Man { pub at: Vec3, pub v: Vec3, pub yaw: f32, pub pitch: f32, pub duck: f32, pub ground: bool, pub hp: i32, pub armor: i32, pub helmet: bool, pub team: u8, pub money: u16, pub alive: bool, pub there: bool, pub bag: Vec<Arm>, pub held: usize, pub brain: Brain, busy: f64, ready: f64, loads: Option<f64>, burst: f32, last: f64, hot: f32, zoom: i32, again: Option<(f64, i32)>, down: [bool; 2], tired: f32, began: f64, leads: f32, /// The ladder they hold on to: the way it faces.
    pub ladder: Option<Vec3>, pub fly: bool, /// A grenade in the hand: since when its pin is out, how hard it will be thrown, and how the arm is held for that.
    pub pin: Option<f64>, pub power: f32, posed: i32, then: Option<(f64, usize)>, before: usize, blind: f64, /// Since when the hammer of a revolver is drawn back.
    cock: Option<f64> }
/// A weapon somebody carries: its number in the demo, the thing itself, and what is in it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Arm { pub w: usize, pub eq: i32, pub item: i32, pub ammo: i32, pub reserve: i32 }
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Brain { Me, /// Goes on as in the demo.
    Follow, Still, Strafe, Come }
impl Brain { pub fn name(self) -> &'static str { match self { Brain::Me => tr!("You", "나"), Brain::Follow => tr!("As in the demo", "데모대로"), Brain::Still => tr!("Stand still", "서 있기"), Brain::Strafe => tr!("Strafe", "좌우로 움직이기"), Brain::Come => tr!("Come closer", "다가오기") } } }

impl Man {
    fn walks(&mut self, walls: &Way, w: &Wish, top: f32) {
        // Standing up needs room above.
        let was = self.duck; self.duck = (self.duck + if w.duck { 1.0 } else { -1.0 } * DT * 6.5).clamp(0.0, 1.0);
        if was > 0.5 && self.duck <= 0.5 && sweep(walls, self.at, 54.0 * UNIT, vec3(0.0, 18.0 * UNIT, 0.0)).is_some() { self.duck = 0.51; }
        let high = tall(self.duck); let (s, c) = self.yaw.to_radians().sin_cos(); let flat = to_world(c, s, 0.0) / UNIT; let side = flat.cross(Vec3::Y);
        let top = top * UNIT * if self.duck > 0.5 { 0.34 } else if w.walk { 0.52 } else { 1.0 }; let wish = (flat * w.ahead + side * w.right).normalize_or_zero(); let want = if wish == Vec3::ZERO { 0.0 } else { top };
        self.tired = (self.tired - 60.0 * DT).max(0.0);
        if self.fly { let up = w.jump as i32 as f32 - w.duck as i32 as f32; let d = look_dir(self.yaw, self.pitch) * w.ahead + side * w.right + Vec3::Y * up; self.at += d.clamp_length_max(1.0) * if w.walk { 250.0 } else { 900.0 } * UNIT * DT; self.v = Vec3::ZERO; self.duck = 0.0; self.ground = false; self.ladder = None; self.down[1] = w.jump; return; }
        if self.climbs(walls, w, high, side) { return; }
        if self.ground && w.jump && !self.down[1] { self.ground = false; self.v.y = JUMP * (1.0 - (self.tired * 0.01 * 0.4).min(0.35)); self.tired = (self.tired + 25.0).min(50.0); }
        self.down[1] = w.jump;
        if self.ground {
            let speed = self.v.length(); if speed > 1e-4 { let drop = speed.max(80.0 * UNIT) * 5.2 * DT; self.v *= (speed - drop).max(0.0) / speed; }
            let more = want - self.v.dot(wish); if more > 0.0 { self.v += wish * (5.5 * want * DT).min(more); } self.v.y = 0.0; let l = self.v.length(); if l > top.max(1e-4) && l > 1e-4 && want > 0.0 { self.v *= (top / l).max(0.94); }
            // Up a step, if that gets further than along its foot.
            let (from, v) = (self.at, self.v); slide(walls, &mut self.at, &mut self.v, high, DT); let (low, slow) = (self.at, self.v);
            if (low - from).length() < v.length() * DT * 0.98 && v.length_squared() > 1e-8 {
                let up = sweep(walls, from, high, vec3(0.0, STEP, 0.0)).map_or(1.0, |m| m.t) * STEP; (self.at, self.v) = (from + vec3(0.0, up, 0.0), v); slide(walls, &mut self.at, &mut self.v, high, DT);
                let fall = vec3(0.0, -up - SKIN, 0.0); let m = sweep(walls, self.at, high, fall); let ok = m.as_ref().is_some_and(|m| m.n.y > 0.7); if let Some(m) = m { self.at += fall * m.t; }
                let far = |p: Vec3| { let d = p - from; d.x * d.x + d.z * d.z }; if !ok || far(self.at) <= far(low) + 1e-8 { (self.at, self.v) = (low, slow); }
            }
            self.v.y = 0.0;
            // Down stairs and slopes one stays on the ground.
            let down = vec3(0.0, -STEP, 0.0); match sweep(walls, self.at, high, down) { Some(m) if m.n.y > 0.7 => self.at += down * m.t, _ => self.ground = false }
        } else {
            self.v.y -= GRAVITY * DT * 0.5; let cap = want.min(30.0 * UNIT); let more = cap - self.v.dot(wish); if more > 0.0 { self.v += wish * (12.0 * want * DT).min(more); }
            slide(walls, &mut self.at, &mut self.v, high, DT); self.v.y -= GRAVITY * DT * 0.5;
            if self.v.y <= 140.0 * UNIT { let down = vec3(0.0, -2.0 * UNIT, 0.0); if let Some(m) = sweep(walls, self.at, high, down) { if m.n.y > 0.7 { self.at += down * m.t; self.ground = true; self.v.y = 0.0; self.tired = (self.tired + 10.0).min(50.0); } } }
        }
    }
    /// On a ladder what one looks and walks towards decides: into it leads up. Returns whether there is one to hold on to.
    fn climbs(&mut self, way: &Way, w: &Wish, high: f32, side: Vec3) -> bool {
        let Some(m) = way.more.filter(|m| !m.ladders.tri.is_empty()) else { return false }; let look = look_dir(self.yaw, self.pitch);
        let to = match self.ladder { Some(n) => -n, None => (look * w.ahead + side * w.right).normalize_or_zero() }; if to == Vec3::ZERO { return false; }
        let mut met = None; meet(&m.ladders, &|_| false, HALF, self.at, high, to * if self.ladder.is_some() { 10.0 } else { 2.0 } * UNIT, &mut met);
        let Some(n) = met.map(|m| m.n).filter(|n| n.y.abs() < 0.7) else { self.ladder = None; return false };
        if w.jump && !self.down[1] { self.v = n * 270.0 * UNIT; self.ladder = None; self.ground = false; self.down[1] = true; return false; } self.down[1] = w.jump;
        let floor = |at: Vec3| sweep(way, at, high, vec3(0.0, -2.0 * UNIT, 0.0)).is_some_and(|m| m.n.y > 0.7); let stands = floor(self.at);
        self.v = rungs(n, self.yaw, self.pitch, w.ahead, w.right, self.duck > 0.5 || w.walk); if stands && (look * w.ahead + side * w.right).dot(n) > 0.1 { self.v += n * 200.0 * UNIT; }
        if stands && self.v.y <= 0.0 { self.ladder = None; self.v = Vec3::ZERO; self.ground = true; return false; }
        self.ladder = Some(n); self.ground = false; slide(way, &mut self.at, &mut self.v, high, DT); true
    }
    pub fn aim(&mut self, at: Vec3) { let d = (at - self.eye()).normalize_or(Vec3::Z); self.yaw = d.x.atan2(d.z).to_degrees(); self.pitch = -d.y.asin().to_degrees(); }
    pub fn eye(&self) -> Vec3 { self.at + vec3(0.0, (64.0 - 18.0 * self.duck) * UNIT, 0.0) }
    pub fn arm(&self) -> Option<&Arm> { self.bag.get(self.held) }
}

// ---- a scene -------------------------------------------------------------------------------

/// Parts of a body that bullets meet: between which bones, how thick, and what the game calls the part.
const PARTS: [(&str, &str, f32, usize); 13] = [("neck_0", "head_0", 0.075, 1), ("spine_2", "neck_0", 0.165, 2), ("pelvis", "spine_2", 0.165, 3), ("arm_upper_l", "arm_lower_l", 0.055, 4), ("arm_lower_l", "hand_l", 0.05, 4), ("arm_upper_r", "arm_lower_r", 0.055, 5), ("arm_lower_r", "hand_r", 0.05, 5), ("leg_upper_l", "leg_lower_l", 0.085, 6), ("leg_lower_l", "ankle_l", 0.065, 6), ("leg_upper_r", "leg_lower_r", 0.085, 7), ("leg_lower_r", "ankle_r", 0.065, 7), ("head_0", "head_0", 0.115, 1), ("spine_1", "spine_3", 0.17, 2)];

pub struct Session { pub moves: Option<Rc<Moves>>, pub src: Rc<Demo>, pub me: usize, pub from: f64, pub now: f64, pub men: Vec<Man>, pub guns: Rc<Guns>, pub paused: bool, pub shoots: bool, over: f64, pub bones: Vec<String>, pub look: (f32, f32), pub wish: Wish, pub asked: Vec<Ask>, pub note: Option<(String, f64)>, pub sense: f32, /// From where on it is meant to be seen, and who was put where: that stays when it is played again.
    pub begin: f64, pub placed: Vec<(usize, Vec3, f32, Brain)>, /// Grenades on their way, smokes and fires that are there, and whether a fire has changed that was drawn already.
    due: Vec<Due>, smokes: Vec<(f64, Vec3)>, fires: Vec<Fire>, pub put_out: bool, count: u32 }
/// A grenade that goes off at a tick.
#[derive(Clone, Copy)]
struct Due { k: f64, eq: i32, by: usize, w: usize, at: Vec3 }
struct Fire { from: f64, to: f64, by: usize, w: usize, at: Vec3, spots: Vec<Vec3>, most: [usize; 6], blaze: usize }
/// What is asked for once.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Ask { Reload, Slot(usize), Last, Place, Change, Remove, All, Gun(i32), Nade(i32), Fly }

/// Where a ray passes a capsule closest, if it meets it.
fn meets(from: Vec3, dir: Vec3, a: Vec3, b: Vec3, r: f32) -> Option<f32> {
    let (u, w) = (b - a, from - a); let (uu, ud, uw, dw) = (u.dot(u), u.dot(dir), u.dot(w), dir.dot(w)); let det = uu - ud * ud; let s = if uu < 1e-8 { 0.0 } else if det < 1e-8 { 0.0 } else { ((uw - ud * dw) / det).clamp(0.0, 1.0) }; let t = (a + u * s - from).dot(dir); if t < 0.0 { return None; }
    let s = if uu < 1e-8 { 0.0 } else { ((from + dir * t - a).dot(u) / uu).clamp(0.0, 1.0) }; let q = a + u * s; let t = (q - from).dot(dir); let d = (from + dir * t).distance(q); (d <= r && t > 0.0).then(|| t - (r * r - d * d).sqrt())
}

/// A map with nobody on it but one, who has just come out where their team begins. Everything else is as in a demo.
pub fn empty(home: &std::path::Path, meta: crate::demo::Meta) -> anyhow::Result<Demo> {
    let team = if meta.id.starts_with("map-3") { 3u8 } else { 2 }; let mut l: Vec<_> = Moves::starts(home, &meta.map)?.into_iter().filter(|s| s.team == team).collect(); l.sort_by_key(|s| s.last); let least = l.first().map_or(0, |s| s.last); l.retain(|s| s.last == least);
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |t| t.as_millis() as usize); let Some(at) = l.get(now % l.len().max(1)) else { anyhow::bail!(trf!("The map {} has no starting points", "{} 맵에는 시작 지점이 없습니다", meta.map)) };
    let guns: Guns = serde_json::from_slice(&std::fs::read(home.join("cache/fx/guns.json"))?)?; let names = (0..10).map(|i| if i < 5 { trf!("Terrorist {}", "테러리스트 {}", i + 1) } else { trf!("Counter-Terrorist {}", "대테러리스트 {}", i - 4) }).collect(); let mine = if team == 2 { vec![303, 2, 405] } else { vec![304, 9, 405] };
    let mut d = Demo::blank(meta, names, mine); let me = if team == 2 { 0 } else { 5 }; d.bags[me].push(crate::demo::Bag { k: 0.0, w: vec![0, 1, 2] }); d.rounds.push(crate::demo::Round { k: 1.0, n: 1, limit: 599.0, live: Some(1.0), ..Default::default() });
    let o = State { x: at.at.z / UNIT, y: at.at.x / UNIT, z: at.at.y / UNIT, yaw: at.yaw, hp: 100, armor: 100, weapon: 0, flags: flag::PRESENT | flag::ALIVE | flag::HELMET | flag::AIRBORNE, team, alive: true, ammo: 30, reserve: 3, money: 16000, ..Default::default() };
    let m = Man::of(&d, me, 0.0, &o, Brain::Me, &guns); for k in 1..3 { let rows: Vec<[u8; RECORD]> = (0..10).map(|s| if s == me { m.row(None, k as f64) } else { [0; RECORD] }).collect(); d.frame(k, &rows); } d.first = 1.0; Ok(d)
}

impl Session {
    /// Goes on from a moment of a demo in somebody's place. Returns the scene and the demo it is written to.
    pub fn new(src: Rc<Demo>, from: f64, me: usize, guns: Rc<Guns>, moves: Option<Rc<Moves>>, bones: Vec<String>, id: String) -> Option<(Session, Demo)> {
        let from = from.floor(); let mut demo = Demo::branch(&src, from, id); if let Some(l) = demo.blinds.get_mut(me) { l.retain(|b| b.k <= from); } let mine = src.sample(from, me)?; if mine.team < 2 { return None; }
        let men: Vec<Man> = (0..src.players.len()).map(|s| { let o = src.sample(from, s).unwrap_or_default(); Man::of(&src, s, from, &o, if s == me { Brain::Me } else { Brain::Follow }, &guns) }).collect();
        let mut s = Session { moves, me, from, now: from, men, guns, paused: false, shoots: false, over: 0.0, bones, look: (mine.yaw, mine.pitch), wish: Wish::default(), asked: vec![], note: None, sense: 1.0, begin: from, placed: vec![], due: vec![], smokes: vec![], fires: vec![], put_out: false, count: 0, src }; demo.blinds.resize_with(demo.players.len(), Vec::new);
        // Whoever is dead comes to life for this.
        let m = &mut s.men[me]; if !m.alive || m.hp < 1 { m.alive = true; m.there = true; m.hp = 100; } if m.bag.iter().all(|a| a.eq >= 400) { s.asked.push(Ask::Gun(303)); } Some((s, demo))
    }
    pub fn seconds(&self) -> f64 { (self.now - self.from) / 64.0 }

    /// Moves everything on by the time that has gone by. `limbs`: where the joints of somebody are.
    pub fn run(&mut self, dt: f32, demo: &mut Demo, walls: &Way, limbs: &dyn Fn(usize) -> Option<Vec<Vec3>>) { if self.paused { return; } self.over = (self.over + dt as f64 * demo.rate).min(8.0); while self.over >= 1.0 { self.over -= 1.0; self.step(demo, walls, limbs); } }
    /// The tick to be shown: between the last two, so that everything moves evenly.
    pub fn shown(&self) -> f64 { (self.now - 1.0 + self.over.clamp(0.0, 1.0)).max(self.from) }

    fn step(&mut self, demo: &mut Demo, walls: &Way, limbs: &dyn Fn(usize) -> Option<Vec<Vec3>>) {
        let k = self.now + 1.0; self.now = k; let follows: Vec<bool> = self.men.iter().map(|m| m.brain == Brain::Follow).collect(); demo.follow(&self.src, k - 1.0, k, &|s| follows.get(s).copied().unwrap_or(false));
        for a in std::mem::take(&mut self.asked) { self.does(a, demo, walls, limbs, k); }
        for s in 0..self.men.len() { match self.men[s].brain {
            Brain::Follow => { let o = self.src.sample(k, s).unwrap_or_default(); let guns = self.guns.clone(); self.men[s] = Man::of(&self.src, s, k, &o, Brain::Follow, &guns); }
            b => { let w = if b == Brain::Me { let w = self.wish; (self.men[s].yaw, self.men[s].pitch) = self.look; w } else { self.thinks(s, b, walls, k) }; if self.men[s].alive { self.lives(s, w, demo, walls, limbs, k); } }
        } }
        for d in { let (now, later) = std::mem::take(&mut self.due).into_iter().partition::<Vec<_>, _>(|d| d.k <= k); self.due = later; now } { self.goes_off(d, demo, walls, k); } self.burns(demo, k);
        for (s, m) in self.men.iter().enumerate() { if m.brain != Brain::Follow { let l = &mut demo.blinds[s]; while l.last().is_some_and(|b| b.k > k) { l.pop(); } } }
        let rows: Vec<[u8; RECORD]> = self.men.iter().enumerate().map(|(s, m)| m.row(self.src.sample(k, s).filter(|_| m.brain == Brain::Follow), k)).collect(); demo.frame(k as i32, &rows); demo.newest(self.me, k);
        for (s, m) in self.men.iter().enumerate() { if m.brain != Brain::Follow && s != self.me { demo.newest(s, k); } }
    }

    /// What somebody does who is not played.
    fn thinks(&mut self, s: usize, b: Brain, walls: &Way, k: f64) -> Wish {
        let (me, at, team) = (self.men[self.me].clone(), self.men[s].eye(), self.men[s].team); let to = me.eye() - at; let far = to.length(); let sees = me.alive && far < 60.0 && walls.ray(at, to / far.max(0.01), far - 0.4).is_none();
        let m = &mut self.men[s]; let mut w = Wish::default(); let sees = sees && m.blind < k + 40.0; let (want, down) = (to.x.atan2(to.z).to_degrees(), -(to.y / far.max(0.01)).asin().to_degrees()); let turn = |a: f32, b: f32, most: f32| a + wrap(b - a).clamp(-most, most);
        if sees && team != me.team { m.yaw = turn(m.yaw, want, 7.0); m.pitch += (down - m.pitch).clamp(-5.0, 5.0); }
        match b { Brain::Strafe => { let t = (k - m.began) / 64.0 + m.leads as f64; w.right = if (t / 0.75).floor() as i64 % 2 == 0 { 1.0 } else { -1.0 }; if t % 0.75 < 0.06 { w.right = 0.0; } } Brain::Come => { if far > 3.0 { m.yaw = turn(m.yaw, want, 6.0); w.ahead = 1.0; } } _ => {} }
        w.fire = self.shoots && sees && team != me.team && wrap(want - m.yaw).abs() < 6.0 && (k / 64.0 + s as f64 * 0.37) % 1.4 < 0.55; w
    }

    fn lives(&mut self, s: usize, w: Wish, demo: &mut Demo, walls: &Way, limbs: &dyn Fn(usize) -> Option<Vec<Vec3>>, k: f64) {
        let guns = self.guns.clone(); let Some(arm) = self.men[s].arm().copied() else { let m = &mut self.men[s]; m.walks(walls, &w, 250.0); return }; if (501..=506).contains(&arm.eq) { self.holds(s, w, arm, demo, walls, k); return; } let none = Gun::default(); let gun = guns.get(&arm.eq).unwrap_or(&none);
        let m = &mut self.men[s]; let way = (m.zoom > 0) as usize; m.walks(walls, &w, if gun.speed[way] > 1.0 { gun.speed[way] } else { 250.0 });
        m.hot *= (-DT * std::f32::consts::LN_10 / gun.calm[(m.duck > 0.5) as usize].max(0.1)).exp(); if (k - m.last) / 64.0 > gun.cycle as f64 * 1.15 + 0.02 { m.burst = (m.burst - DT / gun.cycle.max(0.05) * 1.6).max(0.0); }
        if let Some(t) = m.loads { if k >= t { m.loads = None; let a = &mut m.bag[m.held]; let n = (gun.clip - a.ammo).max(0); a.ammo += n; act(demo, s, k, 801); } }
        if let Some((t, z)) = m.again { if k >= t { m.again = None; m.zoom = z; zoom(demo, s, k, z); } }
        // The scope, and the hard stab of a knife.
        if w.second && !m.down[0] && k >= m.ready { if gun.zooms > 0 && m.loads.is_none() { m.zoom = if m.zoom >= gun.zooms { 0 } else { m.zoom + 1 }; m.again = None; if m.zoom > 0 { let z = m.zoom; zoom(demo, s, k, z); } } }
        // The revolver: the left button draws the hammer back and fires a fifth of a second later, unless one lets go. The right one fires at once, but goes anywhere.
        let fan = arm.eq == 10 && w.second && !w.fire; let way = if fan { 1 } else { way };
        if arm.eq == 10 { let m = &mut self.men[s]; let can = k >= m.ready && m.loads.is_none() && arm.ammo > 0 && (k - m.last) / 64.0 + 1e-6 >= gun.cycle as f64; match m.cock { None if w.fire && can => { m.cock = Some(k); act(demo, s, k, 103); return; } Some(c) if w.fire && can && k - c < 13.0 => return, Some(_) => { m.cock = None; if !w.fire { act(demo, s, k, 50); return; } } _ => {} } }
        let pressed = (w.fire || fan) && !(self.men[s].leads < 0.0); let m = &mut self.men[s]; let stab = arm.eq == 405 && w.second; let held = m.busy > 0.0; let go = (pressed && (gun.auto || !held || arm.eq == 405)) || stab; m.busy = if w.fire { 1.0 } else { 0.0 }; m.down[0] = w.second;
        if !go || k < m.ready || (k - m.last) / 64.0 + 1e-6 < gun.cycle as f64 { return; }
        if arm.eq == 405 { m.last = k; let (eye, dir) = (m.eye(), look_dir(m.yaw, m.pitch)); let hit = self.strikes(s, eye, dir, if stab { 1.25 } else { 1.65 }, walls, limbs); act(demo, s, k, match (stab, hit.is_some()) { (true, true) => 502, (true, false) => 503, (false, true) => 500, _ => 501 }); shot(demo, s, k, arm.w, [0.0; 2]); if let Some((v, part, _)) = hit { let hurt = if stab { 65.0 } else { 40.0 }; self.wounds(s, v, part.max(2), hurt, arm.w, demo, k); } return; }
        if m.loads.is_some() && !(gun.reload <= 0.0) { return; } if arm.ammo <= 0 { if !held { act(demo, s, k, 102); if s != self.me { m.bag[m.held].ammo = gun.clip; } } return; }
        // How far off a bullet may go: standing, moving, in the air, and after the shots before.
        let speed = m.v.length() / UNIT; let quick = ((speed / gun.speed[way].max(1.0) - 0.34) / 0.61).clamp(0.0, 1.0); let mut off = if m.duck > 0.5 { gun.crouch[way] } else { gun.stand[way] } + gun.moving[way] * quick.powf(0.25).min(1.0) * quick.min(1.0).max(if quick > 0.0 { 0.2 } else { 0.0 }) + m.hot; if !m.ground { off += gun.jump[way] * 0.55; }
        let r = |n: f64| hash(k, s as f64, n); let (a, d) = (r(31.0) * std::f32::consts::TAU, (off * r(32.0)).to_degrees()); let aside = [a.cos() * d, a.sin() * d]; let quiet = matches!(arm.eq, 309 | 306 | 310 | 311) && m.zoom == 0;
        m.last = k; m.bag[m.held].ammo -= 1; m.hot += gun.fire[way]; let n = m.burst; m.burst += 1.0; let (eye, yaw, pitch) = (m.eye(), m.yaw, m.pitch); let second = arm.eq == 6 && arm.ammo % 2 == 0 || fan; let zoomed = m.zoom;
        if gun.unzooms && zoomed > 0 { m.zoom = 0; m.again = Some((k + (gun.cycle as f64 * 64.0 - 6.0).max(8.0), zoomed)); }
        act(demo, s, k, if second { 101 } else { 100 }); shot(demo, s, k, arm.w, aside);
        let p = punch_at(demo, s, k - 0.01); let mut kick = gun.throws(n, way); kick.k = k; if arm.eq < 400 { demo.kicks[s].push(kick); }
        // The same ways as the bullets that are drawn.
        let (bullets, wide) = crate::shots::pellets(arm.eq); let mut done: HashMap<usize, (usize, f32)> = HashMap::new();
        for j in 0..bullets { let (a, d) = (hash(k, s as f64, j as f64) * std::f32::consts::TAU, wide * hash(k, j as f64, 5.0).sqrt().to_degrees()); let dir = look_dir(yaw + p.ay * SCALE + aside[0] + a.cos() * d, pitch + p.ax * SCALE + aside[1] + a.sin() * d);
            if let Some((v, part, far)) = self.strikes(s, eye, dir, gun.range.max(200.0) * UNIT, walls, limbs) { let t = &self.men[v]; let mut hurt = gun.damage * gun.fades.powf(far / UNIT / 500.0) * match part { 1 => gun.head.max(1.0), 3 => 1.25, 6 | 7 => 0.75, _ => 1.0 }; if t.armor > 0 && (part != 1 || t.helmet) && part < 6 { hurt *= (gun.armor * 0.5).min(1.0); } let e = done.entry(v).or_insert((part, 0.0)); e.1 += hurt; if part == 1 { e.0 = 1; } } }
        for (v, (part, hurt)) in done { self.wounds(s, v, part, hurt, arm.w, demo, k); if self.men.get(v).is_some_and(|m| !m.alive) { if let Some(l) = demo.kills.last_mut() { if l.v == v as i32 && l.k == k { l.noscope = quiet; } } } }
    }

    /// With a grenade: the pin comes out when a button goes down, and it flies when all are up. The left button is for far, the right one for near, both for in between.
    fn holds(&mut self, s: usize, w: Wish, arm: Arm, demo: &mut Demo, way: &Way, k: f64) {
        let m = &mut self.men[s]; m.walks(way, &w, 245.0); let held = w.fire || w.second; m.down[0] = w.second; m.busy = held as i32 as f64;
        if let Some((t, i)) = m.then { if k >= t { m.then = None; self.takes(s, i, demo, k); } return; }
        let want = match (w.fire, w.second) { (true, true) => 0.5, (false, true) => 0.0, _ => 1.0 };
        let Some(out) = m.pin else { if held && k >= m.ready { m.pin = Some(k); m.power = want; m.posed = 0; act(demo, s, k, 200); } return };
        if held { m.power += (want - m.power).clamp(-2.0 * DT, 2.0 * DT); } let t = (k - out) / 64.0; let pose = if m.power < 0.3 { 1 } else if m.power < 0.7 { 2 } else { 3 };
        if held && t >= 0.5 && pose != m.posed { m.posed = pose; act_at(demo, s, k, 201, m.power); } if held || t < 0.35 { return; }
        // Off it goes: its whole way is known at once.
        m.pin = None; let power = m.power; let (from, v) = crate::nades::leaves(way, m.eye(), m.yaw, m.pitch, m.v, power); m.then = Some((k + 18.0, m.before.min(m.bag.len().saturating_sub(1)))); let (l, end) = crate::nades::flight(way, arm.eq, from, v);
        let place = |p: Vec3| [p.z / UNIT, p.x / UNIT, p.y / UNIT].map(|x| (x * 10.0).round() / 10.0); let mut path: Vec<[f32; 4]> = l.iter().enumerate().map(|(i, p)| { let q = place(*p); [k as f32 + i as f32, q[0], q[1], q[2]] }).collect();
        // The can stays where the smoke comes from.
        if let (true, Some((n, at))) = (arm.eq == crate::nades::SMOKE, end) { let q = place(at); path.push([k as f32 + n as f32 + crate::nades::SMOKES as f32, q[0], q[1], q[2]]); }
        act_at(demo, s, k, 202, power.max(0.001)); shot(demo, s, k, arm.w, [0.0; 2]); happens(demo, Event { t: "nade".into(), k, p: s as i32, kind: crate::nades::kind(arm.eq).into(), path, ..Default::default() });
        if let Some((n, at)) = end { self.due.push(Due { k: k + n as f64, eq: arm.eq, by: s, w: arm.w, at }); }
    }

    /// A grenade goes off.
    fn goes_off(&mut self, d: Due, demo: &mut Demo, way: &Way, k: f64) {
        use crate::nades as n; self.count += 1; let id: serde_json::Value = format!("own{}", self.count).into(); let pos = [d.at.z / UNIT, d.at.x / UNIT, d.at.y / UNIT]; let event = |t: &str, k: f64| Event { t: t.into(), k, p: d.by as i32, id: id.clone(), pos, ..Default::default() };
        let clear = |to: Vec3| { let from = d.at + vec3(0.0, 0.08, 0.0); let v = to - from; let far = v.length(); way.ray(from, v / far.max(0.01), far - 0.05).is_none() };
        match d.eq {
            n::HE => { happens(demo, event("he", k)); for v in 0..self.men.len() { let m = &self.men[v]; if !m.alive || !m.there || v == d.by || m.team == self.men[d.by].team { continue; } let mid = m.at + vec3(0.0, 1.0, 0.0); if !clear(mid) && !clear(m.eye()) { continue; } let hurt = n::harms(mid.distance(d.at)) * if m.armor > 0 { 0.6 } else { 1.0 }; if hurt >= 1.0 { self.wounds(d.by, v, 2, hurt, d.w, demo, k); } } }
            n::FLASH => { happens(demo, event("flash", k)); for v in 0..self.men.len() { let m = &mut self.men[v]; if !m.alive || !m.there || m.brain == Brain::Follow { continue; } let to = d.at - m.eye(); let far = to.length(); if !clear(m.eye()) { continue; }
                let s = n::blinds(far, to.normalize_or_zero().dot(look_dir(m.yaw, m.pitch))) as f64; let left = (m.blind - k) / 64.0; if s < 0.1 || s <= left { continue; } m.blind = k + s * 64.0; let l = &mut demo.blinds[v]; let first = if left > 0.0 { l.last().map_or(k, |b| b.first) } else { k }; if let Some(b) = l.last_mut() { b.end = b.end.min(k); } l.push(crate::demo::Blind { k, end: k + s * 64.0, s, first }); } }
            n::SMOKE => { happens(demo, event("smoke", k)); happens(demo, event("smoke_end", k + n::SMOKES)); self.smokes.push((k, d.at));
                // Smoke puts out what burns under it.
                for f in self.fires.iter_mut().filter(|f| f.to > k && f.at.distance(d.at) < 150.0 * UNIT) { f.to = k; let b = &mut demo.blazes[f.blaze]; b.list.retain(|l| l.0 <= k); b.end = k; self.put_out = true; } }
            _ if n::FIRE.contains(&d.eq) => {
                if self.smokes.iter().any(|(t, at)| k > t + 20.0 && k < t + n::SMOKES - 60.0 && at.distance(d.at) < 150.0 * UNIT) { return; }
                let (spots, most) = n::spread(way.walls, d.at, k); let game = |p: &Vec3| [p.z / UNIT, p.x / UNIT, p.y / UNIT]; let long = n::burns(d.eq); let list = (0..=(long / 16.0) as usize).map(|i| (k + i as f64 * 16.0, spots[..most[i.min(5)]].iter().map(game).collect())).collect();
                demo.blazes.push(crate::demo::Blaze { list, end: 0.0 }); self.fires.push(Fire { from: k, to: k + long, by: d.by, w: d.w, at: d.at, spots, most, blaze: demo.blazes.len() - 1 });
            }
            _ => {}
        }
    }
    /// Whoever stands in a fire is hurt five times a second.
    fn burns(&mut self, demo: &mut Demo, k: f64) {
        let mut l = vec![]; for f in self.fires.iter().filter(|f| k > f.from && k <= f.to && ((k - f.from) as i64) % 13 == 0) { let n = f.most[(((k - f.from) / 16.0) as usize).min(5)]; for (v, m) in self.men.iter().enumerate() { if m.alive && m.there && m.team != self.men[f.by].team && f.spots[..n].iter().any(|p| (p.x - m.at.x).hypot(p.z - m.at.z) < 1.2 && (p.y - m.at.y).abs() < 1.6) { l.push((f.by, v, f.w)); } } }
        for (by, v, w) in l { self.wounds(by, v, 8, 8.0, w, demo, k); }
    }

    /// Who is met first: number, part and distance.
    fn strikes(&self, s: usize, eye: Vec3, dir: Vec3, reach: f32, walls: &Way, limbs: &dyn Fn(usize) -> Option<Vec<Vec3>>) -> Option<(usize, usize, f32)> {
        let far = walls.ray(eye, dir, reach).map_or(reach, |h| h.dist); let mut best: Option<(usize, usize, f32)> = None;
        for (v, m) in self.men.iter().enumerate() { if v == s || !m.alive || !m.there || m.team == self.men[s].team { continue; }
            let c = m.at + vec3(0.0, 0.9, 0.0); let t = (c - eye).dot(dir); if t < -1.0 || (eye + dir * t).distance(c) > 1.7 { continue; }
            let hit = |t: f32, part: usize, best: &mut Option<(usize, usize, f32)>| if t < far && best.is_none_or(|b| t < b.2) { *best = Some((v, part, t)); };
            match limbs(v) { Some(l) => for (a, b, r, part) in PARTS { let of = |n: &str| self.bones.iter().position(|x| x == n).and_then(|i| l.get(i).copied()); let (Some(a), Some(mut b)) = (of(a), of(b)) else { continue }; if a == b { b += vec3(0.0, 0.09, 0.0); } if let Some(t) = meets(eye, dir, a, b, r) { hit(t, part, &mut best); } }
                None => { let h = 1.0 - 0.28 * m.duck; if let Some(t) = meets(eye, dir, m.at + vec3(0.0, 1.62 * h, 0.0), m.at + vec3(0.0, 1.7 * h, 0.0), 0.12) { hit(t, 1, &mut best); } if let Some(t) = meets(eye, dir, m.at + vec3(0.0, 0.3, 0.0), m.at + vec3(0.0, 1.4 * h, 0.0), 0.2) { hit(t, 2, &mut best); } } } }
        best
    }
    fn wounds(&mut self, s: usize, v: usize, part: usize, hurt: f32, w: usize, demo: &mut Demo, k: f64) {
        if v == self.me { return; } let (by, m) = (self.men[s].at, &mut self.men[v]); let hurt = (hurt.floor() as i32).max(1); let taken = hurt.min(m.hp); m.hp -= taken; if m.armor > 0 && part < 6 { m.armor = (m.armor - hurt / 3).max(0); }
        let d = by - m.at; let from = wrap(d.x.atan2(d.z).to_degrees() - m.yaw); let side = if from.abs() > 135.0 { 3 } else if from.abs() < 45.0 { 0 } else if from > 0.0 { 1 } else { 2 }; demo.hurts[v].push(Hurt { k, a: s as i32, v: v as i32, w, g: part, d: taken as f32, side });
        if m.brain == Brain::Follow { m.brain = Brain::Still; m.began = k; }
        if m.hp <= 0 { m.alive = false; demo.kills.push(Kill { k, a: s as i32, v: v as i32, s: -1, w, hs: part == 1, wall: false, smoke: false, noscope: false, blind: false }); }
    }

    fn does(&mut self, a: Ask, demo: &mut Demo, walls: &Way, limbs: &dyn Fn(usize) -> Option<Vec<Vec3>>, k: f64) {
        let me = self.me; let guns = self.guns.clone();
        match a {
            Ask::Reload => { let m = &mut self.men[me]; if let (Some(a), true) = (m.arm().copied(), m.loads.is_none() && k >= m.ready) { if let Some(g) = guns.get(&a.eq).filter(|g| a.ammo < g.clip && g.clip > 0) { m.loads = Some(k + (if g.reload > 0.2 { g.reload } else { 2.4 }) as f64 * 64.0); if m.zoom > 0 { m.zoom = 0; } m.again = None; act(demo, me, k, 800); } } }
            Ask::Slot(n) => { let m = &self.men[me]; let kind = |eq: i32| match eq { 1..=99 => 1, 100..=399 => 0, 405 => 2, _ => 3 }; if n == 3 { let l = [crate::nades::HE, crate::nades::FLASH, crate::nades::SMOKE, if m.team == 2 { 502 } else { 503 }]; let i = m.arm().and_then(|a| l.iter().position(|x| *x == a.eq)).map_or(0, |i| (i + 1) % 4); self.does(Ask::Nade(l[i]), demo, walls, limbs, k); return; } if let Some(i) = m.bag.iter().position(|a| kind(a.eq) == n) { self.takes(me, i, demo, k); } }
            // There are always enough of them.
            Ask::Nade(eq) => { let eq = if eq == 502 && self.men[me].team == 3 { 503 } else { eq }; let w = weapon(demo, eq); let m = &mut self.men[me]; if m.then.is_some() { return; } let i = m.bag.iter().position(|a| a.eq == eq).unwrap_or_else(|| { m.bag.push(Arm { w, eq, item: -1, ammo: 1, reserve: 0 }); m.bag.len() - 1 }); self.takes(me, i, demo, k); }
            Ask::Fly => { let m = &mut self.men[me]; m.fly = !m.fly; let on = m.fly; self.say(if on { tr!("Flying (Space up, Ctrl down, Shift slowly)", "날아다니기 (Space 위로, Ctrl 아래로, Shift 천천히)") } else { tr!("Walking", "걷기") }); }
            Ask::Last => { let m = &self.men[me]; let n = m.bag.len(); if let Some(i) = (1..n).map(|i| (m.held + i) % n).find(|i| m.bag[*i].eq < 500) { self.takes(me, i, demo, k); } }
            Ask::Gun(eq) => { let w = demo.weapons.iter().position(|w| w.eq == eq).unwrap_or_else(|| { demo.weapons.push(crate::demo::Weapon { eq, name: crate::library::gun(eq).into() }); demo.weapons.len() - 1 }); let g = guns.get(&eq).cloned().unwrap_or_default(); let new = Arm { w, eq, item: -1, ammo: g.clip, reserve: g.reserve }; let m = &mut self.men[me]; let long = |e: i32| (100..400).contains(&e); let i = match m.bag.iter().position(|a| a.eq < 400 && long(a.eq) == long(eq)) { Some(i) => { m.bag[i] = new; i } None => { m.bag.push(new); m.bag.len() - 1 } }; m.held = usize::MAX; self.takes(me, i, demo, k); }
            Ask::Place => {
                let m = &self.men[me]; let (eye, dir) = (m.eye(), look_dir(m.yaw, m.pitch)); let foes = if m.team == 2 { 3 } else { 2 }; let h = walls.ray(eye, dir, 60.0); let at = h.as_ref().map_or(eye + dir * 8.0, |h| h.at - dir * 0.5 + h.n * 0.45); let Some(y) = walls.below(at + vec3(0.0, 0.3, 0.0), 30.0) else { self.say(tr!("Nobody can be placed here", "여기에는 놓을 수 없습니다")); return };
                // Whoever is dead or missing first, then whoever is furthest away.
                let pick = (0..self.men.len()).filter(|s| *s != me && (self.men[*s].team == foes || !self.men[*s].there)).max_by(|a, b| { let key = |s: usize| { let m = &self.men[s]; (if m.there && m.alive { if m.brain == Brain::Follow { 1 } else { 0 } } else { 2 }, (m.at.distance(at) * 10.0) as i64) }; key(*a).cmp(&key(*b)) }); let Some(s) = pick else { self.say(tr!("Nobody is left to place", "놓을 상대가 없습니다")); return };
                let (yaw, team) = (m.yaw + 180.0, foes); let eq = if team == 2 { 303 } else { 304 }; let w = demo.weapons.iter().position(|w| w.eq == eq).unwrap_or_else(|| { demo.weapons.push(crate::demo::Weapon { eq, name: crate::library::gun(eq).into() }); demo.weapons.len() - 1 }); let g = guns.get(&eq).cloned().unwrap_or_default();
                let m = &mut self.men[s]; m.at = vec3(at.x, y + SKIN, at.z); m.v = Vec3::ZERO; m.yaw = yaw; m.pitch = 0.0; m.duck = 0.0; m.ground = true; m.hp = 100; m.armor = 100; m.helmet = true; m.team = team; m.alive = true; m.there = true; m.brain = Brain::Still; m.began = k; m.leads = hash(k, s as f64, 1.0); m.loads = None; m.zoom = 0; m.last = 0.0; m.ready = k;
                if m.bag.iter().all(|a| a.eq >= 400) { m.bag = vec![Arm { w, eq, item: -1, ammo: g.clip, reserve: g.reserve }]; } m.held = m.bag.iter().position(|a| a.eq < 400).unwrap_or(0); let i = m.bag[m.held].item; demo.holds[s].push(Mark { k, i }); act(demo, s, k, 11); self.placed.retain(|p| p.0 != s); let (at, yaw) = (self.men[s].at, self.men[s].yaw); self.placed.push((s, at, yaw, Brain::Still)); let n = demo.players[s].name.clone(); self.say(&trf!("{n} placed", "{n} 놓음"));
            }
            Ask::Change | Ask::Remove => { let m = &self.men[me]; let (eye, dir) = (m.eye(), look_dir(m.yaw, m.pitch)); let near = (0..self.men.len()).filter(|s| *s != me && self.men[*s].alive && self.men[*s].there).map(|s| (s, (self.men[s].at + vec3(0.0, 1.0, 0.0) - eye).normalize_or_zero().dot(dir))).filter(|x| x.1 > 0.97).max_by(|a, b| a.1.total_cmp(&b.1)); let Some((s, _)) = near else { self.say(tr!("No player near the crosshair", "조준점 근처에 선수가 없습니다")); return };
                let n = demo.players[s].name.clone(); let _ = limbs; let m = &mut self.men[s]; if a == Ask::Remove { m.there = false; m.alive = false; m.brain = Brain::Still; self.say(&trf!("{n} removed", "{n} 없앰")); } else { m.brain = match m.brain { Brain::Follow => Brain::Still, Brain::Still => Brain::Strafe, Brain::Strafe => Brain::Come, _ => Brain::Still }; m.began = k; let b = m.brain; if let Some(p) = self.placed.iter_mut().find(|p| p.0 == s) { p.3 = b; } let b = b.name(); self.say(&format!("{n}: {b}")); } }
            Ask::All => { let any = self.men.iter().any(|m| m.brain == Brain::Follow && m.alive); for m in self.men.iter_mut() { if any && m.brain == Brain::Follow { m.brain = Brain::Still; m.began = k; } } self.say(if any { tr!("Everybody stands still", "모두 멈춤") } else { tr!("Everybody already stands still", "이미 모두 멈춰 있습니다") }); }
        }
    }
    /// Puts everybody back where they were put before.
    pub fn again(&mut self, l: &[(usize, Vec3, f32, Brain)], demo: &mut Demo) { let k = self.now; let guns = self.guns.clone(); let foes = if self.men[self.me].team == 2 { 3 } else { 2 }; for (s, at, yaw, b) in l { let m = &mut self.men[*s]; m.at = *at; m.v = Vec3::ZERO; m.yaw = *yaw; m.pitch = 0.0; m.duck = 0.0; m.ground = true; (m.hp, m.armor, m.helmet, m.alive, m.there) = (100, 100, true, true, true); m.brain = *b; m.began = k; if m.team < 2 { m.team = foes; } if m.bag.iter().all(|a| a.eq >= 400) { let eq = if m.team == 2 { 303 } else { 304 }; if let Some(w) = demo.weapons.iter().position(|w| w.eq == eq) { m.bag = vec![Arm { w, eq, item: -1, ammo: guns.get(&eq).map_or(30, |g| g.clip), reserve: 3 }]; } } m.held = m.bag.iter().position(|a| a.eq < 400).unwrap_or(0); if let Some(a) = m.arm() { demo.holds[*s].push(Mark { k, i: a.item }); } } self.placed = l.to_vec(); }
    pub fn say(&mut self, s: &str) { self.note = Some((s.into(), self.now)); }
    fn takes(&mut self, s: usize, i: usize, demo: &mut Demo, k: f64) { let guns = self.guns.clone(); let m = &mut self.men[s]; if m.held == i || i >= m.bag.len() { return; } if m.bag.get(m.held).is_some_and(|a| a.eq < 500) { m.before = m.held; } m.pin = None; m.then = None; m.cock = None; m.held = i; m.zoom = 0; m.again = None; m.loads = None; m.burst = 0.0; m.hot = 0.0; let a = m.bag[i]; m.ready = k + guns.get(&a.eq).map_or(0.8, |g| if g.draw > 0.1 { g.draw } else { 0.8 }) as f64 * 64.0; demo.holds[s].push(Mark { k, i: a.item }); act(demo, s, k, 11); }
}

/// The number a kind of weapon has in a demo.
fn weapon(demo: &mut Demo, eq: i32) -> usize { demo.weapons.iter().position(|w| w.eq == eq).unwrap_or_else(|| { demo.weapons.push(crate::demo::Weapon { eq, name: crate::library::gun(eq).into() }); demo.weapons.len() - 1 }) }
/// Puts down something that happened, or will.
fn happens(demo: &mut Demo, e: Event) { let l = demo.other.entry(e.t.clone()).or_default(); let i = l.partition_point(|x| x.k <= e.k); l.insert(i, e); }
/// Puts down what the hands begin to do; `h`: how high the arm is held for a throw.
fn act_at(demo: &mut Demo, s: usize, k: f64, what: i32, h: f32) { let e = Event { t: "act".into(), k, p: s as i32, s: what.into(), h, off: true.into(), ..Default::default() }; chain(&mut demo.acts[s], &e); }
fn act(demo: &mut Demo, s: usize, k: f64, what: i32) { let e = Event { t: "act".into(), k, p: s as i32, s: what.into(), off: true.into(), ..Default::default() }; chain(&mut demo.acts[s], &e); }
fn zoom(demo: &mut Demo, s: usize, k: f64, z: i32) { demo.zooms[s].push(Mark { k, i: z }); }
fn shot(demo: &mut Demo, s: usize, k: f64, w: usize, off: [f32; 2]) { let x = Shot { k, w, p: s, off }; demo.shots[s].push(x); demo.fire.push(x); }

impl Man {
    fn of(d: &Demo, s: usize, k: f64, o: &State, brain: Brain, guns: &Guns) -> Man {
        let mut bag: Vec<Arm> = d.carried(s, k).iter().map(|w| { let eq = d.eq(*w); let g = guns.get(&eq); Arm { w: *w, eq, item: -1, ammo: g.map_or(0, |g| g.clip), reserve: g.map_or(0, |g| g.reserve) } }).filter(|a| a.eq != 0).collect();
        let held = if o.alive && d.eq(o.weapon) != 0 { let a = Arm { w: o.weapon, eq: d.eq(o.weapon), item: d.holding(s, k), ammo: o.ammo as i32, reserve: o.reserve as i32 }; match bag.iter().position(|b| b.w == o.weapon) { Some(i) => { bag[i] = a; i } None => { bag.push(a); bag.len() - 1 } } } else { 0 };
        for (i, a) in bag.iter_mut().enumerate() { if i != held { a.item = d.owned(s, k, a.w); } }
        let v = d.sample(k - 1.0, s).filter(|q| q.alive && o.alive).map_or(Vec3::ZERO, |q| to_world(o.x - q.x, o.y - q.y, o.z - q.z) * d.rate as f32); let v = if v.length() < 12.0 { v } else { Vec3::ZERO };
        Man { at: to_world(o.x, o.y, o.z) + vec3(0.0, SKIN, 0.0), v, yaw: o.yaw, pitch: o.pitch, duck: o.duck, ground: !o.has(flag::AIRBORNE), hp: o.hp as i32, armor: o.armor as i32, helmet: o.has(flag::HELMET), team: o.team, money: o.money, alive: o.alive, there: o.flags & flag::PRESENT != 0, bag, held, brain, busy: 0.0, ready: k, loads: None, burst: 0.0, last: 0.0, hot: 0.0, zoom: if o.has(flag::SCOPED) { d.zoom(s, k) } else { 0 }, again: None, down: [false; 2], tired: 0.0, began: k, leads: 0.0, ladder: None, fly: false, pin: None, power: 1.0, posed: 0, then: None, before: held, blind: 0.0, cock: None }
    }
    /// The state as a demo keeps it.
    fn row(&self, as_is: Option<State>, k: f64) -> [u8; RECORD] {
        let mut b = [0u8; RECORD]; if !self.there { return b; } let p = self.at - vec3(0.0, SKIN, 0.0); let p = as_is.as_ref().map_or([p.z / UNIT, p.x / UNIT, p.y / UNIT], |o| [o.x, o.y, o.z]); for (i, x) in p.iter().enumerate() { b[i * 4..i * 4 + 4].copy_from_slice(&x.to_le_bytes()); }
        let turn = |a: f32| ((a / 360.0).rem_euclid(1.0) * 65536.0) as u32 as u16; b[12..14].copy_from_slice(&turn(self.yaw).to_le_bytes()); b[14..16].copy_from_slice(&turn(self.pitch).to_le_bytes());
        let a = self.arm(); b[16] = self.hp.clamp(0, 255) as u8; b[17] = self.armor.clamp(0, 255) as u8; b[18] = a.map_or(0, |a| a.w) as u8;
        b[19] = flag::PRESENT | if self.alive { flag::ALIVE } else { 0 } | if self.ground { 0 } else { flag::AIRBORNE } | if self.zoom > 0 { flag::SCOPED } else { 0 } | if self.helmet { flag::HELMET } else { 0 }; b[20] = self.team & 3 | if self.loads.is_some() { extra::RELOADING } else { 0 } | if self.ladder.is_some() { extra::LADDER } else { 0 }; b[21] = ((self.blind - k) / 64.0 * 25.0).clamp(0.0, 255.0) as u8;
        if let Some(o) = &as_is { b[19] = o.flags; b[20] = o.extra; b[21] = (o.flash * 25.0) as u8; } b[22] = a.map_or(0, |a| a.ammo).clamp(0, 255) as u8; b[23] = a.map_or(0, |a| a.reserve).clamp(0, 255) as u8; b[24..26].copy_from_slice(&as_is.as_ref().map_or(self.money, |o| o.money).to_le_bytes()); b[26] = (self.duck * 255.0) as u8; b
    }
}

// ---- what lies over the picture ------------------------------------------------------------

/// What is to become of a scene.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Cut { Start, Go, Again, Keep, Film, Drop, Ask(Ask), Shoots(bool), Sense(f32), Begin }

/// A scene as the window sees it: what is pressed, and where one came from.
pub struct Play { pub s: Session, pub keys: std::collections::HashSet<winit::keyboard::KeyCode>, pub buttons: [bool; 2], pub back: (Rc<Demo>, f64, crate::stage::Cam), pub caught: bool, pub begun: std::time::Instant }
impl Play {
    /// Turns what is pressed into what is wanted.
    pub fn hand(&mut self) {
        use winit::keyboard::KeyCode as K; let k = |c: K| self.keys.contains(&c); let way = |a: bool, b: bool| a as i32 as f32 - b as i32 as f32;
        self.s.wish = Wish { ahead: way(k(K::KeyW) || k(K::ArrowUp), k(K::KeyS) || k(K::ArrowDown)), right: way(k(K::KeyD) || k(K::ArrowRight), k(K::KeyA) || k(K::ArrowLeft)), jump: k(K::Space), duck: k(K::ControlLeft) || k(K::KeyC), walk: k(K::ShiftLeft), fire: self.buttons[0], second: self.buttons[1] };
    }
    /// A key went down. Returns what else follows from it.
    pub fn press(&mut self, c: winit::keyboard::KeyCode) -> Option<crate::app::Act> {
        use crate::stage::Cam; use winit::keyboard::KeyCode as K; let ask = |a: Ask| Some(crate::app::Act::Shot(Cut::Ask(a)));
        match c { K::KeyR => ask(Ask::Reload), K::Digit1 => ask(Ask::Slot(0)), K::Digit2 => ask(Ask::Slot(1)), K::Digit3 => ask(Ask::Slot(2)), K::Digit4 => ask(Ask::Slot(3)), K::Digit6 => ask(Ask::Nade(506)), K::Digit7 => ask(Ask::Nade(504)), K::Digit8 => ask(Ask::Nade(505)), K::Digit0 => ask(Ask::Nade(502)), K::KeyZ => ask(Ask::Fly), K::KeyQ => ask(Ask::Last), K::KeyE => ask(Ask::Place), K::KeyF => ask(Ask::Change), K::KeyX => ask(Ask::Remove), K::KeyG => ask(Ask::All), K::KeyT => Some(crate::app::Act::Shot(Cut::Shoots(!self.s.shoots))), K::Backspace => Some(crate::app::Act::Shot(Cut::Again)), K::Enter => Some(crate::app::Act::Shot(Cut::Begin)),
            K::KeyV => Some(crate::app::Act::Cam(Cam::Eyes)), K::KeyB => Some(crate::app::Act::Cam(Cam::Head)), K::KeyJ => Some(crate::app::Act::Cam(Cam::Body)), K::KeyN => Some(crate::app::Act::Cam(Cam::Chase)), _ => None }
    }
    pub fn turn(&mut self, dx: f64, dy: f64) { let zoom = self.s.men[self.s.me].zoom; let much = 0.022 * self.s.sense * match zoom { 0 => 1.0, 1 => 0.45, _ => 0.2 }; self.s.look.0 = (self.s.look.0 - dx as f32 * much).rem_euclid(360.0); self.s.look.1 = (self.s.look.1 + dy as f32 * much).clamp(-89.0, 89.0); }
}

/// Playing a scene oneself is hidden for now: nothing on the screen leads there unless `DEMOVIEW_RECORD` is set.
pub fn shown() -> bool { static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new(); *ON.get_or_init(|| std::env::var_os("DEMOVIEW_RECORD").is_some()) }

const HELP: &[(Says, Says)] = &[(Says("W A S D", "W A S D"), Says("Move, climb ladders", "이동, 사다리 오르내리기")), (Says("Space / Ctrl / Shift", "Space / Ctrl / Shift"), Says("Jump, crouch, walk", "점프, 앉기, 걷기")), (Says("Left / right click", "왼쪽 / 오른쪽 클릭"), Says("Shoot, scope", "쏘기, 조준경")), (Says("1 2 3 / Q", "1 2 3 / Q"), Says("Primary, pistol, knife / next weapon", "주무기, 권총, 칼 / 다음 무기")), (Says("4", "4"), Says("Grenade (press again for the next kind)", "수류탄 (누를 때마다 다음 종류)")), (Says("6 7 8 0", "6 7 8 0"), Says("HE, flashbang, smoke, Molotov", "고폭탄, 섬광탄, 연막탄, 화염병")), (Says("With a grenade", "수류탄을 들고"), Says("Left far, right near, both in between", "왼쪽은 멀리, 오른쪽은 가까이, 둘 다는 중간")), (Says("R", "R"), Says("Reload", "재장전")), (Says("E", "E"), Says("Place an opponent where you aim", "조준한 곳에 상대 놓기")), (Says("F / X", "F / X"), Says("Change what the player you aim at does / remove them", "조준한 선수의 행동 바꾸기 / 없애기")), (Says("G / T", "G / T"), Says("Everybody stops / opponents shoot or not", "모두 멈추기 / 상대가 쏘기 켜고 끄기")), (Says("Z", "Z"), Says("Flying on and off", "날아다니기 켜고 끄기")), (Says("V B J N", "V B J N"), Says("First person, head, bodycam, third person", "1인칭, 머리, 바디캠, 3인칭")), (Says("Enter", "Enter"), Says("Let the scene start here", "여기부터 장면으로 쓰기")), (Says("Backspace", "Backspace"), Says("Start over", "처음부터 다시 찍기")), (Says("Esc", "Esc"), Says("Pause and menu", "멈추고 메뉴"))];

pub fn page(ui: &mut egui::Ui, w: &crate::app::Watch, y: &Play, acts: &mut Vec<crate::app::Act>) {
    use crate::app::Act; use crate::ui::{self, DIM, HIT, INK, PANEL, TEXT, T, bold, plain}; use egui::{Align2, Color32, Pos2, Rect, pos2, vec2};
    let full = ui.max_rect(); let p = ui.painter().clone(); let s = &y.s; let d = &w.demo; let m = &s.men[s.me]; let now = ui::players(d, w.tick);
    if w.cam == crate::stage::Cam::Eyes || w.cam == crate::stage::Cam::Head { if let Some(o) = d.sample(w.tick, s.me).filter(|o| o.alive) { ui::crosshair(&p, full, d, s.me, w.tick, &o); } } ui::feed(&p, full, d, s.me, w.tick, &now, None, 1.0);
    let say = |at: Pos2, a: Align2, t: &str, f: egui::FontId, c: Color32| { p.text(at + vec2(1.0, 1.0), a, t, f.clone(), Color32::from_black_alpha(200)); p.text(at, a, t, f, c) };
    let r = say(pos2(full.left() + 40.0, full.top() + 28.0), Align2::LEFT_CENTER, &trf!("Recording  {:.1} s", "직접 촬영  {:.1}초", s.seconds()), bold(16.0), TEXT); if s.paused || (s.seconds() * 1.4) as i64 % 2 == 0 { p.circle_filled(pos2(full.left() + 26.0, full.top() + 28.0), 6.0, if s.paused { DIM } else { HIT }); }
    if s.begin > s.from { say(pos2(r.right() + 16.0, r.center().y), Align2::LEFT_CENTER, &trf!("The scene starts at {:.1} s", "장면은 {:.1}초부터", (s.begin - s.from) / 64.0), plain(13.0), DIM); } if s.shoots { say(pos2(full.left() + 26.0, full.top() + 52.0), Align2::LEFT_CENTER, tr!("Opponents shoot", "상대가 쏩니다"), plain(13.0), T); }
    if let Some(a) = m.arm() { let name = d.weapons.get(a.w).map_or("", |w| w.name.as_str()); let t = if a.eq < 400 { format!("{name}   {} / {}", a.ammo, s.guns.get(&a.eq).map_or(0, |g| g.clip)) } else if m.pin.is_some() { format!("{name}   {}", if m.power < 0.3 { tr!("Near", "가까이") } else if m.power < 0.7 { tr!("Medium", "중간") } else { tr!("Far", "멀리") }) } else { name.to_string() }; let q = Rect::from_center_size(pos2(full.center().x, full.bottom() - 40.0), vec2(ui::width(ui, &t, bold(16.0)) + 36.0, 38.0)); p.rect_filled(q, 6, PANEL); p.text(q.center(), Align2::CENTER_CENTER, t, bold(16.0), if a.eq < 400 && a.ammo == 0 { HIT } else { TEXT }); }
    if let Some((t, k)) = &s.note { if s.now - k < 110.0 { say(pos2(full.center().x, full.center().y + 90.0), Align2::CENTER_CENTER, t, plain(15.0), TEXT); } }
    if !s.paused { if y.begun.elapsed().as_secs_f32() < 9.0 { let high = HELP.len() as f32 * 22.0 + 12.0; p.rect_filled(Rect::from_min_size(pos2(full.left() + 14.0, full.bottom() - 26.0 - high), vec2(430.0, high)), 6, PANEL); for (i, (k, t)) in HELP.iter().enumerate() { let at = pos2(full.left() + 26.0, full.bottom() - 9.0 - high + i as f32 * 22.0); let r = say(at, Align2::LEFT_CENTER, k, bold(13.0), TEXT); say(pos2(r.right() + 10.0, at.y), Align2::LEFT_CENTER, t, plain(13.0), DIM); } } return; }
    // The menu.
    p.rect_filled(full, 0, Color32::from_black_alpha(120)); let size = vec2(760.0f32.min(full.width() - 40.0), 724.0f32.min(full.height() - 40.0)); let q = Rect::from_center_size(full.center(), size); p.rect_filled(q, 8, PANEL); p.rect_filled(q, 8, Color32::from_rgba_unmultiplied(0x16, 0x1d, 0x1a, 200));
    let mut u = ui.new_child(egui::UiBuilder::new().max_rect(q.shrink(22.0)).id_salt("play")); let u = &mut u; let wide = size.x - 44.0;
    u.label(egui::RichText::new(tr!("Record a scene", "직접 촬영")).font(bold(22.0))); u.label(egui::RichText::new(trf!("{:.1} seconds recorded. Time stands still while this is open.", "{:.1}초 찍었습니다. 멈춘 동안에는 시간이 흐르지 않습니다.", s.seconds())).color(DIM)); u.add_space(10.0);
    u.horizontal(|u| { for (t, c, big) in [(tr!("Go on", "이어서 찍기"), Cut::Go, true), (tr!("Add to frag movie", "프랙무비에 담기"), Cut::Film, false), (tr!("Save", "저장하기"), Cut::Keep, false), (tr!("Start over", "처음부터 다시"), Cut::Again, false), (tr!("Discard and leave", "버리고 나가기"), Cut::Drop, false)] { let b = egui::Button::new(egui::RichText::new(t).font(if big { bold(14.0) } else { plain(14.0) }).color(if big { INK } else { TEXT })).min_size(vec2(0.0, 34.0)); if u.add(if big { b.fill(T) } else { b }).clicked() { acts.push(Act::Shot(c)); } } });
    u.add_space(12.0); u.label(egui::RichText::new(tr!("Weapon", "무기")).font(bold(15.0)));
    for (from, to) in [(1, 99), (100, 199), (200, 299), (300, 399)] { u.horizontal_wrapped(|u| { u.set_width(wide); u.spacing_mut().item_spacing = vec2(5.0, 5.0); for (eq, _) in CLASSES.iter().filter(|c| (from..=to).contains(&c.0) && s.guns.contains_key(&c.0)) { if ui::chip(u, crate::library::gun(*eq), m.bag.iter().any(|a| a.eq == *eq)) { acts.push(Act::Shot(Cut::Ask(Ask::Gun(*eq)))); acts.push(Act::Shot(Cut::Go)); } } }); }
    u.horizontal(|u| { u.spacing_mut().item_spacing = vec2(5.0, 5.0); for (eq, t) in [(506, tr!("HE grenade", "고폭 수류탄")), (504, tr!("Flashbang", "섬광탄")), (505, tr!("Smoke", "연막탄")), (502, if m.team == 3 { tr!("Incendiary grenade", "소이 수류탄") } else { tr!("Molotov", "화염병") })] { if ui::chip(u, t, m.arm().is_some_and(|a| a.eq == eq || eq == 502 && a.eq == 503)) { acts.push(Act::Shot(Cut::Ask(Ask::Nade(eq)))); acts.push(Act::Shot(Cut::Go)); } } });
    u.add_space(10.0); u.horizontal(|u| { u.label(egui::RichText::new(tr!("Opponents", "상대")).font(bold(15.0))); if ui::chip(u, tr!("Do not shoot", "쏘지 않음"), !s.shoots) { acts.push(Act::Shot(Cut::Shoots(false))); } if ui::chip(u, tr!("Shoot on sight", "보이면 쏨"), s.shoots) { acts.push(Act::Shot(Cut::Shoots(true))); } u.colored_label(DIM, tr!("You do not get hurt.", "나는 다치지 않습니다.")); });
    let mut v = s.sense; let t = format!("{v:.2}"); if ui::pull(u, tr!("Mouse speed", "마우스 감도"), &mut v, (0.2, 5.0), &t, wide.min(420.0)) { acts.push(Act::Shot(Cut::Sense(v))); }
    u.add_space(6.0); let l: Vec<_> = HELP.iter().collect(); u.columns(2, |c| for (i, (k, t)) in l.iter().enumerate() { c[(i >= l.len().div_ceil(2)) as usize].horizontal(|u| { u.label(egui::RichText::new(k.now()).font(bold(12.0))); u.label(egui::RichText::new(t.now()).size(12.0).color(DIM)); }); });
}

/// For `--ladders`: climbs along with those who climb in a demo. Which keys they held is worked out from how they moved; whether one gets as far with them is the question. Then up every ladder from its foot.
pub fn climbing(d: &Demo, way: &Way) {
    let guns = Guns::new(); let (mut n, mut off, mut lost) = (0, vec![], 0);
    for s in 0..d.players.len() { let mut k = d.first; while k < d.last { let on = |k: f64| d.sample(k, s).filter(|o| o.alive && o.also(extra::LADDER)); if on(k).is_none() { k += 1.0; continue; } let from = k; while on(k).is_some() { k += 1.0; } if k - from < 24.0 { continue; }
        let o = on(from).unwrap(); let mut m = Man::of(d, s, from, &o, Brain::Me, &guns); m.ground = false; let Some(way_) = way.more else { return }; let mut met = None; for a in 0..8 { let a = a as f32 * std::f32::consts::FRAC_PI_4; meet(&way_.ladders, &|_| false, HALF, m.at, tall(m.duck), vec3(a.cos(), 0.0, a.sin()) * 10.0 * UNIT, &mut met); } let Some(first) = met else { continue }; m.ladder = Some(first.n); let mut far = 0.0f32; let mut held = 0;
        for j in 1..(k - from) as i64 { let (Some(p), Some(q)) = (on(from + j as f64 - 1.0), on(from + j as f64)) else { break }; let v = to_world(q.x - p.x, q.y - p.y, q.z - p.z) * 64.0; let mut best = (f32::MAX, 0.0, 0.0, false); let Some(nl) = m.ladder else { break };
            for a in [-1.0f32, 0.0, 1.0] { for b in [-1.0f32, 0.0, 1.0] { for walk in [false, true] { let e = rungs(nl, q.yaw, q.pitch, a, b, walk || q.duck > 0.5).distance(v); if e < best.0 { best = (e, a, b, walk); } } } }
            (m.yaw, m.pitch) = (q.yaw, q.pitch); m.walks(way, &Wish { ahead: best.1, right: best.2, walk: best.3, duck: q.duck > 0.5, ..Default::default() }, 250.0); held += m.ladder.is_some() as i32; far = far.max(m.at.distance(to_world(q.x, q.y, q.z))); }
        n += 1; off.push(far / UNIT); if held < ((k - from) as i32) * 8 / 10 { lost += 1; } } }
    off.sort_by(f32::total_cmp); let q = |x: f32| off.get((off.len() as f32 * x) as usize).copied().unwrap_or(0.0); println!("  {n} climbs followed, {lost} let go too early; furthest apart {:.0} {:.0} {:.0} units (a quarter, half, three quarters)", q(0.25), q(0.5), q(0.75));
    // Up from below: walk into it, look up a little, and see where one stands in the end.
    let Some(m) = way.more else { return }; let mut feet: Vec<(Vec3, Vec3, f32)> = vec![]; for t in m.ladders.tri.iter() { let n = (t[1] - t[0]).cross(t[2] - t[0]).normalize_or_zero(); if n.y.abs() > 0.3 { continue; } let (lo, hi) = (t[0].min(t[1]).min(t[2]), t[0].max(t[1]).max(t[2])); let mid = (lo + hi) * 0.5; if hi.y - lo.y < 1.5 || feet.iter().any(|f| f.0.distance(vec3(mid.x, lo.y, mid.z)) < 0.6 && f.1.dot(n) > 0.9) { continue; } feet.push((vec3(mid.x, lo.y, mid.z), n, hi.y)); }
    for (foot, n, top) in feet { for n in [n, -n] { let at = foot + n * (HALF + 0.15); let Some(y) = way.walls.below(at + vec3(0.0, 0.6, 0.0), 3.0) else { continue }; let mut m = Man::of(d, 0, d.first, &State { alive: true, team: 2, ..Default::default() }, Brain::Me, &guns); m.at = vec3(at.x, y + SKIN, at.z); m.v = Vec3::ZERO; m.ground = true; m.duck = 0.0; m.yaw = (-n.x).atan2(-n.z).to_degrees(); m.pitch = -30.0; let mut t = 0; let mut climbed = 0; while t < 64 * 14 && !(climbed > 0 && m.ground) { m.walks(way, &Wish { ahead: 1.0, ..Default::default() }, 250.0); climbed += m.ladder.is_some() as i32; t += 1; }
        if climbed > 0 { println!("  ladder at {:.0} {:.0} {:.0}, {:.0} high: held for {:.1} s, then stands {:.0} above its foot{}", foot.z / UNIT, foot.x / UNIT, foot.y / UNIT, (top - foot.y) / UNIT, climbed as f32 / 64.0, (m.at.y - foot.y) / UNIT, if m.ground { "" } else { " (still in the air)" }); } } }
}

/// For `--walk`: lets many walk about at random and looks at whether anybody gets into a wall, falls out of the map, is too fast or gets stuck. Then how somebody runs, jumps and walks on open ground.
pub fn check(d: &Demo, solid: &Collision, moves: Option<&Moves>, n: usize) {
    let way = Way { walls: solid, more: moves }; let walls = &way;
    let (mut fell, mut within, mut fast, mut stuck, mut steps) = (0, 0, 0, 0, 0usize); let t = std::time::Instant::now(); let mut told = 0; let guns = Guns::new(); let mut far = 0.0f32;
    for i in 0..n {
        let k = d.first + (d.last - d.first) * (0.03 + 0.94 * hash(i as f64, 1.0, 0.0) as f64); let s = (hash(i as f64, 2.0, 0.0) * d.players.len() as f32) as usize; let Some(o) = d.sample(k.floor(), s).filter(|o| o.alive && !o.has(flag::AIRBORNE) && !o.also(extra::LADDER)) else { continue };
        let mut m = Man::of(d, s, k.floor(), &o, Brain::Me, &guns); let begin = m.at; let mut w = Wish::default(); let mut still = 0; let mut last = m.at;
        for j in 0..64 * 12 { let r = |x: f64| hash(i as f64 * 1000.0 + (j / 40) as f64, x, 3.0); if j % 40 == 0 { w = Wish { ahead: if r(1.0) < 0.75 { 1.0 } else { 0.0 }, right: if r(2.0) < 0.3 { 1.0 } else if r(2.0) < 0.6 { -1.0 } else { 0.0 }, jump: false, duck: r(3.0) < 0.15, walk: r(4.0) < 0.1, fire: false, second: false }; m.yaw += (r(5.0) - 0.5) * 200.0; } w.jump = r(6.0) < 0.4 && j % 40 == 8;
            m.walks(walls, &w, 250.0); steps += 1; let flat = glam::vec2(m.v.x, m.v.z).length() / UNIT; if m.ground && flat > 262.0 { fast += 1; }
            if (m.at - last).length() < 0.002 && (w.ahead != 0.0 || w.right != 0.0) { still += 1; } else { still = 0; } last = m.at; if still == 64 * 3 { stuck += 1; if told < 6 { told += 1; println!("stuck at {:?} yaw {:.0} {w:?} ground {} duck {:.2}", (m.at.z / UNIT, m.at.x / UNIT, m.at.y / UNIT), m.yaw, m.ground, m.duck); } }
            if j % 16 == 0 { let c = m.at + vec3(0.0, 0.5, 0.0); let e = vec3(HALF * 0.8, 0.3, HALF * 0.8); let mut l = vec![]; solid.near(c - e, c + e, &mut l); if l.iter().any(|t| { let v = solid.tri[*t as usize].map(|p| p - c); apart(v, e).is_none() }) { within += 1; if told < 6 { told += 1; println!("in a wall at {:?}, began {:?}, after {:.1} s", (m.at.z / UNIT, m.at.x / UNIT, m.at.y / UNIT), (begin.z / UNIT, begin.x / UNIT, begin.y / UNIT), j as f32 / 64.0); } break; } }
            if m.at.y < begin.y - 40.0 { fell += 1; if told < 6 { told += 1; println!("fell from {:?}", (begin.z / UNIT, begin.x / UNIT, begin.y / UNIT)); } break; } }
        far += m.at.distance(begin);
    }
    println!("{n} walks, {steps} steps of {:.1} us: {fell} fell, {within} times in a wall, {fast} times too fast, {stuck} stuck, {:.1} m away at the end", t.elapsed().as_secs_f64() * 1e6 / steps.max(1) as f64, far / n as f32);
    // Along the ways that players have really gone.
    let (mut runs, mut lost, mut worst) = (0, 0, vec![]); for i in 0..n { let k = d.first + (d.last - d.first) * (0.03 + 0.94 * hash(i as f64, 11.0, 0.0) as f64); let k = k.floor(); let s = (hash(i as f64, 12.0, 0.0) * d.players.len() as f32) as usize; let Some(o) = d.sample(k, s).filter(|o| o.alive && !o.has(flag::AIRBORNE)) else { continue };
        let mut m = Man::of(d, s, k, &o, Brain::Me, &guns); runs += 1; for j in 1..64 * 10 { let Some(q) = d.sample(k + j as f64, s).filter(|o| o.alive && !o.also(extra::LADDER)) else { break }; let ahead = d.sample(k + j as f64 + 3.0, s).unwrap_or(q); let to = to_world(ahead.x, ahead.y, ahead.z) - m.at; let flat = vec3(to.x, 0.0, to.z); let rise = d.sample(k + j as f64 + 2.0, s).map_or(0.0, |x| x.z - q.z);
            if flat.length() > 0.03 { m.yaw = flat.x.atan2(flat.z).to_degrees(); } let go = flat.length() > 0.05; m.walks(walls, &Wish { ahead: if go { 1.0 } else { 0.0 }, jump: q.has(flag::AIRBORNE) && rise > 4.0 && m.ground, duck: q.duck > 0.5, ..Default::default() }, 300.0);
            let off = m.at.distance(to_world(q.x, q.y, q.z)); if off > 2.5 { lost += 1; let dir = flat.normalize_or_zero() * 0.3; let hit = sweep(walls, m.at, tall(m.duck), dir); let high = sweep(walls, m.at + vec3(0.0, STEP, 0.0), tall(m.duck), dir); worst.push(format!("me {:.0} {:.0} {:.0} duck {:.1} stopped by {:?} and a step up by {:?}; {:.0} {:.0} {:.0} duck {:.1} tick {:.0} player {s}{}", m.at.z / UNIT, m.at.x / UNIT, m.at.y / UNIT, m.duck, hit.map(|h| (h.n * 100.0).round() / 100.0), high.map(|h| (h.n * 100.0).round() / 100.0), q.x, q.y, q.z, q.duck, k + j as f64, if q.has(flag::AIRBORNE) { " in the air" } else { "" })); break; } } }
    if let Some((s, k)) = std::env::var("TRACE").ok().and_then(|t| { let (a, b) = t.split_once(',')?; Some((a.parse::<usize>().ok()?, b.parse::<f64>().ok()?)) }) { if let Some(o) = d.sample(k, s) { let mut m = Man::of(d, s, k, &o, Brain::Me, &guns); for j in 1..90 { let Some(q) = d.sample(k + j as f64, s) else { break }; let to = to_world(q.x, q.y, q.z) - m.at; let flat = vec3(to.x, 0.0, to.z); if flat.length() > 0.03 { m.yaw = flat.x.atan2(flat.z).to_degrees(); } m.walks(walls, &Wish { ahead: 1.0, ..Default::default() }, 300.0); if j % 3 == 0 { println!("{j}: me {:.0} {:.0} {:.1} speed {:.0} ground {} | real {:.0} {:.0} {:.1}", m.at.z / UNIT, m.at.x / UNIT, m.at.y / UNIT, m.v.length() / UNIT, m.ground, q.x, q.y, q.z); } } } }
    println!("{runs} real ways of ten seconds, {lost} lost: {}", worst.iter().take(9).map(|w| format!("\n   {w}")).collect::<String>());
    // On a floor without anything on it.
    let q = |a: f32, b: f32| vec3(a * 500.0, 0.0, b * 500.0); let flat = Collision::of(vec![[q(-1.0, -1.0), q(1.0, -1.0), q(1.0, 1.0)], [q(-1.0, -1.0), q(1.0, 1.0), q(-1.0, 1.0)]], vec![0, 0], vec!["concrete".into()], vec![false], (vec3(-500.0, -1.0, -500.0), vec3(500.0, 1.0, 500.0)), false);
    let mut m = Man::of(d, 0, d.first, &State { alive: true, team: 2, ..Default::default() }, Brain::Me, &guns); m.at = vec3(0.0, SKIN, 0.0); m.v = Vec3::ZERO; let mut say = vec![]; for j in 0..64 { m.walks(&Way { walls: &flat, more: None }, &Wish { ahead: 1.0, ..Default::default() }, 250.0); if [4, 8, 16, 32, 63].contains(&j) { say.push(format!("{:.0} after {:.2} s", m.v.length() / UNIT, (j + 1) as f32 / 64.0)); } } println!("running: {}", say.join(", "));
    let mut j = 0; while m.v.length() > 0.02 && j < 200 { m.walks(&Way { walls: &flat, more: None }, &Wish::default(), 250.0); j += 1; } println!("stands after {:.2} s", j as f32 / 64.0); let (mut top, mut air) = (0.0f32, 0); for j in 0..80 { m.walks(&Way { walls: &flat, more: None }, &Wish { jump: j == 0, ..Default::default() }, 250.0); top = top.max(m.at.y / UNIT); air += !m.ground as i32; } println!("jumps {top:.1} units high, {:.2} s in the air", air as f32 / 64.0);
}
/// Keeps a box and a triangle apart, if anything does.
fn apart(v: [Vec3; 3], e: Vec3) -> Option<()> {
    let n = (v[1] - v[0]).cross(v[2] - v[0]).normalize_or_zero(); let ax = [Vec3::X, Vec3::Y, Vec3::Z]; let mut l = vec![n]; l.extend(ax); for k in 0..3 { let g = v[(k + 1) % 3] - v[k]; for a in ax { l.push(a.cross(g).normalize_or_zero()); } }
    l.into_iter().filter(|a| *a != Vec3::ZERO).any(|a| { let r = e.x * a.x.abs() + e.y * a.y.abs() + e.z * a.z.abs(); let p = v.map(|x| x.dot(a)); p[0].min(p[1]).min(p[2]) > r || p[0].max(p[1]).max(p[2]) < -r }).then_some(())
}
