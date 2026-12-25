//! What a body does to hands that hold something light before the camera on its chest: a knife, a grenade, the bomb. The game has hardly any of that, because its hands hang on the eyes.
//! Nothing here shakes: the arms swing against each other with the stride, everything the body does reaches them a moment later on a spring, and they breathe.
//! Worked out from the moment alone, so that it is the same however one gets there.
use crate::demo::{Demo, after};
use crate::world::look_dir;
use glam::{Quat, Vec3, vec3};
use std::f64::consts::TAU;

/// How much of it there can be, as a setting: none, and twice as much as meant.
pub const RANGE: (f32, f32) = (0.0, 2.0);

/// Where one arm goes: to the right, up and ahead in metres, and how it turns about its shoulder in degrees: up, to the right and clockwise.
#[derive(Clone, Copy, Debug, Default)]
pub struct Way { pub to: Vec3, pub turn: Vec3 }
impl Way {
    /// The turn, for a camera that looks along `ahead` with `over` above it.
    pub fn quat(&self, right: Vec3, over: Vec3, ahead: Vec3) -> Quat { let t = self.turn * std::f32::consts::PI / 180.0; Quat::from_axis_angle(over, -t.y) * Quat::from_axis_angle(right, t.x) * Quat::from_axis_angle(ahead, t.z) }
    pub fn shift(&self, right: Vec3, over: Vec3, ahead: Vec3) -> Vec3 { right * self.to.x + over * self.to.y + ahead * self.to.z }
}
/// How somebody walks just now: where they are in their stride, from 0 to 1 for both feet together, their speed in units, and how far they crouch and are in the air.
#[derive(Clone, Copy, Debug, Default)]
pub struct Gait { pub phase: f32, pub speed: f32, pub duck: f32, pub air: f32 }

/// How far the hands stay behind when the body starts, stops, jumps or lands: to the right, up and ahead, in metres. They hang on a spring that swings a little past.
fn drag(demo: &Demo, tick: f64, slot: usize) -> Vec3 {
    const QUICK: f32 = 9.0; const STIFF: f32 = 0.42; const STEPS: usize = 28; const STEP: f32 = 0.024; const GAIN: f32 = 0.095; const MOST: Vec3 = vec3(0.042, 0.05, 0.045);
    let Some(now) = demo.smooth(tick, slot) else { return Vec3::ZERO }; let swing = QUICK * (1.0 - STIFF * STIFF).sqrt(); let v = |i: usize| demo.velocity(slot, tick - (i as f32 * STEP) as f64 * demo.rate); let (mut sum, mut last) = (Vec3::ZERO, v(0));
    for i in 0..STEPS { let then = v(i + 1); let step = last - then; if step.length() > 16.0 { break; } last = then; let t = (i as f32 + 0.5) * STEP; sum -= step * ((-STIFF * QUICK * t).exp() * (swing * t).sin() / swing); } // whoever is put elsewhere was not pushed there
    let ahead = look_dir(now.1, 0.0); let right = ahead.cross(Vec3::Y).normalize_or(Vec3::X); let x = vec3(sum.dot(right), sum.y, sum.dot(ahead)) * GAIN; vec3(MOST.x * (x.x / MOST.x).tanh(), MOST.y * (x.y / MOST.y).tanh(), MOST.z * (x.z / MOST.z).tanh())
}

/// How much somebody has run in the last seconds, from 0 to 1: it shows in how they breathe.
pub fn effort(demo: &Demo, tick: f64, slot: usize) -> f32 { let l = (0..9).map(|i| { let v = demo.velocity(slot, tick - i as f64 * 0.6 * demo.rate); (v.x.hypot(v.z) / 6.0).min(1.0) * (1.0 - i as f32 / 10.0) }); l.sum::<f32>() / 5.4 }

/// Both arms, the left one first. `apart`: how far each does its own; hands that are both at the same thing go together.
pub fn arms(demo: &Demo, tick: f64, slot: usize, g: Gait, apart: f32, much: f32) -> [Way; 2] {
    if much <= 0.0 { return [Way::default(); 2]; }
    let t = tick / demo.rate; let wave = |a: f64, b: f64, c: f64| ((t * a * TAU + c).sin() * 0.62 + (t * b * TAU + c * 2.3).sin() * 0.38) as f32;
    let (d, tired) = (drag(demo, tick, slot), effort(demo, tick, slot)); let breath = ((t * 0.31 * TAU).sin() + 0.22 * (t * 0.62 * TAU + 0.7).sin()) as f32 * (1.0 + 0.7 * tired);
    // A stride is never quite like the one before.
    let go = (g.speed / 250.0).clamp(0.0, 1.05).powf(1.3) * (1.0 - 0.85 * g.air) * (1.0 - 0.35 * g.duck) * (1.0 + 0.16 * wave(0.37, 0.83, 0.4)); let p = g.phase as f64 * TAU; let step = -((p * 2.0).cos()) as f32 * go;
    let one = |side: f32| { // -1 is the left arm, 1 the right one
        let c = side as f64 * 1.9 + 3.0; let s = ((p + PHASE).sin() as f32 + 0.18 * (p * 2.0 + PHASE * 2.0).sin() as f32) * side * go;
        let to = vec3(-side * 0.008 * s + 0.004 * wave(0.17, 0.41, c) + d.x, 0.006 * s + 0.004 * step + 0.0045 * breath + 0.0025 * wave(0.23, 0.53, c + 1.0) + d.y, 0.034 * s + 0.004 * wave(0.13, 0.37, c + 2.0) + d.z);
        let turn = vec3(0.95 * s + 0.3 * breath + 0.4 * wave(0.19, 0.47, c + 3.0) + d.y * 30.0, -side * 0.8 * s + 0.5 * wave(0.15, 0.39, c + 4.0) + d.x * 30.0, side * 2.4 * s + 0.9 * wave(0.21, 0.43, c + 5.0) + d.x * 90.0);
        Way { to: to * much, turn: turn * much }
    };
    let (l, r) = (one(-1.0), one(1.0)); [Way { to: r.to.lerp(l.to, apart), turn: r.turn.lerp(l.turn, apart) }, r]
}
/// Where in the stride the right arm is furthest ahead, fitted to the clip in which the body runs with a knife: there the hand goes 6 cm to and fro.
const PHASE: f64 = -0.21;

/// What a blow with a knife does to the body behind it, in degrees: to the left, up and clockwise, and how far it throws itself ahead, in metres. The shoulders go with the arm and come back.
pub fn blow(demo: &Demo, tick: f64, slot: usize) -> (Vec3, f32) {
    const QUICK: f32 = 12.0; const STIFF: f32 = 0.5; let Some(l) = demo.acts.get(slot) else { return (Vec3::ZERO, 0.0) }; let swing = QUICK * (1.0 - STIFF * STIFF).sqrt(); let (mut sum, mut far) = (Vec3::ZERO, 0.0);
    for a in l[..after(l, tick)].iter().rev().take(6).filter(|a| (500..=505).contains(&a.s)) {
        let t = ((tick - a.k) / demo.rate) as f32; if t > 1.2 { break; } let w = (-STIFF * QUICK * t).exp() * (swing * t).sin() * 1.83; // one at its most
        let (way, on) = match a.kind { "stab_hit" | "stab_miss" | "stab_back" => (vec3(1.0, -2.4, 0.8), 0.035), k if k.ends_with('2') => (vec3(-2.2, -0.5, 1.7), 0.012), _ => (vec3(2.4, -0.7, -1.9), 0.012) }; sum += way * w; far += on * w;
    }
    (sum, far)
}
