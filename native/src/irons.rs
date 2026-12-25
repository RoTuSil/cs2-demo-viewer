//! Looking over the iron sights of a gun with the camera on the chest. The gun comes up to the eye, turned so that the rear sight and the front sight stand in one line with where the player aims.
//! The game knows nothing of that, so it is the viewer who says when: never, whenever somebody shoots, or all the time.
use crate::demo::{Demo, extra, flag};
use glam::{Vec3, vec3};

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, serde::Serialize, serde::Deserialize)]
pub enum Aim { #[default] Off, Shots, Always }
impl Aim { pub fn next(self) -> Aim { match self { Aim::Off => Aim::Shots, Aim::Shots => Aim::Always, Aim::Always => Aim::Off } } pub fn name(self) -> &'static str { match self { Aim::Off => tr!("Off", "끄기"), Aim::Shots => tr!("When shooting", "쏠 때"), Aim::Always => tr!("Always", "항상") } } }

/// The sights of every gun in its own space, in metres, for the newer (`true`) and the older of its two bodies: the middle of the hole or of the notch at the rear, level with its upper edge, then the tip of the post at the front, and how far behind the rear one the eye belongs.
/// Taken from the shapes that `--shapes` writes out. The AUG has no sights but its scope, the sawed-off shotgun has none at all: there it is the line above the barrel.
#[rustfmt::skip]
const SIGHTS: &[(i32, bool, [f32; 3], [f32; 3], f32)] = &[
    (1, true, [0.0000, 0.1068, 0.0671], [0.0000, 0.1061, 0.2167], 0.34),
    (1, false, [-0.0001, 0.1045, 0.0681], [-0.0002, 0.1045, 0.2182], 0.34),
    (2, true, [0.0000, 0.0789, -0.0260], [0.0000, 0.0790, 0.1526], 0.34),
    (2, false, [-0.0002, 0.0770, -0.0301], [0.0000, 0.0770, 0.1510], 0.34),
    (3, true, [0.0000, 0.1459, 0.0377], [0.0000, 0.1454, 0.1983], 0.34),
    (3, false, [0.0000, 0.1466, 0.0363], [0.0000, 0.1456, 0.1973], 0.34),
    (4, true, [-0.0007, 0.1186, -0.0144], [-0.0007, 0.1185, 0.2223], 0.38),
    (4, false, [-0.0009, 0.1136, -0.0144], [-0.0008, 0.1134, 0.2189], 0.38),
    (5, true, [0.0000, 0.1888, -0.0264], [0.0000, 0.1890, 0.1476], 0.34),
    (5, false, [0.0000, 0.1899, -0.0241], [0.0000, 0.1891, 0.1474], 0.34),
    (7, true, [0.0000, 0.1695, 0.1175], [0.0000, 0.1688, 0.4051], 0.30),
    (7, false, [-0.0001, 0.1706, 0.1141], [0.0000, 0.1732, 0.3990], 0.30),
    (8, true, [0.0000, 0.1448, 0.0393], [0.0000, 0.1431, 0.2055], 0.34),
    (8, false, [0.0001, 0.1466, 0.0443], [-0.0002, 0.1453, 0.2067], 0.34),
    (9, true, [-0.0004, 0.1278, 0.0547], [-0.0004, 0.1243, 0.2365], 0.34),
    (9, false, [-0.0007, 0.1215, 0.0555], [0.0001, 0.1259, 0.2642], 0.34),
    (10, true, [0.0001, 0.1296, 0.0524], [0.0001, 0.1296, 0.2296], 0.36),
    (10, false, [0.0000, 0.1255, 0.0590], [0.0000, 0.1258, 0.2323], 0.36),
    (101, true, [0.0001, 0.1152, -0.1060], [-0.0002, 0.1156, 0.1028], 0.12),
    (101, false, [0.0000, 0.1069, -0.1215], [-0.0001, 0.1084, 0.1125], 0.12),
    (102, true, [0.0000, 0.1682, 0.0670], [0.0000, 0.1656, 0.2459], 0.15),
    (102, false, [0.0000, 0.1716, 0.0650], [0.0001, 0.1671, 0.2614], 0.15),
    (103, true, [0.0000, 0.1161, 0.1932], [0.0000, 0.1161, 0.4189], 0.30),
    (103, false, [-0.0005, 0.1104, 0.1912], [-0.0004, 0.1074, 0.4118], 0.30),
    (104, true, [0.0000, 0.1248, 0.0352], [0.0000, 0.1248, 0.2760], 0.20),
    (104, false, [-0.0010, 0.1218, 0.0330], [-0.0009, 0.1168, 0.2837], 0.20),
    (105, true, [0.0000, 0.1594, 0.0790], [0.0000, 0.1597, 0.4381], 0.17),
    (105, false, [0.0005, 0.1615, 0.0830], [0.0006, 0.1559, 0.4272], 0.17),
    (106, true, [0.0000, 0.2225, 0.2457], [0.0000, 0.2224, 0.3362], 0.15),
    (106, false, [0.0000, 0.2007, 0.2217], [0.0000, 0.2015, 0.3332], 0.15),
    (107, true, [0.0008, 0.1517, 0.0076], [0.0009, 0.1521, 0.4001], 0.14),
    (107, false, [0.0000, 0.1574, 0.0061], [0.0000, 0.1555, 0.3992], 0.14),
    (201, true, [0.0000, 0.0605, 0.0500], [0.0000, 0.0585, 0.5300], 0.22),
    (201, false, [0.0000, 0.0605, 0.0500], [0.0000, 0.0585, 0.5300], 0.22),
    (202, true, [0.0000, 0.1442, 0.1174], [0.0000, 0.1399, 0.7088], 0.17),
    (202, false, [0.0001, 0.1357, 0.1151], [0.0001, 0.1373, 0.6989], 0.17),
    (203, true, [0.0000, 0.2596, -0.1357], [0.0000, 0.2531, 0.3444], 0.14),
    (203, false, [-0.0018, 0.2603, -0.1346], [0.0001, 0.2569, 0.3393], 0.14),
    (204, true, [0.0000, 0.1152, 0.0021], [0.0000, 0.1167, 0.5272], 0.17),
    (204, false, [-0.0007, 0.1228, 0.0009], [-0.0007, 0.1173, 0.5576], 0.17),
    (205, true, [-0.0014, 0.1608, -0.0127], [-0.0014, 0.1607, 0.5590], 0.16),
    (205, false, [-0.0006, 0.1650, -0.0121], [-0.0003, 0.1562, 0.5623], 0.16),
    (206, true, [0.0000, 0.1778, -0.0737], [0.0000, 0.1769, 0.4348], 0.14),
    (206, false, [-0.0000, 0.1705, -0.0696], [0.0001, 0.1708, 0.4418], 0.14),
    (301, true, [0.0000, 0.1391, 0.0943], [0.0000, 0.1358, 0.5052], 0.15),
    (301, false, [0.0000, 0.1297, 0.0860], [0.0000, 0.1316, 0.5238], 0.15),
    (302, true, [0.0000, 0.1692, 0.0624], [0.0000, 0.1696, 0.4441], 0.10),
    (302, false, [0.0000, 0.1689, 0.0704], [0.0000, 0.1644, 0.4395], 0.10),
    (303, true, [0.0002, 0.1136, 0.2112], [0.0002, 0.1133, 0.6201], 0.30),
    (303, false, [0.0001, 0.1110, 0.2270], [0.0000, 0.1083, 0.6282], 0.30),
    (304, true, [0.0000, 0.3879, 0.4014], [0.0000, 0.3880, 0.8374], 0.13),
    (304, false, [0.0004, 0.3844, 0.3993], [-0.0004, 0.3879, 0.8419], 0.13),
    (305, true, [-0.0002, 0.1952, 0.0251], [-0.0002, 0.1930, 0.4901], 0.13),
    (305, false, [-0.0004, 0.1986, 0.0259], [0.0002, 0.1896, 0.4583], 0.13),
    (307, true, [-0.0019, 0.1861, 0.1237], [-0.0018, 0.1880, 0.2553], 0.13),
    (307, false, [-0.0016, 0.1842, 0.1208], [-0.0016, 0.1826, 0.2490], 0.13),
    (401, true, [0.0000, 0.1697, -0.0333], [0.0000, 0.1695, 0.1191], 0.34),
];
pub struct Iron { pub rear: Vec3, pub front: Vec3, pub far: f32 }
pub fn of(eq: i32, fine: bool) -> Option<Iron> { SIGHTS.iter().find(|s| s.0 == eq && s.1 == fine).or_else(|| SIGHTS.iter().find(|s| s.0 == eq)).map(|s| Iron { rear: Vec3::from_array(s.2), front: Vec3::from_array(s.3), far: s.4 }) }
/// Guns whose scope takes the place of the sights.
pub fn glassy(eq: i32) -> bool { eq == 308 }

/// Whether the gun is up at a moment: not while its magazine is out, while it is being drawn or looked at, on a ladder, or at the bomb.
/// `length`: how long the clips of the hands with this gun are.
pub fn on(demo: &Demo, t: f64, slot: usize, how: Aim, length: &dyn Fn(&str) -> f32) -> bool {
    if how == Aim::Off { return false; } let Some(o) = demo.sample(t, slot).filter(|o| o.alive) else { return false }; let eq = demo.eq(o.weapon);
    if !(glassy(eq) || SIGHTS.iter().any(|s| s.0 == eq)) || o.has(flag::DEFUSING) || o.also(extra::RELOADING) || o.also(extra::LADDER) || (o.has(flag::SCOPED) && !glassy(eq)) { return false; }
    let shot = |from: f64, to: f64| demo.last_shot(slot, to).is_some_and(|s| s.k >= from && demo.eq(s.w) == eq); let rate = demo.rate;
    // Whoever shoots does not look at the gun any more, whatever the clip would still do.
    let soon = shot(t - rate * 0.1, t + rate * 0.2); let busy = |x: &crate::action::Laid| { let (long, left) = (length(x.kind), length(x.kind) - x.t); if x.kind.starts_with("draw") { x.t < (long * 0.6).min(0.8) } else { ["reload", "silencer", "look"].iter().any(|k| x.kind.starts_with(k)) && x.w > 0.25 && left > 0.22 } };
    // Nobody aims with an arm before the eyes.
    if !soon && crate::action::shields(demo, t, slot, &[]) > 0.0 { return false; }
    if !soon && crate::action::hands_at(demo, slot, t, length, &mut |_| None).iter().any(busy) { return false; }
    if demo.sample(t - rate * 0.3, slot).is_some_and(|p| demo.eq(p.weapon) != eq) && !shot(t - rate * 0.3, t + rate * 0.2) { return false; }
    how == Aim::Always || shot(t - rate * 0.95, t + rate * 0.34)
}

/// Seconds until the gun is up, and until it is down again; and until the eye has left the sights of a gun that has been put away.
const UP: f32 = 0.19; const DOWN: f32 = 0.26; pub const AWAY: f32 = 0.42;
/// Slow at both ends.
pub fn eased(a: f32) -> f32 { a * a * (3.0 - 2.0 * a) }
/// How far the gun that is held has come up, from 0 to 1. Worked out anew for every moment, so that it is the same however one gets there.
pub fn raised(demo: &Demo, tick: f64, slot: usize, how: Aim, length: &dyn Fn(&str) -> f32) -> f32 {
    if how == Aim::Off { return 0.0; } let Some(own) = demo.sample(tick, slot).filter(|o| o.alive && of(demo.eq(o.weapon), true).is_some()).map(|o| o.weapon) else { return 0.0 };
    // The sights of the gun before are of no use to this one.
    let on = |t: f64| demo.sample(t, slot).is_some_and(|o| o.weapon == own) && on(demo, t, slot, how, length);
    let n = (demo.rate * 0.5).ceil(); let mut t = tick.floor() - n; let mut a = if on(t) { 1.0f32 } else { 0.0 };
    while t < tick { let next = (t + 1.0).min(tick); let dt = ((next - t) / demo.rate) as f32; a = (a + if on(t) { dt / UP } else { -dt / DOWN }).clamp(0.0, 1.0); t = next; }
    eased(a)
}
/// How far the camera is at the sights, from 0 to 1: as far as the gun is up, only that it takes its time to come back when the gun is changed for something else. Otherwise the picture would jump from the narrow lens to the wide one.
/// `on`: whether a gun is up at a moment. `down`: how long it takes to come down while it stays in the hands.
pub fn leaving(demo: &Demo, tick: f64, slot: usize, (up, down): (f32, f32), on: &dyn Fn(f64) -> bool) -> f32 {
    if demo.sample(tick, slot).is_none_or(|o| !o.alive) { return 0.0; } let held = |t: f64| demo.sample(t, slot).map(|o| o.weapon); let n = (demo.rate * 0.5).ceil(); let mut t = tick.floor() - n; let mut gun = held(t).filter(|_| on(t)); let mut a = if gun.is_some() { 1.0f32 } else { 0.0 };
    while t < tick { let next = (t + 1.0).min(tick); let dt = ((next - t) / demo.rate) as f32; let now = held(t); a = (a + if on(t) { gun = now; dt / up } else { -dt / if now == gun { down } else { AWAY } }).clamp(0.0, 1.0); t = next; }
    eased(a)
}
/// `leaving` for iron sights. `length`: how long the clips of the hands are with what they hold at a moment.
pub fn eye(demo: &Demo, tick: f64, slot: usize, how: Aim, length: &dyn Fn(f64, &str) -> f32) -> f32 {
    if how == Aim::Off { return 0.0; } leaving(demo, tick, slot, (UP, DOWN), &|t| demo.sample(t, slot).is_some_and(|o| !glassy(demo.eq(o.weapon))) && on(demo, t, slot, how, &|c| length(t, c)))
}
/// What of a shot is left while the eye is behind the sights: how far it turns the gun, and how far it moves it. A long gun lies at the shoulder and the cheek, so the head goes along with it and the sights stay in line; a pistol flips up.
pub fn held(eq: i32) -> (f32, f32) { if (1..100).contains(&eq) { (0.62, 0.7) } else if (201..=204).contains(&eq) { (0.42, 0.7) } else { (0.24, 0.6) } }
/// How far before the eyes of the body the camera is, so that nothing of what is worn on the head and around the neck is in its way.
pub const AHEAD: f32 = 0.05;

/// What keeps a gun from standing still before the eye: how far the whole line over the sights is off, in degrees up, to the right and clockwise; how far the front sight is off the rear one, up and to the right; and how far all of it is moved, to the right, up and back in metres.
#[derive(Clone, Copy, Debug, Default)]
pub struct Shake { pub way: Vec3, pub tilt: [f32; 2], pub place: Vec3 }
/// How much of it there can be, as a setting.
pub const RANGE: (f32, f32) = (0.0, 2.5);
/// Every shot throws the gun up and a little to one side, never twice the same way; it comes back past the line and settles. Within a burst the shoulder gives way and the sights wander off. Between shots there are breath, hands and steps.
/// `step`: how often the gun has swung with the steps so far, and the speed. `push`: how strong the recoil of gun and arms is set. `much`: how strong all of this is.
pub fn shake(demo: &Demo, tick: f64, slot: usize, step: (f32, f32), push: f32, much: f32) -> Shake {
    let mut o = Shake::default(); if much <= 0.0 { return o; } let r = |k: f64, n: f64| 2.0 * crate::sprites::hash(k, slot as f64, n) - 1.0;
    if let Some(l) = demo.shots.get(slot) { for s in l[..crate::demo::after(l, tick)].iter().rev().take(16) {
        let t = ((tick - s.k) / demo.rate) as f32; if t > 1.8 { break; } let eq = demo.eq(s.w); let w = crate::recoil::weight(eq).powf(0.8) * push; if w == 0.0 { continue; } let short = (1..100).contains(&eq);
        let u = t / if short || eq == 306 || eq == 309 || (201..=204).contains(&eq) { 1.5 } else { 1.05 }; let quick = 1.72 * (-11.0 * u).exp() * (26.0 * u).sin(); let slow = 1.55 * (-3.6 * u).exp() * (5.2 * u).sin(); let hit = (1.0 - (-u / 0.007).exp()) * (-u / 0.08).exp() * 1.3;
        o.way += vec3(if short { 3.2 } else { 2.5 } + 0.9 * r(s.k, 21.0), 2.2 * r(s.k, 22.0), 4.2 * r(s.k, 23.0)) * w * quick + vec3(0.38, 0.75 * r(s.k, 24.0), 1.2 * r(s.k, 25.0)) * w * slow;
        o.tilt[0] += (1.3 + 1.4 * r(s.k, 26.0)) * w * quick + 0.35 * r(s.k, 27.0) * w * slow; o.tilt[1] += 2.0 * r(s.k, 28.0) * w * quick + 0.55 * r(s.k, 29.0) * w * slow;
        o.place += vec3(0.0016 * r(s.k, 30.0) * quick + 0.0012 * r(s.k, 31.0) * slow, 0.0014 * quick + 0.0009 * r(s.k, 32.0) * slow, 0.014 * hit) * w;
    } }
    // What is close to the eye seems to move further.
    let close = demo.sample(tick, slot).and_then(|o| of(demo.eq(o.weapon), true)).map_or(1.0, |i| (i.far / 0.30).clamp(0.4, 1.0)); o.place.x *= close; o.place.y *= close; o.tilt = o.tilt.map(|t| t * (0.55 + 0.45 * close));
    // Nobody holds a gun still, least of all out of breath.
    let t = tick / demo.rate; let wave = |a: f64, b: f64, c: f64| ((t * a * std::f64::consts::TAU + c).sin() * 0.65 + (t * b * std::f64::consts::TAU + c * 1.7).sin() * 0.35) as f32; let tired = 1.0 + 1.6 * crate::carry::effort(demo, tick, slot);
    o.way += vec3(0.34 * wave(0.29, 0.71, 0.3) + 0.05 * wave(6.7, 9.3, 1.0), 0.30 * wave(0.21, 0.57, 2.1) + 0.05 * wave(7.9, 5.9, 2.0), 0.5 * wave(0.17, 0.43, 4.0)) * tired; o.tilt[0] += 0.16 * wave(0.37, 0.93, 5.0) * tired; o.tilt[1] += 0.18 * wave(0.33, 0.79, 6.0) * tired;
    let walk = (step.1 / 130.0).min(1.5); let (a, b) = ((step.0 * std::f32::consts::PI).sin(), (step.0 * std::f32::consts::TAU + 0.8).sin()); o.way += vec3(0.45 * b, 0.35 * a, 0.7 * a) * walk; o.tilt[0] += 0.30 * b * walk; o.tilt[1] += 0.35 * a * walk; o.place += vec3(0.0010 * a, 0.0013 * b, 0.0) * walk;
    let soft = |v: f32, most: f32| most * (v * much / most).tanh();
    Shake { way: vec3(soft(o.way.x, 7.0), soft(o.way.y, 4.5), soft(o.way.z, 8.0)), tilt: [soft(o.tilt[0], 3.4), soft(o.tilt[1], 3.4)], place: vec3(soft(o.place.x, 0.007 * close), soft(o.place.y, 0.007 * close), soft(o.place.z, 0.035)) }
}
