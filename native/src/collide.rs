//! The solid shape of the map, sorted into columns so that what is near a point is found quickly, and the floor map.
use anyhow::Result;
use glam::{Vec3, vec3};
use serde_json::Value;
use std::cell::RefCell;
use std::path::Path;

const CELL: f32 = 2.0; // metres

pub struct Collision { pub tri: std::sync::Arc<Vec<[Vec3; 3]>>, pub kinds: std::sync::Arc<Vec<u8>>, pub names: Vec<String>, w: i32, h: i32, x: f32, z: f32, first: Vec<u32>, list: Vec<u32>, mark: RefCell<(Vec<u32>, u32)>, lets_through: Vec<bool>, /// Whether faces count from their front only, as they do for the eye.
    front: bool }

pub struct Hit<'a> { pub at: Vec3, pub n: Vec3, pub dist: f32, pub kind: &'a str }

/// Where the game lets a team begin. `last`: these are used when the others are taken.
#[derive(Clone, Copy, Debug)]
pub struct Start { pub team: u8, pub at: Vec3, pub yaw: f32, pub last: i32 }
/// What matters only to those who play: ladders, walls nobody sees, and which of the visible things stop whom.
pub struct Moves { pub ladders: Collision, pub players: Collision, pub grenades: Collision, /// Which triangles of the map do not stop players.
    pub free: Vec<bool>, pub starts: Vec<Start> }
impl Moves {
    /// Whether what is there belongs to this version of the game.
    pub fn ready(home: &Path, map: &str) -> bool { crate::files::find_game().is_ok_and(|g| crate::library::fresh(&home.join("cache/maps").join(map).join("moves.json"), crate::convert::parts::MOVES, &crate::files::game_version(&g))) }
    /// What is written down of it. It is taken out of the game first where that has not been done.
    fn info(home: &Path, map: &str) -> Result<(std::path::PathBuf, Value)> {
        let dir = home.join("cache/maps").join(map); if !Moves::ready(home, map) { if let Err(e) = crate::convert::parts::moves_of(map, &dir) { if !dir.join("moves.json").is_file() { return Err(e); } } }
        let info = serde_json::from_slice(&std::fs::read(dir.join("moves.json"))?)?; Ok((dir, info))
    }
    /// Where the teams begin.
    pub fn starts(home: &Path, map: &str) -> Result<Vec<Start>> { let (_, info) = Moves::info(home, map)?; Ok(Moves::begin(&info)) }
    fn begin(info: &Value) -> Vec<Start> { info["starts"].as_array().into_iter().flatten().map(|s| { let o = crate::world::list(s.get("at")); Start { team: s["team"].as_u64().unwrap_or(2) as u8, at: crate::world::to_world(o[0], o[1], o[2]), yaw: s["yaw"].as_f64().unwrap_or(0.0) as f32, last: s["last"].as_f64().unwrap_or(0.0) as i32 } }).collect() }
    pub fn load(home: &Path, map: &str, walls: &Collision) -> Result<Moves> {
        let (dir, info) = Moves::info(home, map)?; let (all, n) = (std::fs::read(dir.join("moves.bin"))?, info["triangles"].as_u64().unwrap_or(0) as usize); let f = |i: usize| f32::from_le_bytes(all[i * 4..i * 4 + 4].try_into().unwrap());
        let tri: Vec<[Vec3; 3]> = (0..n).map(|t| std::array::from_fn(|k| vec3(f(t * 9 + k * 3), f(t * 9 + k * 3 + 1), f(t * 9 + k * 3 + 2)))).collect(); let kinds = &all[n * 36..];
        let some = |of: &[u8]| { let l: Vec<[Vec3; 3]> = tri.iter().zip(kinds).filter(|(_, k)| of.contains(k)).map(|(t, _)| *t).collect(); let (lo, hi) = l.iter().flatten().fold((Vec3::MAX, Vec3::MIN), |(a, b), v| (a.min(*v), b.max(*v))); let (lo, hi) = if l.is_empty() { (Vec3::ZERO, Vec3::ONE) } else { (lo, hi) }; let n = l.len(); Collision::of(l, vec![0; n], vec!["clip".into()], vec![false], (lo, hi), false) };
        let key = |t: &[Vec3; 3]| { let m = (t[0] + t[1] + t[2]) * 100.0; [m.x.round() as i32, m.y.round() as i32, m.z.round() as i32] }; let loose: std::collections::HashSet<[i32; 3]> = tri.iter().zip(kinds).filter(|(_, k)| **k == 5).map(|(t, _)| key(t)).collect();
        let starts = Moves::begin(&info);
        Ok(Moves { ladders: some(&[0]), players: some(&[0, 1, 3]), grenades: some(&[2, 3, 4]), free: walls.tri.iter().map(|t| loose.contains(&key(t))).collect(), starts })
    }
}

impl Collision {
    pub fn load(dir: &Path) -> Result<Collision> {
        let info: Value = serde_json::from_slice(&std::fs::read(dir.join("collide.json"))?)?;
        let (all, n) = (std::fs::read(dir.join("collide.bin"))?, info["triangles"].as_u64().unwrap_or(0) as usize);
        let f = |i: usize| f32::from_le_bytes(all[i * 4..i * 4 + 4].try_into().unwrap());
        let tri: Vec<[Vec3; 3]> = (0..n).map(|t| std::array::from_fn(|k| vec3(f(t * 9 + k * 3), f(t * 9 + k * 3 + 1), f(t * 9 + k * 3 + 2)))).collect();
        let v = |k: &str| { let l = crate::world::list(info.get(k)); vec3(l[0], l[1], l[2]) };
        let names: Vec<String> = info["names"].as_array().into_iter().flatten().map(|x| x.as_str().unwrap_or("").to_string()).collect();
        let through = names.iter().map(|n| n.contains("passbullet") || n.contains("water")).collect(); Ok(Collision::of(tri, all[n * 36..].to_vec(), names, through, (v("lo"), v("hi")), false))
    }

    /// Sorts triangles into columns. `lets_through`: which kinds are no obstacle.
    pub fn of(tri: Vec<[Vec3; 3]>, kinds: Vec<u8>, names: Vec<String>, lets_through: Vec<bool>, (lo, hi): (Vec3, Vec3), front: bool) -> Collision {
        let (w, h) = (((hi.x - lo.x) / CELL).ceil() as i32 + 1, ((hi.z - lo.z) / CELL).ceil() as i32 + 1);
        let cells = |t: &[Vec3; 3]| {
            let (a, b) = (t[0].min(t[1]).min(t[2]), t[0].max(t[1]).max(t[2]));
            let c = |x: f32, o: f32, n: i32| (((x - o) / CELL).floor() as i32).clamp(0, n - 1);
            let (i0, i1, j0, j1) = (c(a.x, lo.x, w), c(b.x, lo.x, w), c(a.z, lo.z, h), c(b.z, lo.z, h));
            (j0..=j1).flat_map(move |j| (i0..=i1).map(move |i| (j * w + i) as usize))
        };
        let mut first = vec![0u32; (w * h) as usize + 1];
        for t in &tri { for c in cells(t) { first[c + 1] += 1; } }
        for c in 0..(w * h) as usize { first[c + 1] += first[c]; }
        let (mut list, mut at) = (vec![0u32; first[(w * h) as usize] as usize], first.clone());
        for (i, t) in tri.iter().enumerate() { for c in cells(t) { list[at[c] as usize] = i as u32; at[c] += 1; } }
        let n = tri.len(); Collision { mark: RefCell::new((vec![0; n], 0)), lets_through, front, kinds: std::sync::Arc::new(kinds), tri: std::sync::Arc::new(tri), names, w, h, x: lo.x, z: lo.z, first, list }
    }

    /// Numbers of the triangles whose boxes touch a box.
    pub fn near(&self, lo: Vec3, hi: Vec3, out: &mut Vec<u32>) {
        out.clear();
        let mut m = self.mark.borrow_mut(); m.1 += 1;
        let (marks, stamp) = (&mut *m).split();
        let c = |x: f32, o: f32| ((x - o) / CELL).floor() as i32;
        for j in c(lo.z, self.z).max(0)..=c(hi.z, self.z).min(self.h - 1) { for i in c(lo.x, self.x).max(0)..=c(hi.x, self.x).min(self.w - 1) {
            let cell = (j * self.w + i) as usize;
            for &t in &self.list[self.first[cell] as usize..self.first[cell + 1] as usize] {
                if marks[t as usize] == stamp { continue; }
                marks[t as usize] = stamp;
                let v = &self.tri[t as usize];
                let (a, b) = (v[0].min(v[1]).min(v[2]), v[0].max(v[1]).max(v[2]));
                if a.cmple(hi).all() && b.cmpge(lo).all() { out.push(t); }
            }
        } }
    }

    /// The first thing on a straight way. Bullets pass what is made for them to pass.
    pub fn ray(&self, from: Vec3, dir: Vec3, reach: f32) -> Option<Hit<'_>> {
        let mut m = self.mark.borrow_mut(); m.1 += 1;
        let (marks, stamp) = (&mut *m).split();
        let (sx, sz) = (if dir.x > 0.0 { 1 } else { -1 }, if dir.z > 0.0 { 1 } else { -1 });
        let inv = |d: f32| if d.abs() > 1e-9 { CELL / d.abs() } else { f32::INFINITY };
        let (ax, az) = (inv(dir.x), inv(dir.z));
        let (mut i, mut j) = (((from.x - self.x) / CELL).floor() as i32, ((from.z - self.z) / CELL).floor() as i32);
        let edge = |i: i32, s: i32, o: f32, f: f32, d: f32| if d.abs() > 1e-9 { ((i + (s > 0) as i32) as f32 * CELL + o - f) / d } else { f32::INFINITY };
        let (mut tx, mut tz, mut best, mut hit, mut t) = (edge(i, sx, self.x, from.x, dir.x), edge(j, sz, self.z, from.z, dir.z), reach, None, 0.0);
        while t < best {
            if i >= 0 && j >= 0 && i < self.w && j < self.h {
                let cell = (j * self.w + i) as usize;
                for &n in &self.list[self.first[cell] as usize..self.first[cell + 1] as usize] {
                    if marks[n as usize] == stamp { continue; }
                    marks[n as usize] = stamp;
                    let v = &self.tri[n as usize];
                    let (e, g) = (v[1] - v[0], v[2] - v[0]);
                    let p = dir.cross(g); let det = e.dot(p);
                    if det.abs() < 1e-10 || self.front && det < 0.0 { continue; }
                    let q = from - v[0]; let a = q.dot(p) / det;
                    if !(-1e-6..=1.000001).contains(&a) { continue; }
                    let r = q.cross(e); let b = dir.dot(r) / det;
                    if b < -1e-6 || a + b > 1.000001 { continue; }
                    let d = g.dot(r) / det;
                    if d > 0.01 && d < best && !self.lets_through.get(self.kinds[n as usize] as usize).copied().unwrap_or(false) { best = d; hit = Some(n as usize); }
                }
            }
            if tx == f32::INFINITY && tz == f32::INFINITY { break; }
            if tx < tz { t = tx; tx += ax; i += sx; } else { t = tz; tz += az; j += sz; }
        }
        let h = hit?;
        let v = &self.tri[h];
        let mut n = (v[1] - v[0]).cross(v[2] - v[0]).normalize_or_zero();
        if n.dot(dir) > 0.0 { n = -n; }
        Some(Hit { at: from + dir * best, n, dist: best, kind: self.names.get(self.kinds[h] as usize).map_or("default", |s| s) })
    }

    /// Heights of the floor on a grid of `w` by `h` points from `lo` on, `cell` apart: the highest surface between a little above and some way below `level` at each.
    pub fn floors(&self, lo: Vec3, hi: Vec3, cell: f32, (w, h): (usize, usize), level: &[f32], up: f32, down: f32) -> Vec<Option<f32>> {
        let mut out = vec![None::<f32>; w * h]; let mut l = vec![];
        self.near(vec3(lo.x, lo.y - down, lo.z), vec3(hi.x, hi.y + up, hi.z), &mut l);
        for t in l {
            let v = &self.tri[t as usize]; let (u, s) = (v[1] - v[0], v[2] - v[0]); let d = u.x * s.z - u.z * s.x;
            if d.abs() < 1e-9 { continue; }
            let (a, b) = (v[0].min(v[1]).min(v[2]), v[0].max(v[1]).max(v[2]));
            let span = |a: f32, b: f32, o: f32, n: usize| (((a - o) / cell).ceil().max(0.0) as usize, (((b - o) / cell).floor() as i64 + 1).clamp(0, n as i64) as usize);
            let ((i0, i1), (j0, j1)) = (span(a.x, b.x, lo.x, w), span(a.z, b.z, lo.z, h));
            for j in j0..j1 { for i in i0..i1 {
                let (x, z) = (lo.x + i as f32 * cell - v[0].x, lo.z + j as f32 * cell - v[0].z); let (p, q) = ((x * s.z - z * s.x) / d, (u.x * z - u.z * x) / d);
                if p < 0.0 || q < 0.0 || p + q > 1.0 { continue; }
                let (y, k) = (v[0].y + u.y * p + s.y * q, j * w + i);
                if y <= level[k] + up && y >= level[k] - down && out[k].is_none_or(|o| y > o) { out[k] = Some(y); }
            } }
        }
        out
    }

    /// Height of the first surface straight below a point.
    pub fn below(&self, p: Vec3, reach: f32) -> Option<f32> {
        let mut l = vec![];
        self.near(p - vec3(0.01, reach, 0.01), p + vec3(0.01, 0.0, 0.01), &mut l);
        l.iter().filter_map(|&t| {
            let v = &self.tri[t as usize];
            let (u, w, q) = (v[1] - v[0], v[2] - v[0], p - v[0]);
            let d = u.x * w.z - u.z * w.x;
            if d.abs() < 1e-9 { return None; }
            let (s, t) = ((q.x * w.z - q.z * w.x) / d, (u.x * q.z - u.z * q.x) / d);
            let y = v[0].y + u.y * s + w.y * t;
            (s >= 0.0 && t >= 0.0 && s + t <= 1.0 && y <= p.y).then_some(y)
        }).fold(None, |a: Option<f32>, y| Some(a.map_or(y, |a| a.max(y))))
    }
}

trait Split { fn split(&mut self) -> (&mut [u32], u32); }
impl Split for (Vec<u32>, u32) { fn split(&mut self) -> (&mut [u32], u32) { (&mut self.0, self.1) } }

/// What a player stands on, from the floor map made by the converter.
pub struct Ground { x: f32, z: f32, cell: f32, w: i32, h: i32, first: Vec<u32>, height: Vec<i16>, kind: Vec<u8>, surfaces: Vec<String> }

impl Ground {
    pub fn load(dir: &Path) -> Result<Ground> {
        let g: Value = serde_json::from_slice(&std::fs::read(dir.join("ground.json"))?)?;
        let b = std::fs::read(dir.join("ground.bin"))?;
        let n = |k: &str| g[k].as_f64().unwrap_or(0.0);
        let (w, h, floors) = (n("w") as usize, n("h") as usize, n("floors") as usize);
        let (cells, padded) = (w * h + 1, floors + (floors & 1));
        Ok(Ground {
            x: n("x") as f32, z: n("z") as f32, cell: n("cell") as f32, w: w as i32, h: h as i32, surfaces: g["surfaces"].as_array().into_iter().flatten().map(|s| s.as_str().unwrap_or("").into()).collect(),
            first: b[..cells * 4].chunks_exact(4).map(|c| u32::from_le_bytes(c.try_into().unwrap())).collect(), height: b[cells * 4..(cells * 4 + floors * 2)].chunks_exact(2).map(|c| i16::from_le_bytes(c.try_into().unwrap())).collect(), kind: b[cells * 4 + padded * 2..][..floors].to_vec(),
        })
    }
    /// All floors that somebody who sets out from these places can walk, climb or drop to: where they are, and what they are made of.
    pub fn reach(&self, starts: &[Vec3], walls: &Collision) -> Vec<(Vec3, &str)> {
        let (mut seen, mut todo, mut out) = (vec![false; self.height.len()], vec![], vec![]);
        for p in starts { let (i, j) = self.cell(*p); if let Some(k) = self.floors(i, j).min_by_key(|k| ((self.height[*k] as f32 / 100.0 - p.y).abs() * 1000.0) as i32).filter(|k| (self.height[*k] as f32 / 100.0 - p.y).abs() < 1.5) { if !std::mem::replace(&mut seen[k], true) { todo.push((i, j, k)); } } }
        while let Some((i, j, k)) = todo.pop() {
            let y = self.height[k] as f32 / 100.0; let at = |i: i32, j: i32, y: f32| vec3(self.x + (i as f32 + 0.5) * self.cell, y, self.z + (j as f32 + 0.5) * self.cell); let p = at(i, j, y); out.push((p, self.surfaces.get(self.kind[k] as usize).map_or("default", |s| s.as_str())));
            for (a, b) in [(1, 0), (-1, 0), (0, 1), (0, -1)] { for q in self.floors(i + a, j + b) {
                let h = self.height[q] as f32 / 100.0; if seen[q] || h > y + 1.3 || h < y - 4.0 { continue; }
                // Nothing may stand between, neither at the knees nor at the chest.
                let top = y.max(h); let d = vec3(a as f32, 0.0, b as f32); if [0.5, 1.1].iter().any(|u| walls.ray(at(i, j, top + u), d, self.cell).is_some()) { continue; }
                seen[q] = true; todo.push((i + a, j + b, q));
            } }
        }
        out
    }
    fn floors(&self, i: i32, j: i32) -> std::ops::Range<usize> { if i < 0 || j < 0 || i >= self.w || j >= self.h { return 0..0; } let c = (j * self.w + i) as usize; self.first[c] as usize..self.first[c + 1] as usize }
    fn cell(&self, p: Vec3) -> (i32, i32) { (((p.x - self.x) / self.cell).floor() as i32, ((p.z - self.z) / self.cell).floor() as i32) }

    /// Surface under a world position, or 'default' where the map has no floor close by.
    pub fn at(&self, p: Vec3) -> &str {
        let ((i, j), mut best, mut kind) = (self.cell(p), 0.35, 0); // metres between the feet and the floor they may belong to
        // The feet are often at the edge of a cell, so the neighbours count too, a little less.
        for dj in -1..=1 { for di in -1..=1 { for k in self.floors(i + di, j + dj) { let d = (self.height[k] as f32 / 100.0 - p.y).abs() + if di != 0 || dj != 0 { 0.12 } else { 0.0 }; if d < best { best = d; kind = self.kind[k] as usize; } } } }
        self.surfaces.get(kind).map_or("default", |s| s)
    }
}
