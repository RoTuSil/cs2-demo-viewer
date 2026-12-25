//! Molotov fire: the game's filmed flames on every burning spot of the demo, with embers, smoke, scorched ground and light.
use crate::demo::{Blaze, Demo};
use crate::collide::Collision;
use crate::gfx::{self, Block, Cards, Defines, Over, Program, Programs, see_through};
use crate::sprites::{Info, hash};
use crate::store::{Store, Tex};
use crate::world::{Camera, Drawing, Light, UNIT, to_world};
use anyhow::{Context, Result};
use glam::{Vec3, Vec4, vec3};
use std::collections::HashMap;
use std::rc::Rc;

const FLAME: f32 = 0.0; const GLOW: f32 = 1.0; const EMBER: f32 = 2.0; const SMOKE: f32 = 3.0; const SCORCH: f32 = 4.0; const CREEP: f32 = 5.0; const METAL: f32 = 6.0; const SPARK: f32 = 7.0; const GAS: f32 = 8.0; const RIM: f32 = 9.0; const METAL_RIM: f32 = 10.0;
/// The game's films of fire, in the order in which they are drawn over each other: what runs over the ground, two of small flames, those of incendiaries, large flames of gas, sparks.
const FILMS: [(&str, usize); 6] = [("ground", 2048), ("flame", 2048), ("flame_a", 4096), ("flame_v", 4096), ("gas", 2048), ("sparks", 2048)];
const GROUND: usize = 0; const TONGUE: usize = 1; const BILLOW: usize = 2; const BRIGHT: usize = 3; const LARGE: usize = 4; const SPARKS: usize = 5;
type Row = [f32; 14];
struct Spot { p: Vec3, from: f64, to: f64, seed: f64, parent: usize }
/// A point of the burning ground from which flames rise: how large they get there, in the game's units, how far it is from the middle, and the way out from there.
struct Point { p: Vec3, from: f64, to: f64, seed: f64, r: f32, off: f32, out: (f32, f32) }
/// The ground a fire covers, as a net laid over the floor.
struct Patch { buffers: [u32; 2], count: i32, fill: Vec<Point>, edge: Vec<Point> }
impl Drop for Patch { fn drop(&mut self) { gfx::discard(&[], &self.buffers); } }

pub struct Fire { cards: Cards, frames: u32, films: Vec<(Tex, Vec<(usize, usize)>, Vec<Row>)>, smoke: Tex, smokes: Vec<(usize, usize)>, over: Vec<Row>, add: Vec<Row>, kinds: HashMap<usize, bool>, spots: HashMap<usize, Vec<Spot>>, patches: HashMap<usize, Option<Patch>>, now: Vec<(usize, f32, bool)>, fuel: Rc<Program>, block: Block, vao: u32, none: u32 }

/// Every burning spot of a fire, with the ticks between which it burnt.
fn spots(f: &Blaze) -> Vec<Spot> {
    // Position, first and last tick it was seen, and the tick before the first at which the fire was looked at.
    let (mut index, mut out, mut before) = (HashMap::<[i32; 3], usize>::new(), Vec::<([f32; 3], f64, f64, f64)>::new(), f.list.first().map_or(0.0, |l| l.0));
    for (k, pts) in &f.list { for p in pts {
        let i = *index.entry([(p[0] / 8.0).round() as i32, (p[1] / 8.0).round() as i32, (p[2] / 16.0).round() as i32]).or_insert_with(|| { out.push((*p, *k, *k, before)); out.len() - 1 });
        if k - out[i].2 < 54.0 { out[i].2 = *k; }
    } before = *k; }
    let end = if f.end > 0.0 { f.end } else { f64::INFINITY };
    let mut l: Vec<Spot> = out.iter().map(|(p, _, to, _)| Spot { p: to_world(p[0], p[1], p[2]), from: 0.0, to: (to + 18.0).min(end), seed: hash(p[0] as f64, p[1] as f64, p[2] as f64) as f64 * 997.0, parent: 0 }).collect();
    // A fire spreads from what burns already. Demos tell of it only now and then; in between, what lies further off catches later.
    let mut long = vec![0f32; l.len()];
    for i in 0..l.len() {
        let near = (0..l.len()).filter(|j| out[*j].1 < out[i].1).min_by(|a, b| l[*a].p.distance_squared(l[i].p).total_cmp(&l[*b].p.distance_squared(l[i].p)));
        l[i].parent = near.unwrap_or(i); long[i] = l[l[i].parent].p.distance(l[i].p);
    }
    for i in 0..l.len() {
        let most = (0..l.len()).filter(|j| out[*j].1 == out[i].1).map(|j| long[j]).fold(0.01, f32::max);
        l[i].from = out[i].3 + (out[i].1 - out[i].3) * (long[i] / most).clamp(0.1, 1.0) as f64;
    }
    l
}

/// How far the ground burns around a spot, and to each side of the way a fire took to the next one, in metres.
const AROUND: f32 = 1.55; const ALONG: f32 = 0.55;
/// When the fire reaches a place on the ground, when it is over there, and how far inside the burning ground it lies (nothing or less: outside).
fn reaches(l: &[Spot], x: f32, z: f32, rate: f64) -> (f64, f64, f32) {
    let mut best = (f64::INFINITY, 0.0, 0f32);
    let mut take = |from: f64, to: f64, inside: f32| if inside > 0.0 { if from < best.0 { best.0 = from; } best.1 = to.max(best.1); best.2 = best.2.max(inside); };
    for s in l {
        let d = (s.p.x - x).hypot(s.p.z - z) / AROUND;
        take(s.from + rate * 0.75 * (d as f64).powf(1.3), s.to, 1.0 - d);
        let q = &l[s.parent]; let (vx, vz) = (s.p.x - q.p.x, s.p.z - q.p.z); let n = vx * vx + vz * vz;
        if n > 0.01 {
            let u = (((x - q.p.x) * vx + (z - q.p.z) * vz) / n).clamp(0.0, 1.0); let d = (q.p.x + vx * u - x).hypot(q.p.z + vz * u - z) / ALONG;
            let set_out = q.from.max(s.from - rate * 0.6); take(set_out + (s.from - set_out) * u as f64 + rate * 0.2 * d as f64, s.to.min(q.to), 1.0 - d);
        }
    }
    best
}

impl Patch {
    /// Lays the net: where there is no floor close to the fire's height it has a hole.
    fn new(l: &[Spot], start: f64, rate: f64, walls: &Collision) -> Option<Patch> {
        const CELL: f32 = 0.2;
        let (mut lo, mut hi) = (Vec3::MAX, Vec3::MIN); for s in l { lo = lo.min(s.p); hi = hi.max(s.p); }
        let more = vec3(AROUND + CELL, 0.0, AROUND + CELL); lo -= more; hi += more;
        let (w, h) = ((((hi.x - lo.x) / CELL) as usize + 2).min(110), (((hi.z - lo.z) / CELL) as usize + 2).min(110));
        let place = |i: usize| (lo.x + (i % w) as f32 * CELL, lo.z + (i / w) as f32 * CELL);
        let level: Vec<f32> = (0..w * h).map(|i| { let (x, z) = place(i); let d = |s: &&Spot| (s.p.x - x).powi(2) + (s.p.z - z).powi(2); l.iter().min_by(|a, b| d(a).total_cmp(&d(b))).map_or(0.0, |s| s.p.y) }).collect();
        let floors = walls.floors(lo, hi, CELL, (w, h), &level, 0.55, 0.95);
        let floor = |x: f32, z: f32| -> Option<f32> { let (i, j) = ((((x - lo.x) / CELL).round() as usize).min(w - 1), (((z - lo.z) / CELL).round() as usize).min(h - 1)); floors[j * w + i] };
        let second = |k: f64| ((k - start) / rate) as f32;
        let points: Vec<Option<[f32; 6]>> = (0..w * h).map(|i| { let (x, z) = place(i); let y = floors[i]?; let (a, b, e) = reaches(l, x, z, rate); a.is_finite().then_some([x, y, z, second(a), second(b), e]) }).collect();
        let (mut at, mut v, mut index) = (vec![u32::MAX; w * h], Vec::<f32>::new(), Vec::<u32>::new());
        for j in 0..h - 1 { for i in 0..w - 1 {
            let c = [j * w + i, j * w + i + 1, (j + 1) * w + i, (j + 1) * w + i + 1]; let p = c.map(|k| points[k]); let (low, high) = p.iter().flatten().fold((f32::MAX, f32::MIN), |(a, b), p| (a.min(p[1]), b.max(p[1]))); if high < low { continue; }
            // At the edge of a ledge the net goes on at each of the heights that meet there: what of it hangs in the air is not drawn, and what lies within something cannot be seen.
            if p.iter().any(|p| p.is_none()) || high - low > 0.1 {
                for (k, y) in [low, high].into_iter().enumerate() { if k == 1 && high - low < 0.05 { break; }
                    let near = |p: &Option<[f32; 6]>| p.map(|p| p[1]).filter(|q| (q - y).abs() < 0.1); let n = v.len() as u32 / 6;
                    for i in 0..4 { let (x, z) = place(c[i]); let (a, b, e) = reaches(l, x, z, rate); let (a, b) = if a.is_finite() { (second(a), second(b)) } else { (1e9, 1e9) }; v.extend([x, near(&p[i]).unwrap_or(y), z, a, b, e]); }
                    index.extend([0, 2, 1, 1, 2, 3].map(|i| n + i)); }
                continue;
            }
            for k in c { if at[k] == u32::MAX { at[k] = v.len() as u32 / 6; v.extend(points[k].unwrap()); } }
            index.extend([c[0], c[2], c[1], c[1], c[2], c[3]].map(|k| at[k]));
        } }
        // Points all over it, closer together than people walk, and others along its edge; the game lays them the same way.
        let mid = l.iter().map(|s| s.p).sum::<Vec3>() / l.len().max(1) as f32; let tick = |s: f32| start + s as f64 * rate;
        let (mut fill, mut edge) = (vec![], vec![]);
        for j in 1..h - 1 { for i in 1..w - 1 {
            let k = j * w + i; let Some(q) = points[k] else { continue }; let r = |c: f64| hash(k as f64 * 1.7 + start, c, 11.0);
            let e = |k: usize| points[k].map_or(0.0, |p| p[5].max(0.0)); let (gx, gz) = (e(k - 1) - e(k + 1), e(k - w) - e(k + w)); let g = gx.hypot(gz).max(1e-4);
            let at = |much: f32| { let (x, z) = (q[0] + (r(1.0) - 0.5) * much, q[2] + (r(2.0) - 0.5) * much); vec3(x, floor(x, z).unwrap_or(q[1]), z) };
            let point = |p: Vec3, r_: f32| Point { p, from: tick(q[3]), to: tick(q[4]), seed: r(3.0) as f64 * 997.0 + k as f64, r: r_, off: p.distance(mid) / UNIT, out: (gx / g, gz / g) };
            if q[5] > 0.10 && (i + (j / 2) % 2) % 2 == 0 && j % 2 == 0 { fill.push(point(at(0.26), 17.0 + 17.0 * (q[5] * 1.4).min(1.0))); }
            if q[5] > 0.0 && q[5] < 0.17 && (i + j) % 2 == 0 { edge.push(point(at(0.2), 17.0 + 9.0 * r(4.0))); }
        } }
        if index.is_empty() { return None; }
        let raw = |p: *const u8, n: usize| unsafe { std::slice::from_raw_parts(p, n) };
        Some(Patch { buffers: [gfx::buffer(raw(v.as_ptr() as *const u8, v.len() * 4)), gfx::buffer(raw(index.as_ptr() as *const u8, index.len() * 4))], count: index.len() as i32, fill, edge })
    }
}

/// Whether a fire came from an incendiary grenade: the grenade that ended its flight where the fire began tells.
pub fn incendiary(demo: &Demo, f: &Blaze) -> bool {
    let Some((k, p)) = f.list.first().and_then(|l| Some((l.0, *l.1.first()?))) else { return false };
    demo.events("nade").iter().filter(|e| e.k < k + 4.0 && e.k > k - demo.rate * 12.0).filter_map(|e| { let q = e.path.last()?; let s = e.kind.to_lowercase(); let inc = s.contains("incend"); (inc || s.contains("molo")).then(|| ((q[0] as f64 - k).abs() * 2.0 + ((q[1] - p[0]).hypot(q[2] - p[1])) as f64, inc)) }).min_by(|a, b| a.0.total_cmp(&b.0)).is_some_and(|b| b.1)
}

/// The value of a curve of straight lines at a place.
fn curve(l: &[(f32, f32)], x: f32) -> f32 {
    if x <= l[0].0 { return l[0].1; } for w in l.windows(2) { if x < w[1].0 { return w[0].1 + (w[1].1 - w[0].1) * (x - w[0].0) / (w[1].0 - w[0].0); } } l[l.len() - 1].1
}

/// Like `hash`, but quicker: a fire asks some ten thousand times for every picture.
fn dice(a: f64, b: f64, c: f64) -> f32 {
    let mix = |mut x: u64| { x = (x ^ (x >> 32)).wrapping_mul(0xd6e8_feb8_6659_fd93); x ^ (x >> 32) };
    (mix(mix(mix(a.to_bits()) ^ b.to_bits()) ^ c.to_bits()) >> 40) as f32 / (1u64 << 24) as f32
}
/// All flames of one fire at one moment. Sizes, times, colours and strengths are those of the game's particles `molotov_groundfire` and `incendiary_groundfire`, which consist of the same parts.
fn burn(films: &mut [(Tex, Vec<(usize, usize)>, Vec<Row>)], fill: &[Point], edge: &[Point], (now, tick, rate): (f64, f64, f64), age: f32, metal: bool) {
    // Two pictures of a film and how far it is from one to the other.
    let film = |(at, n): (usize, usize), a: f32| { let f = a.clamp(0.0, 0.999) * (n - 1) as f32; let i = f as usize; [(at + i) as f32, (at + (i + 1).min(n - 1)) as f32, f.fract()] };
    let mut put = |which: usize, kind: f32, seq: f32, play: f32, p: Vec3, w: f32, h: f32, roll: f32, c: [f32; 3], a: f32| { if a < 0.004 || w == 0.0 { return; } let f = &mut films[which]; let q = f.1[(seq * f.1.len() as f32) as usize % f.1.len()]; let [x, y, z] = film(q, play); f.2.push([p.x, p.y, p.z, w, h, roll, kind, c[0], c[1], c[2], a, x, y, z]); };
    // Something that begins anew over and over: which one it is, how old, and how much of its life is over. Nothing between two of them.
    let turn = |seed: f64, k: f64, long: f32, every: f32| { let e = every.max(long) as f64; let u = (now + dice(seed, k, 0.5) as f64 * e) / e; let t = u.fract() as f32 * e as f32; (t < long).then_some((u.floor(), t, t / long)) };
    let near = |x: f32, (a, b): (f32, f32), (c, d): (f32, f32)| c + (d - c) * ((x - a) / (b - a)).clamp(0.0, 1.0);
    // The strengths are the game's; this is how they relate to the light of the maps here.
    let gain = |c: [f32; 3], g: f32| c.map(|v| v.powf(2.2) * g * if metal { 0.34 } else { 0.23 });
    let cooler = if metal { let u = (age / 8.0).clamp(0.0, 1.0); [curve(&[(0.0, 0.98), (0.13, 0.93), (0.31, 0.88), (1.0, 0.87)], u), curve(&[(0.0, 0.96), (0.13, 0.80), (0.31, 0.71), (1.0, 0.52)], u), curve(&[(0.0, 0.93), (0.13, 0.65), (0.31, 0.40), (1.0, 0.48)], u)] } else { [1.0; 3] };
    for s in fill {
        let (t, left) = (((tick - s.from) / rate) as f32, ((s.to - tick) / rate) as f32); let live = (t * 3.5).clamp(0.0, 1.0) * (left * 1.6 + 0.15).clamp(0.0, 1.0); if live <= 0.0 { continue; }
        let small = 0.35 + 0.65 * live; let inward = vec3(-s.out.0, 0.0, -s.out.1);
        // What runs over the ground itself.
        { let long = 1.0 + 0.9 * dice(s.seed, 1.0, 1.0); if let Some((id, _, a)) = turn(s.seed, 1.0, long, long) { let r = |c: f64| dice(s.seed + 11.0, id, c); let size = UNIT * (s.r * 1.15).clamp(25.0, 60.0) * (0.7 + 0.3 * a) * small; let tone = 1.0 - 0.62 * r(1.0);
            put(GROUND, CREEP, r(2.0), a, s.p + vec3(0.0, 0.05, 0.0), size, size, s.out.1.atan2(s.out.0) + (r(3.0) - 0.5) * 1.6, if metal { [tone * 0.8, tone * 0.86, tone * 1.0] } else { [tone * 1.17; 3] }, curve(&[(0.0, 0.0), (0.12, 0.87), (0.8, 0.9), (1.0, 0.0)], a) * live); } }
        // The body of the fire.
        { let h = |c: f64| dice(s.seed, 2.0, c); let long = if metal { (0.75 + 0.75 * h(1.0)) * curve(&[(20.0, 0.6), (26.6, 1.07), (35.0, 1.25)], s.r) } else { (1.0 + h(1.0)) * curve(&[(20.0, 0.75), (26.6, 0.93), (35.0, 1.0)], s.r) } * near(s.off, (25.0, 250.0), (1.0, 0.75));
          if let Some((id, t, a)) = turn(s.seed, 2.0, long, 1.43) { let r = |c: f64| dice(s.seed + 23.0, id, c); let ease = a * a * (3.0 - 2.0 * a);
            let size = UNIT * (s.r * 0.75 * if metal { near(s.off, (60.0, 150.0), (1.4, 0.95)) } else { near(s.off, (25.0, 250.0), (1.65, 1.0)) }).clamp(10.0, 55.0) * (0.6 + 0.55 * ease) * small;
            let p = s.p + inward * (0.45 * (1.0 - (-t * 1.6).exp())) + vec3((r(4.0) - 0.5) * 0.12, 0.06 + size * 0.34 + if metal { 0.12 * t + 0.10 * t * t } else { 0.24 * t + 0.14 * t * t }, (r(5.0) - 0.5) * 0.12);
            let alpha = (0.40 + 0.19 * r(6.0)) * (t / 0.12).min(1.0) * ((1.0 - a) / 0.5).min(1.0) * live * 1.35; let roll = (-60.0 + 150.0 * r(7.0)).to_radians() * 0.55;
            if metal { put(BRIGHT, METAL, r(1.0), a, p, if r(8.0) < 0.5 { -size } else { size }, size, roll, gain([1.0; 3], 2.5), alpha); } else { let u = r(9.0); put(BILLOW, FLAME, r(1.0), a, p, if r(8.0) < 0.5 { -size } else { size }, size, roll, gain([1.0 - 0.06 * u, 1.0 - 0.15 * u, 1.0 - 0.47 * u], 8.0), alpha * 0.8); } } }
        // Tongues between it, only for molotovs; sparks for incendiaries.
        if !metal { let long = (1.0 + 0.1 * dice(s.seed, 3.0, 1.0)) * curve(&[(15.0, 0.75), (21.8, 0.97), (29.0, 1.24), (45.0, 1.5)], s.r) * near(s.off, (25.0, 500.0), (1.0, 0.75)); if let Some((id, t, a)) = turn(s.seed, 3.0, long, 1.8) { let r = |c: f64| dice(s.seed + 37.0, id, c);
            let size = UNIT * (s.r * 0.9 * near(s.off, (25.0, 200.0), (1.35, 0.75))).clamp(18.0, 48.0) * (0.5 + 0.5 * a.powf(0.6)) * small; let tone = 1.0 - 0.52 * r(2.0);
            put(TONGUE, FLAME, r(1.0), a, s.p + inward * (0.35 * (1.0 - (-t * 1.6).exp())) + vec3((r(4.0) - 0.5) * 0.25, 0.05 + size * 0.45 + 0.30 * t + 0.2 * t * t, (r(5.0) - 0.5) * 0.25), if r(8.0) < 0.5 { -size } else { size }, size * 1.1, (r(7.0) - 0.4) * 1.1, gain([tone; 3], 4.0), (a / 0.1).min(1.0) * ((1.0 - a) / 0.15).min(1.0) * live * 0.8); } }
        else { for k in 0..3 { let long = near(s.r, (20.0, 30.0), (0.7, 1.3)) * (0.8 + 0.4 * dice(s.seed, 4.0, k as f64)); if let Some((id, _, a)) = turn(s.seed, 4.0 + k as f64 * 0.13, long, long) { let r = |c: f64| dice(s.seed + 41.0 + k as f64 * 5.0, id, c); let u = r(2.0);
            let size = UNIT * s.r * near(s.off, (15.0, 100.0), (1.7, 1.15)) * (0.5 + 0.7 * a.powf(0.6)) * small; let c = [0.94 - 0.28 * u, 0.67 - 0.03 * u, 0.49 + 0.09 * u].map(|v| 0.45 * v + 0.55); // the game's bloom takes most of the colour out of them
            put(SPARKS, SPARK, r(1.0), curve(&[(0.0, 0.0), (0.127, 0.186), (0.381, 0.84), (0.5, 1.0)], a), s.p + vec3((r(4.0) - 0.5) * 0.4, size * 0.40, (r(5.0) - 0.5) * 0.4), if r(8.0) < 0.5 { -size } else { size }, size, (r(7.0) - 0.5) * 0.9, gain([c[0] * cooler[0], c[1] * cooler[1], c[2] * cooler[2]], 62.0), live); } } }
    }
    // The edge: tongues that lean outwards, darker than the rest.
    for s in edge {
        let (t, left) = (((tick - s.from) / rate) as f32, ((s.to - tick) / rate) as f32); let live = (t * 3.5).clamp(0.0, 1.0) * (left * 1.6 + 0.1).clamp(0.0, 1.0); if live <= 0.0 { continue; }
        let long = 0.5 + dice(s.seed, 5.0, 1.0); let Some((id, t, a)) = turn(s.seed, 5.0, long, long.max(1.0)) else { continue }; let r = |c: f64| dice(s.seed + 53.0, id, c);
        let size = UNIT * s.r * (0.5 + 0.5 * a.powf(0.45)) * (0.4 + 0.6 * live) * 0.9; let warm = ((a - 0.6) / 0.4).clamp(0.0, 1.0) * if metal { 0.3 } else { 1.0 };
        put(TONGUE, if metal { METAL_RIM } else { RIM }, r(1.0), curve(&[(0.0, 0.0), (0.14, 0.14), (1.0, 1.0)], a), s.p + vec3(s.out.0, 0.0, s.out.1) * (0.12 * t) + vec3(0.0, size * 0.62 + 0.25 * t, 0.0), if r(8.0) < 0.5 { -size } else { size }, size * 1.25, (r(7.0) - 0.5) * 0.9, gain([1.0, 1.0 - 0.45 * warm, 1.0 - warm * 0.8], if metal { 7.0 } else { 3.6 }), (a / 0.08).min(1.0) * ((1.0 - a) / 0.6).clamp(0.0, 1.0).powf(0.8) * live);
    }
    // Large flames in the middle, which shrink after a while.
    let Some(m) = fill.iter().min_by(|a, b| a.off.total_cmp(&b.off)) else { return }; let left = ((m.to - tick) / rate) as f32; let live = (left * 1.4 + 0.1).clamp(0.0, 1.0); if live <= 0.0 { return; }
    let strong = 0.35 + 0.65 * curve(&[(0.19, 1.0), (0.49, 0.29), (0.9, 0.0)], age / 7.0); let wide = UNIT * near(age, (2.0, 8.0), (8.0, 50.0));
    for k in 0..12 {
        let gas = k % 2 == 1; let long = near(age, (0.0, 0.7), (0.7, 1.5)); let seed = m.seed + k as f64 * 19.0; let Some((id, t, a)) = turn(seed, 6.0, long, if age < 5.0 { long } else { 2.2 }) else { continue }; let r = |c: f64| dice(seed, id, c + 60.0);
        let (w, d) = (r(1.0) * std::f32::consts::TAU, r(2.0).sqrt() * wide); let size = UNIT * if gas { near(age, (0.0, 0.65), (24.0, 55.0)) } else { 28.0 + 17.0 * r(3.0) } * strong * if gas { 0.8 + 0.45 * a.powf(0.6) } else { 1.35 - 0.55 * a.powf(0.7) } * (0.4 + 0.6 * live);
        let p = m.p + vec3(w.cos() * d, 0.12 + size * 0.42 + (0.45 + 0.8 * strong) * t * 0.6, w.sin() * d); let u = r(4.0); let flip = if r(5.0) < 0.5 { -size } else { size }; let roll = (r(6.0) - 0.5) * if gas { 1.4 } else { 0.84 };
        if gas { put(LARGE, GAS, r(7.0), curve(&[(0.0, 0.0), (0.32, 0.51), (1.0, 1.0)], a), p, flip, size, roll, gain([1.0, 0.93, 0.78], 9.0), if metal { 0.5 } else { 0.88 } * near(age, (0.0, 4.5), (1.0, 0.45)) * (1.0 - a).min(0.3) / 0.3 * live); }
        else { let c = [0.96 - 0.04 * u, 0.93 - 0.26 * u, 0.82 - 0.45 * u]; put(if metal { BRIGHT } else { TONGUE }, if metal { METAL } else { FLAME }, r(7.0), curve(&[(0.0, 0.0), (0.29, 0.26), (1.0, 1.0)], a), p, flip, size, roll, gain(c, if metal { 3.0 } else { 12.0 }), 0.53 * ((1.0 - a) / 0.3).min(1.0) * live); }
    }
}

impl Fire {
    pub fn new(info: &Info, store: &Store, programs: &mut Programs) -> Result<Fire> {
        let s = info.sheets.get("smoke").context("no smoke")?;
        let mut at = 0; let mut rows: Vec<f32> = vec![];
        let mut starts = |l: &[Vec<[f32; 8]>], rows: &mut Vec<f32>| l.iter().map(|q| { rows.extend(q.iter().flatten()); at += q.len(); (at - q.len(), q.len()) }).collect::<Vec<_>>();
        // Files from before these films were known have only one of them.
        let films = FILMS.iter().map(|(n, max)| { let f = info.sheets.get(*n).or(info.sheets.get("flame")).context("no flames")?; Ok((store.texture(&f.texture, false, *max), starts(&f.sequences, &mut rows), vec![])) }).collect::<Result<Vec<_>>>()?;
        let smokes = starts(&s.sequences[..s.sequences.len().min(4)], &mut rows);
        let fuel = programs.get(include_str!("../shaders/fuel.vert"), include_str!("../shaders/fuel.frag"), &Defines::new())?;
        let mut vao = 0; unsafe { gl::CreateVertexArrays(1, &mut vao); for (at, off) in [(0, 0), (1, 12)] { gl::EnableVertexArrayAttrib(vao, at); gl::VertexArrayAttribFormat(vao, at, 3, gl::FLOAT, gl::FALSE, off); gl::VertexArrayAttribBinding(vao, at, 0); } }
        Ok(Fire { cards: Cards::new(programs, include_str!("../shaders/fire.vert"), include_str!("../shaders/fire.frag"), &Defines::new(), &[("iPos", 3), ("iShape", 4), ("iColor", 4), ("iFrame", 3)])?, frames: gfx::numbers(2, rows.len() as i32 / 8, &rows), films, smoke: store.texture(&s.texture, false, 2048), smokes, over: vec![], add: vec![], kinds: HashMap::new(), spots: HashMap::new(), patches: HashMap::new(), now: vec![], block: fuel.block(), fuel, vao, none: gfx::solid([0; 4]) })
    }
    pub fn clear(&mut self) { self.spots.clear(); self.patches.clear(); self.kinds.clear(); }

    /// Sets up what burns at a tick and returns the fires that light their surroundings, nearest first.
    pub fn update(&mut self, demo: &Demo, tick: f64, camera: &Camera, walls: Option<&Collision>) -> [Vec4; 4] {
        let (rate, now, eye, mut lights) = (demo.rate, tick / demo.rate, camera.eye, vec![]);
        self.over.clear(); self.add.clear(); self.now.clear(); for f in &mut self.films { f.2.clear(); }
        let row = |kind: f32, p: Vec3, w: f32, h: f32, roll: f32, c: [f32; 3], a: f32, f: (f32, f32, f32)| -> Row { [p.x, p.y, p.z, w, h, roll, kind, c[0], c[1], c[2], a, f.0, f.1, f.2] };
        // Two pictures of a film and how far it is from one to the other.
        let film = |(at, n): (usize, usize), a: f32| { let f = a * (n - 1) as f32; let i = f as usize; ((at + i) as f32, (at + (i + 1).min(n - 1)) as f32, f.fract()) };
        let still = (0.0, 0.0, 0.0);
        for (i, f) in demo.blazes.iter().enumerate() {
            let Some(first) = f.list.first() else { continue };
            let (start, last) = (first.0, if f.end > 0.0 { f.end } else { f.list.last().unwrap().0 + 24.0 });
            if start > tick || tick > last + rate * 16.0 { continue; }
            let (mut mid, mut n, age) = (Vec3::ZERO, 0, ((tick - start) / rate) as f32);
            let l = self.spots.entry(i).or_insert_with(|| spots(f));
            let patch = self.patches.entry(i).or_insert_with(|| Patch::new(l, start, rate, walls?)).as_ref();
            let metal = *self.kinds.entry(i).or_insert_with(|| incendiary(demo, f)); if patch.is_some() { self.now.push((i, age, metal)); }
            for s in l.iter() {
                let (t, left, x) = (((tick - s.from) / rate) as f32, ((s.to - tick) / rate) as f32, s.p);
                if t < 0.0 || left < -1.4 { continue; }
                let grow = { let g = (t * 2.2).min(1.0); g * g * (3.0 - 2.0 * g) }; let live = grow * (left * 2.2 + 0.4).clamp(0.0, 1.0);
                // Scorched ground stays a little longer than the flames.
                if patch.is_none() { self.over.push(row(SCORCH, x + vec3(0.0, 0.025, 0.0), 0.85, 0.85, 0.0, [0.02, 0.015, 0.01], 0.42 * grow * (left + 1.4).clamp(0.0, 1.4) / 1.4, still)); }
                let turn = |k: f64, long: f64, c: f64| { let u = (now + hash(s.seed, k, c) as f64 * long) / long; (u.floor(), u.fract() as f32) };
                if hash(s.seed, 5.0, 0.0) < 0.4 && !self.smokes.is_empty() {
                    let ((id, a), h) = (turn(0.0, 2.6 + hash(s.seed, 0.0, 3.0) as f64, 0.0), |c: f64, id: f64| hash(s.seed, id, c));
                    let (q, size) = (self.smokes[(h(7.0, id) * self.smokes.len() as f32) as usize % self.smokes.len()], (0.5 + 0.7 * a) * (0.8 + 0.5 * h(2.0, id)));
                    self.over.push(row(SMOKE, x + vec3((h(4.0, id) - 0.5) * 0.5, 0.7 + a * 2.1, (h(5.0, id) - 0.5) * 0.5), size, size, (h(6.0, id) - 0.5) * 2.0, [0.07, 0.065, 0.06], 0.5 * live * (a * 4.0).min(1.0) * (1.0 - a), film(q, a)));
                }
                if live <= 0.0 { continue; }
                mid += x; n += 1;
                let flick = 0.75 + 0.25 * ((now * 17.0 + s.seed).sin() * (now * 11.3 + s.seed * 2.0).sin()) as f32;
                self.add.push(row(GLOW, x + vec3(0.0, 0.04, 0.0), 1.15, 1.15, 0.0, [1.0, 0.36, 0.08], 0.26 * live * flick, still));
                for k in 0..2 {
                    let k = k as f64;
                    let (id, a) = turn(k, 1.5 + 0.5 * hash(s.seed, k, 9.0) as f64, 8.0);
                    let r = |c: f64| hash(s.seed + k * 17.0, id, c);
                    if r(1.0) < 0.45 { continue; }
                    let w = 0.008 + 0.012 * r(2.0);
                    self.add.push(row(EMBER, x + vec3((r(3.0) - 0.5) * 0.9 + (a * 6.0 + r(4.0) * 6.0).sin() * 0.12, 0.15 + a * (0.8 + 1.4 * r(5.0)), (r(6.0) - 0.5) * 0.9 + (a * 5.0 + r(7.0) * 6.0).cos() * 0.12), w, w, 0.0, [1.0, 0.55, 0.12], 1.3 * (1.0 - a) * live, still));
                }
            }
            // Without a floor to lie on, the spots themselves have to do.
            let bare: Vec<Point>; let (fill, edge): (&[Point], &[Point]) = match patch { Some(p) => (&p.fill, &p.edge), None => { let c = l.iter().map(|s| s.p).sum::<Vec3>() / l.len().max(1) as f32; bare = l.iter().map(|s| Point { p: s.p, from: s.from, to: s.to, seed: s.seed, r: 38.0, off: s.p.distance(c) / UNIT, out: (0.0, 0.0) }).collect(); (&bare, &[]) } };
            burn(&mut self.films, fill, edge, (now, tick, rate), age, metal);
            // The bottle breaks: a ball of fire that bursts outwards.
            if let (true, Some(p)) = (age < 1.05, first.1.first()) {
                let (p, u) = (to_world(p[0], p[1], p[2]), (age / 0.7).min(1.0));
                for k in 0..11 {
                    let r = |c: f64| hash(k as f64, start, c); let (long, w) = (0.55 + 0.5 * r(0.0), k as f32 * 2.4 + (start % 6.28) as f32); let a = age / long; if a >= 1.0 { continue; }
                    let far = (1.0 - (-age * 5.0).exp()) * (0.35 + 1.15 * r(1.0)); let size = UNIT * (46.0 + 30.0 * r(2.0)) * a.powf(0.42) + 0.08; let film_ = &self.films[LARGE]; let q = film_.1[k % film_.1.len()];
                    let y = 0.3 + r(3.0) * 1.0 * (1.0 - (-age * 4.0).exp()) + size * 0.25;
                    self.films[LARGE].2.push(row(GAS, p + vec3(w.cos() * far, y, w.sin() * far), if r(5.0) < 0.5 { -size } else { size }, size, (r(4.0) - 0.5) * 1.6, [5.0, 4.6, 3.6], ((1.0 - a) / 0.35).min(1.0), film(q, (a * 0.97).min(0.999))));
                }
                self.add.push(row(GLOW, p + vec3(0.0, 0.06, 0.0), 3.4, 3.4, 0.0, [1.0, 0.5, 0.16], 0.9 * (1.0 - u).powi(2), still));
            }
            if n > 0 { let m = mid / n as f32; lights.push(vec3(m.x, m.y + 0.55, m.z).extend((0.3 + n as f32 * 0.095).min(1.6) * (0.9 + 0.1 * ((now * 13.7 + start).sin() * (now * 7.9).sin()) as f32) + if age < 0.4 { 1.2 * (1.0 - age / 0.4) } else { 0.0 })); }
        }
        lights.sort_by(|a, b| a.truncate().distance(eye).total_cmp(&b.truncate().distance(eye)));
        let far = |s: &Row| (Vec3::new(s[0], s[1], s[2]) - eye).length_squared();
        self.over.sort_by(|a, b| (b[6] == SCORCH).cmp(&(a[6] == SCORCH)).then(far(b).total_cmp(&far(a))));
        let deep = |s: &Row| if s[6] == GLOW { 1e6 } else { far(s) };
        self.add.sort_by(|a, b| deep(b).total_cmp(&deep(a)));
        std::array::from_fn(|i| lights.get(i).copied().unwrap_or(Vec4::ZERO))
    }

    fn layer(&self, d: &mut Drawing, list: &[Row], over: Over) {
        if list.is_empty() { return; }
        see_through(over);
        self.cards.draw(d.stream, list[list.len().saturating_sub(4000)..].as_flattened(), &|n| match n { "tFrames" => self.frames, "tFlame" => self.films[0].0.or(self.none), _ => self.smoke.or(self.none) });
    }
    pub fn draw_smoke(&mut self, d: &mut Drawing, _: &Light) {
        if !self.now.is_empty() {
            see_through(Over::Premultiplied);
            unsafe { gl::UseProgram(self.fuel.id); gl::BindVertexArray(self.vao); }
            for (i, age, metal) in &self.now {
                let Some(Some(p)) = self.patches.get(i) else { continue };
                self.block.set("uAge", &[*age]); self.block.set("uMetal", &[*metal as i32 as f32]); let at = d.stream.put(&self.block.bytes, 256);
                unsafe { gl::BindBufferRange(gl::UNIFORM_BUFFER, 1, d.stream.id, at as isize, self.block.bytes.len() as isize); gl::VertexArrayVertexBuffer(self.vao, 0, p.buffers[0], 0, 24); gl::VertexArrayElementBuffer(self.vao, p.buffers[1]); gl::DrawElements(gl::TRIANGLES, p.count, gl::UNSIGNED_INT, std::ptr::null()); }
            }
        }
        self.layer(d, &self.over, Over::Alpha);
    }
    pub fn draw_flames(&self, d: &mut Drawing, _: &Light) {
        self.layer(d, &self.add, Over::Premultiplied);
        for (picture, _, list) in &self.films { if list.is_empty() || !picture.ready() { continue; } see_through(Over::Premultiplied); self.cards.draw(d.stream, list[..list.len().min(4000)].as_flattened(), &|n| match n { "tFrames" => self.frames, "tFlame" => picture.or(self.none), _ => self.smoke.or(self.none) }); }
    }
}
