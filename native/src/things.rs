//! Things that stand in a map and can break, be pushed or open. What became of the game's own ones is in the demo; whatever else gets hit is worked out from the shots.
use crate::collide::Collision;
use crate::convert::objects::turned;
use crate::demo::{Demo, after};
use crate::shots::Shots;
use crate::sprites::{Kind, Look, Sprites, hash};
use crate::world::{World, to_world};
use glam::{Mat4, Quat, Vec3, vec3};
use serde::Deserialize;
use serde_json::Value;
use std::{collections::HashMap, ops::Range, path::Path, rc::Rc, sync::Arc, sync::mpsc::{Receiver, channel}, time::{Duration, Instant}};

const STEP: f32 = 1.0 / 60.0; const LASTS: usize = 210; // how finely the fall of a piece is worked out, and for how long at most
const FADES: f32 = 0.7;
pub const MOST: usize = 4096; // pieces and moved things that can be drawn at the same time

pub struct Model { pub name: String, pub kind: String, health: f32, breaks: bool, flies: bool, lo: Vec3, hi: Vec3, tri: Range<usize>, pieces: Vec<(u32, f32, f32)> }
/// `w`: from the model into the map. `game`: its place and turn as the game writes them.
pub struct One { pub model: usize, w: Mat4, back: Mat4, mid: Vec3, r: f32, game: Option<(Vec3, Vec3, u64)>, off: bool, pub big: bool, /// What a door sounds like: when it is opened, while it moves, once it is open, once it is shut.
    noise: Option<[String; 4]> }
pub enum Entry { Thing(One), Piece { c: Vec3, h: Vec3 } }
/// Everything of that kind in a part of a map; a thing's number is its place in the list, from 1 on.
pub struct Stock { pub models: Vec<Model>, pub list: Vec<Entry>, shapes: Vec<[Vec3; 3]> }

fn three(v: &Value) -> Vec3 { let f = |i: usize| v[i].as_f64().unwrap_or(0.0) as f32; vec3(f(0), f(1), f(2)) }
fn slab(lo: Vec3, hi: Vec3, from: Vec3, dir: Vec3) -> Option<(f32, f32)> { let inv = dir.recip(); let (a, b) = ((lo - from) * inv, (hi - from) * inv); let (n, f) = (a.min(b).max_element(), a.max(b).min_element()); (f >= n.max(0.0)).then_some((n, f)) }

impl Stock {
    pub fn read(info: &Value, dir: &Path) -> Option<Stock> {
        let o = info.get("objects")?; let f = |v: &Value| v.as_f64().unwrap_or(0.0) as f32;
        let models: Vec<Model> = o["models"].as_array()?.iter().map(|m| { let a = m["tri"][0].as_u64().unwrap_or(0) as usize; Model { name: m["name"].as_str().unwrap_or("").into(), kind: m["kind"].as_str().unwrap_or("").into(), health: f(&m["health"]), breaks: m["way"] == "breaks", flies: m["way"] == "flies", lo: three(&m["lo"]), hi: three(&m["hi"]), tri: a..a + m["tri"][1].as_u64().unwrap_or(0) as usize, pieces: m["pieces"].as_array().into_iter().flatten().map(|p| (p[0].as_u64().unwrap_or(0) as u32, f(&p[1]), f(&p[2]))).collect() } }).collect();
        let list = o["list"].as_array()?.iter().map(|x| {
            let Some(model) = x["m"].as_u64().map(|m| m as usize).filter(|m| *m < models.len()) else { return Entry::Piece { c: three(&x["c"]), h: three(&x["h"]) } };
            let p: Vec<f32> = x["p"].as_array().into_iter().flatten().map(f).collect(); let c = |i: usize| vec3(p[i], p[i + 1], p[i + 2]); let w = if p.len() == 12 { Mat4::from_cols(c(0).extend(0.0), c(3).extend(0.0), c(6).extend(0.0), c(9).extend(1.0)) } else { Mat4::IDENTITY };
            let m = &models[model]; let mid = (m.lo + m.hi) * 0.5; let r = w.transform_vector3((m.hi - m.lo) * 0.5).length().max(0.02); // stretched evenly, nearly always
            Entry::Thing(One { model, w, back: w.inverse(), mid: w.transform_point3(mid), r, game: x["hash"].as_str().and_then(|h| Some((three(&x["at"]), three(&x["ang"]), u64::from_str_radix(h, 16).ok()?))), off: x.get("off").is_some(), big: r > 1.3, noise: x["noise"].as_array().map(|l| [0, 1, 2, 3].map(|i| l.get(i).and_then(Value::as_str).unwrap_or("").to_string())) })
        }).collect();
        let raw = std::fs::read(dir.join("objects.bin")).unwrap_or_default(); let n: Vec<f32> = raw.chunks_exact(4).map(|b| f32::from_le_bytes([b[0], b[1], b[2], b[3]])).collect();
        Some(Stock { models, list, shapes: n.chunks_exact(9).map(|t| [0, 3, 6].map(|i| vec3(t[i], t[i + 1], t[i + 2]))).collect() })
    }
    pub fn thing(&self, i: u32) -> Option<&One> { match self.list.get(i.checked_sub(1)? as usize)? { Entry::Thing(o) => Some(o), _ => None } }
    pub fn big(&self, i: u32) -> bool { self.thing(i).is_some_and(|o| o.big) }
    /// Where a bullet meets a thing: how far away, and which way the surface looks. `moved`: how far it has been moved from where it stood.
    fn ray(&self, o: &One, moved: Option<Mat4>, from: Vec3, dir: Vec3, reach: f32) -> Option<(f32, Vec3)> {
        let (mid, back) = match moved { Some(m) => (m.transform_point3(o.mid), o.back * m.inverse()), None => (o.mid, o.back) };
        let to = mid - from; let along = to.dot(dir); if along < -o.r || along > reach + o.r || to.length_squared() - along * along > o.r * o.r { return None; }
        let (a, d) = (back.transform_point3(from), back.transform_vector3(dir)); let m = &self.models[o.model]; let (near, far) = slab(m.lo - 0.004, m.hi + 0.004, a, d)?; if near > reach { return None; }
        let out = |n: Vec3| { let n = back.transpose().transform_vector3(n).normalize_or(-dir); if n.dot(dir) > 0.0 { -n } else { n } };
        if m.tri.is_empty() { let p = a + d * near - (m.lo + m.hi) * 0.5; let q = (p / ((m.hi - m.lo) * 0.5).max(Vec3::splat(1e-4))).to_array(); let k = (0..3).max_by(|a, b| q[*a].abs().total_cmp(&q[*b].abs())).unwrap(); let mut n = Vec3::ZERO; n[k] = q[k].signum(); return (near > 0.0 && far > 0.0).then(|| (near, out(n))); }
        let mut best: Option<(f32, Vec3)> = None;
        for [p, q, r] in &self.shapes[m.tri.clone()] { let (u, v) = (*q - *p, *r - *p); let h = d.cross(v); let k = u.dot(h); if k.abs() < 1e-12 { continue; } let (i, s) = (1.0 / k, a - *p); let x = s.dot(h) * i; if !(0.0..=1.0).contains(&x) { continue; } let w = s.cross(u); let y = d.dot(w) * i; if y < 0.0 || x + y > 1.0 { continue; } let t = v.dot(w) * i; if t > 1e-3 && t < best.map_or(reach, |b| b.0) { best = Some((t, u.cross(v))); } }
        best.map(|(t, n)| (t, out(n)))
    }
}

/// How the things of a part of a map are to be drawn: 0 not at all, 1 where they stand, from 2 on at each of the places in a list.
#[derive(Default, Clone)]
pub struct Shown { pub who: Vec<u32>, pub many: Vec<Vec<u32>>, pub ways: Vec<Mat4> }
impl Shown {
    pub fn new(s: &Stock) -> Shown { Shown { who: s.list.iter().map(|e| matches!(e, Entry::Thing(o) if !o.off) as u32).collect(), many: vec![], ways: vec![Mat4::IDENTITY] } }
    pub fn of(&self, object: u32) -> u32 { if object == 0 { 1 } else { self.who.get(object as usize - 1).copied().unwrap_or(1) } }
    fn at(&mut self, object: u32, m: Mat4) { if self.ways.len() >= MOST { return; } let w = &mut self.who[object as usize - 1]; if *w < 2 { self.many.push(vec![]); *w = self.many.len() as u32 + 1; } if self.ways.is_empty() { self.ways.push(Mat4::IDENTITY); } self.many[*w as usize - 2].push(self.ways.len() as u32); self.ways.push(m); }
    /// Adds what has to be drawn of a stretch of triangles.
    pub fn put(&self, list: &mut Vec<[u32; 5]>, who: u32, start: u32, n: u32) {
        match who { 0 => {} 1 => match list.last_mut() { Some(c) if c[2] + c[0] == start && c[4] == 0 => c[0] += n, _ => list.push([n, 1, start, 0, 0]) }, w => for k in &self.many[w as usize - 2] { list.push([n, 1, start, 0, *k]); } }
    }
}

// ---- what a demo says -----------------------------------------------------------------------

#[derive(Deserialize)]
struct Life { /// Where it stood at first in this life, if that is not where the thing stood when it was first seen.
    #[serde(skip)] at: Option<[f64; 6]>, from: f64, to: f64, #[serde(default)] moves: Vec<[f64; 7]>, #[serde(default)] shown: Vec<[f64; 2]> }
#[derive(Deserialize)]
struct Told { model: String, at: [f64; 6], lives: Vec<Life> }
#[derive(Deserialize)]
struct Track { things: Vec<Told> }

#[derive(Clone, Copy, PartialEq, Debug)]
enum State { Here, Moved(Mat4), /// Since when it is broken, and how it lay then.
    Gone(f64, Option<Mat4>), Never }

fn spin(a: &[f64]) -> Quat { turned(vec3(a[0] as f32, a[1] as f32, a[2] as f32)) }
/// From where a thing stood in the map to where it is now.
fn shift((at, ang, _): &(Vec3, Vec3, u64), p: Vec3, q: Quat) -> Mat4 { let s = crate::convert::map::SWAP; s * Mat4::from_rotation_translation(q, p) * Mat4::from_rotation_translation(turned(*ang), *at).inverse() * s.inverse() }

impl Told {
    /// `off`: the map hides it at first. Such things come when something else happens, like what is left of a broken shutter, and go without a sound when the round is over.
    fn state(&self, home: &(Vec3, Vec3, u64), k: f64, off: bool) -> State {
        let n = self.lives.partition_point(|l| l.from <= k); let Some(l) = n.checked_sub(1).map(|i| &self.lives[i]) else { return if off { State::Never } else { State::Here } }; if off && l.to > 0.0 && k >= l.to { return State::Never; }
        let place = |k: f64| {
            let i = l.moves.partition_point(|m| m[0] <= k); let pos = |m: &[f64; 7]| vec3(m[1] as f32, m[2] as f32, m[3] as f32); let at = l.at.unwrap_or(self.at); let first = [0.0, at[0], at[1], at[2], at[3], at[4], at[5]];
            let a = if i > 0 { &l.moves[i - 1] } else if at_home(&at, home) { return None } else { &first };
            let (mut p, mut q) = (pos(a), spin(&a[4..])); if let Some(b) = l.moves.get(i).filter(|b| i > 0 && b[0] - a[0] < 24.0) { let t = ((k - a[0]) / (b[0] - a[0])) as f32; p = p.lerp(pos(b), t); q = q.slerp(spin(&b[4..]), t); }
            Some(shift(home, p, q))
        };
        if l.to > 0.0 && k >= l.to { if self.lives.get(n).is_some_and(|b| b.from - l.to < 64.0) { return State::Here; } return State::Gone(l.to, place(l.to - 1.0)); }
        if l.shown[..l.shown.partition_point(|s| s[0] <= k)].last().is_some_and(|s| s[1] == 0.0) { return State::Never; }
        place(k).map_or(State::Here, State::Moved)
    }
}
fn at_home(it: &[f64; 6], (at, ang, _): &(Vec3, Vec3, u64)) -> bool { let f = |i: usize| it[i] as f32; vec3(f(0), f(1), f(2)).distance(*at) < 0.6 && turned(vec3(f(3), f(4), f(5))).angle_between(turned(*ang)) < 0.02 }

/// A door that stood open when the recording began is told of twice: once as it stood then, and again as it stands from the next round on. Both are one thing.
fn joined(mut t: Track) -> Track {
    let mut i = 0; while i < t.things.len() {
        let near = |a: &Told, b: &Told| a.model == b.model && (0..3).all(|k| (a.at[k] - b.at[k]).abs() < 1.5) && a.lives.last().zip(b.lives.first()).is_some_and(|(x, y)| y.from > x.from);
        if let Some(j) = (i + 1..t.things.len()).find(|j| near(&t.things[i], &t.things[*j])) { let b = t.things.remove(j); let at = b.at; t.things[i].lives.extend(b.lives.into_iter().map(|mut l| { l.at.get_or_insert(at); l })); } else { i += 1; }
    }
    t
}
/// Reads what the program `parse-things` finds in a demo; it is asked only once for each.
fn track(home: &Path, id: &str, file: &Path) -> Option<Track> {
    let f = home.join("cache/things").join(format!("{id}.json"));
    if let Some(t) = std::fs::read(&f).ok().and_then(|b| serde_json::from_slice(&b).ok()) { return Some(joined(t)); }
    let exe = home.join("bin/parse-things.exe"); if !file.is_file() || !exe.exists() { return None; }
    let o = crate::movie::quiet(&exe).arg(file).stdin(std::process::Stdio::null()).stderr(std::process::Stdio::null()).output().ok()?; let t: Track = serde_json::from_slice(&o.stdout).ok()?;
    let part = f.with_extension(format!("{}.part", std::process::id())); if std::fs::create_dir_all(f.parent()?).is_ok() && std::fs::write(&part, &o.stdout).is_ok() { let _ = std::fs::rename(part, f); }
    Some(joined(t))
}

// ---- falling to pieces ----------------------------------------------------------------------

struct Way { list: Vec<(Vec3, Quat)> }
struct Fall { ways: Vec<Way>, w: Mat4 }

/// The way of one piece through the air until it lies: a box that hits floors and walls and comes to rest on its broad side. `axes` are its sides as they lie at first, `h` half their lengths.
#[allow(clippy::too_many_arguments)]
fn tumble(hit: &Collision, start: Vec3, mut v: Vec3, mut w: Vec3, axes: [Vec3; 3], h: [f32; 3], wait: usize, bounce: f32) -> Way {
    let (mut p, mut q, mut list) = (start, Quat::IDENTITY, vec![(start, Quat::IDENTITY); wait + 1]); let thin = (0..3).min_by(|a, b| h[*a].total_cmp(&h[*b])).unwrap(); let r = h.iter().fold(0.0f32, |a, b| a.max(*b)).max(0.01);
    let wide = |n: Vec3, q: Quat| (0..3).map(|i| n.dot(q * axes[i]).abs() * h[i]).sum::<f32>(); let mut lies = 0;
    while list.len() < LASTS {
        v.y -= 9.8 * STEP; let l = v.length(); let d = v / l.max(1e-6);
        let mut flat = None;
        if let Some(x) = hit.ray(p, d, l * STEP + wide(d, q)) {
            let n = if x.n.dot(d) > 0.0 { -x.n } else { x.n }; let into = v.dot(n); p += n * (wide(n, q).max(0.004) - (p - x.at).dot(n)).clamp(0.0, 0.25);
            if into < 0.0 { v -= n * into * (1.0 + if into < -0.7 { bounce } else { 0.0 }); let slide = v - n * v.dot(n); v -= slide * 0.3; w = w * 0.55 + n.cross(v) * (0.5 / r).min(12.0); }
            if n.y > 0.55 { flat = Some(n); }
        } else { p += v * STEP; }
        let turn = w * STEP; q = (Quat::from_scaled_axis(turn) * q).normalize(); w *= 0.992;
        if let Some(n) = flat { lies += 1; let a = q * axes[thin]; let rest = Quat::from_rotation_arc(if a.dot(n) < 0.0 { -a } else { a }, n) * q; q = q.slerp(rest, 0.3); w *= 0.75;
            if lies > 8 && v.length() < 0.35 { q = rest; list.push((p, q)); if let Some(f) = hit.ray(p + n * 0.05, -n, 0.4) { p = f.at + n * h[thin].max(0.003); } list.push((p, q)); break; } }
        list.push((p, q));
    }
    Way { list }
}
impl Way { fn at(&self, t: f32) -> (Vec3, Quat) { let x = (t / STEP).max(0.0); let i = (x as usize).min(self.list.len() - 1); let (a, b) = (self.list[i], self.list[(i + 1).min(self.list.len() - 1)]); (a.0.lerp(b.0, x.fract()), a.1.slerp(b.1, x.fract())) } }

/// Lets a broken thing fall apart, or fly off as a whole. `w`: how it stood; `at`, `dir`: where and which way it was hit.
fn fall(s: &Stock, o: &One, w: Mat4, at: Vec3, dir: Vec3, k: f64, hit: &Collision) -> Fall {
    let m = &s.models[o.model]; let mid = w.transform_point3((m.lo + m.hi) * 0.5); let side = |i: usize| w.col(i).truncate(); let axes: [Vec3; 3] = std::array::from_fn(|i| side(i).normalize_or(Vec3::Y)); let scale: [f32; 3] = std::array::from_fn(|i| side(i).length());
    let size = (m.hi - m.lo) * 0.5; let pane = m.kind == "glass" && size.min_element() < size.max_element() * 0.12;
    let one = |i: usize, c: Vec3, h: Vec3, whole: bool| {
        let r = |n: f64| hash(k + i as f64 * 13.7, c.x as f64 * 9.1 + c.y as f64 * 3.3 + c.z as f64, n); let p = w.transform_point3(c); let far = p.distance(at); let any = vec3(r(1.0) - 0.5, r(2.0) - 0.5, r(3.0) - 0.5) * 2.0;
        let light = (0.2 / o.r).clamp(0.2, 1.0); // a large thing is heavy
        let (v, wait) = if whole { ((dir * (1.6 + 2.4 * r(4.0)) + vec3(any.x * 0.7, 1.1 + 1.6 * r(5.0), any.z * 0.7)) * light, 0) }
            else if pane { (dir * (0.25 + 2.6 * (-far * 3.0).exp()) * (0.5 + r(4.0)) + any * 0.28, ((far * 0.11 + r(6.0) * 0.07) / STEP) as usize) }
            else { ((p - mid).normalize_or(any) * (0.9 + 1.4 * r(4.0)) + dir * (0.5 + 1.8 * (-far * 4.0).exp()) + any * 0.6 + Vec3::Y * (0.5 + r(5.0)), 0) };
        tumble(hit, p, v, any * if whole { 9.0 * light } else if pane { 3.5 } else { 8.0 }, axes, std::array::from_fn(|i| h[i] * scale[i]), wait.min(24), if m.kind == "glass" || m.kind == "pottery" { 0.22 } else { 0.35 })
    };
    let ways = if m.pieces.is_empty() { vec![one(0, (m.lo + m.hi) * 0.5, size, true)] } else { let l: Vec<(usize, Vec3, Vec3)> = m.pieces.iter().enumerate().map(|(i, p)| match s.list.get(p.0 as usize - 1) { Some(Entry::Piece { c, h }) => (i, *c, *h), _ => (i, Vec3::ZERO, Vec3::splat(0.02)) }).collect(); l.into_iter().map(|(i, c, e)| one(i, c, e, false)).collect() };
    Fall { ways, w }
}

/// For checks: a place from which something can be seen, as `--shots` wants it.
fn spot(hit: &Collision, at: Vec3, r: f32) -> String {
    let far = (r * 2.6).clamp(1.0, 4.5); let mut best = (0.0f32, Vec3::X); for i in 0..24 { let a = i as f32 * 0.2618; let d = vec3(a.sin(), 0.35, a.cos()).normalize(); let free = hit.ray(at + d * 0.05, d, far + 0.2).map_or(far + 0.2, |h| h.dist); if free > best.0 + 0.05 { best = (free, d); } }
    let e = at + best.1 * (best.0 - 0.2).max(0.1); let d = -best.1; format!("at,{:.0},{:.0},{:.0},{:.0},{:.0}", e.z / crate::world::UNIT, e.x / crate::world::UNIT, e.y / crate::world::UNIT, d.x.atan2(d.z).to_degrees(), -d.y.asin().to_degrees())
}

// ---- all of it together ---------------------------------------------------------------------

/// Something in the way of a bullet: in which part of the map (1: the dress), which thing, where, how the surface lies there, how far away.
#[derive(Clone, Copy, Debug)]
pub struct Struck { pub part: usize, pub object: u32, pub at: Vec3, pub n: Vec3, pub dist: f32 }
/// Something that broke or was knocked away.
#[derive(Clone, Copy, Debug)]
pub struct Broken { pub k: f64, pub at: Vec3, pub kind: &'static str, pub size: f32, pub whole: bool }
/// A sound that a door makes: when, where, and the event the map names for it.
pub struct Creak { pub k: f64, pub at: Vec3, pub event: String }
/// When a door begins to move and when it gets somewhere. `far`: how far from shut it is at each of its places. Tells the times at which it is opened (0), sets out (1), stands open (2) or is shut (3).
fn creaks(life: &Life, far: &[f32]) -> Vec<(f64, usize)> {
    let (m, mut out, mut i) = (&life.moves, vec![], 0); let on = |j: usize| j + 1 < m.len() && m[j + 1][0] - m[j][0] <= 12.0;
    while i + 1 < m.len() {
        if !on(i) { i += 1; continue; } let up = far[i + 1] > far[i]; let mut j = i + 1; while on(j) && (far[j + 1] > far[j]) == up { j += 1; }
        if (far[j] - far[i]).abs() > 3.0 {
            if m[i][0] - life.from > 8.0 { if up { out.push((m[i][0], 0)); } out.push((m[i][0], 1)); }
            if life.to <= 0.0 || life.to - m[j][0] > 2.0 { if !up && far[j] < 2.0 { out.push((m[j][0], 3)); } else if up && !on(j) { out.push((m[j][0], 2)); } }
        }
        i = j;
    }
    out
}
#[derive(Clone, Copy)]
struct Break { part: usize, object: u32, k: f64, at: Vec3, dir: Vec3 }

#[derive(Default)]
pub struct Things {
    of: String, stocks: [Option<Rc<Stock>>; 2], track: Option<Arc<Track>>, reading: Option<Receiver<Option<Track>>>, links: Vec<Option<usize>>, /// Those that are ever anywhere else than in the map.
    roams: Vec<bool>, /// What the doors of the map let hear in this demo, in order.
    pub creaks: Vec<Creak>,
    round: f64, done: usize, booms: usize, harm: HashMap<(usize, u32), f32>, broken: Vec<Break>, falls: HashMap<(usize, u32, i64), Rc<Fall>>, /// What broke lately, for the ears; and a number that changes whenever something is not where it was.
    clean: bool, pub lately: Vec<Broken>, pub stamp: u64, pub pending: bool, /// For checks: tells of everything that gets hit.
    pub told: Option<Rc<Collision>>,
}

const KINDS: [&str; 9] = ["glass", "pottery", "wood", "metal", "plastic", "cardboard", "food", "stone", "cloth"];
fn known(k: &str) -> &'static str { KINDS.iter().find(|x| **x == k).copied().unwrap_or("metal") }

impl Things {
    pub fn clear(&mut self) { *self = Things { told: self.told.take(), ..Default::default() }; }
    /// Begins to read about a demo that will be shown soon.
    pub fn ahead(home: &Path, demo: &Demo) { if demo.meta.game == "csgo" || home.join("cache/things").join(format!("{}.json", demo.meta.id)).exists() { return; } let (home, id, file) = (home.to_path_buf(), demo.meta.id.clone(), demo.meta.file.clone()); std::thread::spawn(move || { track(&home, &id, &file); }); }

    fn state(&self, part: usize, object: u32, k: f64) -> State {
        let Some(o) = self.stocks[part].as_ref().and_then(|s| s.thing(object)) else { return State::Never };
        if part == 0 { if let Some(t) = &self.track { if let (Some(home), Some(l)) = (&o.game, self.links.get(object as usize - 1).copied().flatten()) { return t.things[l].state(home, k, o.off); } if o.off { return State::Never; } } }
        if o.off { return State::Never; }
        self.broken.iter().find(|b| b.part == part && b.object == object && b.k <= k).map_or(State::Here, |b| State::Gone(b.k, None))
    }
    /// Whether what becomes of a thing is known from the demo.
    fn sure(&self, part: usize, object: u32) -> bool { part == 0 && self.track.is_some() && self.links.get(object as usize - 1).copied().flatten().is_some() }
    /// How far a thing has been moved at a time, if it is there.
    pub fn moved(&self, part: usize, object: u32, k: f64) -> Option<Mat4> { match self.state(part, object, k) { State::Here => Some(Mat4::IDENTITY), State::Moved(m) => Some(m), _ => None } }

    /// Everything a bullet meets on its way, nearest first; the first number tells whether it stops there.
    pub fn struck(&self, from: Vec3, dir: Vec3, reach: f32, k: f64) -> Vec<(bool, Struck, &'static str)> {
        let mut out = vec![];
        for (part, s) in self.stocks.iter().enumerate() { let Some(s) = s else { continue };
            for (i, e) in s.list.iter().enumerate() { let Entry::Thing(o) = e else { continue }; let object = i as u32 + 1;
                // A pushed thing can be anywhere; for all others a look at where they stand is enough.
                let far = o.mid - from; let along = far.dot(dir); let near = along > -o.r && along < reach + o.r && far.length_squared() - along * along < o.r * o.r; if !near && !(part == 0 && self.roams.get(i).copied().unwrap_or(false)) { continue; } let sure = self.sure(part, object);
                let m = if sure { match self.state(part, object, k) { State::Here => None, State::Moved(m) => Some(m), _ => continue } } else if o.off { continue } else { None };
                if let Some((dist, n)) = s.ray(o, m, from, dir, reach) { let m = &s.models[o.model]; out.push((!m.breaks && !m.flies, Struck { part, object, at: from + dir * dist, n, dist }, known(&m.kind))); }
            } }
        out.sort_by(|a, b| a.1.dist.total_cmp(&b.1.dist)); out
    }

    /// Finds out how everything stands at a tick and tells the map.
    pub fn update(&mut self, home: &Path, demo: &Demo, tick: f64, world: &mut World, shots: &mut Shots, hit: Option<&Collision>, patient: bool) {
        let begun = Instant::now(); let stocks = [world.stock.clone(), world.dress.as_ref().filter(|_| world.dressed).and_then(|d| d.stock.clone())]; let same = |a: &Option<Rc<Stock>>, b: &Option<Rc<Stock>>| match (a, b) { (Some(a), Some(b)) => Rc::ptr_eq(a, b), (None, None) => true, _ => false };
        if self.of != demo.meta.id || !same(&stocks[0], &self.stocks[0]) { self.clear(); self.of = demo.meta.id.clone(); self.stocks = stocks.clone(); self.round = -1.0; shots.forget();
            if stocks[0].is_some() && demo.meta.game != "csgo" { let (tell, got) = channel(); let (home, id, file) = (home.to_path_buf(), demo.meta.id.clone(), demo.meta.file.clone()); std::thread::spawn(move || { let _ = tell.send(track(&home, &id, &file)); }); self.reading = Some(got); } }
        if !same(&stocks[1], &self.stocks[1]) { self.stocks[1] = stocks[1].clone(); self.clean = false; self.round = -1.0; shots.forget(); }
        if let Some(r) = &self.reading { let got = if patient { r.recv().ok() } else { r.recv_timeout(Duration::from_micros(200)).ok() }; if let Some(t) = got { self.reading = None; if let Some(t) = t { self.link(&t); self.track = Some(Arc::new(t)); self.round = -1.0; shots.forget(); } } }
        let begins = demo.round_at(tick).map_or(0.0, |r| r.k); if begins != self.round { self.round = begins; self.done = demo.fire.partition_point(|s| s.k < begins); self.booms = 0; self.harm.clear(); self.broken.clear(); self.falls.clear(); self.clean = false; }
        self.pending = self.reading.is_some(); let Some(hit) = hit else { self.show(tick, world); return };
        self.hits(demo, tick, shots, hit, patient);

        // Who is gone, who has moved, and what flies about.
        self.show(tick, world); self.clean = self.stocks[1].is_some() && self.broken.is_empty(); let mut h = 0xcbf2_9ce4_8422_2325u64; let mut mix = |x: u64| h = (h ^ x).wrapping_mul(0x100_0000_01b3); self.lately.clear(); let stop = Instant::now() + Duration::from_millis(4);
        for part in 0..2 { let Some(s) = self.stocks[part].clone() else { continue }; if part == 1 && self.clean { continue; }
            for (i, e) in s.list.iter().enumerate() { let Entry::Thing(o) = e else { continue }; let object = i as u32 + 1;
                match self.state(part, object, tick) {
                    State::Moved(m) => { mix(object as u64 * 3 + 1); mix(m.w_axis.x.to_bits() as u64 ^ (m.x_axis.z.to_bits() as u64) << 32); } State::Gone(k, how) => { mix(object as u64 * 3 + 2 + ((part as u64) << 40)); let t = ((tick - k) / demo.rate) as f32; let m = &s.models[o.model];
                        if k < begins || !m.breaks && !m.flies { continue; } let stay = m.pieces.iter().fold(20.0f32, |a, p| a.min(p.2)); if t > stay + FADES && !m.pieces.is_empty() || t > 6.0 && m.pieces.is_empty() && self.sure(part, object) { continue; }
                        let w = how.unwrap_or(Mat4::IDENTITY) * o.w; let mid = w.transform_point3((m.lo + m.hi) * 0.5);
                        if t < 2.0 { self.lately.push(Broken { k, at: mid, kind: known(&m.kind), size: o.r, whole: m.pieces.is_empty() }); }
                        let key = (part, object, k as i64);
                        if !self.falls.contains_key(&key) { if !patient && Instant::now() > stop { self.pending = true; continue; } let (at, dir) = self.blow(demo, part, object, k, mid, shots, hit); let f = fall(&s, o, w, at, dir, k, hit); if std::env::var_os("BREAKS").is_some() { println!("fall {} at {mid:.2?} hit {at:.2?} {dir:.2?}: {} pieces", m.name, f.ways.len()); for (x, p) in f.ways.iter().zip(&m.pieces).take(4) { println!("   {:?} steps {} : {:.2?} {:.2?} {:.2?} {:.2?}", match s.list.get(p.0 as usize - 1) { Some(Entry::Piece { c, h }) => (*c, *h), _ => (Vec3::ZERO, Vec3::ZERO) }, x.list.len(), x.at(0.0).0, x.at(0.15).0, x.at(0.4).0, x.at(3.0).0); } } self.falls.insert(key, Rc::new(f)); }
                        let f = &self.falls[&key]; let shown = if part == 0 { &mut world.shown } else { &mut world.dress.as_mut().unwrap().shown }; let last = ((stay + FADES - t) / FADES).clamp(0.0, 1.0);
                        if m.pieces.is_empty() { let (p, q) = f.ways[0].at(t); let c = f.w.transform_point3((m.lo + m.hi) * 0.5); shown.at(object, Mat4::from_rotation_translation(q, p) * Mat4::from_translation(-c) * f.w * o.back); continue; }
                        for (j, (piece, chance, _)) in m.pieces.iter().enumerate() { if *chance < 1.0 && hash(k, object as f64, j as f64) > *chance { continue; } let Some(Entry::Piece { c, .. }) = s.list.get(*piece as usize - 1) else { continue }; let (p, q) = f.ways[j].at(t); shown.at(*piece, Mat4::from_rotation_translation(q, p) * Mat4::from_scale(Vec3::splat(last.max(0.001))) * Mat4::from_mat3(glam::Mat3::from_mat4(f.w)) * Mat4::from_translation(-*c)); }
                    }
                    _ => {}
                } } }
        if std::env::var_os("BREAKS").is_some() { let n = &world.shown; println!("tick {tick}: {} things gone, {} drawn elsewhere, the last at {:?}", n.who.iter().filter(|w| **w == 0).count(), n.ways.len(), n.ways.last().map(|m| (m.w_axis, m.x_axis))); }
        self.stamp = h; if self.told.is_some() { println!("things took {:.2} ms, {} shots looked at", begun.elapsed().as_secs_f64() * 1e3, self.done); }
    }

    /// Takes away what is not there and moves what has moved.
    fn show(&self, tick: f64, world: &mut World) {
        for part in 0..2 { let Some(s) = &self.stocks[part] else { continue }; if part == 1 && self.clean { continue; } let mut n = Shown::new(s);
            for (i, e) in s.list.iter().enumerate() { if !matches!(e, Entry::Thing(_)) { continue; } let object = i as u32 + 1; match self.state(part, object, tick) { State::Here => n.who[i] = 1, State::Moved(m) => { n.who[i] = 0; n.at(object, m); } _ => n.who[i] = 0 } }
            if part == 0 { world.shown = n; } else if let Some(d) = &mut world.dress { d.shown = n; } }
    }

    /// Finds the things of the demo among those of the map.
    fn link(&mut self, t: &Track) {
        let Some(s) = self.stocks[0].clone() else { return }; let mut left: HashMap<u64, Vec<usize>> = HashMap::new(); self.links = vec![None; s.list.len()];
        for (i, x) in t.things.iter().enumerate() { if let Ok(h) = u64::from_str_radix(&x.model, 16) { left.entry(h).or_default().push(i); } }
        for reach in [3.0f32, 120.0] { for (i, e) in s.list.iter().enumerate() { let Entry::Thing(One { game: Some((at, _, h)), .. }) = e else { continue }; if self.links[i].is_some() { continue; } let Some(l) = left.get_mut(h) else { continue };
            let far = |j: usize| { let a = &t.things[j].at; vec3(a[0] as f32, a[1] as f32, a[2] as f32).distance(*at) }; if let Some(b) = (0..l.len()).min_by(|a, b| far(l[*a]).total_cmp(&far(l[*b]))).filter(|b| far(l[*b]) < reach) { self.links[i] = Some(l.swap_remove(b)); } } }
        self.creaks = s.list.iter().zip(&self.links).filter_map(|(e, l)| match (e, l) { (Entry::Thing(o @ One { game: Some(home), noise: Some(n), .. }), Some(l)) => Some((o, home, n, &t.things[*l])), _ => None }).flat_map(|(o, home, n, told)| told.lives.iter().flat_map(move |life| {
            let far: Vec<f32> = life.moves.iter().map(|m| vec3(m[1] as f32, m[2] as f32, m[3] as f32).distance(home.0) + spin(&m[4..]).angle_between(turned(home.1)).to_degrees()).collect();
            creaks(life, &far).into_iter().filter(|(_, w)| !n[*w].is_empty()).map(move |(k, w)| Creak { k, at: match told.state(home, k, false) { State::Moved(m) => m.transform_point3(o.mid), _ => o.mid }, event: n[w].clone() }).collect::<Vec<_>>()
        })).collect(); self.creaks.sort_by(|a, b| a.k.total_cmp(&b.k));
        self.roams = s.list.iter().zip(&self.links).map(|(e, l)| matches!((e, l), (Entry::Thing(One { game: Some(home), .. }), Some(l)) if t.things[*l].lives.iter().any(|v| !v.moves.is_empty() || !at_home(&v.at.unwrap_or(t.things[*l].at), home)))).collect();
    }

    /// Goes through the shots and explosions of the round so far and notes what they broke of the things the demo knows nothing about.
    fn hits(&mut self, demo: &Demo, tick: f64, shots: &mut Shots, hit: &Collision, patient: bool) {
        if self.stocks.iter().all(|s| s.is_none()) { return; } let (stop, last) = (Instant::now() + Duration::from_millis(3), after(&demo.fire, tick)); let booms = demo.events("he");
        while self.done < last || self.booms < booms.len() && booms[self.booms].k <= tick {
            if !patient && Instant::now() > stop { self.pending = true; return; }
            let boom = booms.get(self.booms).filter(|b| b.k <= tick && (self.done >= last || b.k < demo.fire[self.done].k));
            if let Some(b) = boom { self.booms += 1; if b.k < self.round { continue; } let from = to_world(b.pos[0], b.pos[1], b.pos[2]) + Vec3::Y * 0.12; let mut l = vec![];
                for part in 0..2 { if let Some(s) = &self.stocks[part] { for (i, e) in s.list.iter().enumerate() { if let Entry::Thing(o) = e { let d = o.mid - from; let far = d.length(); let object = i as u32 + 1; if far < 5.5 && !self.sure(part, object) && hit.ray(from, d / far.max(1e-4), (far - o.r).max(0.0)).is_none() { l.push((part, object, 150.0 * (1.0 - far / 6.0), o.mid - d.normalize_or(Vec3::Y) * o.r, d.normalize_or(Vec3::Y))); } } } } }
                for (part, object, much, at, dir) in l { self.harm(part, object, b.k, much, at, dir); } continue; }
            let i = self.done; self.done += 1; let e = demo.fire[i]; let much = match demo.eq(e.w) { 309 | 306 | 310 | 311 => 110.0, x if (200..300).contains(&x) => 18.0, _ => 30.0 };
            let l: Vec<(Struck, Vec3)> = shots.ways(demo, i, hit, self).into_iter().flat_map(|(dir, l)| l.into_iter().map(move |s| (s, dir))).collect();
            for (s, dir) in l { if !self.sure(s.part, s.object) { self.harm(s.part, s.object, e.k + (s.dist / 90.0) as f64, much, s.at, dir); } }
        }
    }
    fn harm(&mut self, part: usize, object: u32, k: f64, much: f32, at: Vec3, dir: Vec3) {
        let Some(s) = &self.stocks[part] else { return }; let Some(o) = s.thing(object) else { return }; let m = &s.models[o.model]; if !m.breaks && !m.flies || o.off || self.broken.iter().any(|b| b.part == part && b.object == object) { return; }
        let h = self.harm.entry((part, object)).or_default(); *h += much; if *h >= m.health { if let Some(hit) = &self.told { println!("{k:.0} hit {part} {} {} {}", m.kind, m.name.rsplit('/').next().unwrap_or(""), spot(hit, o.mid, o.r)); } self.clean = false; self.broken.push(Break { part, object, k, at, dir }); }
    }
    /// For checks: when things break or begin to move in a demo, and from where that can be seen well.
    pub fn list(home: &Path, demo: &Demo) {
        let dir = home.join("cache/maps").join(&demo.map); let (Ok(b), Ok(hit)) = (std::fs::read(dir.join("map.json")), Collision::load(&dir)) else { return println!("no map") }; let info: Value = serde_json::from_slice(&b).unwrap_or_default();
        let Some(s) = Stock::read(&info, &dir) else { return println!("the map knows of no things") }; let Some(t) = track(home, &demo.meta.id, &demo.meta.file) else { return println!("nothing found in the demo") };
        let mut x = Things { stocks: [Some(Rc::new(s)), None], ..Default::default() }; x.link(&t); let s = x.stocks[0].clone().unwrap(); println!("{} things, {} of them in the demo", s.list.iter().filter(|e| matches!(e, Entry::Thing(_))).count(), x.links.iter().flatten().count());
        for (i, e) in s.list.iter().enumerate() { let (Entry::Thing(o), Some(l)) = (e, x.links[i]) else { continue }; if o.off { continue; } let m = &s.models[o.model]; let name = m.name.rsplit('/').next().unwrap_or(""); let l = &t.things[l];
            for (j, v) in l.lives.iter().enumerate() { if v.to > 0.0 && l.lives.get(j + 1).is_none_or(|n| n.from - v.to > 64.0) { println!("{:.0} breaks {} {name} {}", v.to, m.kind, spot(&hit, o.mid, o.r)); } if let Some(q) = v.moves.last().filter(|_| v.moves.len() > 3) { let at = to_world(q[1] as f32, q[2] as f32, q[3] as f32); println!("{:.0} moves {} {name} {} to {}", v.moves[0][0], m.kind, spot(&hit, o.mid, o.r), spot(&hit, at, o.r)); } } }
    }
    /// Where and which way something was hit when it broke.
    fn blow(&self, demo: &Demo, part: usize, object: u32, k: f64, mid: Vec3, shots: &mut Shots, hit: &Collision) -> (Vec3, Vec3) {
        if let Some(b) = self.broken.iter().find(|b| b.part == part && b.object == object) { return (b.at, b.dir); }
        let end = after(&demo.fire, k + 3.0); for i in (0..end).rev() { if demo.fire[i].k < k - 8.0 { break; } for (dir, l) in shots.ways(demo, i, hit, self) { if let Some(s) = l.iter().find(|s| s.part == part && s.object == object) { return (s.at, dir); } } }
        // A blast, or somebody who ran or stabbed through it.
        for b in demo.events("he") { if (b.k - k).abs() < 6.0 { let p = to_world(b.pos[0], b.pos[1], b.pos[2]); if p.distance(mid) < 9.0 { return (mid, (mid - p).normalize_or(Vec3::Y)); } } }
        let near = (0..demo.players.len()).filter_map(|p| { let o = demo.sample(k, p).filter(|o| o.alive)?; let at = to_world(o.x, o.y, o.z + 40.0); Some((at.distance(mid), at, crate::world::look_dir(o.yaw, 0.0))) }).min_by(|a, b| a.0.total_cmp(&b.0)); near.filter(|n| n.0 < 2.6).map_or((mid, Vec3::ZERO), |n| (mid, ((mid - n.1) * vec3(1.0, 0.0, 1.0)).normalize_or(n.2)))
    }

    /// Dust and splinters where something has just broken.
    pub fn dust(&self, tick: f64, rate: f64, s: &mut Sprites) {
        for b in &self.lately { let t = ((tick - b.k) / rate) as f32; if !(0.0..1.4).contains(&t) || b.whole { continue; } let r = |n: f64| hash(b.k, b.at.x as f64 * 7.0 + n, b.at.z as f64); let c = match b.kind { "glass" => [0.75, 0.82, 0.85], "pottery" => [0.55, 0.36, 0.25], "wood" => [0.42, 0.32, 0.2], "stone" => [0.6, 0.58, 0.55], "food" => [0.5, 0.35, 0.12], _ => [0.4, 0.4, 0.4] };
            let much = match b.kind { "glass" => 0.16, "pottery" | "stone" => 0.6, "wood" => 0.4, _ => 0.12 };
            for j in 0..5 { let j = j as f64 * 11.0; let u = t / (0.7 + 0.6 * r(j)); if u >= 1.0 { continue; } let v = vec3(r(j + 1.0) - 0.5, r(j + 2.0) * 0.6, r(j + 3.0) - 0.5) * b.size * 2.2; let w = b.size * (0.35 + 0.75 * u); s.add(Kind::Puff, b.at + v * (1.0 - (-3.0 * t).exp()) - Vec3::Y * 0.25 * t * t, w, w, r(j + 4.0) * 6.3, c, much * (t * 30.0).min(1.0) * (1.0 - u).powf(1.6), Look { play: r(j + 5.0), ..Default::default() }); }
            // Glass glitters.
            if b.kind == "glass" { for j in 0..26 { let j = 100.0 + j as f64 * 5.0; let u = t / (0.35 + 0.5 * r(j)); if u >= 1.0 { continue; } let v = vec3(r(j + 1.0) - 0.5, r(j + 2.0) - 0.3, r(j + 3.0) - 0.5) * 3.2; let from = b.at + vec3(r(j + 4.0) - 0.5, r(j + 1.5) - 0.5, r(j + 2.5) - 0.5) * b.size * 1.2; let p = from + v * t - Vec3::Y * 4.9 * t * t; let w = 0.004 + 0.008 * r(j + 3.5); s.add(Kind::Puff, p, w, w, r(j) * 6.3, [1.6, 1.8, 1.9], 0.8 * (1.0 - u), Look { play: 0.2, ..Default::default() }); } }
        }
    }
}
