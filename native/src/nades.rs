//! Grenades somebody throws in a scene of their own: how they fly and bounce, and what comes of them. The rules are the game's, checked against the flights in demos (`--throws`).
use crate::collide::{Collision, Moves};
use crate::play::{Met, Way, meet};
use crate::world::{UNIT, look_dir};
use glam::{Vec3, vec3};

pub const DT: f32 = 1.0 / 64.0;
/// Grenades fall more slowly than people, and lose more than half their speed whenever they bounce.
const FALL: f32 = 800.0 * 0.4 * UNIT; const BOUNCE: f32 = 0.45; const SIZE: f32 = 2.0 * UNIT;
/// High explosive, flashbang, smoke, fire of either team.
pub const HE: i32 = 506; pub const FLASH: i32 = 504; pub const SMOKE: i32 = 505; pub const FIRE: [i32; 2] = [502, 503];
pub fn kind(eq: i32) -> &'static str { match eq { 506 => "HE Grenade", 504 => "Flashbang", 505 => "Smoke Grenade", 502 => "Molotov", 503 => "Incendiary Grenade", _ => "Decoy Grenade" } }

/// The first thing a small box meets on its way.
pub fn toss(way: &Way, at: Vec3, d: Vec3) -> Option<Met> {
    let mut best = None; let foot = at - vec3(0.0, SIZE, 0.0);
    // What lets bullets through is asked for again among what is there for grenades.
    let skip: Vec<bool> = way.walls.names.iter().map(|n| n.contains("water") || n.contains("passbullets")).collect(); let kinds = &way.walls.kinds;
    meet(way.walls, &|i| skip[kinds[i as usize] as usize], SIZE, foot, SIZE * 2.0, d, &mut best); if let Some(m) = way.more { meet(&m.grenades, &|_| false, SIZE, foot, SIZE * 2.0, d, &mut best); }
    best.map(|b| { let back = 0.03125 * UNIT / d.dot(b.n).abs().max(1e-6); Met { t: (b.t - back).clamp(0.0, 1.0), n: b.n } })
}

/// Where a grenade leaves the hand and how fast. `strength`: 0 rolled from below, 1 thrown.
pub fn leaves(way: &Way, eye: Vec3, yaw: f32, pitch: f32, own: Vec3, strength: f32) -> (Vec3, Vec3) {
    let dir = look_dir(yaw, pitch - 10.0 * (90.0 - pitch.abs()) / 90.0); let from = eye - vec3(0.0, 12.0 * (1.0 - strength) * UNIT, 0.0);
    // Never through a wall one stands at.
    let reach = dir * 22.0 * UNIT; let t = toss(way, from, reach).map_or(1.0, |m| m.t); (from + reach * t - dir * 6.0 * UNIT, dir * 675.0 * UNIT * (0.3 + 0.7 * strength) + own * 1.25)
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Touch { None, Wall, Floor }
/// One that is in the air, or lies somewhere.
#[derive(Clone, Copy, Debug)]
pub struct Fly { pub at: Vec3, pub v: Vec3, pub still: bool }
impl Fly {
    /// One tick. Says what it touched, and how that lies.
    pub fn on(&mut self, way: &Way) -> (Touch, Vec3) {
        if self.still { return (Touch::None, Vec3::Y); }
        let slow = self.v.y - FALL * DT; let d = vec3(self.v.x, (self.v.y + slow) * 0.5, self.v.z) * DT; self.v.y = slow;
        let Some(m) = toss(way, self.at, d) else { self.at += d; return (Touch::None, Vec3::Y) }; self.at += d * m.t; let floor = m.n.y > 0.7;
        let mut v = (self.v - m.n * (2.0 * self.v.dot(m.n))) * BOUNCE;
        // Hard on the floor it loses more, the steeper it comes.
        if floor && v.length_squared() > 96000.0 * UNIT * UNIT { let along = v.normalize_or_zero().dot(m.n); if along > 0.5 { v *= 1.0 - along + 0.5; } }
        self.v = v; if floor && v.length_squared() < (20.0 * UNIT).powi(2) { self.v = Vec3::ZERO; self.still = true; return (Touch::Floor, m.n); }
        let rest = v * DT * (1.0 - m.t); self.at += rest * toss(way, self.at, rest).map_or(1.0, |m| m.t); (if floor { Touch::Floor } else { Touch::Wall }, m.n)
    }
}

/// Ticks from the first place of its way until it goes off: by the clock, or at the latest.
const CLOCK: usize = 104; const LATEST: usize = 128;
/// How long smoke stays, and how long each kind of fire burns.
pub const SMOKES: f64 = 1412.0; pub fn burns(eq: i32) -> f64 { if eq == 503 { 352.0 } else { 448.0 } }

/// The whole way of a grenade, one place for every tick, and after how many ticks it goes off where. Fire that finds no ground comes to nothing.
pub fn flight(way: &Way, eq: i32, from: Vec3, v: Vec3) -> (Vec<Vec3>, Option<(usize, Vec3)>) {
    let mut f = Fly { at: from, v, still: false }; f.on(way); let mut l = vec![f.at]; let fire = FIRE.contains(&eq);
    loop {
        let i = l.len(); let (touch, n) = f.on(way); l.push(f.at);
        if fire { if touch == Touch::Floor && n.y > 0.866 { return (l, Some((i + 1, f.at))); } if i >= LATEST { let y = way.walls.below(f.at, 100.0 * UNIT); return (l, y.map(|y| (i, vec3(f.at.x, y + SIZE, f.at.z)))); } }
        else if eq == HE || eq == FLASH { if i >= CLOCK { return (l, Some((i, f.at))); } }
        else if f.still || i > 64 * 14 { return (l, Some((i + 2, f.at))); }
    }
}

/// Where a fire spreads to: for each quarter of a second how many places burn, in the order in which they catch. From what burns already to the sides, never through walls.
pub fn spread(walls: &Collision, at: Vec3, seed: f64) -> (Vec<Vec3>, [usize; 6]) {
    let steps = [1usize, 4, 8, 12, 14, 16]; let mut l = vec![at]; let mut most = [1usize; 6]; let r = |n: f64| crate::sprites::hash(seed, n, 7.0); let mut n = 0.0;
    for (i, want) in steps.iter().enumerate() { let there = l.len(); for _ in 0..(want.saturating_sub(there)) * 14 { if l.len() >= *want { break; } n += 1.0;
        let from = l[(r(n) * there as f32) as usize % there]; let (a, d) = (r(n + 0.3) * std::f32::consts::TAU, (31.0 + 24.0 * r(n + 0.6)) * UNIT); let dir = vec3(a.cos(), 0.0, a.sin()); let up = from + vec3(0.0, 0.5, 0.0); let to = up + dir * d;
        if vec3(to.x - at.x, 0.0, to.z - at.z).length() > 150.0 * UNIT || walls.ray(up, dir, d + 0.15).is_some() { continue; } let Some(y) = walls.below(to, 1.9) else { continue }; let p = vec3(to.x, y, to.z); if l.iter().any(|q| vec3(q.x - p.x, 0.0, q.z - p.z).length() < 30.0 * UNIT) { continue; } l.push(p); }
        most[i] = l.len(); }
    (l, most)
}

/// Seconds without sight from a flashbang, by how far away it was and how far to the side, as demos have it.
pub fn blinds(far: f32, dot: f32) -> f32 { let s = 5.4 - 0.0722 * far; (s * if dot >= 0.6 { 1.0 } else if dot >= 0.3 { 0.7 } else if dot >= -0.2 { 0.4 } else { 0.2 }).max(0.0) }
/// What high explosive does to somebody at a distance.
pub fn harms(far: f32) -> f32 { let d = far / UNIT; if d > 350.0 { 0.0 } else { 98.0 * (-d * d / (2.0 * (350.0f32 / 3.0).powi(2))).exp() } }

/// For checks: throws every grenade of a demo again, from how it left the hand, and says how far from the real one it ends.
pub fn check(d: &crate::demo::Demo, walls: &Collision, moves: &Moves) {
    let way = Way { walls, more: Some(moves) }; let (mut first, mut last, mut late, mut told) = (vec![], vec![], vec![], 0);
    for e in d.events("nade") { let p = &e.path; if p.len() < 12 { continue; } let at = |i: usize| crate::world::to_world(p[i][1], p[i][2], p[i][3]);
        // The speed from the first few places, as they are written with one digit only.
        let n = 7.min(p.len() - 1); let t = n as f32 * DT; let mut v = (at(n) - at(0)) / t; v.y += FALL * t * 0.5; let mut f = Fly { at: at(0), v, still: false }; let bend = |i: usize| (at(i + 1) - at(i)) - (at(i) - at(i - 1));
        if (1..n).any(|i| (bend(i) + vec3(0.0, FALL * DT * DT, 0.0)).length() > 0.02) { continue; }
        let hit = (1..p.len() - 1).find(|i| p[*i + 1][0] - p[*i][0] < 1.5 && (bend(*i) + vec3(0.0, FALL * DT * DT, 0.0)).length() > 0.03).unwrap_or(p.len() - 1); let end = (1..p.len()).rev().find(|i| p[*i][0] - p[*i - 1][0] < 1.5).unwrap_or(1);
        let rest = (1..end).find(|i| at(*i).distance(at(*i + 1)) < 0.0015).unwrap_or(end); let mut still = None; let mut off = 0.0;
        for i in 1..=end { f.on(&way); if f.still && still.is_none() { still = Some(i); } if i == (hit + 12).min(end) { off = f.at.distance(at(i)); } }
        let far = f.at.distance(at(end)); first.push(off / UNIT); last.push(far / UNIT); if let Some(s) = still { late.push(s as f32 - rest as f32); }
        if std::env::var_os("FAR").is_some() && far / UNIT > 40.0 && told < 12 { told += 1; println!("  {} at {:.0} by {}: first touch after {hit} ticks, then {:.0} off, in the end {:.0} off; {:.0?} instead of {:.0?}", e.kind, e.k, e.p, off / UNIT, far / UNIT, (f.at / UNIT).to_array(), (at(end) / UNIT).to_array()); } }
    let q = |l: &mut Vec<f32>| { l.sort_by(f32::total_cmp); [0.25, 0.5, 0.75, 0.9].map(|x| l.get((l.len() as f32 * x) as usize).copied().unwrap_or(0.0)) }; println!("{} {}: {} flights; 12 ticks after the first bounce {:.1?} units off, in the end {:.1?}, comes to rest {:.0?} ticks later (a quarter, half, three quarters, nine tenths)", d.meta.id, d.map, first.len(), q(&mut first), q(&mut last), q(&mut late));
}
