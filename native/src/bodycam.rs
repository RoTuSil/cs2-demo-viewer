//! A camera that a player wears on the chest: a wide lens that bends straight lines, a body that turns after the gun does, and the plain picture of a cheap sensor.
use crate::demo::Demo;
use crate::world::{Camera, look_dir};

/// How far the picture reaches to the side, in radians: 108 degrees across.
const WIDE: f32 = 0.942;
/// The lens: the angle from the middle to the upper rim, the same as a tangent in the straight picture it is taken from, and the angle of view of that picture, in degrees.
#[derive(Clone, Copy)]
pub struct Lens { pub up: f32, pub tan: f32, pub fov: f32 }
/// How much closer the picture gets while the wearer aims over the sights.
const CLOSER: f32 = 0.64;
/// A straight picture that reaches into the corners of the bent one. `aims`: how far the gun is up, from 0 to 1.
pub fn lens(aspect: f32, aims: f32) -> Lens {
    let corner = |up: f32| up * (1.0 + aspect * aspect).sqrt(); let up = (WIDE / aspect.max(1.0)).min(1.15 / (1.0 + aspect * aspect).sqrt()) * (1.0 + (CLOSER - 1.0) * aims); let tan = corner(up).tan() / (1.0 + aspect * aspect).sqrt(); Lens { up, tan, fov: 2.0 * tan.atan().to_degrees() }
}

/// Turns a camera that is where it is worn to where the chest looks. The body follows the aim on a spring: it comes a moment later and swings a little past, so the gun moves in the picture first.
/// Worked out from the last moments alone, so that it is the same whenever a moment is looked at.
/// `kick`: how strong the blow of a shot is. `loose`: how much the body goes along with a blow of its own knife.
#[allow(clippy::too_many_arguments)]
pub fn hold(demo: &Demo, tick: f64, slot: usize, aim: &Camera, c: &mut Camera, alive: bool, speed: f32, kick: f32, loose: f32) {
    if !alive { return; } const QUICK: f32 = 9.5; const STIFF: f32 = 0.6; const STEPS: usize = 26; const STEP: f32 = 0.024;
    let Some(now) = demo.smooth(tick, slot) else { return }; let swing = QUICK * (1.0 - STIFF * STIFF).sqrt(); let (mut yaw, mut pitch, mut all, mut last) = (0.0f32, 0.0f32, 0.0f32, (0.0f32, now.1));
    for i in 0..STEPS {
        let t = (i as f32 + 0.5) * STEP; let Some(p) = demo.smooth(tick - (t as f64) * demo.rate, slot) else { break }; let step = (p.1 - last.1 + 540.0).rem_euclid(360.0) - 180.0; if step.abs() > 100.0 { break; } // somebody was put elsewhere
        last = (last.0 + step, p.1); let w = (-STIFF * QUICK * t).exp() * (swing * t).sin(); all += w; yaw += w * last.0; pitch += w * p.2;
    }
    let (yaw, pitch) = if all > 0.3 { (now.1 + (yaw / all).clamp(-34.0, 34.0), pitch / all) } else { (now.1, now.2) };
    // Hands that shake, steps, and the blow of every shot.
    let t = tick / demo.rate; let wave = |a: f64, b: f64| ((t * a).sin() * 0.6 + (t * b + 1.3).sin() * 0.4) as f32; let much = 0.10 + 0.5 * (speed / 250.0).min(1.0);
    let blow = demo.last_shot(slot, tick).map_or(0.0, |s| { let t = ((tick - s.k) / demo.rate) as f32; (t / 0.012).min(1.0) * (-t / 0.07).exp() * crate::recoil::weight(demo.eq(s.w)) * kick }); let kick = |k: f64| crate::sprites::hash(demo.last_shot(slot, tick).map_or(0.0, |s| s.k), k, 3.0) - 0.5;
    let (stab, far) = crate::carry::blow(demo, tick, slot); let dir = look_dir(yaw + much * wave(9.1, 17.3) + blow * 1.6 * kick(1.0) + stab.x * loose, (pitch * 0.82 + 3.0 + much * wave(11.7, 6.9) - blow * (0.7 + 0.8 * kick(2.0)) - stab.y * loose).clamp(-80.0, 80.0));
    c.dir = dir.lerp(c.dir, 0.12).normalize_or(aim.dir); c.roll = c.roll * 0.45 + aim.roll * 0.6 + much * 0.8 * wave(5.3, 9.7) + blow * 1.5 * kick(5.0) + stab.z * loose; c.eye += aim.dir * far * loose;
}
