//! Builds poses from the game's own animation clips.
use crate::action::Laid;
use glam::{Mat4, Quat, Vec3};
use memmap2::Mmap;
use serde::Deserialize;
use std::cell::OnceCell;
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::Arc;

/// A turn and a place.
#[derive(Clone, Copy, Debug, Default)]
pub struct Xf { pub q: Quat, pub t: Vec3 }
impl Xf {
    /// So many times as much of a small movement.
    pub fn times(self, s: f32) -> Xf { let q = if self.q.w < 0.0 { -self.q } else { self.q }; let (axis, angle) = q.normalize().to_axis_angle(); Xf { q: Quat::from_axis_angle(axis, (angle * s).min(1.1)), t: (self.t * s).clamp_length_max(0.25) } }
    pub fn inverse(self) -> Xf { let q = self.q.conjugate(); Xf { q, t: -(q * self.t) } }
    pub fn matrix(self) -> Mat4 { Mat4::from_rotation_translation(self.q, self.t) }
}
impl std::ops::Mul for Xf { type Output = Xf; fn mul(self, b: Xf) -> Xf { Xf { q: self.q * b.q, t: self.t + self.q * b.t } } }

/// Between two turns, the short way round.
pub fn mix(a: Quat, b: Quat, u: f32) -> Quat { let v = a * (1.0 - u) + b * if a.dot(b) < 0.0 { -u } else { u }; if v.length_squared() > 0.0 { v.normalize() } else { v } }

#[derive(Deserialize, Clone, Debug)]
pub struct Bone { pub name: String, pub parent: i32, pub r: [f32; 4], pub t: [f32; 3], #[serde(default)] pub inv: Option<[f32; 16]> }
impl Bone { pub fn local(&self) -> Xf { Xf { q: Quat::from_array(self.r), t: Vec3::from_array(self.t) } } }

/// Places of all bones at rest.
pub fn rest(bones: &[Bone]) -> Vec<Mat4> { let mut g: Vec<Mat4> = Vec::with_capacity(bones.len()); for b in bones { let l = b.local().matrix(); g.push(if b.parent < 0 { l } else { g[b.parent as usize] * l }); } g }

#[derive(Deserialize, Clone, Debug)]
pub struct ClipInfo { frames: usize, moving: Vec<usize>, rot: usize, still: usize, #[serde(rename = "move")] moves: i64, #[serde(default)] add: Option<serde_json::Value>, #[serde(default)] hidden: Vec<(usize, Vec<usize>)> }
#[derive(Deserialize, Clone, Debug)]
pub struct RigInfo { pub skeleton: Vec<Bone>, animations: HashMap<String, ClipInfo> }

impl RigInfo {
    pub fn empty() -> RigInfo { RigInfo { skeleton: vec![], animations: HashMap::new() } }
    /// Takes over clips it does not have from another set for the very same bones.
    pub fn borrow(&mut self, from: &RigInfo, names: &[&str]) { if self.skeleton.len() == from.skeleton.len() && self.skeleton.iter().zip(&from.skeleton).all(|(a, b)| a.name == b.name) { for n in names { if let Some(c) = from.animations.get(*n) { self.animations.entry(n.to_string()).or_insert_with(|| c.clone()); } } } }
}

pub struct Clip { info: ClipInfo, pub length: f32, add: bool, again: OnceCell<Option<(f32, f32)>> }

pub struct Skeleton { pub bones: Vec<Bone>, pub clips: HashMap<String, Clip>, data: Arc<Mmap>, upper: Vec<f32>, spine: Vec<usize>, pub hand: Option<usize>, pub wpn: Option<usize>, pub pelvis: usize, pub head: usize, /// Both eyes, if the bones have them.
    pub eyes: Option<(usize, usize)>, /// Upper arm, lower arm and hand, on both sides.
    pub arms: Vec<[usize; 3]>, pub chest: Option<usize>, pub rest: Pose, pub back: Vec<Mat4> }

/// One turn and one place per bone, relative to the parent.
#[derive(Clone, Default)]
pub struct Pose { pub q: Vec<Quat>, pub t: Vec<Vec3> }
impl Pose { fn new(n: usize) -> Pose { Pose { q: vec![Quat::IDENTITY; n], t: vec![Vec3::ZERO; n] } } fn at(&self, i: usize) -> Xf { Xf { q: self.q[i], t: self.t[i] } } }

impl Skeleton {
    pub fn new(info: RigInfo, data: Arc<Mmap>) -> Rc<Skeleton> {
        let bones = info.skeleton;
        let find = |n: &str| bones.iter().position(|b| b.name == n);
        let spine: Vec<usize> = ["spine_1", "spine_2", "spine_3"].into_iter().filter_map(find).collect();
        // Upper body: everything from the second spine bone up, plus the weapon.
        let (from, mut upper) = (spine.first().copied().unwrap_or(0), vec![0.0f32; bones.len()]);
        for (i, b) in bones.iter().enumerate() { upper[i] = if i == from || b.name.starts_with("wpn") { 1.0 } else if b.parent >= 0 { upper[b.parent as usize] } else { 0.0 }; }
        Rc::new(Skeleton {
            hand: find("hand_R").or(find("hand_r")), wpn: find("wpn"), pelvis: find("pelvis").unwrap_or(0), head: find("head_0").unwrap_or(0), eyes: find("eyeball_l").zip(find("eyeball_r")), chest: find("spine_3"), arms: ["L", "R"].iter().filter_map(|s| Some([find(&format!("armUpperShoulder_{s}")).or(find(&format!("arm_upper_{s}")))?, find(&format!("arm_lower_{s}"))?, find(&format!("hand_{s}"))?])).collect(), spine, upper,
            rest: Pose { q: bones.iter().map(|b| Quat::from_array(b.r)).collect(), t: bones.iter().map(|b| Vec3::from_array(b.t)).collect() }, back: rest(&bones).iter().map(Mat4::inverse).collect(),
            clips: info.animations.into_iter().map(|(n, c)| (n, Clip { length: ((c.frames as f32 - 1.0) / 30.0).max(1.0 / 30.0), add: c.add.as_ref().is_some_and(|a| a.as_bool().unwrap_or(a.as_f64() != Some(0.0))), info: c, again: OnceCell::new() })).collect(), bones, data,
        })
    }

    fn turns(&self, c: &Clip) -> &[[i16; 4]] { let n = c.info.frames * self.bones.len(); let b = &self.data[c.info.rot..c.info.rot + n * 8]; debug_assert!(b.as_ptr() as usize % 2 == 0); unsafe { std::slice::from_raw_parts(b.as_ptr() as *const [i16; 4], n) } }
    fn places(&self, at: usize, n: usize) -> &[[f32; 3]] { let b = &self.data[at..at + n * 12]; debug_assert!(b.as_ptr() as usize % 4 == 0); unsafe { std::slice::from_raw_parts(b.as_ptr() as *const [f32; 3], n) } }

    /// Whether a bone is another one or hangs on it.
    pub fn within(&self, mut b: usize, of: usize) -> bool { loop { if b == of { return true; } match self.bones[b].parent { p if p >= 0 => b = p as usize, _ => return false } } }
    /// Both arms go along when what the hands hold is moved by `by`, in the model's space.
    pub fn carry(&self, g: &mut [Xf], by: Xf) { self.carry_by(g, by, &self.arms); }
    /// The same for one arm alone.
    pub fn carry_by(&self, g: &mut [Xf], by: Xf, arms: &[[usize; 3]]) {
        let old = g.to_vec(); let mut moved = vec![false; g.len()];
        for j in arms { let to = by * g[j[2]]; bend(g, *j, to); for i in j { moved[*i] = true; } }
        for (i, b) in self.bones.iter().enumerate() { if !moved[i] && b.parent >= 0 && moved[b.parent as usize] { let p = b.parent as usize; g[i] = g[p] * (old[p].inverse() * old[i]); moved[i] = true; } }
    }
    /// For `--grips`: in every clip that hands do something in, how far the gun gets from where it lies in the right and in the left hand while nothing happens, in centimetres.
    pub fn grips(&self) {
        let left = self.bones.iter().position(|b| b.name == "hand_L"); let (Some(l), Some(w)) = (left, self.wpn) else { return }; let mut names: Vec<&String> = self.clips.keys().filter(|n| n.contains('/') && !n.contains("idle")).collect(); names.sort();
        let gap = |p: &Pose, h: usize, q: &Pose| { let (a, b) = (self.global(p, h).inverse() * self.global(p, w), self.global(q, h).inverse() * self.global(q, w)); (a.t.distance(b.t) * 100.0, a.q.angle_between(b.q).to_degrees()) };
        for n in names {
            let (own, low) = (n.split('/').next().unwrap(), n.ends_with("_crouch")); let hold = own.split('_').next().unwrap(); let mut base = self.rest.clone();
            if !self.read(&format!("idle_{}{hold}", if low { "crouch_" } else { "" }), 0.0, &mut base, true) { continue; } let mut d = self.rest.clone(); if self.read(&format!("{own}/idle{}", if low { "_crouch" } else { "" }), 0.0, &mut d, true) { if self.clips[&format!("{own}/idle{}", if low { "_crouch" } else { "" })].add { add(&mut base, &d, 1.0); } else { base = d.clone(); } }
            let c = &self.clips[n]; let rows: Vec<_> = (0..=10).map(|i| { let mut p = self.rest.clone(); self.read(n, c.length * i as f32 / 10.0, &mut p, false); let q = if c.add { let mut b = base.clone(); add(&mut b, &p, 1.0); b } else { p }; (gap(&q, self.hand.unwrap_or(0), &base), gap(&q, l, &base)) }).collect();
            println!("{n}{}: right {} | left {}", if c.add { " (added)" } else { "" }, rows.iter().map(|r| format!("{:.0}/{:.0}", r.0.0, r.0.1)).collect::<Vec<_>>().join(" "), rows.iter().map(|r| format!("{:.0}/{:.0}", r.1.0, r.1.1)).collect::<Vec<_>>().join(" "));
        }
    }
    /// For checks: how far a bone gets from where it rests in every clip, in centimetres and degrees.
    pub fn strays(&self, bone: &str) -> Vec<(String, f32, f32)> {
        let Some(i) = self.bones.iter().rposition(|b| b.name == bone) else { return vec![] }; let rest = self.global(&self.rest, i); let mut l: Vec<_> = self.clips.iter().map(|(n, c)| { let mut most = (0.0f32, 0.0f32); for k in 0..=24 { let mut p = self.rest.clone(); self.read(n, c.length * k as f32 / 24.0, &mut p, false); if c.add { let mut b = self.rest.clone(); add(&mut b, &p, 1.0); p = b; } let g = self.global(&p, i); most = (most.0.max(g.t.distance(rest.t) * 100.0), most.1.max(g.q.angle_between(rest.q).to_degrees())); } (n.clone(), most.0, most.1) }).collect(); l.sort_by(|a, b| a.0.cmp(&b.0)); l
    }
    pub fn length(&self, name: &str) -> f32 { self.clips.get(name).map_or(0.0, |c| c.length) }

    /// Reads a clip at `time` seconds into a pose.
    fn read(&self, name: &str, time: f32, out: &mut Pose, looped: bool) -> bool {
        let Some(c) = self.clips.get(name) else { return false };
        let (n, last) = (self.bones.len(), c.info.frames as f32 - 1.0);
        let f = if last <= 0.0 { 0.0 } else if looped { (time * 30.0).rem_euclid(last) } else { (time * 30.0).clamp(0.0, last) };
        let i = f as usize; let (j, u) = ((i + 1).min(last.max(0.0) as usize), f - i as f32);
        let r = self.turns(c);
        let q = |v: [i16; 4]| Quat::from_xyzw(v[0] as f32, v[1] as f32, v[2] as f32, v[3] as f32);
        for (b, o) in out.q.iter_mut().enumerate() { *o = mix(q(r[i * n + b]), q(r[j * n + b]), u); }
        for (o, v) in out.t.iter_mut().zip(self.places(c.info.still, n)) { *o = Vec3::from_array(*v); }
        let m = c.info.moving.len();
        if m > 0 { let p = self.places(c.info.moves as usize, c.info.frames * m); for (k, b) in c.info.moving.iter().enumerate() { out.t[*b] = Vec3::from_array(p[i * m + k]).lerp(Vec3::from_array(p[j * m + k]), u); } }
        true
    }

    /// How far some bones are turned in one clip against another one, by their names.
    pub fn turned(&self, name: &str, time: f32, base: &str, of: &dyn Fn(&str) -> bool) -> Vec<(&str, Quat)> {
        let (mut a, mut b) = (self.rest.clone(), self.rest.clone()); if !self.read(base, 0.0, &mut a, false) || !self.read(name, time, &mut b, false) { return vec![]; } let add = self.clips[name].add;
        self.bones.iter().enumerate().filter(|(_, x)| of(&x.name)).map(|(i, x)| (x.name.as_str(), if add { b.q[i] } else { a.q[i].conjugate() * b.q[i] })).collect()
    }

    /// The stretch of a shell-by-shell reload that repeats: where the pose comes back closest to an earlier one.
    pub fn repeats(&self, name: &str) -> Option<(f32, f32)> {
        let c = self.clips.get(name)?;
        *c.again.get_or_init(|| {
            let (r, n, frames, mut best, mut found) = (self.turns(c), self.bones.len(), c.info.frames, f64::INFINITY, None);
            for a in 6..frames.saturating_sub(12) { for b in a + 11..(frames - 6).min(a + 22) {
                let d: f64 = (0..n).map(|i| { let s: f64 = (0..4).map(|k| r[a * n + i][k] as f64 * r[b * n + i][k] as f64).sum(); 1.0 - s.abs() / 1.0737e9 }).sum();
                if d < best { best = d; found = Some((a as f32 / 30.0, b as f32 / 30.0)); }
            } }
            found
        })
    }

    fn global(&self, p: &Pose, bone: usize) -> Xf { let (mut x, mut b) = (p.at(bone), self.bones[bone].parent); while b >= 0 { x = p.at(b as usize) * x; b = self.bones[b as usize].parent; } x }
    /// The weapon in the hand, as a pose has it.
    fn grip(&self, p: &Pose) -> Xf { match (self.hand, self.wpn) { (Some(h), Some(w)) => self.global(p, h).inverse() * self.global(p, w), _ => Xf::default() } }
}

/// What a player's body is doing.
#[derive(Default)]
pub struct Motion<'a> { pub hold: &'a str, pub folder: Option<&'a str>, pub speed: f32, pub angle: f32, pub phase: f32, pub duck: f32, pub air: f32, pub time: f32, pub turn: f32, pub jump: f32, pub land: f32, pub climb: f32, pub climbing: f32, pub actions: &'a [Laid], pub defuse: f32, /// How far an arm is held before blinded eyes.
    pub flash: f32, pub flinch: Option<(String, f32)> }

/// A skeleton at work: the pose being put together, and where its bones end up.
pub struct Rig { pub sk: Rc<Skeleton>, pub a: Pose, b: Pose, c: Pose, d: Pose, pub g: Vec<Xf>, held: Xf, /// Hands that keep to their places on the weapon: shoulder, elbow, hand, the place, and how the hand lies on it now.
    glue: Vec<([usize; 4], Xf)>, /// The same for a body with a gun: shoulder, elbow and hand, how the hand lies on it when its owner stands still, and how much it keeps to that; and those places for every gun.
    keep: Vec<([usize; 3], Xf, f32)>, /// How far the left hand goes around the gun on its way between the eyes and its place, from 0 to 1.
    around: f32, homes: HashMap<String, Option<[Xf; 2]>>, /// What a shot does to the gun, seen from where it rests: its own clip knows, and the hands go along.
    pub kick: Xf, pub fixed: bool, pub off: Vec<usize> }

const N8: [&str; 8] = ["n", "ne", "e", "se", "s", "sw", "w", "nw"];

fn blend(a: &mut Pose, b: &Pose, u: f32, mask: Option<&[f32]>) {
    if u <= 0.0 { return; }
    for i in 0..a.q.len() { let w = mask.map_or(u, |m| u * m[i]); if w <= 0.0 { continue; } a.q[i] = mix(a.q[i], b.q[i], w); a.t[i] = a.t[i].lerp(b.t[i], w); }
}
/// Adds a difference pose on top (base * difference, as the game does).
fn add(a: &mut Pose, d: &Pose, u: f32) {
    for i in 0..a.q.len() {
        let q = if d.q[i].w < 0.0 { -d.q[i] } else { d.q[i] };
        a.q[i] *= Quat::from_xyzw(q.x * u, q.y * u, q.z * u, 1.0 + (q.w - 1.0) * u).normalize();
        a.t[i] += d.t[i] * u;
    }
}

/// Bends shoulder and elbow so that the hand comes to a place.
/// How far aside and down a hand goes around the gun, in metres.
const AROUND: (f32, f32) = (0.17, 0.05);
fn bend(g: &mut [Xf], [a, b, c]: [usize; 3], to: Xf) {
    let (p, q, r) = (g[a].t, g[b].t, g[c].t);
    let (l1, l2) = ((q - p).length(), (r - q).length()); let way = to.t - p; let far = way.length().clamp((l1 - l2).abs() + 1e-4, l1 + l2 - 1e-4); let dir = way.normalize_or(Vec3::X);
    // The elbow stays on the side where it was.
    let side = (q - p) - dir * (q - p).dot(dir); let side = side.normalize_or(Vec3::Y); let along = (l1 * l1 - l2 * l2 + far * far) / (2.0 * far); let out = (l1 * l1 - along * along).max(0.0).sqrt();
    let elbow = p + dir * along + side * out; let hand = p + dir * far;
    let t1 = Quat::from_rotation_arc((q - p).normalize_or(Vec3::X), (elbow - p).normalize_or(Vec3::X)); let t2 = Quat::from_rotation_arc((t1 * (r - q)).normalize_or(Vec3::X), (hand - elbow).normalize_or(Vec3::X));
    g[a].q = t1 * g[a].q; g[b] = Xf { q: t2 * t1 * g[b].q, t: elbow }; g[c] = Xf { q: to.q, t: hand };
}

impl Rig {
    /// For `--grips fire`: how far each hand is from its place on every gun, in centimetres and degrees at most, however its owner stands: while nothing happens, and while it fires. Its place is where the gun's own clip of standing still has it.
    /// The course of a shot by itself, on somebody who stands still: how far hand, gun and head go, and how far the muzzle rises.
    pub fn course(sk: Rc<Skeleton>, guns: &[String]) {
        let (Some(w), 2) = (sk.wpn, sk.arms.len()) else { return }; let head = sk.bones.iter().position(|b| b.name.eq_ignore_ascii_case("head_0")).unwrap_or(0);
        for gun in guns {
            let hold = gun.split('_').next().unwrap().to_string(); let mut r = Rig::new(sk.clone()); let long = sk.length(&format!("{gun}/shoot"));
            let mut set = |t: Option<f32>| { let a: Vec<Laid> = t.map(|t| Laid { kind: "shoot", t, w: ((long - t) / 0.15).clamp(0.0, 1.0), clip: format!("{gun}/shoot") }).into_iter().collect(); r.pose(&Motion { hold: &hold, folder: Some(gun), speed: 0.0, angle: 0.0, phase: 0.0, duck: 0.0, air: 0.0, time: 0.0, turn: 0.0, jump: -1.0, land: -1.0, climb: -1.0, climbing: 0.0, actions: &a, defuse: -1.0, flash: 0.0, flinch: None }); r.solve(0.0); (r.g[sk.arms[1][2]], r.g[w], r.g[head]) };
            let home = set(None); println!("{gun}: {long:.3} s (without what its own clip adds)"); let mut t = 0.0;
            while t < long + 0.01 { let p = set(Some(t)); let d = |a: Xf, b: Xf| (a.t - b.t) * 100.0; let (h, g, e) = (d(p.0, home.0), d(p.1, home.1), d(p.2, home.2)); let turn = p.1.q * home.1.q.conjugate(); let up = turn * Vec3::Z; println!("  {t:.3} hand {h:5.1} gun {g:5.1} head {e:5.1} muzzle up {:5.1} aside {:5.1}", up.y.asin().to_degrees(), up.x.atan2(up.z).to_degrees()); t += 1.0 / 30.0; }
        }
    }
    pub fn check(sk: Rc<Skeleton>) {
        let mut guns: Vec<String> = sk.clips.keys().filter_map(|n| n.strip_suffix("/shoot")).filter(|n| !n.starts_with("knife")).map(String::from).collect(); guns.sort(); let (Some(w), 2) = (sk.wpn, sk.arms.len()) else { return };
        println!("{:24}{}", "", ["still", "walking", "running", "crouched", "crouched, walking", "jumping"].map(|s| format!("{s:>34}")).concat());
        for gun in guns {
            let hold = gun.split('_').next().unwrap().to_string(); let mut r = Rig::new(sk.clone()); let lies = |r: &Rig| -> [Xf; 2] { std::array::from_fn(|i| { let x = r.g[w]; Xf { q: x.q.conjugate(), t: x.q.conjugate() * -x.t } * r.g[sk.arms[i][2]] }) };
            let mut set = |speed: f32, duck: f32, air: f32, phase: f32, shot: Option<(&'static str, f32)>| { let actions: Vec<Laid> = shot.map(|(k, t)| Laid { kind: k, t, w: 1.0, clip: { let c = format!("{gun}/{k}_crouch"); if duck > 0.5 && sk.clips.contains_key(&c) { c } else { format!("{gun}/{k}") } } }).into_iter().collect();
                r.pose(&Motion { hold: &hold, folder: Some(&gun), speed, angle: 0.0, phase, duck, air, time: phase, turn: 0.0, jump: -1.0, land: -1.0, climb: -1.0, climbing: 0.0, actions: &actions, defuse: -1.0, flash: 0.0, flinch: None }); r.solve(0.0); lies(&r) };
            let home = set(0.0, 0.0, 0.0, 0.0, None); let mut line = format!("{gun:24}");
            for (speed, duck, air) in [(0.0, 0.0, 0.0), (90.0, 0.0, 0.0), (210.0, 0.0, 0.0), (0.0, 1.0, 0.0), (70.0, 1.0, 0.0), (0.0, 0.0, 1.0)] {
                let mut most = [[(0.0f32, 0.0f32); 2]; 2]; let mut see = |k: usize, l: [Xf; 2], from: &[Xf; 2]| for i in 0..2 { let m = &mut most[k][i]; m.0 = m.0.max(l[i].t.distance(from[i].t) * 100.0); m.1 = m.1.max(l[i].q.angle_between(from[i].q).to_degrees()); };
                for p in 0..8 { let phase = p as f32 / 8.0; let rest = set(speed, duck, air, phase, None); see(0, rest, &home); let long = sk.length(&format!("{gun}/shoot")).min(0.3); for t in 0..8 { let l = set(speed, duck, air, phase, Some(("shoot", long * t as f32 / 8.0))); see(1, l, &rest); } }
                line += &format!("{:>34}", format!("L{:.0}/{:.0} R{:.0}/{:.0} fire L{:.0}/{:.0} R{:.0}/{:.0}", most[0][0].0, most[0][0].1, most[0][1].0, most[0][1].1, most[1][0].0, most[1][0].1, most[1][1].0, most[1][1].1));
            }
            println!("{line}");
        }
    }
    pub fn new(sk: Rc<Skeleton>) -> Rig { let n = sk.bones.len(); let p = || Pose::new(n); Rig { a: p(), b: p(), c: p(), d: p(), g: vec![Xf::default(); n], held: Xf::default(), glue: vec![], around: 0.0, keep: vec![], homes: HashMap::new(), kick: Xf::default(), fixed: false, off: vec![], sk } }

    /// From here on both hands stay where the clips put them on the weapon, also halfway between two clips.
    pub fn glued(mut self) -> Rig {
        let find = |n: String| self.sk.bones.iter().position(|b| b.name == n);
        for s in ["L", "R"] { if let (Some(a), Some(b), Some(c), Some(d)) = (find(format!("armUpperShoulder_{s}")), find(format!("arm_lower_{s}")), find(format!("hand_{s}")), find(format!("wpnHand_{s}"))) { self.glue.push(([a, b, c, d], Xf::default())); } }
        self
    }
    fn lies(sk: &Skeleton, p: &Pose, j: &[usize; 4]) -> Xf { sk.global(p, j[3]).inverse() * sk.global(p, j[2]) }

    /// Bends arm and elbow so that the hand comes to its place on the weapon.
    fn reach(&mut self) {
        let sk = self.sk.clone(); if self.glue.is_empty() { return; }
        let mut moved = vec![false; sk.bones.len()];
        for ([a, b, c, d], lie) in &self.glue {
            let to = self.g[*d] * *lie; if (to.t - self.g[*c].t).length() < 1e-6 { continue; }
            bend(&mut self.g, [*a, *b, *c], to); moved[*a] = true; moved[*b] = true; moved[*c] = true;
        }
        let own: Vec<usize> = self.glue.iter().flat_map(|g| g.0[..3].to_vec()).collect();
        for (i, b) in sk.bones.iter().enumerate() { if !own.contains(&i) && b.parent >= 0 && moved[b.parent as usize] { self.g[i] = self.g[b.parent as usize] * self.a.at(i); moved[i] = true; } }
    }

    pub fn start(&mut self, name: &str, time: f32, looped: bool) { self.off.clear(); self.fixed = false; self.sk.read(name, time, &mut self.a, looped); for (j, lie) in &mut self.glue { *lie = Rig::lies(&self.sk, &self.a, j); } }
    pub fn start_rest(&mut self) { self.off.clear(); self.fixed = false; self.a.clone_from(&self.sk.rest); }

    /// Lays a clip over the pose, whole or as a difference, whichever it was made as.
    pub fn over(&mut self, name: &str, time: f32, w: f32, upper: bool, looped: bool) {
        let sk = self.sk.clone();
        let Some(c) = sk.clips.get(name) else { return };
        if w <= 0.0 || !sk.read(name, time, &mut self.b, looped) { return; }
        if c.add {
            // A hand can leave the gun: to work the bolt of a rifle, the right one does. The gun then stays where the clip has it, in the other hand.
            let own = self.fixed && name.contains('/'); let before = if own { sk.grip(&self.a) } else { Xf::default() }; add(&mut self.a, &self.b, w);
            if own { self.held = self.held * (before.inverse() * sk.grip(&self.a)); }
        } else {
            if upper && self.fixed { let now = sk.grip(&self.b); self.held = Xf { q: mix(self.held.q, now.q, w), t: self.held.t.lerp(now.t, w) }; }
            for (j, lie) in &mut self.glue { let now = Rig::lies(&sk, &self.b, j); *lie = Xf { q: mix(lie.q, now.q, w), t: lie.t.lerp(now.t, w) }; }
            blend(&mut self.a, &self.b, w, upper.then_some(&sk.upper));
            if !upper && self.fixed { self.held = sk.grip(&self.a); }
        }
        if w > 0.5 { self.off.clear(); let f = ((time * 30.0).round().max(0.0) as usize).min(c.info.frames - 1); self.off.extend(c.info.hidden.iter().filter(|h| h.1.contains(&f)).map(|h| h.0)); }
    }

    /// Eight-way movement: the two nearest directions, kept in step with each other.
    fn step(sk: &Skeleton, gait: &str, hold: &str, angle: f32, phase: f32, out: &mut Pose, spare: &mut Pose) -> bool {
        let k = (angle / 45.0).rem_euclid(8.0); let i = k as usize % 8;
        let (a, b) = (format!("{gait}_{}_{hold}", N8[i]), format!("{gait}_{}_{hold}", N8[(i + 1) % 8]));
        if !sk.read(&a, phase * sk.length(&a), out, true) { return false; }
        if k > i as f32 && sk.read(&b, phase * sk.length(&b), spare, true) { blend(out, spare, k - i as f32, None); }
        true
    }

    pub fn pose(&mut self, s: &Motion) {
        let sk = self.sk.clone();
        let (hold, low) = (match s.hold { "pistol" => "pistol", "knife" | "grenade" | "c4" => "knife", _ => "rifle" }, s.duck > 0.5);
        let up01 = |x: f32| x.clamp(0.0, 1.0);
        self.start(&format!("idle_{hold}"), s.time, true);
        let moving = up01((s.speed - 8.0) / 50.0);
        if moving > 0.0 {
            let run = up01((s.speed - 125.0) / 60.0);
            if Rig::step(&sk, "walk", hold, s.angle, s.phase, &mut self.b, &mut self.d) {
                if run > 0.0 && Rig::step(&sk, "run", hold, s.angle, s.phase, &mut self.c, &mut self.d) { blend(&mut self.b, &self.c, run, None); }
                blend(&mut self.a, &self.b, moving, None);
            }
        }
        // Standing still and looking around: the feet shuffle after the body.
        let (turning, side) = (up01((s.turn.abs() - 40.0) / 60.0) * (1.0 - moving) * (1.0 - s.air), if s.turn > 0.0 { "left" } else { "right" });
        if turning > 0.0 && sk.read(&format!("turn_{side}_loop_90_{hold}"), s.time, &mut self.b, true) { blend(&mut self.a, &self.b, turning, None); }
        if s.duck > 0.01 {
            sk.read(&format!("idle_crouch_{hold}"), s.time, &mut self.c, true);
            if moving > 0.0 && Rig::step(&sk, "crouch", hold, s.angle, s.phase, &mut self.b, &mut self.d) { blend(&mut self.c, &self.b, moving, None); }
            if turning > 0.0 && sk.read(&format!("turn_{side}_loop_90_crouch_{hold}"), s.time, &mut self.b, true) { blend(&mut self.c, &self.b, turning, None); }
            blend(&mut self.a, &self.c, s.duck, None);
        }
        let c = if low { "crouch_" } else { "" };
        if s.climb >= 0.0 {
            if sk.read(&format!("ladder_facing_{}_{hold}", if low { "crouch" } else if s.climbing.abs() > 110.0 { "fast" } else { "slow" }), s.climb * 1.6, &mut self.b, true) { blend(&mut self.a, &self.b, 1.0, None); }
        } else if s.air > 0.01 {
            let way = if s.speed > 60.0 { ["n", "e", "s", "w"][((s.angle.rem_euclid(360.0) / 90.0 + 0.5).floor() as usize) % 4] } else { "stand" };
            let jump = format!("jump_{c}{way}_{hold}");
            if s.jump >= 0.0 && s.jump < sk.length(&jump) { sk.read(&jump, s.jump, &mut self.b, false); } else { sk.read(&format!("inair_{c}{way}_{hold}"), s.time, &mut self.b, true); }
            blend(&mut self.a, &self.b, s.air, None);
        }
        if s.land >= 0.0 { let n = format!("jump_additive_{c}land_{hold}"); let n = if sk.clips.contains_key(&n) { n } else { format!("jump_additive_{c}land") }; self.over(&n, s.land, (1.0 - s.land / 0.6).max(0.0), false, false); }
        if let Some(f) = s.folder { self.over(&format!("{f}/idle"), s.time, 1.0 - s.duck, true, true); self.over(&format!("{f}/idle_crouch"), s.time, s.duck, true, true); }
        if s.hold == "grenade" { self.over(if low { "idle_crouch_grenade" } else { "idle_grenade" }, s.time, 1.0, true, true); }
        if s.hold == "c4" { self.over(if low { "idle_crouch_c4" } else { "idle_c4" }, s.time, 1.0, true, true); }
        // Where the weapon sits in the right hand. The clips place it from the ground, which only fits while the whole body plays one clip.
        self.held = sk.grip(&self.a); self.fixed = sk.hand.is_some();
        // The game's clips move the body and the gun and leave it to the hands to stay on it: walking, running and firing would pull them off by up to ten centimetres. 
        self.keep.clear(); let home = s.folder.filter(|f| self.fixed && s.climb < 0.0 && !f.starts_with("knife") && matches!(s.hold, "rifle" | "pistol")).and_then(|f| self.home(f, hold));
        if let Some(l) = home { for (j, lie) in sk.arms.iter().zip(l) { self.keep.push((*j, lie, 1.0)); } }
        let place = |p: &Pose, w: usize, j: &[usize; 3]| sk.global(p, w).inverse() * sk.global(p, j[2]); let calm: Vec<Xf> = sk.wpn.map_or(vec![], |w| self.keep.iter().map(|k| place(&self.a, w, &k.0)).collect());
        for x in s.actions {
            self.over(&x.clip, x.t, x.w, !x.clip.starts_with("planting"), false);
            // A clip that tells everything about the arms is right by itself. A hand that a shot sends further away than a kick takes the gun has something else to do: a bolt, a pump or a hammer.
            let whole = sk.clips.get(&x.clip).is_some_and(|c| !c.add);
            if let Some(w) = sk.wpn { for (i, k) in self.keep.iter_mut().enumerate() { if whole { k.2 *= 1.0 - x.w.clamp(0.0, 1.0); } else { let off = (self.kick.inverse() * place(&self.a, w, &k.0)).t.distance(calm[i].t) / x.w.max(1.0); let u = ((off - 0.07) / 0.05).clamp(0.0, 1.0); k.2 = k.2.min(1.0 - u * u * (3.0 - 2.0 * u)); } } }
        }
        if s.defuse >= 0.0 { self.keep.clear(); } for k in &mut self.keep { k.2 *= 1.0 - s.flash; } self.around = 4.0 * s.flash * (1.0 - s.flash);
        // With a gun in each hand every shot moves one of them, and its hand with it.
        if let (Some("pistol_elite"), Some(w)) = (s.folder, sk.wpn) { for (i, k) in self.keep.iter_mut().enumerate() { k.1 = k.1 * (calm[i].inverse() * place(&self.a, w, &k.0)); } }
        if s.defuse >= 0.0 {
            let enter = format!("defuse_{c}enter_{hold}"); let n = sk.length(&enter);
            if s.defuse < n { self.over(&enter, s.defuse, (s.defuse * 6.0).min(1.0), false, false); } else { let l = format!("defuse_{c}loop_{hold}"); let l = if sk.clips.contains_key(&l) { l } else { format!("defuse_{c}loop_rifle") }; self.over(&l, s.defuse - n, 1.0, false, true); }
        }
        if s.flash > 0.0 {
            // Both, so that nothing jumps while somebody ducks. Neither says where the gun is: it would lie across, beside the hand. It stays in the grip it had.
            let (was, w, d) = (self.held, s.flash.min(1.0), s.duck.clamp(0.0, 1.0)); self.over("flashed", s.time, w * (1.0 - d) / (1.0 - w * d).max(1e-3), true, true); self.over("flashed_crouch", s.time, w * d, true, true); self.held = was;
        }
        if let Some((n, t)) = &s.flinch { self.over(n, *t, 1.0, false, false); }
    }

    /// For the parts of a gun: where shots take the whole gun, seen from the bone that holds it.
    pub fn jolt<'a>(&mut self, shots: impl Iterator<Item = (&'a str, f32, f32)>) -> Xf {
        let sk = self.sk.clone(); let find = |n: &str| sk.bones.iter().rposition(|b| b.name == n); let (Some(top), Some(off)) = (find("weapon"), find("weapon_offset")) else { return Xf::default() };
        self.start_rest(); let (still, home) = (sk.global(&self.a, top).inverse(), sk.global(&self.a, off)); for (kind, t, w) in shots { self.over(kind, t, w, false, false); }
        still * sk.global(&self.a, off) * home.inverse() * still.inverse()
    }

    /// Local pose to places in the model's space. `pitch` bends the spine so the player aims where they look.
    pub fn solve(&mut self, pitch: f32) {
        let sk = self.sk.clone();
        let bend = if pitch != 0.0 && !sk.spine.is_empty() { Quat::from_rotation_x(pitch.to_radians() / sk.spine.len() as f32) } else { Quat::IDENTITY };
        for (i, b) in sk.bones.iter().enumerate() {
            let l = self.a.at(i);
            self.g[i] = if b.parent < 0 { l } else { self.g[b.parent as usize] * l };
            // Turn about the model's left-right axis. The arms and the weapon follow through their parents.
            if pitch != 0.0 && sk.spine.contains(&i) { self.g[i].q = bend * self.g[i].q; }
        }
        self.reach();
        if self.fixed { if let (Some(h), Some(w)) = (sk.hand, sk.wpn) { self.g[w] = self.g[h] * self.held * self.kick; self.hold(w); } }
    }
    /// Where the hands lie on a gun, left and right, when its owner stands still.
    fn home(&mut self, gun: &str, hold: &str) -> Option<[Xf; 2]> {
        if let Some(h) = self.homes.get(gun) { return *h; }
        let sk = self.sk.clone(); let mut p = sk.rest.clone(); let own = format!("{gun}/idle"); let h = (|| { let w = sk.wpn.filter(|_| sk.arms.len() == 2)?; if !sk.read(&format!("idle_{hold}"), 0.0, &mut p, true) { return None; } let c = sk.clips.get(&own)?; let mut d = sk.rest.clone(); if !sk.read(&own, 0.0, &mut d, true) { return None; } if c.add { add(&mut p, &d, 1.0); } else { blend(&mut p, &d, 1.0, Some(&sk.upper)); }
            let x = sk.global(&p, w).inverse(); Some(std::array::from_fn(|i| x * sk.global(&p, sk.arms[i][2]))) })();
        self.homes.insert(gun.into(), h); h
    }
    /// Brings the hands to the gun, which stays where it is.
    fn hold(&mut self, w: usize) {
        if self.keep.iter().all(|k| k.2 <= 0.0) { return; } let sk = self.sk.clone(); let gun = self.g[w]; let mut moved = vec![false; sk.bones.len()];
        // Straight down from the eyes a hand would go through scope and barrel: it stays outside and takes hold from below.
        let out = if self.around > 0.0 && sk.arms.len() == 2 { let l = self.g[sk.arms[0][0]].t - self.g[sk.arms[1][0]].t; (Vec3::new(l.x, 0.0, l.z).normalize_or(Vec3::X) * AROUND.0 - Vec3::Y * AROUND.1) * self.around } else { Vec3::ZERO };
        for (j, lie, much) in self.keep.iter().filter(|k| k.2 > 0.0) { let (now, to) = (self.g[j[2]], gun * *lie); let out = if *j == sk.arms[0] { out } else { Vec3::ZERO }; bend(&mut self.g, *j, Xf { q: mix(now.q, to.q, *much), t: now.t.lerp(to.t, *much) + out }); for i in j { moved[*i] = true; } }
        for (i, b) in sk.bones.iter().enumerate() { if !moved[i] && i != w && b.parent >= 0 && moved[b.parent as usize] { self.g[i] = self.g[b.parent as usize] * self.a.at(i); moved[i] = true; } }
    }
}
