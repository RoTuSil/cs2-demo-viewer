//! What the finest quality puts into a map on top of what its author did: plants, litter, lamps, cables and laundry, all of them models of the game.
//! Walls and ways stay as they are. Whatever stands on the ground hugs a wall or is flat, and the rest hangs above everybody's head, so nobody is hidden and nothing stands in the way.
//! What stands at walls comes in sets of things that belong together (see `props`), and only where the eye sees a plain wall and even ground.
use crate::collide::{Collision, Ground};
use crate::convert::map::{self, Fade, Item, Models, bundle, pictures, write_info};
use crate::convert::model::Model;
use crate::convert::objects::Objects;
use crate::convert::pack::Pack;
use crate::convert::props::{Set, Thing, fits, round, says, t, theme};
use crate::files::GameFiles;
use crate::world::{UNIT, to_world};
use anyhow::Result;
use glam::{Mat4, Quat, Vec3, vec3};
use rayon::prelude::*;
use serde_json::json;
use std::collections::{HashMap, HashSet};
use std::path::Path;

pub const FORMAT: u32 = 6;

/// The box around a model, in the game's units, and how many triangles it has.
pub fn size(m: &Model) -> (Vec3, Vec3, usize) {
    let (mut lo, mut hi, mut n) = (Vec3::MAX, Vec3::MIN, 0);
    for x in &m.meshes { for d in &x.draws { n += d.count / 3; if let (Some((v, f)), Ok((_, span))) = (x.find(d, "POSITION", 0), x.corners(d)) { if let Ok((p, _)) = v.floats(f, &span) { for p in p { let p = Vec3::new(p[0], p[1], p[2]); lo = lo.min(p); hi = hi.max(p); } } } } }
    (lo, hi, n)
}

/// The upper end of something long that stands: its middle, and how thick it is there from front to back, in the game's units.
fn tip(m: &Model, top: f32) -> (Vec3, f32) {
    let (mut lo, mut hi) = (Vec3::MAX, Vec3::MIN);
    for x in &m.meshes { for d in &x.draws { if let (Some((v, f)), Ok((_, span))) = (x.find(d, "POSITION", 0), x.corners(d)) { if let Ok((p, _)) = v.floats(f, &span) { for p in p.iter().filter(|p| p[2] > top - 5.0) { let p = Vec3::new(p[0], p[1], p[2]); lo = lo.min(p); hi = hi.max(p); } } } } }
    ((lo + hi) * 0.5, hi.x - lo.x)
}

/// For checks: the size of every model whose name holds one of these words.
pub fn list(files: &GameFiles, words: &[String]) {
    let mut l: Vec<&String> = files.names().filter(|n| n.ends_with(".vmdl_c") && words.iter().any(|w| w.split('+').all(|w| n.contains(w)))).collect(); l.sort();
    let mut models = Models::new(files);
    for n in l { let n = &n[..n.len() - 2]; if let Some(m) = models.get(n) { let (a, b, t) = size(&m); let r = |v: Vec3| format!("{:.0} {:.0} {:.0}", v.x, v.y, v.z); println!("{n}  [{} | {}]  {t} tri  {} mat  skins {}", r(a), r(b), m.meshes.iter().map(|x| x.draws.len()).sum::<usize>(), m.skins.iter().map(|s| s.0.as_str()).collect::<Vec<_>>().join(",")); } }
}

/// Numbers that look random and are the same every time for the same map.
struct Dice(u64);
impl Dice {
    fn next(&mut self) -> f32 { self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15); let mut z = self.0; z = (z ^ z >> 30).wrapping_mul(0xBF58_476D_1CE4_E5B9); z = (z ^ z >> 27).wrapping_mul(0x94D0_49BB_1331_11EB); ((z ^ z >> 31) >> 40) as f32 / 16777216.0 }
    fn span(&mut self, a: f32, b: f32) -> f32 { a + (b - a) * self.next() }
    fn any<'a, T>(&mut self, l: &'a [T]) -> &'a T { &l[(self.next() * l.len() as f32) as usize % l.len()] }
    fn mix<T>(&mut self, l: &mut [T]) { for i in (1..l.len()).rev() { let j = (self.next() * (i + 1) as f32) as usize; l.swap(i, j.min(i)); } }
}

/// A spot where the ground meets a wall: which way the wall looks, whether the sky is open above, and whether another wall stands beside it.
#[derive(Clone, Copy)]
struct Edge { p: Vec3, n: Vec3, open: bool, corner: Option<Vec3>, soil: bool, /// Whether the floor is one that rooms have.
    room: bool, /// Whether it is a wooden one.
    wood: bool }
/// Turns a direction of the world into the game's axes, and back into degrees around the upright one.
fn yaw(d: Vec3) -> f32 { d.x.atan2(d.z).to_degrees() }


/// What has been put at a wall: the middle of its foot, the way out of the wall, half its width along the wall, how far it reaches into the room, how high it is, and how it is turned.
#[derive(Clone, Copy)]
struct Spot { at: Vec3, half: f32, deep: f32, high: f32, turn: f32 }

/// `walls` is what stops people, `seen` what the eye sees: both have to agree wherever something is put. The kinds of `seen` are "" for a plain face, "door", "window", "picture" and "water".
struct Scene<'a> { models: Models<'a>, objects: Objects, sizes: HashMap<&'static str, Option<(Vec3, Vec3, usize)>>, walls: &'a Collision, seen: Collision, out: Vec<Item>, triangles: usize, most: usize, lamps: Vec<[f32; 11]>, dice: Dice, missing: HashSet<&'static str>, /// What stands somewhere already, with its reach and the set it belongs to; what hangs on walls; and what leans on them.
    taken: Vec<(Vec3, f32, usize)>, hung: Vec<(Vec3, f32)>, leant: Vec<(Vec3, &'static str)>, group: usize, /// For checks: what has been put where, and why.
    told: Vec<String>, why: &'static str, /// The map's own things; and what has been placed for a set that may still be given up.
    signs: Vec<Sign>, hold: bool, held: Vec<(Thing, Mat4)> }

/// The faces that can be seen near the places where people walk.
fn visible(files: &GameFiles, items: &[Item], near: &HashSet<(i32, i32)>) -> Collision {
    // Water is known by how it is drawn, not by its name.
    let names: HashSet<&str> = items.iter().flat_map(|i| i.mesh.draws.iter().map(|d| d.material.as_str())).collect(); let wet: HashSet<String> = names.into_iter().filter(|m| crate::convert::matl::Material::read(files, m).is_some_and(|x| x.shader.contains("water"))).map(String::from).collect();
    // What a face shows, as far as it matters here. Leaves and wires are no wall, nor a floor.
    let sort = |m: &str| -> Option<u8> { let m = m.rsplit('/').next().unwrap_or(m); let has = |l: &[&str]| l.iter().any(|w| m.contains(w));
        if has(&["foliage", "grass", "plant", "ivy", "leaves", "leaf", "tree", "cable", "wire", "rope", "beam", "cloud", "fog", "smoke", "chainlink", "bush", "palm", "vine", "flower", "weed", "light_"]) { None } else if has(&["water"]) { Some(4) } else if has(&["door", "gate", "shutter", "garage", "hatch"]) { Some(1) } else if has(&["window", "glass", "blinds", "curtain"]) { Some(2) } else if has(&["sign", "poster", "decal", "overlay", "graffiti", "logo", "painting", "stencil", "banner", "mural", "billboard", "board", "text"]) { Some(3) } else { Some(0) } };
    let one = |i: &Item| -> Vec<([Vec3; 3], u8)> {
        let mut out = vec![]; let flip = i.place.determinant() < 0.0;
        for (n, d) in i.mesh.draws.iter().enumerate() {
            if i.only.is_some_and(|o| o != n) || map::hidden(&d.material) { continue; } let Some(kind) = (if wet.contains(&d.material) { Some(4) } else { sort(&d.material) }) else { continue };
            let (Some((v, f)), Ok((corners, span))) = (i.mesh.find(d, "POSITION", 0), i.mesh.corners(d)) else { continue }; let Ok((p, _)) = v.floats(f, &span) else { continue };
            let p: Vec<Vec3> = p.iter().map(|p| { let q = i.place.transform_point3(Vec3::new(p[0], p[1], p[2])); to_world(q.x, q.y, q.z) }).collect();
            for t in corners.chunks(3).filter(|t| t.len() == 3) {
                let [a, mut b, mut c] = [0, 1, 2].map(|k| p[t[k] as usize + d.base - span.start]); if flip { std::mem::swap(&mut b, &mut c); }
                let (lo, hi) = (a.min(b).min(c), a.max(b).max(c)); let q = |x: f32| (x / 2.0).floor() as i32; let (x0, x1, z0, z1) = (q(lo.x), q(hi.x), q(lo.z), q(hi.z));
                if (x1 - x0 + 1) as i64 * (z1 - z0 + 1) as i64 > 600 || (x0..=x1).any(|x| (z0..=z1).any(|z| near.contains(&(x, z)))) { out.push(([a, b, c], kind)); }
            }
        } out
    };
    let all: Vec<([Vec3; 3], u8)> = items.par_iter().flat_map_iter(one).collect(); let (lo, hi) = near.iter().fold((Vec3::MAX, Vec3::MIN), |(a, b), (x, z)| { let p = vec3(*x as f32 * 2.0, 0.0, *z as f32 * 2.0); (a.min(p), b.max(p + 2.0)) });
    let (tri, kinds) = all.into_iter().unzip(); Collision::of(tri, kinds, ["", "door", "window", "picture", "water"].map(String::from).into(), vec![false; 5], if near.is_empty() { (Vec3::ZERO, Vec3::ONE) } else { (lo, hi) }, true)
}
/// The box around a model after it has been turned and stretched.
fn around(lo: Vec3, hi: Vec3, m: Mat4) -> (Vec3, Vec3) { (0..8).map(|i| m.transform_point3(vec3(if i & 1 == 0 { lo.x } else { hi.x }, if i & 2 == 0 { lo.y } else { hi.y }, if i & 4 == 0 { lo.z } else { hi.z }))).fold((Vec3::MAX, Vec3::MIN), |(a, b), p| (a.min(p), b.max(p))) }

/// Something the map itself has: the box around it, what it says about the place, and its name.
struct Sign { lo: Vec3, hi: Vec3, kinds: u32, name: String }
/// Reads from their names what the map's own things are, as far as they are no larger than a car or a stall.
fn signs(items: &[Item], near: &HashSet<(i32, i32)>) -> Vec<Sign> {
    items.par_iter().flat_map_iter(|i| {
        let mut out = vec![]; let own = i.model.name.rsplit('/').next().unwrap_or("").to_lowercase(); let own = if own.starts_with("n0_") { String::new() } else { own };
        for (n, d) in i.mesh.draws.iter().enumerate() {
            if i.only.is_some_and(|o| o != n) { continue; } let name = format!("{own} {}", d.material.rsplit('/').next().unwrap_or("").to_lowercase()); let kinds = says(&name);
            if kinds == 0 && !["extinguish", "hose", "alarm", "alert", "vent", "conditioner", "dish", "acunit", "cooler", "dispense", "panel"].iter().any(|w| name.contains(w)) { continue; }
            let (Some((v, f)), Ok((_, span))) = (i.mesh.find(d, "POSITION", 0), i.mesh.corners(d)) else { continue }; let Ok((p, _)) = v.floats(f, &span) else { continue };
            let (lo, hi) = p.iter().map(|p| { let q = i.place.transform_point3(Vec3::new(p[0], p[1], p[2])); to_world(q.x, q.y, q.z) }).fold((Vec3::MAX, Vec3::MIN), |(a, b), p| (a.min(p), b.max(p)));
            let c = (lo + hi) * 0.5; if (hi - lo).max_element() > 7.0 || !near.contains(&((c.x / 2.0).floor() as i32, (c.z / 2.0).floor() as i32)) { continue; } out.push(Sign { lo, hi, kinds, name });
        } out
    }).collect()
}

impl Scene<'_> {
    /// Whether the map has one of these things close to a place, on the same storey and with no wall between.
    fn sees(&self, p: Vec3, n: Vec3, kinds: u32, far: f32) -> bool {
        let eye = p + n * 0.35 + Vec3::Y * 0.9;
        self.signs.iter().any(|s| { if s.kinds & kinds == 0 || s.lo.y > p.y + 2.4 || s.hi.y < p.y + 0.02 { return false; } let q = p.clamp(s.lo, s.hi); if (q.x - p.x).hypot(q.z - p.z) > far { return false; }
            let to = eye.clamp(s.lo, s.hi).lerp((s.lo + s.hi) * 0.5, 0.3); let d = to - eye; let long = d.length(); long < 0.3 || self.walls.ray(eye, d / long, long).is_none_or(|h| h.dist > long - 0.7) })
    }
    /// Whether the map already has something whose name holds one of these words within so many metres.
    fn has(&self, p: Vec3, words: &[&str], far: f32) -> bool { self.signs.iter().any(|s| p.clamp(s.lo, s.hi).distance_squared(p) < far * far && words.iter().any(|w| s.name.contains(w))) }
    /// Whether the wall goes on as high as that of a house, and not only as that of a yard.
    fn tall(&self, e: &Edge, high: f32) -> bool { [0.82, 1.0].iter().all(|u| self.walls.ray(e.p + e.n * 0.4 + Vec3::Y * high * *u, -e.n, 0.9).is_some()) }
    /// Whether a box reaches into something of the map that nobody walks into, such as a bicycle in its stand.
    fn meets(&self, lo: Vec3, hi: Vec3) -> bool { self.signs.iter().any(|s| s.kinds & !crate::convert::props::DOOR != 0 && lo.cmplt(s.hi).all() && hi.cmpgt(s.lo).all()) }
    /// Whether something on a wall suits the place.
    fn suits(&self, k: &str, e: &Edge) -> bool { let (near, far, open, tall, own) = fits(k); (!open || e.open) && (!tall || !e.open || self.tall(e, if own.contains(&"dish") { 5.2 } else { 4.2 })) && (near == 0 || self.sees(e.p, e.n, near, far)) && !self.has(e.p + Vec3::Y * 1.5, own, 7.0) }
    fn size(&mut self, k: &'static str) -> Option<(Vec3, Vec3, usize)> { let m = &mut self.models; if let Some(s) = self.sizes.get(k) { return *s; } let s = m.get(&format!("models/{k}.vmdl")).map(|m| size(&m)).filter(|s| s.2 > 0); if s.is_none() { self.missing.insert(k); } self.sizes.insert(k, s); s }
    /// The box of a thing in metres: x out of the wall when its front looks there, y along the wall, z up.
    fn boxed(&mut self, k: Thing, s: f32) -> Option<(Vec3, Vec3)> { let (lo, hi, _) = self.size(k.0)?; Some(around(lo, hi, Mat4::from_rotation_z(k.2.to_radians()) * Mat4::from_scale(Vec3::splat(s * UNIT)))) }
    /// Puts a model somewhere, in the game's own space.
    fn add(&mut self, (k, skin, _): Thing, place: Mat4) -> bool {
        let Some((lo, hi, n)) = self.size(k) else { return false }; if self.triangles + n > self.most { return false; }
        let Some(m) = self.models.get(&format!("models/{k}.vmdl")) else { return false }; self.triangles += n;
        let (a, b) = around(lo, hi, place); let big = (b - a).max_element() * UNIT; let gone = (big * 230.0).clamp(18.0, 195.0);
        if std::env::var_os("SHOW").is_some() { let line = self.view(k, skin, big, (a + b) * 0.5, place.x_axis.y.atan2(place.x_axis.x).to_degrees()); self.told.push(line); }
        // What may still be taken back is only noted.
        if self.hold { self.held.push(((k, skin, 0.0), place)); return true; }
        let fade = Some(Fade { gone, full: gone * 0.82, tint: [1.0; 3] }); let object = self.objects.add(&mut self.models, &m, "", skin, Vec3::ONE, place, fade, false, json!({}));
        for x in &m.meshes { self.out.push(Item { name: String::new(), mesh: x.clone(), model: m.clone(), only: None, place, skin: skin.into(), tint: Vec3::ONE, fade, object, clip: None }); }
        true
    }
    /// The same in metres. `stretch` is along its own axes, before it is turned.
    fn put(&mut self, k: Thing, at: Vec3, turn: Quat, degrees: f32, stretch: Vec3) -> bool { let q = vec3(at.z, at.x, at.y) / UNIT; self.add(k, Mat4::from_translation(q) * Mat4::from_quat(turn) * Mat4::from_rotation_z((degrees + k.2).to_radians()) * Mat4::from_scale(stretch)) }
    /// Puts a model so that the middle of its foot is at a place.
    fn sit(&mut self, k: Thing, c: Vec3, degrees: f32, s: f32) -> bool {
        let Some((lo, hi, _)) = self.size(k.0) else { return false }; let mid = (lo + hi) * 0.5 * UNIT * s; let (sin, cos) = (degrees + k.2).to_radians().sin_cos(); let (x, y) = (cos * mid.x - sin * mid.y, sin * mid.x + cos * mid.y);
        self.put(k, c - vec3(y, lo.z * UNIT * s, x), Quat::IDENTITY, degrees, Vec3::splat(s))
    }
    /// For checks: what stands somewhere, and a place from which a camera sees it well.
    fn view(&self, k: &str, skin: &str, big: f32, mid: Vec3, turn: f32) -> String {
        let c = to_world(mid.x, mid.y, mid.z); let far = if std::env::var("SHOW").is_ok_and(|s| s == "far") { 3.4 } else { (big * 1.5).clamp(0.55, 3.2) + 0.35 }; let mut best = (0.0f32, Vec3::X);
        for i in 0..12 { let a = (turn + i as f32 * 30.0).to_radians(); let d = vec3(a.sin(), 0.42, a.cos()).normalize(); let from = c + Vec3::Y * 0.06; let free = self.walls.ray(from, d, far + 0.2).map_or(far + 0.2, |h| h.dist).min(self.walls.ray(from + d * (far + 0.2), -d, far + 0.1).map_or(far + 0.2, |_| 0.3)); if free > best.0 + 0.05 { best = (free, d); } }
        let e = c + best.1 * (best.0 - 0.2).min(far); let q = vec3(e.z, e.x, e.y) / UNIT; let d = -best.1; format!("prop {} {k}|{skin} {:.0},{:.0},{:.0},{:.0},{:.0} at {:.0},{:.0},{:.0}", self.why, q.x, q.y, q.z, d.x.atan2(d.z).to_degrees(), -d.y.asin().to_degrees(), mid.x, mid.y, mid.z)
    }

    /// The ground that can be seen below a spot and how it leans, if somebody can stand on it and it is close to the height it should have.
    fn floor(&self, p: Vec3, near: f32) -> Option<(Vec3, Vec3)> {
        let from = p + vec3(0.0, 0.5, 0.0); let h = self.walls.ray(from, -Vec3::Y, 1.2)?; if (h.at.y - p.y).abs() > near || h.n.y < 0.8 { return None; }
        let v = self.seen.ray(from, -Vec3::Y, 1.2)?; ((v.at.y - h.at.y).abs() < 0.08 && v.n.y > 0.8 && v.kind != "water").then_some((v.at, v.n))
    }
    /// How far behind an even wall its visible face is at a place, and what it shows.
    fn face(&self, p: Vec3, n: Vec3) -> Option<(f32, &str)> { self.seen.ray(p + n * 0.6, -n, 0.9).filter(|h| h.n.dot(n) > 0.9).map(|h| (h.dist - 0.6, h.kind)) }
    /// Turns the game's upright axis onto a slope.
    fn lean(n: Vec3) -> Quat { Quat::from_rotation_arc(Vec3::Z, vec3(n.z, n.x, n.y).normalize()) }
    fn clear(&self, p: Vec3, r: f32, dirs: &[Vec3]) -> bool { dirs.iter().all(|d| self.walls.ray(p, *d, r).is_none() && self.seen.ray(p, *d, r).is_none()) }
    fn free(&self, p: Vec3, r: f32) -> bool { self.taken.iter().all(|q| q.2 == self.group || (q.0.y - p.y).abs() > 1.2 || (q.0.x - p.x).hypot(q.0.z - p.z) > q.1 + r) }

    /// Something flat or small on the ground.
    fn drop(&mut self, l: &'static [Thing], p: Vec3, small: f32) -> bool {
        if l.is_empty() { return false; } let k = *self.dice.any(l); let Some((lo, hi, _)) = self.size(k.0) else { return false }; let s = self.dice.span(0.85, 1.15) * small; let r = (hi - lo).truncate().max_element() * 0.5 * UNIT * s;
        let Some((at, n)) = self.floor(p, 0.12) else { return false }; if !self.free(at, r) { return false; }
        // The ground has to go on evenly as far as the thing reaches.
        let side = n.cross(Vec3::X).normalize(); let other = n.cross(side); let ring: &[(f32, f32)] = if r > 0.25 { &[(1.0, 0.0), (-1.0, 0.0), (0.0, 1.0), (0.0, -1.0), (0.7, 0.7), (-0.7, -0.7)] } else { &[(1.0, 0.0), (-0.5, 0.86), (-0.5, -0.86)] };
        for (a, b) in ring { let q = at + (side * *a + other * *b) * r; if self.floor(q, 0.06).is_none_or(|f| (f.0 - q).dot(n).abs() > 0.03) { return false; } } if !self.clear(at + n * 0.08, r + 0.01, &[side, -side, other, -other]) { return false; }
        let turn = self.dice.span(0.0, 360.0); self.put(k, at, Scene::lean(n), turn, Vec3::splat(s))
    }

    /// Something that stands at a wall, `along` from the middle of an edge, with its back to it. `s`: how large it is. It needs a plain wall behind it, even ground below, and room to walk past.
    fn place(&mut self, k: Thing, e: &Edge, along: f32, deepest: f32, s: f32) -> Option<Spot> {
        let (lo, hi) = self.boxed(k, s)?; let round = round(k.0); let (mut half, mut deep, high) = ((hi.y - lo.y) * 0.5, hi.x - lo.x, hi.z - lo.z); if round { half = half.max(deep * 0.5); deep = half * 2.0; } if deep > deepest { return None; }
        let side = Vec3::Y.cross(e.n); let mid = e.p + side * along; let (mut near, mut far) = (f32::MAX, f32::MIN);
        for (y, x) in [(0.12, 0.0), (0.12, -0.9), (0.12, 0.9), (0.5, -0.9), (0.5, 0.0), (0.5, 0.9), (0.92, -0.7), (0.92, 0.7)] {
            let Some((d, kind)) = self.face(mid + side * (x * half) + Vec3::Y * (high * y).max(0.05), e.n) else { if y > 0.9 && high > 0.9 { continue; } return None };
            if kind == "door" || kind == "window" && high > 0.6 || kind == "picture" && high > 1.2 { return None; } near = near.min(d); far = far.max(d);
        }
        if near < -0.2 || far - near > 0.09 { return None; }
        // Nor in front of what is fixed to the wall or grows on it.
        if self.hung.iter().any(|q| (q.0.x - mid.x).hypot(q.0.z - mid.z) < half + q.1 && q.0.y - q.1 < mid.y + high + 0.12 && q.0.y > mid.y) { return None; }
        // Not on a sill or a narrow ledge either, nor where hardly anybody could get past.
        if self.floor(mid + e.n * (deep + 0.85), 0.4).is_none() { return None; }
        { let (a, b) = (mid - side * (half - 0.03) + e.n * 0.05, mid + side * (half - 0.03) + e.n * (deep - near)); if self.meets(a.min(b) + Vec3::Y * 0.06, a.max(b) + Vec3::Y * (high - 0.02)) { return None; } }
        let c = mid + e.n * (-near + 0.012 + self.dice.span(0.0, 0.035) + deep * 0.5); let (mut low, mut top) = (f32::MAX, f32::MIN);
        for (a, b) in [(0.0, 0.0), (0.8, 0.8), (0.8, -0.8), (-0.8, 0.8), (-0.8, -0.8)] { let (f, n) = self.floor(c + side * (a * half) + e.n * (b * deep * 0.5), 0.07)?; if n.y < 0.95 { return None; } low = low.min(f.y); top = top.max(f.y); }
        // Not on a step: the ground goes on in front of it and to both sides.
        if [(e.n, deep * 0.5 + 0.22), (e.n, deep * 0.5 + 0.45), (side, half + 0.18), (-side, half + 0.18)].iter().any(|(d, r)| self.walls.ray(c + *d * *r + Vec3::Y * 0.4, -Vec3::Y, 1.0).is_none_or(|h| (h.at.y - low).abs() > 0.1) && (d.dot(e.n) > 0.5 || self.clear(c + Vec3::Y * 0.2, *r, &[*d]))) { return None; }
        if top - low > 0.045 { return None; } let at = vec3(c.x, low + (top - low) * 0.3, c.z);
        let reach = [side, -side].map(|d| (d, half + 0.03)).into_iter().chain([(e.n, deep * 0.5 + 0.03)]); if reach.into_iter().any(|(d, r)| [0.1f32.min(high * 0.5), high * 0.5, high * 0.9].iter().any(|y| !self.clear(at + Vec3::Y * *y, r, &[d]))) { return None; }
        if !self.clear(at + Vec3::Y * 0.04, high + 0.03, &[Vec3::Y]) || self.walls.ray(at + Vec3::Y * 0.4, e.n, deep * 0.5 + if deep > 0.7 { 1.9 } else { 1.45 }).is_some() || !self.free(at, half.max(deep * 0.5)) { return None; }
        let turn = yaw(e.n) + if round { self.dice.span(0.0, 360.0) } else { self.dice.span(-5.0, 5.0) }; if !self.sit(k, at, turn, s) { return None; }
        self.taken.push((at, half.max(deep * 0.5), self.group)); Some(Spot { at, half, deep, high, turn })
    }

    /// Takes back what was held, or puts it down for good.
    fn undo(&mut self, mark: (usize, usize, usize, usize)) { self.held.clear(); self.hold = false; self.taken.truncate(mark.0); self.triangles = mark.1; self.told.truncate(mark.2); self.leant.truncate(mark.3); }
    fn settle(&mut self) { self.hold = false; let (l, n) = (std::mem::take(&mut self.held), self.told.len()); for (k, m) in l { let many = self.size(k.0).map_or(0, |s| s.2); self.triangles -= many; self.add(k, m); } self.told.truncate(n); }

    /// Things that belong together: next to each other along a wall, from the corner on if there is one, in stacks, filled, with something on top, and something that leans beside them.
    fn arrange(&mut self, set: &Set, e: &Edge) -> bool {
        self.why = "set"; self.group += 1; let mark = (self.taken.len(), self.triangles, self.told.len(), self.leant.len()); self.hold = true; let side = Vec3::Y.cross(e.n); let mut count = 0; let mut first = None;
        let (toward, mut x) = match e.corner { Some(c) => { let a = c.dot(side).signum(); let d = self.seen.ray(e.p + e.n * 0.25 + Vec3::Y * 0.3, c, 1.2).map_or(0.6, |h| h.dist); (-a, Some(a * (d - 0.03))) } None => (if self.dice.next() < 0.5 { 1.0 } else { -1.0 }, None) };
        let n = set.n.0 + (self.dice.next() * (set.n.1 - set.n.0 + 1) as f32) as i32; let mut k = *self.dice.any(set.main); let same = set.same || set.layers > 1 && self.dice.next() < 0.7;
        for i in 0..n {
            if i > 0 && !same { k = *self.dice.any(set.main); } let s = if set.layers > 1 { 1.0 } else { self.dice.span(0.92, 1.06) }; let Some((lo, hi)) = self.boxed(k, s) else { continue };
            let half = if round(k.0) { (hi.y - lo.y).max(hi.x - lo.x) } else { hi.y - lo.y } * 0.5; let gap = if count == 0 { 0.0 } else { self.dice.span(0.02, 0.09) }; let along = x.map_or(0.0, |x| x + toward * (half + gap));
            let Some(p) = self.place(k, e, along, set.deep, s) else { if count == 0 && i > 0 || i > 1 { break; } continue }; count += 1; first.get_or_insert(p.at); x = Some(along + toward * half);
            let mut layers = 1; while layers < set.layers && layers as f32 * p.high < 1.05 && self.dice.next() < 0.62 { let c = p.at + Vec3::Y * (p.high * layers as f32) + side * self.dice.span(-0.015, 0.015) + e.n * self.dice.span(-0.01, 0.012); let turn = p.turn + self.dice.span(-5.0, 5.0); if !self.clear(c + Vec3::Y * 0.02, p.high + 0.02, &[Vec3::Y]) || !self.sit(k, c, turn, s) { break; } layers += 1; }
            // Inside the uppermost, side by side; or a thing or two on top of it.
            if !set.fill.is_empty() && self.dice.next() < 0.75 {
                let f = *self.dice.any(set.fill); if let Some((a, b)) = self.boxed(f, 1.0) { let r = ((b.x - a.x).max(b.y - a.y) * 0.5).max(0.02); let (nx, ny) = (((p.half - 0.035) / r) as i32, ((p.deep * 0.5 - 0.035) / r) as i32); let much = self.dice.span(0.3, 0.95);
                    for ix in 0..nx { for iy in 0..ny { if self.dice.next() > much { continue; } let turn = self.dice.span(0.0, 360.0); let (u, v) = ((ix as f32 - (nx - 1) as f32 * 0.5) * 2.0 * r * 0.98, (iy as f32 - (ny - 1) as f32 * 0.5) * 2.0 * r * 0.98); let (sin, cos) = (p.turn - yaw(e.n)).to_radians().sin_cos(); let (u, v) = (u * cos + v * sin, v * cos - u * sin); self.sit(f, p.at + Vec3::Y * (p.high * (layers - 1) as f32 + 0.025) + side * u + e.n * v, turn, 1.0); } }
                }
            } else if !set.top.is_empty() { let mut on: Vec<Vec3> = vec![]; for _ in 0..(self.dice.next() * 3.4) as i32 { let c = p.at + Vec3::Y * p.high * layers as f32 + side * self.dice.span(-0.55, 0.55) * p.half + e.n * self.dice.span(-0.5, 0.5) * p.deep * 0.5; if on.iter().all(|q| q.distance(c) > 0.12) { let (f, turn) = (*self.dice.any(set.top), self.dice.span(0.0, 360.0)); if self.sit(f, c, turn, 1.0) { on.push(c); } } } }
        }
        let Some(at) = first else { self.undo(mark); return false }; let mut x = x.unwrap_or(0.0);
        for _ in 0..(self.dice.next() * (set.sides + 1) as f32) as i32 { let k = *self.dice.any(set.side); let Some((lo, hi)) = self.boxed(k, 1.0) else { continue }; let half = if round(k.0) { (hi.y - lo.y).max(hi.x - lo.x) } else { hi.y - lo.y } * 0.5; let along = x + toward * (half + self.dice.span(0.02, 0.12)); if self.place(k, e, along, set.deep, 1.0).is_some() { x = along + toward * half; count += 1; } }
        if !set.lean.is_empty() && self.dice.next() < 0.5 { let k = *self.dice.any(set.lean); let half = self.boxed(k, 1.0).map_or(0.3, |(a, b)| (b.y - a.y).max(if b.z - a.z < 0.35 * (b.x - a.x) { b.y - a.y } else { 0.0 }) * 0.5); let along = x + toward * (half + self.dice.span(0.06, 0.2)); if self.prop(k, e, along) { count += 1; } }
        // Something forlorn in front of a wall looks as if it had been forgotten there.
        if count < 2 && !set.alone && self.held.len() < 3 { self.undo(mark); return false; } self.settle();
        if !set.litter.is_empty() { self.group += 1; for _ in 0..2 + (self.dice.next() * 5.0) as i32 { let (a, r) = (self.dice.span(-1.3, 1.3), self.dice.span(0.45, 1.25)); self.drop(set.litter, at + (e.n * a.cos() + side * a.sin()) * r, 1.0); } }
        true
    }

    /// Something long or flat that is leaned on a wall: its foot stands a little way off, and its upper end touches the wall, if one can be seen at that height and nothing sticks out below it.
    fn prop(&mut self, k: Thing, e: &Edge, along: f32) -> bool {
        self.why = "lean"; let Some((lo, hi, _)) = self.size(k.0) else { return false }; let s = self.dice.span(0.95, 1.04); let d = hi - lo; let lies = d.z < 0.35 * d.x.max(d.y);
        if self.leant.iter().any(|q| q.1 == k.0 && q.0.distance_squared(e.p) < 15.0 * 15.0) { return false; }
        // What lies is set upright first.
        let own = Mat4::from_rotation_z(k.2.to_radians()) * if lies { Mat4::from_rotation_y(-std::f32::consts::FRAC_PI_2) } else { Mat4::IDENTITY } * Mat4::from_scale(Vec3::splat(s)); let (a, b) = around(lo, hi, own); let (a, b) = (a * UNIT, b * UNIT); let long = b.z - a.z; let half = (b.y - a.y) * 0.5;
        let slim = !lies && d.x.max(d.y) < 0.35 * d.z && k.2 == 0.0; let (back, off) = if slim { let Some((end, thick)) = self.models.get(&format!("models/{}.vmdl", k.0)).map(|m| tip(&m, hi.z)) else { return false }; ((end.x - thick * 0.5) * UNIT * s, end.y * UNIT * s) } else { (a.x, (a.y + b.y) * 0.5) };
        let side = Vec3::Y.cross(e.n); let far = long * self.dice.span(0.11, 0.17); let turn = if half < 0.2 { self.dice.span(-5.0, 5.0) } else { self.dice.span(-1.0, 1.0) }; let Some((foot, _)) = self.floor(e.p + side * along + e.n * far, 0.05) else { return false }; let wide = (half * 0.9).max(0.07);
        if !self.free(foot, half.max(0.12)) || [-half, half].iter().any(|x| self.floor(foot + side * *x, 0.04).is_none()) { return false; }
        let gap = |y: f32, x: f32| self.seen.ray(foot + Vec3::Y * y + side * x + e.n * 0.4, -e.n, 1.2).filter(|h| h.n.dot(e.n) > 0.95 && h.kind == "").map(|h| h.dist - 0.4); let (mut angle, mut wall) = (0.13f32, 0.0);
        for _ in 0..3 { let Some(d) = gap(long * angle.cos(), off) else { return false }; wall = d; angle = ((d + back) / long).clamp(0.0, 1.0).asin(); }
        if !(0.05..0.32).contains(&angle) { return false; } let high = long * angle.cos();
        if [(-0.02, -wide), (-0.02, wide), (-0.12, 0.0)].iter().any(|(y, x)| gap(high + y, off + x).is_none_or(|d| (d - wall).abs() > 0.025)) { return false; }
        for i in 1..8 { let y = high * i as f32 / 8.0; let to = 0.4 + (y * angle.tan() - back - 0.03).max(0.0); for x in [-wide, 0.0, wide] { let from = foot + Vec3::Y * y + side * (off + x) + e.n * 0.4; if self.seen.ray(from, -e.n, to).is_some() || self.walls.ray(from, -e.n, to).is_some() { return false; } } }
        // The upper end goes towards the wall; what that would press into the ground is lifted.
        let tilt = Quat::from_axis_angle(vec3(side.z, side.x, side.y), -angle); let at = foot + Vec3::Y * (-a.x * angle.sin()).max(0.0); let q = vec3(at.z, at.x, at.y) / UNIT;
        if !self.add(k, Mat4::from_translation(q) * Mat4::from_quat(tilt) * Mat4::from_rotation_z((yaw(e.n) + turn).to_radians()) * Mat4::from_translation(vec3(0.0, 0.0, -a.z / UNIT)) * own) { return false; }
        self.taken.push((foot, half.max(0.12), self.group)); self.leant.push((e.p, k.0)); true
    }

    /// Something that is fixed to a wall, with its middle at a height between two. The wall has to be plain and even behind all of it. Returns where on the wall it is.
    fn hang(&mut self, (k, from, to): (Thing, f32, f32), e: &Edge) -> Option<Vec3> {
        let (lo, hi) = self.boxed(k, 1.0)?; let (w, h) = ((hi.y - lo.y) * 0.5, (hi.z - lo.z) * 0.5); let side = Vec3::Y.cross(e.n); if !self.suits(k.0, e) { return None; } let c = e.p + Vec3::Y * self.dice.span(from, to); if self.taken.iter().any(|q| (q.0.x - c.x).hypot(q.0.z - c.z) < q.1 + w + 0.1 && (c.y - q.0.y - h) < 0.9 && q.0.y < c.y) { return None; } let (mut a, mut b) = (f32::MAX, f32::MIN);
        for y in [-1.0, 0.0, 1.0] { for x in [-1.0, 0.0, 1.0] { let (d, kind) = self.face(c + side * (x * (w + 0.03)) + Vec3::Y * (y * (h + 0.03)), e.n)?; if !kind.is_empty() { return None; } a = a.min(d); b = b.max(d); } }
        if b - a > 0.014 || a.abs() > 0.12 { return None; } let on = c - e.n * a; let out = on + e.n * 0.07;
        if !self.clear(out, w + 0.08, &[side, -side]) || !self.clear(out, h + 0.08, &[Vec3::Y, -Vec3::Y]) || !self.clear(out, hi.x - lo.x + 0.35, &[e.n]) || self.hung.iter().any(|q| q.0.distance(on) < q.1 + w.max(h) + 0.12) { return None; }
        if !self.put(k, on - side * (lo.y + hi.y) * 0.5 - Vec3::Y * (lo.z + hi.z) * 0.5 + e.n * (0.002 - lo.x), Quat::IDENTITY, yaw(e.n), Vec3::ONE) { return None; }
        self.hung.push((on, w.max(h))); Some(on)
    }

    /// Whether a wall is plain and even around a height, for the eye as well: it has to be there across `half` to both sides and from `low` to `high`.
    fn even(&self, e: &Edge, half: f32, low: f32, high: f32) -> bool {
        let side = Vec3::Y.cross(e.n);
        [low, (low + high) * 0.5, high].iter().all(|y| [-half, 0.0, half].iter().all(|x| { let p = e.p + side * *x + Vec3::Y * *y; self.walls.ray(p + e.n * 0.6, -e.n, 0.75).is_some_and(|h| (h.dist - 0.6).abs() < 0.035 && h.n.dot(e.n) > 0.97) && self.face(p, e.n).is_some_and(|(d, k)| d.abs() < 0.07 && k.is_empty()) }))
    }
}

fn edges(ground: &Ground, walls: &Collision, starts: &[Vec3]) -> (Vec<Edge>, Vec<(Vec3, bool, bool)>) {
    let soil = |k: &str| ["grass", "dirt", "sand", "gravel", "mud", "foliage", "rock"].iter().any(|s| k.contains(s));
    let spots = ground.reach(starts, walls);
    let (mut out, mut seen, mut free) = (vec![], HashSet::new(), vec![]);
    for (p, kind) in &spots {
        let open = walls.ray(*p + vec3(0.0, 0.4, 0.0), vec3(0.1, 1.0, 0.07).normalize(), 60.0).is_none(); free.push((*p, open, soil(kind)));
        for i in 0..8 {
            let a = i as f32 * std::f32::consts::FRAC_PI_4; let d = vec3(a.cos(), 0.0, a.sin()); let low = *p + vec3(0.0, 0.25, 0.0);
            let Some(h) = walls.ray(low, d, 0.75).filter(|h| h.n.y.abs() < 0.12) else { continue }; let n = vec3(h.n.x, 0.0, h.n.z).normalize(); let Some(h) = walls.ray(low, -n, 0.8).filter(|h| h.n.dot(n) > 0.98) else { continue };
            let at = vec3(h.at.x, p.y, h.at.z); let key = ((at.x / 0.45).round() as i32, (at.y / 0.6).round() as i32, (at.z / 0.45).round() as i32, (yaw(n) / 30.0).round() as i32); if !seen.insert(key) { continue; }
            let side = Vec3::Y.cross(n); let from = at + n * 0.3;
            // A real wall, not the edge of a door or a post: it goes on to both sides and up to the chest.
            if ![(0.25, -0.3), (0.25, 0.3), (0.95, 0.0), (0.95, 0.25), (0.95, -0.25)].iter().all(|(y, x)| walls.ray(from + side * *x + Vec3::Y * *y, -n, 0.36).is_some_and(|h| (h.dist - 0.3).abs() < 0.04)) { continue; }
            let Some(f) = walls.ray(from + Vec3::Y * 0.5, -Vec3::Y, 1.0).filter(|f| (f.at.y - p.y).abs() < 0.12 && f.n.y > 0.9) else { continue }; let at = vec3(at.x, f.at.y, at.z);
            let corner = [side, -side].into_iter().find(|s| walls.ray(at + n * 0.3 + Vec3::Y * 0.3, *s, 0.9).is_some_and(|h| h.n.dot(*s) < -0.95));
            out.push(Edge { p: at, n, open, corner, soil: soil(kind), room: !open && !soil(kind) && !["snow", "ice", "asphalt", "slush"].iter().any(|w| kind.contains(w)), wood: kind.contains("wood") });
        }
    }
    (out, free)
}

/// Keeps chosen places apart from each other.
#[derive(Default)]
struct Apart(Vec<Vec3>);
impl Apart { fn take(&mut self, p: Vec3, r: f32) -> bool { if self.0.iter().any(|q| q.distance_squared(p) < r * r) { return false; } self.0.push(p); true } }

pub fn dress(files: &GameFiles, version: &str, name: &str, dir: &Path, tell: &dyn Fn(&str)) -> Result<()> {
    let out = crate::library::dress_folder(dir.parent().unwrap_or(dir), name); std::fs::create_dir_all(&out)?; let _ = std::fs::remove_file(out.join("map.json")); tell(tr!("Looking for places for props", "소품을 놓을 자리를 찾는 중"));
    let (_, nodes, ents) = map::world(files, name)?; let (ground, walls) = (Ground::load(dir)?, Collision::load(dir)?); let th = theme(name);
    let at = |e: &crate::convert::ents::Entity| { let p = e.v3("origin", Vec3::ZERO); to_world(p.x, p.y, p.z) };
    let starts: Vec<Vec3> = ents.iter().filter(|e| e.class().starts_with("info_player_") || e.class().starts_with("info_deathmatch")).map(at).collect(); let doors: Vec<Vec3> = ents.iter().filter(|e| e.class().contains("door")).map(at).collect();
    let (mut edges, mut free) = edges(&ground, &walls, &starts); edges.retain(|e| doors.iter().all(|d| d.distance_squared(e.p) > 2.2));
    let seed = name.bytes().fold(7u64, |a, b| a.wrapping_mul(131).wrapping_add(b as u64));
    let mut models = Models::new(files); let (seen, signs) = { let near: HashSet<(i32, i32)> = free.iter().flat_map(|f| { let (x, z) = ((f.0.x / 2.0).floor() as i32, (f.0.z / 2.0).floor() as i32); (-2..=2).flat_map(move |i| (-2..=2).map(move |j| (x + i, z + j))) }).collect(); let all = map::items(&mut models, &nodes, &ents, None); if std::env::var_os("NAMES").is_some() { for i in &all { for (n, d) in i.mesh.draws.iter().enumerate() { if i.only.is_none_or(|o| o == n) { println!("name {}|{}|{}", i.model.name, i.name, d.material); } } } } (visible(files, &all, &near), signs(&all, &near)) };
    let mut s = Scene { models, objects: Objects::default(), sizes: HashMap::new(), walls: &walls, seen, signs, hold: false, held: vec![], out: vec![], triangles: 0, most: 2_600_000, lamps: vec![], dice: Dice(seed), missing: HashSet::new(), taken: vec![], hung: vec![], leant: vec![], group: 0, told: vec![], why: "" };
    s.dice.mix(&mut edges); s.dice.mix(&mut free); let area = free.len() as f32 * 0.16; tell(&trf!("Placing props: {} along the walls, {area:.0} m² of floor", "소품을 놓는 중: 벽을 따라 {}곳, 바닥 {area:.0}㎡", edges.len()));

    // For checks: `LINEUP=<model>|<skin>,...` puts nothing but these up in the air, one beside the other, with their fronts to the camera.
    if let Ok(l) = std::env::var("LINEUP") {
        edges.clear(); free.clear(); s.why = "row";
        for (i, m) in l.split(',').enumerate() { let (k, skin) = m.split_once('|').unwrap_or((m, "")); let k: Thing = (Box::leak(k.to_string().into_boxed_str()), Box::leak(skin.to_string().into_boxed_str()), 0.0); if !s.put(k, vec3((i / 12) as f32 * 5.0 - 20.0, 14.0, (i % 12) as f32 * 5.0 - 30.0), Quat::IDENTITY, 0.0, Vec3::ONE) { eprintln!("no model {m}"); } }
    }
    // Above everybody's head first: lamps, what hangs on walls, cables and laundry between houses. They are few and seen from far away.
    let (mut lit, mut hung, mut lines, mut vines) = (Apart::default(), Apart::default(), Apart::default(), Apart::default());
    for e in &edges {
        s.why = "wall"; let top = walls.ray(e.p + e.n * 0.5 + Vec3::Y * 1.0, Vec3::Y, 9.0).map_or(9.0, |h| h.dist + 1.0); let side = Vec3::Y.cross(e.n);
        if !th.lamps.is_empty() && s.lamps.len() < 60 && top > 2.75 {
            let y = (top - 0.45).min(3.05); let far = if e.open { 11.0 } else { 7.5 };
            if lit.0.iter().all(|q| q.distance_squared(e.p) > far * far) && s.even(e, 0.32, y - 0.45, y + 0.3) && s.clear(e.p + e.n * 0.12 + Vec3::Y * y, 0.7, &[e.n, side, -side]) {
                let k = *s.dice.any(th.lamps); if let Some((lo, hi)) = s.boxed(k, 1.0) {
                    // Their own middle is where they are screwed on.
                    let back = s.face(e.p + Vec3::Y * y, e.n).map_or(0.0, |f| f.0); let p = e.p + Vec3::Y * y - e.n * (back - 0.004);
                    if s.put(k, p, Quat::IDENTITY, yaw(e.n), Vec3::ONE) { lit.0.push(e.p); s.hung.push((p, 0.4)); let g = th.glow; let q = p + e.n * (hi.x * 0.78).max(0.12) + Vec3::Y * (lo.z * 0.35).max(-0.25); let d = (e.n * 0.45 - Vec3::Y).normalize(); s.lamps.push([q.x, q.y, q.z, d.x, d.y, d.z, g[0], g[1], g[2], if e.open { 11.0 } else { 9.0 }, !e.open as i32 as f32]); }
                }
                continue;
            }
        }
        if !e.open { continue; }
        if !th.ivy.is_empty() && vines.0.iter().all(|q| q.distance_squared(e.p) > (64.0 / th.green.max(0.2)).max(30.0)) && s.even(e, 0.6, 0.35, 2.7) {
            let k = *s.dice.any(th.ivy); let (y, z) = (if k.0.contains("anubis") { 3.0 } else { 0.0 }, s.dice.span(0.9, 1.25)); let back = s.face(e.p + Vec3::Y * 1.4, e.n).map_or(0.0, |f| f.0);
            if (y == 0.0 || s.even(e, 1.4, 1.2, 3.1)) && s.put(k, e.p + Vec3::Y * y - e.n * back, Quat::IDENTITY, yaw(e.n), Vec3::splat(z)) { vines.0.push(e.p); s.hung.push((e.p + Vec3::Y * 1.4, 0.9)); s.hung.push((e.p + Vec3::Y * 3.0, 0.9)); continue; }
        }
        if !th.high.is_empty() && hung.0.iter().all(|q| q.distance_squared(e.p) > 90.0) {
            let k = *s.dice.any(th.high); if let Some(on) = s.hang(k, e) { hung.0.push(e.p); let y = on.y - e.p.y;
                // Its cable goes up the wall.
                if s.even(e, 0.1, y + 0.7, y + 3.2) { s.put(t("generic/cable_kit_02/cable_kit_02_str_128_a"), on + Vec3::Y * 0.35 + side * 0.18, Quat::from_axis_angle(vec3(e.n.z, e.n.x, 0.0), std::f32::consts::FRAC_PI_2), yaw(e.n), Vec3::splat(0.95)); } continue; }
        }
        // From house to house.
        s.why = "line";
        if lines.0.len() < 34 && lines.0.iter().all(|q| q.distance_squared(e.p) > 42.0) {
            let y = s.dice.span(4.3, 6.2); let a = e.p + Vec3::Y * y + e.n * 0.03; let slant = (e.n + side * s.dice.span(-0.35, 0.35)).normalize();
            if !s.even(e, 0.25, y - 0.2, y + 0.3) { continue; } let Some(h) = walls.ray(a, slant, 17.0).filter(|h| h.dist > 3.6 && h.n.dot(e.n) < -0.75) else { continue }; if !s.face(h.at, h.n).is_some_and(|(d, k)| d.abs() < 0.08 && k.is_empty()) { continue; } let b = h.at - slant * 0.03 + Vec3::Y * s.dice.span(-0.3, 0.3);
            let long = a.distance(b); let wash = th.laundry && long < 7.5 && s.dice.next() < 0.7; let sag = long * if wash { 0.018 } else { 0.05 }; let on = |u: f32| a.lerp(b, u) - Vec3::Y * sag * 4.0 * u * (1.0 - u);
            if (1..12).any(|i| walls.ray(on(i as f32 / 12.0), -Vec3::Y, 2.6 + if wash { 1.1 } else { 0.0 }).is_some()) || (0..11).any(|i| { let (p, q) = (on(i as f32 / 12.0 + 0.02), on((i + 1) as f32 / 12.0)); walls.ray(p, (q - p).normalize(), p.distance(q)).is_some() }) { continue; }
            lines.0.push((a + b) * 0.5); let n = (long / 1.1).ceil() as i32;
            for i in 0..n { let (p, q) = (on(i as f32 / n as f32), on((i + 1) as f32 / n as f32)); let d = vec3(q.z - p.z, q.x - p.x, q.y - p.y); s.put(t("generic/cable_kit_02/cable_kit_02_str_64_a"), p, Quat::from_rotation_arc(Vec3::Y, d.normalize()), 0.0, vec3(0.42, d.length() / UNIT / 64.0, 0.42)); }
            let across = yaw((b - a).normalize()) - 90.0;
            if wash { let mut u = 0.14; while u < 0.88 { let k = *s.dice.any(&[t("cs_italy/props/clothing/italy_hanging_clothes_1"), t("cs_italy/props/clothing/italy_hanging_clothes_2"), t("cs_italy/props/clothing/italy_hanging_clothes_3"), t("cs_italy/props/clothing/italy_hanging_clothes_4")]); let k = (k.0, "no_motion", 0.0); s.put(k, on(u) - Vec3::Y * 0.02, Quat::IDENTITY, across, Vec3::ONE); u += s.dice.span(0.55, 0.95) / long; } }
            else if th.lights && s.dice.next() < 0.75 {
                let m = (long / 0.85) as i32; for i in 1..m { let p = on(i as f32 / m as f32) - Vec3::Y * 0.09; let c = vec3(45.5, 0.0, 9.0) * 0.8 * UNIT; let turn = Quat::from_rotation_x(std::f32::consts::PI); let c = turn * c; s.put(("generic/lamp_kit_01/lamp_01_a_bulb_b", "Glow_White_100", 0.0), p - vec3(c.y, c.z, c.x), turn, 0.0, Vec3::splat(0.8)); }
                let g = th.glow; let q = on(0.5) - Vec3::Y * 0.15; s.lamps.push([q.x, q.y, q.z, 0.0, -1.0, 0.0, g[0], g[1], g[2], 8.5, 2.0]);
            }
        }
    }

    // Along the walls: what somebody put there, what is mounted within reach, what broke off, weeds, and what the wind gathers.
    let mut stood: Vec<(Vec3, *const Set)> = vec![]; let mut nailed: Vec<(Vec3, &str)> = vec![]; let (mut grown, mut near, mut broken) = (Apart::default(), Apart::default(), Apart::default());
    for e in &edges {
        let side = Vec3::Y.cross(e.n);
        if s.dice.next() < if e.corner.is_some() { 0.8 } else { 0.5 } && (e.open || s.tall(e, 1.6)) && stood.iter().all(|q| q.0.distance_squared(e.p) > if e.corner.is_some() { 16.0 } else { 25.0 }) {
            // Only what is at home here: there has to be something of the map close by that goes with it, in a corner or right beside that thing.
            let fit: Vec<(&Set, f32)> = th.sets.iter().filter(|(x, _)| stood.iter().all(|q| q.1 != std::ptr::from_ref(*x) || q.0.distance_squared(e.p) > x.apart * x.apart) && !(e.wood && x.near & (crate::convert::props::WORK | crate::convert::props::TANK) != 0) && x.open.is_none_or(|o| if o { e.open } else { e.room }) && (x.soil || !e.soil || th.green < 0.6) && (x.near == 0 || s.sees(e.p, e.n, x.near, if e.corner.is_some() { x.within } else { x.within.min(2.2) })) && !x.main.iter().any(|k| k.0.contains("cooler") && s.has(e.p, &["cooler", "dispense"], 14.0))).copied().collect();
            let mut u = s.dice.next() * fit.iter().map(|x| x.1).sum::<f32>(); if let Some((set, _)) = fit.iter().find(|x| { u -= x.1; u <= 0.0 }) { if s.arrange(set, e) { stood.push((e.p, std::ptr::from_ref(*set))); } }
        }
        s.why = "hung"; if !th.hung.is_empty() && s.dice.next() < 0.12 && near.0.iter().all(|q| q.distance_squared(e.p) > 49.0) { let fit: Vec<(Thing, f32, f32)> = th.hung.iter().filter(|k| nailed.iter().all(|q| q.1 != k.0.0 || q.0.distance_squared(e.p) > if k.0.0.contains("vent") { 750.0 } else { 260.0 }) && s.suits(k.0.0, e)).copied().collect(); if !fit.is_empty() { let k = *s.dice.any(&fit); if s.hang(k, e).is_some() { near.0.push(e.p); nailed.push((e.p, k.0.0)); } } }
        // Where a wall crumbles, its pieces lie below: the larger ones close to it.
        s.why = "rubble"; if !th.rubble.is_empty() && s.dice.next() < 0.02 * th.mess && broken.0.iter().all(|q| q.distance_squared(e.p) > 81.0) && s.even(e, 0.5, 0.3, 1.6) {
            s.group += 1; let n = s.dice.span(4.0, 10.0) as i32; let mut any = false; for i in 0..n { let p = e.p + side * (s.dice.span(-1.0, 1.0) * s.dice.next() * 0.9) + e.n * (0.1 + 0.7 * s.dice.next().powi(2)); any |= s.drop(th.rubble, p, 1.05 - 0.06 * i as f32); } if any { broken.0.push(e.p); }
        }
        if e.open && !th.weeds.is_empty() && s.dice.next() < th.green * if e.soil { 1.0 } else { 0.6 } && grown.take(e.p, if e.soil { 0.8 } else { 1.25 }) {
            let n = 1 + (s.dice.next() * if e.soil { 5.0 } else { 3.0 }) as i32; s.group += 1;
            s.why = "weed"; for _ in 0..n { let p = e.p + side * s.dice.span(-0.75, 0.75) + e.n * s.dice.span(0.03, 0.2); if s.face(p - e.n * (p - e.p).dot(e.n) + Vec3::Y * 0.2, e.n).is_none_or(|(d, k)| d.abs() > 0.2 || k == "door" || k == "window") { continue; } let Some((at, nn)) = s.floor(p, 0.08) else { continue }; if !s.free(at, 0.0) { continue; } let k = *s.dice.any(th.weeds); let (z, y) = (s.dice.span(0.55, 1.0) * if e.soil { 1.0 } else { 0.75 }, s.dice.span(0.0, 360.0)); s.put(k, at, Scene::lean(nn), y, Vec3::splat(z)); }
        }
        // What the wind and people leave gathers at walls.
        s.why = "drop"; if s.dice.next() < 0.16 * th.mess { s.group += 1; let l = if e.open { th.litter } else { th.inside }; let n = 1 + (s.dice.next().powi(2) * 4.0) as i32; for _ in 0..n { let p = e.p + side * s.dice.span(-0.8, 0.8) + e.n * (0.1 + 0.9 * s.dice.next().powi(2)); if s.clear(e.p + e.n * 0.2 + Vec3::Y * 0.2, 0.9, &[(p - e.p).normalize_or(e.n)]) { s.drop(l, p, 1.0); } } }
    }
    // Leaves, stones and grass out in the open.
    let mut wide = Apart::default(); let (leaves, stones) = (th.flat.first().is_some_and(|f| f.0.contains("leaves")), th.flat); s.group += 1;
    for (p, open, soil) in &free {
        if !*open { s.why = "drop"; if s.dice.next() < 0.008 * th.mess { s.drop(th.inside, *p, 1.0); } continue; }
        s.why = "flat"; if leaves { if s.dice.next() < 0.05 && wide.0.iter().all(|q| q.distance_squared(*p) > 14.0 / th.green.max(0.3)) { let z = s.dice.span(0.3, 0.7); if s.drop(stones, *p, z) { wide.0.push(*p); } } } else if s.dice.next() < 0.014 { let z = s.dice.span(0.22, 0.5); s.drop(stones, *p, z); }
        s.why = "soil"; if *soil && s.dice.next() < 0.16 * th.green { let q = *p + vec3(s.dice.span(-0.2, 0.2), 0.0, s.dice.span(-0.2, 0.2)); let z = s.dice.span(0.6, 1.0); s.drop(th.soil, q, z); }
        else if s.dice.next() < 0.004 * th.mess { s.why = "drop"; s.drop(th.litter, *p, 0.9); }
    }
    if std::env::var_os("SHOW").is_some() { for l in &s.told { eprintln!("{l}"); } for m in &s.missing { eprintln!("no model {m}"); } eprintln!("{} edges, {} spots, {} faces, {} sets, {} hung, {} lines, {} lean, {} groups of weeds", edges.len(), free.len(), s.seen.tri.len(), stood.len(), near.0.len(), lines.0.len(), s.leant.len(), grown.0.len()); }

    let Scene { out: items, lamps, triangles, mut objects, .. } = s; tell(&trf!("{} props, {} lamps, {:.2}M triangles", "소품 {}개, 등 {}개, 삼각형 {:.2}M", items.len(), lamps.len(), triangles as f64 / 1e6));
    let mut items = items; items.extend(objects.pieces()); let laid = bundle(files, &items, &out)?; let things = objects.finish(&laid, &out)?; let mut pack = Pack::new(files); let mats = pictures(&mut pack, laid.mats, &laid.tex, 512); let (list, bytes) = pack.write(&out.join("textures.bin"))?;
    let info = json!({ "name": name, "stride": 48, "vertices": laid.vertices, "indices": laid.indices, "parts": laid.table, "ranges": laid.ranges, "materials": mats, "textures": list, "textureBytes": bytes, "lightmap": { "color": -1, "dir": -1, "shadow": -1 }, "bounds": [laid.lo.x, laid.lo.y, laid.lo.z, laid.hi.x, laid.hi.y, laid.hi.z], "sky": { "tex": -1 }, "lamps": lamps, "objects": things });
    write_info(&out.join("map.json"), FORMAT, "version", version, &info)?; tell(&trf!("{} prop textures, {:.0} MB", "소품 텍스처 {}개 {:.0}MB", info["textures"].as_array().map_or(0, Vec::len), bytes as f64 / 1e6));
    Ok(())
}
