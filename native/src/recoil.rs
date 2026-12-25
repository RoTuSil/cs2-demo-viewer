//! How shots throw the aim and shake the view, worked out from the pushes in the demo.
use crate::demo::{Demo, after};

// Rates checked against demos that also keep the result: the rebuilt aim stays within a tenth of a degree over a whole magazine.
const PULL: f32 = 8.0; const SETTLE: f32 = 18.0; const SLOW: f32 = 4.5; const VIEW: f32 = 18.0; const SHARE: f32 = 0.055; const STEP: f32 = 1.0 / 128.0;
pub const SCALE: f32 = 2.0; pub const TRACKING: f32 = 0.45; // bullets go this many times the punch off; the camera follows this part of it

/// Punch of the aim (ax, ay) and shake of the view (vx, vy) in degrees; negative is up and to the right.
#[derive(Clone, Copy, Debug, Default)]
pub struct Punch { pub ax: f32, pub ay: f32, pub vx: f32, pub vy: f32 }

pub fn punch_at(demo: &Demo, slot: usize, tick: f64) -> Punch {
    let Some(l) = demo.kicks.get(slot) else { return Punch::default() };
    let (rate, now) = (demo.rate, after(l, tick));
    if now == 0 || tick - l[now - 1].k > rate * 2.0 { return Punch::default(); }
    // A spray starts after a pause long enough for everything to have settled.
    let end = now - 1;
    let mut i = end;
    while i > 0 && l[i].k - l[i - 1].k < rate * 1.2 && end - i < 160 { i -= 1; }
    let (mut x, mut y, mut u, mut v, mut a, mut b) = (0f32, 0f32, 0f32, 0f32, 0f32, 0f32);
    for i in i..=end {
        let e = &l[i];
        if e.h { a += e.x; b += e.y; } else { u += e.x; v += e.y; a += e.x * SHARE; b += e.y * SHARE; }
        let mut t = ((if i < end { l[i + 1].k } else { tick } - e.k) / rate) as f32;
        while t > 1e-6 {
            let s = STEP.min(t);
            let k = (-s * PULL).exp(); x *= k; y *= k;
            let n = x.hypot(y); let c = if n > 1e-9 { (n - SETTLE * s).max(0.0) / n } else { 0.0 };
            x = x * c + u * s * 0.5; y = y * c + v * s * 0.5;
            let d = (-s * SLOW).exp(); u *= d; v *= d;
            x += u * s * 0.5; y += v * s * 0.5;
            let w = (-s * VIEW).exp(); a *= w; b *= w;
            t -= STEP;
        }
    }
    Punch { ax: x, ay: y, vx: a, vy: b }
}

/// How much larger than in the game the recoil is for a camera on the head or the chest, unless somebody sets it otherwise: there it is the body that is hit, not only the aim.
pub const MORE: f32 = 1.6;
pub const RANGE: (f32, f32) = (0.0, 4.0);

/// For a camera on the body: how much of the way that the first person's gun is thrown.
pub const FIRST: f32 = 0.75;
/// How much longer than a rifle a gun takes to come down again.
fn slow(eq: i32) -> f32 { match eq { 4 | 10 | 201..=204 | 306 | 309 => 1.8, 1..=99 => 1.4, _ => 1.15 } }

/// How hard a gun kicks, compared with a rifle.
pub fn weight(eq: i32) -> f32 {
    match eq { 4 => 1.9, 10 => 2.1, 3 | 8 => 0.8, 1..=9 => 0.65, 101..=107 => 0.6, 201..=203 => 2.1, 204 => 1.7, 205 => 1.05, 206 => 0.85, 303 => 1.15, 305 => 0.8, 306 => 1.5, 309 => 2.6, 310 | 311 => 1.4, 301..=308 => 0.95, 401 => 0.4, _ => 0.0 }
}

/// What the last shots do to the one who fires: degrees up, to the side and of tilt, and metres back.
#[derive(Clone, Copy, Debug, Default)]
pub struct Shove { pub up: f32, pub side: f32, pub roll: f32, pub back: f32 }
/// Each shot throws everything up within a twentieth of a second; it comes back a little too far and settles.
pub fn shove(demo: &Demo, slot: usize, tick: f64) -> Shove {
    let mut o = Shove::default(); let Some(l) = demo.shots.get(slot) else { return o };
    for s in l[..after(l, tick)].iter().rev().take(9) {
        let t = ((tick - s.k) / demo.rate) as f32; if t > 1.1 { break; } let much = weight(demo.eq(s.w)); if much == 0.0 { continue; } let t = t / slow(demo.eq(s.w));
        let r = |n: f64| crate::sprites::hash(s.k, slot as f64, n) - 0.5; let a = 1.77 * (-10.0 * t).exp() * (24.0 * t).sin() * much;
        o.up += 2.4 * a; o.side += 2.6 * a * r(1.0); o.roll += 4.2 * a * r(2.0); o.back += 0.013 * much * (t / 0.012).min(1.0) * (-t / 0.07).exp();
    }
    o
}
/// What the last shots do to the gun in the hands and to the arms that hold it: metres back into the shoulder, and degrees the muzzle goes up, aside and over.
#[derive(Clone, Copy, Debug, Default)]
pub struct Jolt { pub back: f32, pub rise: f32, pub side: f32, pub roll: f32 }
/// On top of the way the first person's clip takes the gun: the blow into the shoulder, and that no shot is quite like the other. `much`: how strong, one being as it is meant to be.
pub fn jolt(demo: &Demo, slot: usize, tick: f64, much: f32, hand: Option<bool>) -> Jolt {
    let mut o = Jolt::default(); let Some(l) = demo.shots.get(slot) else { return o };
    for s in l[..after(l, tick)].iter().rev().take(9) {
        let t = ((tick - s.k) / demo.rate) as f32; if t > 1.0 { break; } let eq = demo.eq(s.w); let own = eq == 6; let t = t / slow(eq); let w = weight(eq) * if eq == 6 { 0.85 } else { 1.0 }; if w == 0.0 || other(demo, slot, s.k, hand) { continue; }
        let short = (1..100).contains(&eq); let r = |n: f64| 2.0 * crate::sprites::hash(s.k, slot as f64, n) - 1.0; let hit = (1.0 - (-t / 0.008).exp()) * (-t / 0.075).exp() * 1.25; let swing = 1.75 * (-14.0 * t).exp() * (34.0 * t).sin(); let swing = if swing < 0.0 { swing * 0.45 } else { swing };
        o.back += if own { 0.030 } else { 0.012 } * w.powf(0.8) * hit; o.rise += if own { 8.5 } else if short { 1.5 } else { 1.8 } * w.powf(0.9) * swing; o.side += 1.8 * w * swing * r(4.0); o.roll += 4.0 * w * swing * r(5.0);
    }
    Jolt { back: (o.back * much).min(0.12), rise: (o.rise * much).clamp(-12.0, 26.0), side: (o.side * much).clamp(-9.0, 9.0), roll: (o.roll * much).clamp(-16.0, 16.0) }
}
/// Whether a shot came out of the other one of two guns. `hand`: whether it is the left one that counts, if there are two.
fn other(demo: &Demo, slot: usize, k: f64, hand: Option<bool>) -> bool { hand.is_some_and(|l| crate::action::left_hand(demo, slot, k) != l) }
/// How far a muzzle climbs on top of all that while the butt stays in the shoulder, or the grip in the hand: degrees up for one shot of a rifle and of a pistol. In a burst it does not get down all the way in time, so it climbs.
const FLIP: (f32, f32) = (3.6, 5.0);
/// How much of it can be set.
pub const FLIPS: (f32, f32) = (0.0, 2.0);
pub fn flip(demo: &Demo, slot: usize, tick: f64, much: f32, hand: Option<bool>) -> f32 {
    let Some(l) = demo.shots.get(slot).filter(|_| much > 0.0) else { return 0.0 }; let mut up = 0.0;
    for s in l[..after(l, tick)].iter().rev().take(14) {
        let t = ((tick - s.k) / demo.rate) as f32; if t > 1.6 { break; } let eq = demo.eq(s.w); let w = weight(eq); if w == 0.0 || other(demo, slot, s.k, hand) { continue; } let t = t / slow(eq);
        let one = if (1..100).contains(&eq) { FLIP.1 } else { FLIP.0 } * w.powf(0.85) * (0.85 + 0.3 * crate::sprites::hash(s.k, slot as f64, 8.0));
        up += one * (1.30 * (1.0 - (-t / 0.014).exp()) * (-t / 0.09).exp() + 0.15 * (1.0 - (-t / 0.03).exp()) * (-t / 0.30).exp()); // each shot jumps, and a little of it stays
    }
    // The higher it is, the harder it is pulled down.
    let most = 15.0 * much.max(1.0); let up = up * much; most * (up / most).tanh()
}
/// How much stronger the movement of the hands is while a shot is fresh. What they do afterwards, such as working a bolt, stays as it is.
pub fn stronger(kick: f32, t: f32) -> f32 { 1.0 + (kick - 1.0) * 0.7 * (1.0 - ((t - 0.12) / 0.2).clamp(0.0, 1.0)) }
