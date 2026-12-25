//! What a Zeus does, from the game's own effect files: a pair of electric wires from the gun to whoever is hit, a crackle at both ends,
//! and arcs that run over the body of the killed for two seconds. The game keeps 120 such arcs ready, drawn on a body at rest; they go along with its bones.
use crate::actors::Actors;
use crate::collide::Collision;
use crate::demo::{Demo, after};
use crate::gfx::{Cards, Defines, Over, Programs, Stream, see_through};
use crate::sprites::{Kind, Look, Sprites, hash};
use crate::store::{Store, Tex};
use crate::world::{Camera, UNIT, look_dir, to_world};
use anyhow::Result;
use glam::{Mat4, Vec3, Vec4, vec3};
use serde::Deserialize;

pub const ZEUS: i32 = 401;
/// How long it takes to be ready again, in seconds.
const CHARGES: f64 = 30.0;
/// When somebody last really fired one before a tick. Demos also tell of every click while it is empty; those come less than half a minute after a shot. Whoever has died in between has another one.
pub fn fired(demo: &Demo, slot: usize, tick: f64) -> Option<f64> {
    let l = demo.shots.get(slot)?; let l = &l[..crate::demo::after(l, tick)]; let from = l.partition_point(|s| s.k < tick - 150.0 * demo.rate); let mut last: Option<f64> = None;
    for s in l[from..].iter().filter(|s| demo.eq(s.w) == ZEUS) { if last.is_none_or(|k| s.k - k >= (CHARGES - 0.5) * demo.rate || demo.kills.iter().any(|d| d.v == slot as i32 && d.k > k && d.k < s.k || d.a == slot as i32 && (d.k - s.k).abs() < 4.0 && demo.eq(d.w) == ZEUS)) { last = Some(s.k); } } last
}
/// Whether what a demo calls a shot was only a click.
pub fn empty(demo: &Demo, s: &crate::demo::Shot) -> bool { demo.eq(s.w) == ZEUS && demo.meta.game != "csgo" && fired(demo, s.p, s.k) != Some(s.k) }
/// What the meter on its back shows: how far its picture is moved and how bright it is, worked out as the game's own material does. One column of the picture for every number up to 99, and a green one for ready.
pub fn meter(demo: &Demo, slot: usize, tick: f64) -> [f32; 2] {
    let Some(k) = fired(demo, slot, tick).filter(|k| tick - k < CHARGES * demo.rate && !demo.kills.iter().any(|d| d.v == slot as i32 && d.k > *k && d.k < tick)) else { return [0.9, 1.0] };
    let c = (tick - k) / (CHARGES * demo.rate); [(c * 100.0).floor() as f32 / 128.0, 0.7 + 0.3 * (tick / demo.rate * 6.0).fract() as f32]
}
/// Where the wires leave the gun, in its own space: its model has no bone for that.
pub const FRONT: Vec3 = vec3(0.0, 0.132, 0.187);
/// How long the arcs run over a body, and the wires hang in the air, in seconds.
const LONG: f64 = 2.0; const WIRE: f32 = 0.45;
/// Added to the strength of a light that is blue.
const BLUE: f32 = 100.0;

/// The game's arcs: the bone, place and half width of every point, twelve to an arc, and how long each arc is to be seen.
#[derive(Deserialize, Clone, Default)]
pub struct Zap { bones: Vec<String>, points: Vec<(usize, [f32; 3], f32)>, life: Vec<f32> }
const POINTS: usize = 12;
struct Arc { start: f32, long: f32 }

pub struct Zeus { zap: Zap, arcs: Vec<Arc>, bones: Vec<usize>, cards: Cards, wire: Tex, flame: Tex, arc: Tex, list: Vec<[f32; 22]>, none: u32 }

/// Players whose bodies are under current at a tick, with the moment it began.
pub fn victims(demo: &Demo, tick: f64) -> Vec<(usize, f64)> { let l = &demo.kills; l[..l.partition_point(|k| k.k <= tick)].iter().rev().take_while(|k| tick - k.k < LONG * demo.rate).filter(|k| demo.eq(k.w) == ZEUS && k.v >= 0).map(|k| (k.v as usize, k.k)).collect() }

impl Zeus {
    pub fn new(zap: Option<Zap>, store: &Store, programs: &mut Programs) -> Result<Zeus> {
        let zap = zap.unwrap_or_default();
        // Two arcs begin with every picture of the game, as long as there are no more than 275 points in all; the time an arc lasts comes from a curve.
        let curve = |x: f32| if x < 0.329 { 1.422 + (0.42 - 1.422) * x / 0.329 } else { 0.42 + (0.905 - 0.42) * (x - 0.329) / 0.671 };
        let (mut arcs, mut t) = (Vec::<Arc>::new(), 0.0f32); let n = zap.points.len() / POINTS;
        while arcs.len() < n && t < LONG as f32 { for _ in 0..2 { if arcs.len() < n && (arcs.iter().filter(|a| a.start + a.long > t).count() + 1) * POINTS <= 275 { let l = zap.life.get(arcs.len()).copied().unwrap_or(0.5); arcs.push(Arc { start: t, long: l * curve(l) }); } } t += 1.0 / 60.0; }
        let cards = Cards::new(programs, include_str!("../shaders/bolt.vert"), include_str!("../shaders/bolt.frag"), &Defines::new(), &[("iPos", 4), ("iAxis", 4), ("iColor", 4), ("iShape", 4), ("iFrame", 3), ("iSize", 3)])?;
        Ok(Zeus { arcs, bones: vec![], cards, wire: store.texture("beam_crack_06_bw_center", false, 512), flame: store.texture("beam_flame", false, 512), arc: store.texture("beam_crack_02", false, 512), list: vec![], none: crate::gfx::solid([0; 4]), zap })
    }

    /// A band through points with half widths. `v`: how much of the picture goes by per metre, and how far it has run.
    fn band(&mut self, p: &[(Vec3, f32)], wide: f32, (per, run): (f32, f32), kind: f32, c: [f32; 3], a: f32) {
        let way = |i: usize| (p[(i + 1).min(p.len() - 1)].0 - p[i.saturating_sub(1)].0).normalize_or(Vec3::Y); let mut v = run;
        for i in 1..p.len() {
            let ((a0, w0), (a1, w1), (t0, t1)) = (p[i - 1], p[i], (way(i - 1), way(i))); let next = v + a0.distance(a1) * per;
            self.list.push([a0.x, a0.y, a0.z, w0 * wide, a1.x, a1.y, a1.z, w1 * wide, c[0], c[1], c[2], a, v, next, kind, 0.0, t0.x, t0.y, t0.z, t1.x, t1.y, t1.z]); v = next;
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub fn update(&mut self, demo: &Demo, tick: f64, camera: &Camera, actors: &Actors, eyes: Option<usize>, hit: Option<&Collision>, sprites: &mut Sprites, lights: &mut Vec<Vec4>) {
        self.list.clear(); let rate = demo.rate;
        if self.bones.is_empty() && !self.zap.bones.is_empty() { let own = actors.bone_names(); self.bones = self.zap.bones.iter().map(|n| own.iter().position(|b| b == n).unwrap_or(0)).collect(); }
        // The wires.
        for e in demo.fire[..after(&demo.fire, tick)].iter().rev().take_while(|e| tick - e.k < WIRE as f64 * rate).filter(|e| demo.eq(e.w) == ZEUS && !empty(demo, e)) {
            let (t, own) = (((tick - e.k) / rate) as f32, eyes == Some(e.p)); let Some(s) = demo.sample(e.k, e.p) else { continue };
            let (from, dir) = (to_world(s.x, s.y, s.z + 64.0 - 18.0 * s.duck), look_dir(s.yaw, s.pitch));
            // Many change to another gun at once: then the wires stay where the shot was.
            let still = demo.sample(tick, e.p).is_some_and(|o| o.alive && demo.eq(o.weapon) == ZEUS); let side = dir.cross(Vec3::Y).normalize_or_zero();
            let tip = if own { actors.tip } else { actors.muzzles.get(&e.p).copied() }.filter(|_| still).unwrap_or(from + dir * 0.55 + side * 0.09 - vec3(0.0, 0.13, 0.0));
            let body = demo.kills.iter().find(|k| k.a == e.p as i32 && (k.k - e.k).abs() < 4.0 && demo.eq(k.w) == ZEUS).and_then(|k| actors.bodies.get(&(k.v.max(0) as usize))).and_then(|b| Some(b.get(actors.bone_names().iter().position(|n| n == "spine_2")?)?.transform_point3(vec3(0.0, 1.36, 0.07))));
            let struck = demo.hurts.iter().flat_map(|l| l[..after(l, e.k + 3.0)].iter().rev().take_while(|h| h.k >= e.k - 1.0)).find(|h| h.a == e.p as i32 && demo.eq(h.w) == ZEUS).and_then(|h| demo.sample(h.k - 1.0, h.v.max(0) as usize)).map(|v| to_world(v.x, v.y, v.z + 50.0 - 14.0 * v.duck));
            let end = body.or(struck).unwrap_or_else(|| { let far = 190.0 * UNIT; hit.and_then(|h| h.ray(from, dir, far)).map_or(from + dir * far, |h| h.at) });
            let r = |n: f64| hash(e.k, e.p as f64, n); let long = tip.distance(end).max(0.05);
            if t > 0.03 && long < 8.0 { for (j, g) in [350.0f32, 500.0].into_iter().enumerate() {
                // Both ends are held; what is between them falls, slowed by the air.
                let life = ((t - 0.03) / (WIRE - 0.03)).clamp(0.0, 1.0); let fall = g * UNIT / 2.37 * ((-1.54 * t).exp() - 1.0 + 1.54 * t);
                let p: Vec<(Vec3, f32)> = (0..15).map(|i| {
                    let u = i as f32 / 14.0; let edge = ((u.min(1.0 - u) * long / UNIT - 8.0) / 17.0).clamp(0.0, 1.0); let k = (i + j * 20) as f64;
                    let near = vec3(r(k) - 0.5, r(k + 50.0) - 0.5, r(k + 100.0) - 0.5) * 2.0 * UNIT * (3.0 * u.min(1.0 - u)).min(1.0);
                    let x = i as f32; let w = if x < 3.04 { 0.501 * x / 3.04 } else if x < 7.06 { 0.501 + 1.499 * (x - 3.04) / 4.02 } else if x < 11.277 { 2.0 - 1.451 * (x - 7.06) / 4.217 } else { 0.549 * (15.0 - x) / 3.723 };
                    (tip.lerp(end, u) + near - vec3(0.0, fall * edge, 0.0), (w.max(0.16)) * UNIT * (1.0 - 0.65 * life))
                }).collect();
                let a = ((1.0 - life) / 0.12).min(1.0) * (0.75 + 0.25 * hash((t * 40.0).floor() as f64, j as f64, e.k));
                self.band(&p, 1.0, (0.1 / UNIT, -10.0 * t + r(j as f64 + 7.0)), 0.0, [1.2, 3.1, 4.0], a); self.band(&p, 3.2, (0.0, 0.0), 2.0, [0.10, 0.28, 0.42], a * 0.8);
            } }
            // Both ends crackle for a moment, and blue sparks fly.
            for (at, big, n) in [(tip, if own { 0.35 } else { 1.0 }, 20), (end, 1.0, 40)] {
                let f = 1.0 - t / 0.2; if f > 0.0 { sprites.add(Kind::Glow, at, big * (0.05 + 1.1 * t), big * (0.05 + 1.1 * t), 0.0, [0.42, 0.75, 1.5], f * 1.1, Look::default()); lights.push(at.extend(BLUE + 0.9 * f)); }
                for i in 0..5 { let (b, l) = (i as f32 * 0.03, 0.1 + 0.05 * r(n as f64 + i as f64)); let u = (t - b) / l; if !(0.0..1.0).contains(&u) { continue; } let w = UNIT * (0.75 + 0.65 * r(n as f64 + 5.0 + i as f64)) * (0.5 + 2.5 * u.powf(0.6)) * 2.2 * big; sprites.add(Kind::Crackle, at + (camera.eye - at).normalize_or_zero() * 0.06, w, w, r(n as f64 + 10.0 + i as f64) * 6.3, [1.3, 3.2, 4.2], (1.0 - u).min(0.4) * 2.5, Look { seq: i, play: u, ..Default::default() }); }
                for i in 0..10 { let b = i as f32 * 0.01; let u = (t - b) / 0.3; if !(0.0..1.0).contains(&u) { continue; } let s = t - b; let q = |k: i32| r((n + 20 + i * 3 + k) as f64) - 0.5; let v = (vec3(q(0), q(1) + 0.15, q(2)) * 120.0 + if n == 20 { dir * 50.0 } else { Vec3::ZERO }) * UNIT * 1.4; sprites.add(Kind::Beam, at + v * s - vec3(0.0, 100.0 * UNIT * s * s, 0.0), 0.0035 * big, 0.028 * big, 0.0, [1.4, 1.7, 6.0], (u * 8.0).min(1.0) * (1.0 - u), Look { axis: (v - vec3(0.0, 200.0 * UNIT * s, 0.0)).normalize_or(Vec3::Y), ..Default::default() }); }
            }
        }
        // The arcs on the body.
        for (slot, k) in victims(demo, tick) {
            let (Some(b), t) = (actors.bodies.get(&slot), ((tick - k) / rate) as f32) else { continue }; let mut all = vec![];
            for (n, a) in self.arcs.iter().enumerate().filter(|(_, a)| t >= a.start && t < a.start + a.long) {
                let u = (t - a.start) / a.long; let grow = 0.25 + 0.75 * u.powf(0.35);
                let p: Vec<(Vec3, f32)> = self.zap.points[n * POINTS..(n + 1) * POINTS].iter().map(|(j, at, w)| (b.get(self.bones[*j]).copied().unwrap_or(Mat4::IDENTITY).transform_point3(Vec3::from_array(*at)), w * UNIT * grow)).collect();
                // On a body that lies twisted, an arc from one limb to another would cross the air.
                if p.windows(2).all(|q| q[0].0.distance(q[1].0) < 0.16) { all.push((p, n)); }
            }
            for (p, n) in all { let a = 0.8 + 0.2 * hash(n as f64, (t * 30.0).floor() as f64, 1.0); let run = 2.0 * t + n as f32 * 0.37; self.band(&p, 1.0, (0.2 / UNIT, run), 1.0, [5.0; 3], a); self.band(&p, 0.25, (0.067 / UNIT, run), 1.0, [7.0; 3], a); self.band(&p, 1.9, (0.0, 0.0), 2.0, [0.02, 0.16, 0.30], a); }
            if let Some(m) = self.zap.bones.iter().position(|n| n == "spine_2").and_then(|i| b.get(self.bones[i])) { let f = (1.0 - t / LONG as f32).min(0.4) * 2.5; lights.push(m.transform_point3(vec3(0.0, 1.35, 0.1)).extend(BLUE + 0.32 * f * (0.45 + 0.55 * hash((t * 22.0).floor() as f64, k, 2.0)))); }
        }
    }

    pub fn draw(&self, stream: &mut Stream) {
        if self.list.is_empty() { return; } see_through(Over::Premultiplied);
        self.cards.draw(stream, self.list.as_flattened(), &|n| match n { "tWire" => self.wire.or(self.none), "tFlame" => self.flame.or(self.none), _ => self.arc.or(self.none) });
    }
}
