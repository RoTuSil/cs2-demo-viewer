//! Bodies of the dead: fifteen heavy parts held together by joints, thrown by the shot that killed them.
//! Masses, shapes and joint limits are the game's. Every fall is worked out once and kept, so it can be played, paused and rewound.
use crate::anim::{Bone, Xf, mix};
use crate::collide::Collision;
use glam::{DQuat, DVec3, Vec3, dvec3};
use serde::Deserialize;
use std::collections::HashMap;
use std::rc::Rc;
use std::time::Instant;

const STEP: f64 = 1.0 / 64.0; const SUB: usize = 10; const GRAVITY: f64 = 20.32; const IN: f64 = 0.0254; const LONG: f64 = 6.0; // seconds, per second, m/s2 (800 units), metres per unit, seconds
const GRIP: f64 = 0.7; const FIT: f64 = 0.5; // friction of bodies on the ground; seconds in which joints bent too far come back

#[derive(Deserialize)]
struct PartInfo { bone: String, mass: f64, inertia: f64, damp: f64, balls: Vec<[f64; 4]> }
#[derive(Deserialize)]
struct JointInfo { a: usize, b: usize, fa: [f64; 7], fb: [f64; 7], hinge: bool, swing: f64, twist: [f64; 2], friction: f64 }
#[derive(Deserialize)]
pub struct Info { parts: Vec<PartInfo>, joints: Vec<JointInfo> }

struct Part { bone: usize, com: DVec3, mass: f64, turn: f64, slow: f64, balls: Vec<(DVec3, f64)>, size: f64 }
struct Joint { a: usize, b: usize, pa: DVec3, pb: DVec3, qa: DQuat, qb: DQuat, hinge: bool, swing: f64, twist: [f64; 2], grip: f64 }
/// The game's description fitted to a skeleton: numbers of the bones, metres instead of units.
pub struct Plan { parts: Vec<Part>, joints: Vec<Joint>, pub by: HashMap<String, usize>, pub of: HashMap<usize, usize> }

impl Plan {
    pub fn new(info: Info, bones: &[Bone]) -> Rc<Plan> {
        let (mut parts, mut from, mut by, mut of) = (Vec::<Part>::new(), HashMap::new(), HashMap::new(), HashMap::new());
        for (i, p) in info.parts.iter().enumerate() {
            let Some(bone) = bones.iter().position(|b| b.name.eq_ignore_ascii_case(&p.bone)) else { continue };
            let s: Vec<(DVec3, f64)> = p.balls.iter().map(|b| (dvec3(b[0], b[1], b[2]) * IN, b[3] * IN)).collect();
            let com = s.iter().map(|b| b.0).sum::<DVec3>() / s.len() as f64;
            let (r, h) = (s[0].1, s.last().unwrap().0.distance(s[0].0));
            from.insert(i, parts.len()); by.insert(p.bone.to_lowercase(), parts.len()); of.insert(bone, parts.len());
            parts.push(Part { bone, com, mass: p.mass, turn: p.inertia * p.mass * (0.4 * r * r + h * h / 12.0), slow: p.damp, balls: s.iter().map(|b| (b.0 - com, b.1)).collect(), size: h / 2.0 + r });
        }
        let joints = info.joints.iter().filter_map(|j| {
            let (a, b) = (*from.get(&j.a)?, *from.get(&j.b)?);
            let (at, q) = (|f: &[f64; 7], p: &Part| dvec3(f[0], f[1], f[2]) * IN - p.com, |f: &[f64; 7]| DQuat::from_xyzw(f[3], f[4], f[5], f[6]));
            Some(Joint { a, b, pa: at(&j.fa, &parts[a]), pb: at(&j.fb, &parts[b]), qa: q(&j.fa), qb: q(&j.fb), hinge: j.hinge, swing: j.swing, twist: j.twist, grip: j.friction })
        }).collect();
        Rc::new(Plan { parts, joints, by, of })
    }
}

/// Speed of the player in metres per second, the part that was hit, and the push it got in kg m/s.
pub struct Push { pub velocity: Vec3, pub part: Option<usize>, pub force: Vec3 }

pub struct Ragdoll { plan: Rc<Plan>, x: Vec<DVec3>, q: Vec<DQuat>, v: Vec<DVec3>, w: Vec<DVec3>, x0: Vec<DVec3>, q0: Vec<DQuat>, slack: Vec<[f64; 3]>, near: Vec<Vec<u32>>, time: f64, rest: u32, done: bool, frames: Vec<Vec<Xf>> }

fn bend(j: &Joint, q: &[DQuat]) -> (f64, f64, DVec3, DVec3) {
    let (a, b) = (q[j.a] * j.qa, q[j.b] * j.qb);
    let (r, s, d) = (a * DVec3::Z, b * DVec3::Z, a.conjugate() * b);
    let mut twist = 2.0 * d.z.atan2(d.w);
    if twist > std::f64::consts::PI { twist -= std::f64::consts::TAU; } else if twist < -std::f64::consts::PI { twist += std::f64::consts::TAU; }
    (r.dot(s).clamp(-1.0, 1.0).acos(), twist, r, s)
}

/// Point of a triangle closest to `p`.
fn closest(v: &[DVec3; 3], p: DVec3) -> DVec3 {
    let (u, w, q) = (v[1] - v[0], v[2] - v[0], p - v[0]);
    let at = |s: f64, t: f64| v[0] + u * s + w * t;
    let (d1, d2) = (u.dot(q), w.dot(q));
    if d1 <= 0.0 && d2 <= 0.0 { return v[0]; }
    let q1 = q - u; let (d3, d4) = (u.dot(q1), w.dot(q1));
    if d3 >= 0.0 && d4 <= d3 { return at(1.0, 0.0); }
    let c = d1 * d4 - d3 * d2;
    if c <= 0.0 && d1 >= 0.0 && d3 <= 0.0 { return at(d1 / (d1 - d3), 0.0); }
    let q2 = q - w; let (d5, d6) = (u.dot(q2), w.dot(q2));
    if d6 >= 0.0 && d5 <= d6 { return at(0.0, 1.0); }
    let b = d5 * d2 - d1 * d6;
    if b <= 0.0 && d2 >= 0.0 && d6 <= 0.0 { return at(0.0, d2 / (d2 - d6)); }
    let a = d3 * d6 - d5 * d4;
    if a <= 0.0 && d4 - d3 >= 0.0 && d5 - d6 >= 0.0 { let k = (d4 - d3) / (d4 - d3 + (d5 - d6)); return at(1.0 - k, k); }
    let k = 1.0 / (a + b + c);
    at(b * k, c * k)
}

impl Ragdoll {
    /// `g` holds the places of all bones in the world at the moment of death.
    pub fn new(plan: Rc<Plan>, g: &[Xf], push: &Push) -> Ragdoll {
        let n = plan.parts.len();
        let q: Vec<DQuat> = plan.parts.iter().map(|p| g[p.bone].q.as_dquat().normalize()).collect();
        let x = plan.parts.iter().zip(&q).map(|(p, q)| g[p.bone].t.as_dvec3() + *q * p.com).collect();
        let mut v = vec![push.velocity.as_dvec3(); n];
        if let Some(p) = push.part { v[p] += push.force.as_dvec3() / plan.parts[p].mass; }
        // How far each joint starts beyond its limits: living arms bend further than the game's ragdoll allows.
        let slack = plan.joints.iter().map(|j| { let (swing, twist, ..) = bend(j, &q); [(swing - j.swing).max(0.0), (j.twist[0] - twist).max(0.0), (twist - j.twist[1]).max(0.0)] }).collect();
        let mut r = Ragdoll { x0: vec![DVec3::ZERO; n], q0: q.clone(), w: vec![DVec3::ZERO; n], near: vec![vec![]; n], x, q, v, slack, time: 0.0, rest: 0, done: false, frames: vec![], plan };
        r.keep();
        r
    }

    /// Turns a part by a small rotation vector.
    fn turn(&mut self, i: usize, v: DVec3) { let q = self.q[i]; self.q[i] = (q + DQuat::from_xyzw(v.x, v.y, v.z, 0.0) * q * 0.5).normalize(); }
    fn relate(&mut self, a: usize, b: usize, v: DVec3) { let (ia, ib) = (1.0 / self.plan.parts[a].turn, 1.0 / self.plan.parts[b].turn); let s = 1.0 / (ia + ib); self.turn(a, v * ia * s); self.turn(b, -v * ib * s); }
    /// Moves a part by an impulse (in kg m) acting at `r` from its centre.
    fn shift(&mut self, i: usize, r: DVec3, p: DVec3) { let (m, t) = (1.0 / self.plan.parts[i].mass, 1.0 / self.plan.parts[i].turn); self.x[i] += p * m; self.turn(i, r.cross(p) * t); }
    fn weight(&self, i: usize, r: DVec3, n: DVec3) -> f64 { let p = &self.plan.parts[i]; 1.0 / p.mass + r.cross(n).length_squared() / p.turn }

    fn joints(&mut self, loose: f64) {
        let plan = self.plan.clone();
        for (j, free) in plan.joints.iter().zip(self.slack.clone()) {
            let (swing, mut twist, mut r, s) = bend(j, &self.q);
            let limit = if j.hinge { 0.0 } else { j.swing } + free[0] * loose;
            if swing > limit { let a = r.cross(s); let l = a.length(); if l > 1e-6 { self.relate(j.a, j.b, a * (swing - limit) / l); (_, twist, r, _) = bend(j, &self.q); } }
            let (lo, hi) = (j.twist[0] - free[1] * loose, j.twist[1] + free[2] * loose);
            let over = if twist < lo { twist - lo } else if twist > hi { twist - hi } else { 0.0 };
            if over != 0.0 { self.relate(j.a, j.b, r * over); }
            let (r, s) = (self.q[j.a] * j.pa, self.q[j.b] * j.pb);
            let d = self.x[j.b] + s - self.x[j.a] - r; let l = d.length();
            if l < 1e-7 { continue; }
            let n = d / l;
            let f = n * l / (self.weight(j.a, r, n) + self.weight(j.b, s, n));
            self.shift(j.a, r, f); self.shift(j.b, s, -f);
        }
    }

    fn ground(&mut self, hit: &Collision) {
        let (plan, early) = (self.plan.clone(), self.time < 0.3);
        let core = plan.by.get("pelvis").copied().unwrap_or(0);
        for i in 0..plan.parts.len() {
            let list = std::mem::take(&mut self.near[i]);
            if !list.is_empty() { for (b, radius) in &plan.parts[i].balls {
                let radius = *radius;
                let old = self.x0[i] + self.q0[i] * *b; // where this ball was before the step
                for &o in &list {
                    let t = hit.tri[o as usize].map(|v| v.as_dvec3());
                    let r = self.q[i] * *b; let p = self.x[i] + r;
                    let mut n = p - closest(&t, p); let d = n.length();
                    if d > radius + if early { 0.4 } else { 0.12 } { continue; }
                    // The side it came from decides which way out is: fast parts may already be through.
                    let g = (t[1] - t[0]).cross(t[2] - t[0]).normalize_or_zero();
                    let (before, now) = ((old - t[0]).dot(g), (p - t[0]).dot(g));
                    // Feet can start a little below uneven ground. The side of the hips is then the right one.
                    let mid = if early && now.abs() < 0.35 { (self.x[core] - t[0]).dot(g) } else { 0.0 };
                    let buried = mid * now < 0.0 && { let c = self.x[core]; let h = c + (p - c) * (mid / (mid - now)); h.distance(closest(&t, h)) < 0.01 };
                    let deep;
                    if buried { n = g * if mid < 0.0 { -1.0 } else { 1.0 }; deep = radius + now.abs(); }
                    else if before * now < 0.0 || d < 1e-6 {
                        // Crossed: only if the way led through the triangle itself.
                        let u = before / if before != now { before - now } else { 1.0 };
                        let h = old + (p - old) * u;
                        if h.distance(closest(&t, h)) > 0.01 { continue; }
                        n = g * if before < 0.0 { -1.0 } else { 1.0 }; deep = radius + now.abs();
                    } else { if d >= radius { continue; } n /= d; deep = radius - d; }
                    let r = r - n * radius;
                    let push = deep.min(0.08) / self.weight(i, r, n);
                    // Sliding: how far the touching point moved along the surface in this step.
                    let mut along = p - old; along -= n * along.dot(n);
                    let slid = along.length();
                    self.shift(i, r, n * push);
                    if slid > 1e-7 { let along = along / slid; let f = (slid / self.weight(i, r, along)).min(GRIP * push); self.shift(i, r, -along * f); }
                }
            } }
            self.near[i] = list;
        }
    }

    fn step(&mut self, hit: &Collision) {
        let (plan, h) = (self.plan.clone(), STEP / SUB as f64);
        for (i, p) in plan.parts.iter().enumerate() {
            let reach = DVec3::splat(p.size + if self.time < 0.3 { 0.35 } else { 0.05 } + self.v[i].length() * STEP);
            hit.near((self.x[i] - reach).as_vec3(), (self.x[i] + reach).as_vec3(), &mut self.near[i]);
        }
        for _ in 0..SUB {
            self.time += h;
            self.x0.clone_from(&self.x); self.q0.clone_from(&self.q);
            for i in 0..plan.parts.len() { self.v[i].y -= GRAVITY * h; let l = self.v[i].length(); self.x[i] += self.v[i] * if l > 70.0 { 70.0 / l } else { 1.0 } * h; self.turn(i, self.w[i] * h); }
            self.joints((1.0 - self.time / FIT).max(0.0)); self.ground(hit);
            for (i, p) in plan.parts.iter().enumerate() {
                self.v[i] = (self.x[i] - self.x0[i]) / h;
                // Turn since the start of the step, in world axes.
                let d = self.q[i] * self.q0[i].conjugate();
                self.w[i] = (d.xyz() * if d.w < 0.0 { -2.0 } else { 2.0 } / h * (-p.slow * h).exp()).clamp_length_max(30.0);
            }
            for j in &plan.joints { let (ia, ib) = (1.0 / plan.parts[j.a].turn, 1.0 / plan.parts[j.b].turn); let d = (self.w[j.b] - self.w[j.a]) * ((j.grip * 14.0 * h).min(1.0) / (ia + ib)); self.w[j.a] += d * ia; self.w[j.b] -= d * ib; }
        }
        let fast = self.v.iter().map(|v| v.abs().max_element()).fold(0.0, f64::max);
        self.rest = if fast < 0.12 { self.rest + 1 } else { 0 };
        if self.rest > 16 || self.time > LONG { self.done = true; }
        self.keep();
    }

    /// Remembers where the bones are now.
    fn keep(&mut self) { self.frames.push(self.plan.parts.iter().enumerate().map(|(i, p)| Xf { q: self.q[i].as_quat(), t: (self.x[i] - self.q[i] * p.com).as_vec3() }).collect()); }

    /// Works ahead to `t` seconds after death, but not past `end`. Returns whether it got there.
    pub fn reach(&mut self, hit: &Collision, t: f64, end: Option<Instant>) -> bool {
        while !self.done && (self.frames.len() - 1) as f64 * STEP < t { if end.is_some_and(|e| Instant::now() > e) { return false; } self.step(hit); }
        true
    }

    /// Place of one part at `t` seconds, blended between steps.
    pub fn at(&self, t: f64, part: usize) -> Xf {
        let u = (t / STEP).clamp(0.0, (self.frames.len() - 1) as f64);
        let i = u as usize; let (a, b, k) = (self.frames[i][part], self.frames[(i + 1).min(self.frames.len() - 1)][part], (u - i as f64) as f32);
        Xf { q: mix(a.q, b.q, k), t: a.t.lerp(b.t, k) }
    }
}
