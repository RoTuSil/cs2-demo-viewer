//! Where an arm goes into a glove, or a glove into a sleeve. Bodies and gloves of the game are made apart from each other and to be seen from afar;
//! before a camera on the body the skin of some characters came through the cuff, and the cuff through some sleeves. When a character puts on gloves,
//! whatever is inside is drawn in a little at the wrist, so that it stays inside while the hand turns.
use crate::anim::{rest, Bone};
use crate::store::Vertex;
use glam::{Mat4, Quat, Vec3};
use rayon::prelude::*;

/// Rows along the forearm, the wrist being 0, and steps around it.
const LOW: f32 = -0.20; const STEP: f32 = 0.0025; const ROWS: usize = 104; const ROUND: usize = 48;

pub struct Part<'a> { pub v: &'a [Vertex], pub i: &'a [u32] }
pub struct Kind<'a> { pub bones: &'a [Bone], pub parts: Vec<Part<'a>> }
/// `inside`: the arm ends in the glove, as bare skin does; otherwise a sleeve lies over it. Only changed meshes are given.
pub struct Fit { pub inside: bool, /// How much wider the arm is than the glove where both are, in metres.
    pub over: f32, pub arm: Vec<Option<Vec<Vertex>>>, pub glove: Vec<Option<Vec<Vertex>>> }

/// One forearm at rest: the way from the elbow to the wrist and two directions across.
struct Side { elbow: Vec3, wrist: Vec3, a: Vec3, x: Vec3, y: Vec3, long: f32, low: [usize; 3], hand: usize, mine: Vec<bool> }
impl Side {
    fn new(bones: &[Bone], side: &str) -> Option<Side> {
        let g = rest(bones); let find = |n: &str| bones.iter().position(|b| b.name.eq_ignore_ascii_case(&format!("{n}_{side}"))).or_else(|| bones.iter().position(|b| b.name.eq_ignore_ascii_case(&n.replacen("lower", &format!("lower_{side}"), 1))));
        let low = [find("arm_lower")?, find("arm_lower_TWIST")?, find("arm_lower_TWIST1")?]; let hand = find("hand")?;
        let still = |i: usize| bones[i].inv.map_or(g[i], |m| Mat4::from_cols_array(&m).inverse()).w_axis.truncate(); let (elbow, wrist) = (still(low[0]), still(hand));
        let a = (wrist - elbow).normalize(); let x = a.cross(Vec3::Y).normalize(); let mut mine = vec![false; bones.len()]; for (i, b) in bones.iter().enumerate() { mine[i] = i == low[0] || b.parent >= 0 && mine[b.parent as usize]; }
        Some(Side { elbow, wrist, a, x, y: a.cross(x), long: elbow.distance(wrist), low, hand, mine })
    }
    /// How far past the wrist, the angle and the distance from the middle of the forearm.
    fn at(&self, p: Vec3) -> (f32, f32, f32) { let q = p - self.wrist; let t = q.dot(self.a); let f = q - self.a * t; (t, f.dot(self.y).atan2(f.dot(self.x)), f.length()) }
    fn near(&self, v: &Vertex) -> bool { let (t, _, r) = self.at(v.place()); t > LOW && t < 0.07 && r < 0.10 && v.bones().iter().zip(v.weights()).filter(|(j, _)| self.mine.get(**j as usize) == Some(&true)).map(|(_, w)| w as u32).sum::<u32>() > 127 }
}

/// The outermost surface around a wrist, or -1 where there is none.
#[derive(Clone)]
struct Round(Vec<f32>);
impl Round {
    fn cell(t: f32, angle: f32) -> Option<usize> { let r = ((t - LOW) / STEP).floor(); if !(0.0..ROWS as f32).contains(&r) { return None; } let c = ((angle / std::f32::consts::TAU + 1.0) * ROUND as f32) as usize % ROUND; Some(r as usize * ROUND + c) }
    fn of(s: &Side, parts: &[(Vec<Vec3>, Vec<bool>, &[u32])]) -> Round {
        let mut o = Round(vec![-1.0; ROWS * ROUND]); for (p, near, i) in parts { samples(p, near, i, |q, _| { let (t, angle, r) = s.at(q); if let Some(c) = Self::cell(t, angle) { o.0[c] = o.0[c].max(r); } }); } o
    }
    /// Where a glove is open, a lining or the end of a strap inside it is not its surface.
    fn outer(mut self) -> Round {
        for row in self.0.chunks_mut(ROUND) { let mut l: Vec<f32> = row.iter().copied().filter(|x| *x > 0.0).collect(); if l.is_empty() { continue; } l.sort_by(f32::total_cmp); let least = l[l.len() / 2] * 0.65; for x in row { if *x < least { *x = -1.0; } } } self
    }
    /// Closes gaps around the arm where most of the way round is known.
    fn whole(self) -> Round {
        let mut o = self.outer();
        for r in 0..ROWS { let row = o.0[r * ROUND..][..ROUND].to_vec(); if row.iter().filter(|x| **x > 0.0).count() * 5 < ROUND * 2 { o.0[r * ROUND..][..ROUND].fill(-1.0); continue; }
            for c in 0..ROUND { if row[c] > 0.0 { continue; } let go = |d: usize| (1..ROUND).find_map(|k| { let v = row[(c + k * d) % ROUND]; (v > 0.0).then_some((k as f32, v)) }).unwrap(); let ((i, a), (j, b)) = (go(1), go(ROUND - 1)); o.0[r * ROUND + c] = (a * j + b * i) / (i + j); } }
        o
    }
    /// Where this begins (`first`) or ends, for every step around it. The end of a sleeve is folded in and closed: what lies there is much narrower than its opening and does not count.
    fn edges(&self, first: bool) -> Vec<Option<usize>> {
        (0..ROUND).map(|c| { let v = |r: usize| self.0[r * ROUND + c]; if first { return (0..ROWS).find(|r| v(*r) > 0.0); } (0..ROWS).rev().find(|r| v(*r) > 0.0 && v(*r) >= 0.86 * (r.saturating_sub(12)..*r).map(v).fold(0.0, f32::max)) }).collect()
    }
    /// How far out an arm may reach that has to stay within this glove, from where it begins towards the hand.
    fn room(&self) -> Round {
        let mut o = Round(vec![1.0; ROWS * ROUND]); let edges = self.edges(true);
        for c in 0..ROUND { let v = |r: usize| self.0[r * ROUND + c]; let Some(edge) = edges[c] else { continue };
            for r in 0..ROWS { let d = (r as f32 - edge as f32) * STEP; // positive under the cover
                let cover = if d < 0.0 { v(edge) } else if v(r) > 0.0 { v(r) } else { continue }; o.0[r * ROUND + c] = if d < 0.0 { cover - 0.003 - d * 3.0 } else { cover - 0.003 - 0.25 * d.min(0.04) }; } }
        let l = o.0.clone(); for r in 0..ROWS { for c in 0..ROUND { for (i, j) in [(r.saturating_sub(1), c), ((r + 1).min(ROWS - 1), c), (r, (c + 1) % ROUND), (r, (c + ROUND - 1) % ROUND)] { let k = r * ROUND + c; o.0[k] = o.0[k].min(l[i * ROUND + j]); } } } o
    }
}

/// What only lies on an arm, like a bracelet or a watch: pieces of their own that begin near the wrist.
fn trinkets(s: &Side, p: &[Vec3], near: &[bool], i: &[u32]) -> Vec<bool> {
    let mut at = std::collections::HashMap::new(); let mut up: Vec<usize> = (0..p.len()).map(|k| if near[k] { *at.entry((p[k] * 20000.0).round().as_ivec3()).or_insert(k) } else { k }).collect();
    fn root(up: &mut [usize], mut k: usize) -> usize { while up[k] != k { up[k] = up[up[k]]; k = up[k]; } k }
    for t in i.chunks_exact(3) { if t.iter().any(|k| !near[*k as usize]) { continue; } for k in 1..3 { let (a, b) = (root(&mut up, t[0] as usize), root(&mut up, t[k] as usize)); up[a] = b; } }
    let mut span = vec![(f32::MAX, f32::MIN); p.len()]; for k in 0..p.len() { if near[k] { let r = root(&mut up, k); let t = s.at(p[k]).0; span[r] = (span[r].0.min(t), span[r].1.max(t)); } } (0..p.len()).map(|k| near[k] && span[root(&mut up, k)].0 > -0.08).collect()
}
/// Goes over triangles in steps of about two millimetres.
fn samples(p: &[Vec3], near: &[bool], i: &[u32], mut f: impl FnMut(Vec3, [(usize, f32); 3])) {
    for t in i.chunks_exact(3) { let t = [t[0] as usize, t[1] as usize, t[2] as usize]; if t.iter().any(|k| !near[*k]) { continue; } let [a, b, c] = t.map(|k| p[k]); let n = (a.distance(b).max(b.distance(c)).max(c.distance(a)) / 0.002).ceil().clamp(1.0, 40.0) as usize;
        for u in 0..=n { for v in 0..=n - u { let (x, y) = (u as f32 / n as f32, v as f32 / n as f32); let z = 1.0 - x - y; f(a * x + b * y + c * z, [(t[0], x), (t[1], y), (t[2], z)]); } } }
}
/// Lets a table over the forearm change by no more than a little from one place to the next, always downwards.
/// Where nobody sees it, under the cover, it may change faster.
fn even(l: &mut [f32], hidden: &[bool]) {
    const ALONG: [f32; 2] = [0.012, 0.08]; const ABOUT: f32 = 0.025;
    for _ in 0..2 {
        for r in 0..ROWS { for c in 0..ROUND * 2 { let (a, b) = (r * ROUND + c % ROUND, r * ROUND + (c + 1) % ROUND); l[b] = l[b].min(l[a] + ABOUT); } for c in (0..ROUND * 2).rev() { let (a, b) = (r * ROUND + (c + 1) % ROUND, r * ROUND + c % ROUND); l[b] = l[b].min(l[a] + ABOUT); } }
        for c in 0..ROUND { let along = |r: usize| ALONG[hidden[r * ROUND + c] as usize]; for r in 1..ROWS { l[r * ROUND + c] = l[r * ROUND + c].min(l[(r - 1) * ROUND + c] + along(r)); } for r in (0..ROWS - 1).rev() { l[r * ROUND + c] = l[r * ROUND + c].min(l[(r + 1) * ROUND + c] + along(r)); } }
    }
}
/// A table over the forearm between its places.
fn spread(l: &[f32], t: f32, angle: f32) -> f32 {
    let (r, c) = (((t - LOW) / STEP - 0.5).clamp(0.0, ROWS as f32 - 1.001), (angle / std::f32::consts::TAU + 1.0) * ROUND as f32 - 0.5); let (i, j) = (r as usize, c.floor()); let (x, y) = (r - i as f32, c - j); let j = j as usize; let at = |r: usize, c: usize| l[r * ROUND + c % ROUND];
    (at(i, j) * (1.0 - y) + at(i, j + 1) * y) * (1.0 - x) + (at(i + 1, j) * (1.0 - y) + at(i + 1, j + 1) * y) * x
}
fn soft(a: f32, b: f32, x: f32) -> f32 { let x = ((x - a) / (b - a)).clamp(0.0, 1.0); x * x * (3.0 - 2.0 * x) }
type Loose<'a> = Vec<(Vec<Vec3>, Vec<bool>, &'a [u32])>;
fn loose<'a>(s: &Side, k: &Kind<'a>) -> Loose<'a> { k.parts.iter().map(|p| (p.v.iter().map(Vertex::place).collect(), p.v.iter().map(|v| s.near(v)).collect(), p.i)).collect() }

/// The same without what only lies on the arm.
fn skin<'a>(s: &Side, l: &Loose<'a>) -> Loose<'a> { l.iter().map(|(p, near, i)| { let t = trinkets(s, p, near, i); (p.clone(), near.iter().zip(t).map(|(n, t)| *n && !t).collect(), *i) }).collect() }

/// Turns of the hand as they happen: around the forearm, up or down, and aside, in degrees. Picked from 714 hands in two demos (`TURNS=1` prints them)
/// so that nearly every one of them is close to one of these; a hand that holds a rifle from below is bent by more than fifty degrees.
const POSES: [(f32, f32, f32); 24] = [(30.0, 12.0, 19.0), (-8.0, 1.0, -4.0), (45.0, -1.0, 31.0), (6.0, 14.0, -28.0), (-103.0, -8.0, -58.0), (-7.0, 4.0, 21.0), (47.0, 17.0, 0.0), (-31.0, 35.0, -30.0), (-54.0, 13.0, -28.0), (-72.0, 17.0, -50.0), (-81.0, 9.0, -22.0), (70.0, 22.0, 19.0), (16.0, 32.0, 25.0), (-22.0, 17.0, -52.0), (-14.0, 30.0, -2.0), (27.0, 1.0, 8.0), (1.0, -26.0, -11.0), (31.0, -1.0, -20.0), (-27.0, 31.0, 14.0), (56.0, -14.0, -8.0), (17.0, -25.0, 21.0), (78.0, -18.0, 12.0), (-11.0, 34.0, -21.0), (-78.0, 43.0, -59.0)];
fn pose(s: &Side, bones: &[Bone], (turn, up, aside): (f32, f32, f32)) -> Vec<Mat4> {
    let about = |q: Quat| Mat4::from_translation(s.wrist) * Mat4::from_quat(q) * Mat4::from_translation(-s.wrist); let t = |f: f32| Quat::from_axis_angle(s.a, (turn * f).to_radians()); let hand = Quat::from_axis_angle(s.x, up.to_radians()) * Quat::from_axis_angle(s.y, aside.to_radians()) * t(1.0);
    (0..bones.len()).map(|i| { let mut j = i; loop { if j == s.hand { return about(hand); } if j == s.low[2] { return about(t(1.0)); } if j == s.low[1] { return about(t(0.5)); } let p = bones[j].parent; if p < 0 { return Mat4::IDENTITY; } j = p as usize; } }).collect()
}
/// Where a corner at `p` goes in a pose. `turn`: the forearm turns little by little, as the shader does it for bare arms.
fn put(s: &Side, m: &[Mat4], v: &Vertex, p: Vec3, turn: Option<f32>) -> Vec3 {
    let f = soft(0.05, 0.6, (p - s.elbow).dot(s.a) / s.long); v.bones().iter().zip(v.weights()).map(|(j, w)| { let j = *j as usize; w as f32 / 255.0 * if let (Some(turn), true) = (turn, s.low.contains(&j)) { s.wrist + Quat::from_axis_angle(s.a, (turn * f).to_radians()) * (p - s.wrist) } else { m[j].transform_point3(p) } }).sum()
}

/// For `TURNS=1`: how far the hands of a drawn character are turned against the forearms, as the turns below are given.
pub fn turns(bones: &[Bone], m: impl Fn(usize) -> Mat4) -> String {
    ["L", "R"].iter().filter_map(|n| Some((n, Side::new(bones, n)?))).map(|(n, s)| { let back = m(s.low[0]).inverse(); let of = |i: usize| { let q = Quat::from_mat4(&(back * m(i))).normalize(); let along = Vec3::new(q.x, q.y, q.z).dot(s.a); let t = Quat::from_xyzw(s.a.x * along, s.a.y * along, s.a.z * along, q.w).normalize(); let wrap = |a: f32| (a.to_degrees() + 540.0).rem_euclid(360.0) - 180.0; let (axis, angle) = (q * t.conjugate()).to_axis_angle(); let v = axis * wrap(angle); (wrap(2.0 * along.atan2(q.w)), v.dot(s.x), v.dot(s.y)) };
        let (h, a, b) = (of(s.hand), of(s.low[1]), of(s.low[2])); format!("TURNS {n} {:.0} {:.0} {:.0} half {:.0} full {:.0}", h.0, h.1, h.2, a.0, b.0) }).collect::<Vec<_>>().join("\n")
}

/// Whether a place on a glove belongs to its cuff; the palm lies free.
fn below(s: &Side, was: &[Vec3], w: &[(usize, f32); 3]) -> bool { s.at(w.iter().map(|(v, w)| was[*v] * *w).sum()).0 < 0.004 }

/// Draws the cuff of a glove in under a sleeve, only where it comes through in some turn of the hand and only as far as it does. What is seen of the glove stays as it is made.
fn tuck(a: &Side, g: &Side, arm: &Kind, glove: &Kind, p: &Loose, q: &Loose, cover: &Round) -> Vec<(usize, usize, Vec3, f32)> {
    let over: Vec<(Vec<Mat4>, Round, Vec<Option<usize>>)> = POSES.par_iter().map(|t| { let m = pose(a, arm.bones, *t); let x: Loose = arm.parts.iter().zip(p).map(|(k, (l, near, i))| (k.v.iter().zip(l).zip(near).map(|((v, l), n)| if *n { put(a, &m, v, *l, None) } else { *l }).collect(), near.clone(), *i)).collect(); let r = Round::of(a, &x).outer(); let e = r.edges(false); (pose(g, glove.bones, *t), r, e) }).collect();
    let mut hidden = vec![false; ROWS * ROUND]; for (c, edge) in cover.edges(false).into_iter().enumerate() { if let Some(e) = edge { for r in 0..e.saturating_sub(2) { hidden[r * ROUND + c] = true; } } }
    let mut draw = vec![1.0f32; ROWS * ROUND]; let cell = |v: Vec3| { let (t, angle, _) = g.at(v); Round::cell(t.clamp(LOW, LOW + (ROWS as f32 - 0.5) * STEP), angle).unwrap() };
    let shrunk = |draw: &[f32], v: Vec3| { let (t, angle, _) = g.at(v); let q = v - g.wrist; let along = g.a * q.dot(g.a); g.wrist + along + (q - along) * spread(draw, t, angle) };
    for _ in 0..10 {
        even(&mut draw, &hidden); let new: Vec<Vec<Vec3>> = q.iter().map(|(l, near, _)| l.iter().zip(near).map(|(v, n)| if *n { shrunk(&draw, *v) } else { *v }).collect()).collect();
        let less = over.par_iter().map(|(m, cover, edge)| { let mut less = vec![1.0f32; ROWS * ROUND];
            for ((k, (was, near, i)), new) in glove.parts.iter().zip(q).zip(&new) { let now: Vec<Vec3> = k.v.iter().zip(new).zip(near).map(|((v, l), n)| if *n { put(g, m, v, *l, None) } else { *l }).collect();
                samples(&now, near, i, |x, w| { if !below(g, was, &w) { return; } let (t, angle, r) = g.at(x); let Some(c) = Round::cell(t, angle) else { return }; let Some(e) = edge[c % ROUND] else { return }; if c / ROUND + 1 >= e || t > 0.015 { return; } let most = cover.0[c] - 0.0015; if cover.0[c] < 0.0 || r <= most + 0.0002 || r < 1e-4 { return; }
                    let k = most.max(0.005) / r; for (v, w) in w { if w < 0.15 { continue; } let c = cell(was[v]); less[c] = less[c].min(1.0 - (1.0 - k) * (w * 1.6).min(1.0)); } }); }
            less }).reduce(|| vec![1.0; ROWS * ROUND], |mut x, y| { for (x, y) in x.iter_mut().zip(y) { *x = x.min(y); } x });
        if less.iter().all(|x| *x > 0.998) { break; } for (d, l) in draw.iter_mut().zip(less) { *d *= l; }
    }
    even(&mut draw, &hidden); if draw.iter().all(|d| *d > 0.995) { return vec![]; }
    q.iter().enumerate().flat_map(|(m, (l, near, _))| (0..l.len()).filter(|k| near[*k]).map(|k| (m, k, shrunk(&draw, l[k]), 0.0)).collect::<Vec<_>>()).collect()
}

/// Fits an arm and a glove to each other. None if they do not meet.
pub fn fit(arm: &Kind, glove: &Kind) -> Option<Fit> {
    let sides: Vec<(Side, Side)> = ["L", "R"].iter().filter_map(|s| Some((Side::new(arm.bones, s)?, Side::new(glove.bones, s)?))).collect();
    let mut both: Vec<(Loose, Loose, Round, Round)> = sides.par_iter().map(|(a, g)| { let (p, q) = (loose(a, arm), loose(g, glove)); let (x, y) = (Round::of(a, &skin(a, &p)), Round::of(g, &q)); (p, q, x, y) }).collect();
    let (mut sum, mut n) = (0.0f32, 0); for (_, _, a, g) in &both { for (x, y) in a.0.iter().zip(&g.0) { if *x > 0.0 && *y > 0.0 { sum += x - y; n += 1; } } } if n < 60 { return None; }
    let over = sum / n as f32; let inside = over < 0.0; let mut out = Fit { inside, over, arm: arm.parts.iter().map(|_| None).collect(), glove: glove.parts.iter().map(|_| None).collect() };
    let moved: Vec<Vec<(usize, usize, Vec3, f32)>> = sides.par_iter().zip(&mut both).map(|((a, g), (p, q, x, y))| {
        if !inside { return tuck(a, g, arm, glove, p, q, &x.clone().outer()); }
        let (s, own, l, cover) = (a, x.clone().whole(), p, y.clone().whole()); let room = cover.room();
        // Some arms end before the glove does, and a hole in the back of it shows the ground.
        let end = (0..ROWS).rev().find(|r| own.0[r * ROUND] > 0.0).map_or(0.0, |r| LOW + (r as f32 + 1.0) * STEP); let far = (0.012 - end).clamp(0.0, 0.035); let stretch = |t: f32| t + far * soft(end - 0.03, end, t);
        // Bracelets go up the arm as far as the glove needs it, and fit it there.
        let on: Vec<Vec<bool>> = l.iter().map(|(p, near, i)| trinkets(s, p, near, i)).collect(); let last = l.iter().zip(&on).flat_map(|(x, on)| x.0.iter().zip(on)).filter(|x| *x.1).map(|x| s.at(*x.0).0).fold(f32::MIN, f32::max);
        let mut begins: Vec<usize> = (0..ROUND).filter_map(|c| (0..ROWS).find(|r| cover.0[r * ROUND + c] > 0.0)).collect(); begins.sort(); let up = begins.get(begins.len() / 3).map_or(0.0, |r| (LOW + *r as f32 * STEP - 0.002 - last).clamp(-0.06, 0.0));
        for ((pos, near, _), on) in l.iter_mut().zip(&on) { for ((v, near), on) in pos.iter_mut().zip(near.iter()).zip(on) { if !*near { continue; } let (t, angle, _) = s.at(*v);
            if *on { let (was, now) = (spread(&own.0, t, angle), spread(&own.0, t + up, angle)); let q = *v - s.wrist; let along = s.a * q.dot(s.a); *v = s.wrist + along + s.a * up + (q - along) * if was > 0.01 && now > 0.01 { now / was } else { 1.0 }; } else { *v += s.a * (stretch(t) - t); } } }
        // How much is drawn in, changing little by little from place to place: what lies on the skin moves with it, and the arm grows no waist.
        let mut room = room; for c in 0..ROUND { let Some(e) = (0..ROWS).find(|r| cover.0[r * ROUND + c] > 0.0 && own.0[r * ROUND + c] > 0.0) else { continue }; let k = own.0[e * ROUND + c].min(room.0[e * ROUND + c]); for r in 0..e { let x = &mut room.0[r * ROUND + c]; let d = (e - r) as f32 * STEP; *x = x.min(k + (d * 0.3).max(0.012) + (d - 0.08).max(0.0) * 3.0); } } // some arms swell all at once behind the wrist; farther up there may be a sleeve
        let mut draw: Vec<f32> = own.0.iter().zip(&room.0).map(|(o, r)| if *o > 0.0 { (r.max(0.005) / o).min(1.0) } else { 1.0 }).collect();
        let shrunk = |draw: &[f32], v: Vec3| { let (t, angle, _) = s.at(v); let whole = soft(LOW, LOW + 0.05, t); let q = v - s.wrist; let along = s.a * q.dot(s.a); s.wrist + along + (q - along) * (1.0 + (spread(draw, t, angle) - 1.0) * whole) };
        let mut hidden = vec![false; ROWS * ROUND]; for (c, edge) in cover.edges(true).into_iter().enumerate() { if let Some(e) = edge { for r in 0..ROWS { hidden[r * ROUND + c] = r > e + 2; } } }
        let bare = skin(s, l);
        for _ in 0..12 { even(&mut draw, &hidden); let mut any = false; let mut next = draw.clone();
            for ((pos, near, i), (_, skin, _)) in l.iter().zip(&bare) { let new: Vec<Vec3> = pos.iter().zip(near).map(|(v, n)| if *n { shrunk(&draw, *v) } else { *v }).collect();
                samples(&new, skin, i, |q, w| { let (t, angle, r) = s.at(q); let Some(c) = Round::cell(t, angle) else { return }; let most = room.0[c]; if r <= most + 0.0002 || r < 1e-4 { return; } any = true; let k = most.max(0.005) / r;
                    for (v, w) in w { if w < 0.15 { continue; } let (t, angle, _) = s.at(pos[v]); let c = Round::cell(t.clamp(LOW, LOW + (ROWS as f32 - 0.5) * STEP), angle).unwrap(); next[c] = next[c].min(draw[c] * (1.0 - (1.0 - k) * (w * 1.6).min(1.0))); } }); }
            draw = next; if !any { break; } }
        even(&mut draw, &hidden);
        l.iter().enumerate().map(|(m, (pos, near, _))| (0..pos.len()).filter(|k| near[*k]).map(|k| { let p = shrunk(&draw, pos[k]); (m, k, p, soft(0.88, 1.02, (p - s.elbow).dot(s.a) / s.long)) }).collect::<Vec<_>>()).collect::<Vec<_>>().concat()
    }).collect();
    let from = if inside { arm } else { glove }; let to = if inside { &mut out.arm } else { &mut out.glove };
    for ((a, _), l) in sides.iter().zip(moved) { for (m, k, p, but) in l { let v = &mut to[m].get_or_insert_with(|| from.parts[m].v.to_vec())[k]; v.put(p); if inside { v.hand_over(a.hand, a.low[2], but); } } }
    Some(out)
}

/// How thick a glove stays where it comes out of a sleeve: the thinnest place up to five centimetres before the edge of the sleeve, as part of what it was.
fn seen(arm: &Kind, glove: &Kind, f: &Fit) -> f32 {
    ["L", "R"].iter().filter_map(|s| Some((Side::new(arm.bones, s)?, Side::new(glove.bones, s)?))).map(|(a, b)| {
        fn of<'a>(k: &Kind<'a>, s: &Side, new: &[Option<Vec<Vertex>>]) -> Loose<'a> { loose(s, k).into_iter().zip(new).map(|((p, near, i), n)| (n.as_ref().map_or(p, |v| v.iter().map(Vertex::place).collect()), near, i)).collect() }
        let none: Vec<Option<Vec<Vertex>>> = glove.parts.iter().map(|_| None).collect(); let cover = Round::of(&a, &of(arm, &a, &f.arm)).outer(); let (was, now) = (Round::of(&b, &of(glove, &b, &none)), Round::of(&b, &of(glove, &b, &f.glove)));
        let edge: Vec<usize> = cover.edges(false).into_iter().map(|e| e.unwrap_or(ROWS)).collect();
        (0..20).map(|d| { let (mut x, mut y) = (0.0, 0.0); for c in 0..ROUND { let r = edge[c] + 1 + d; if r >= ROWS { continue; } let (i, j) = (was.0[r * ROUND + c], now.0[r * ROUND + c]); if i > 0.0 { x += i; y += j.max(0.0); } } if x > 0.0 { y / x } else { 1.0 } }).fold(1.0, f32::min) }).fold(1.0, f32::min)
}

/// For `--cuffs`: every character with all gloves in the turns of the hand above; how far what should be inside comes out, before and after, in millimetres, and how thick the wrist stays.
pub fn check(home: &std::path::Path, only: &[String]) -> anyhow::Result<()> {
    let looks = home.join("cache/looks"); struct Own { name: String, bones: Vec<Bone>, parts: Vec<(String, String, Vec<Vertex>, Vec<u32>)> }
    let load = |n: &str| -> anyhow::Result<Own> { let (bones, parts) = crate::store::raw(&looks.join(n))?; Ok(Own { name: n.rsplit('~').next().unwrap().replace("glove_", ""), bones, parts }) };
    let kind = |o: &'static Own, of: &str| Kind { bones: &o.bones, parts: o.parts.iter().filter(|p| p.0.starts_with(of)).map(|p| Part { v: &p.2, i: &p.3 }).collect() };
    let mut names: Vec<String> = std::fs::read_dir(&looks)?.flatten().map(|e| e.file_name().to_string_lossy().into_owned()).filter(|n| n.starts_with("agents")).collect(); names.sort();
    let gloves: &'static Vec<Own> = Box::leak(Box::new(names.iter().filter(|n| n.contains("~glove_")).filter_map(|n| load(n).ok()).collect())); names.retain(|n| !n.contains("~glove_") && (only.is_empty() || only.iter().any(|o| n.ends_with(o.as_str()))));
    let rows: Vec<Option<String>> = names.par_iter().map(|n| { let own: &'static Own = Box::leak(Box::new(load(n).ok()?)); let arm = kind(own, "thirdperson_body"); let bare = own.parts.iter().any(|p| p.0 == "thirdperson_body" && p.1.starts_with("bare_arm")); let mut line = String::new(); let mut thin = [1.0f32; 2]; let mut time = 0.0;
        for (g, glove) in std::iter::once(("default", kind(own, "thirdperson_default_gloves"))).chain(gloves.iter().map(|g| (g.name.as_str(), kind(g, "worldmodel")))) {
            let t0 = std::time::Instant::now(); let Some(f) = fit(&arm, &glove) else { line += &format!(" {:.4}: apart", g); continue }; time += t0.elapsed().as_secs_f64() * 1000.0; let mut worst = [0.0f32; 2]; let mut slim = 1.0f32;
            for side in ["L", "R"] { let (Some(a), Some(b)) = (Side::new(arm.bones, side), Side::new(glove.bones, side)) else { continue }; let near = |s: &Side, k: &Kind| k.parts.iter().map(|p| p.v.iter().map(|v| s.near(v)).collect::<Vec<bool>>()).collect::<Vec<_>>(); let (mut na, ng) = (near(&a, &arm), near(&b, &glove)); let was = loose(&b, &glove); if f.inside { na = skin(&a, &loose(&a, &arm)).into_iter().map(|x| x.1).collect(); }
                for p in &POSES { let (ma, mg) = (pose(&a, arm.bones, *p), pose(&b, glove.bones, *p));
                    for new in [false, true] { let turn = (if new { f.inside } else { bare }).then_some(p.0);
                        let x: Loose = arm.parts.iter().enumerate().map(|(k, q)| (f.arm[k].as_deref().filter(|_| new).unwrap_or(q.v).iter().map(|v| put(&a, &ma, v, v.place(), turn)).collect(), na[k].clone(), q.i)).collect(); let y: Loose = glove.parts.iter().enumerate().map(|(k, q)| (f.glove[k].as_deref().filter(|_| new).unwrap_or(q.v).iter().map(|v| put(&b, &mg, v, v.place(), None)).collect(), ng[k].clone(), q.i)).collect();
                        let mut round = Round::of(&b, &y); if !f.inside { round.0.fill(-1.0); for ((p, near, i), was) in y.iter().zip(&was) { samples(p, near, i, |q, w| { if !below(&b, &was.0, &w) { return; } let (t, angle, r) = b.at(q); if let Some(c) = Round::cell(t, angle) { round.0[c] = round.0[c].max(r); } }); } }
                        let (x, y) = (Round::of(&a, &x), round); let (x, y) = if f.inside { (x, y.outer()) } else { (x.outer(), y) }; let still = Round::of(&a, &skin(&a, &loose(&a, &arm))); let (into, cover) = if f.inside { (&x, &y) } else { (&y, &x) }; let ends = cover.edges(false); for c in 0..ROUND { let last = if f.inside { 0 } else { ends[c].unwrap_or(0) }; for r in 0..if f.inside { ROWS } else { last.saturating_sub(1).min(86) } { let (i, c) = (into.0[r * ROUND + c], cover.0[r * ROUND + c]); if i > 0.0 && c > 0.0 { worst[new as usize] = worst[new as usize].max(i - c); } } }
                        let mean = |r: &Round| { let l: Vec<f32> = r.0.iter().zip(&y.0).skip(ROUND * 50).take(ROUND * 22).filter(|(x, g)| **x > 0.0 && **g < 0.0).map(|(x, _)| *x).collect(); l.iter().sum::<f32>() / l.len().max(1) as f32 }; if f.inside { let k = mean(&x) / mean(&still); thin[new as usize] = thin[new as usize].min(k); if new { slim = slim.min(k); } } } } }
            if !f.inside { slim = seen(&arm, &glove, &f); thin[1] = thin[1].min(slim); }
            line += &format!("  {:.4} {}{:+.0}: {:.0}>{:.0} {:.0}%", g, if f.inside { "in" } else { "OVER" }, f.over * 1000.0, worst[0] * 1000.0, worst[1] * 1000.0, slim * 100.0); }
        Some(format!("{:<28}{} {:.0}>{:.0}% {:.0}ms {line}", n.rsplit('~').next().unwrap(), if bare { " bare" } else { "" }, thin[0] * 100.0, thin[1] * 100.0, time / 9.0)) }).collect();
    for r in rows.into_iter().flatten() { println!("{r}"); } Ok(())
}
