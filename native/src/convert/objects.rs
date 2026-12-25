//! Things in a map that can break, be pushed or open. Each keeps to itself, so that the viewer can take it away or move it, and what it breaks into comes along.
use crate::convert::dress::size;
use crate::convert::map::{Fade, Item, Laid, Models, SWAP};
use crate::convert::model::Model;
use crate::convert::text;
use anyhow::Result;
use glam::{Mat4, Quat, Vec3, Vec4, vec3};
use serde_json::{Value, json};
use std::{collections::HashMap, path::Path, sync::Arc};

/// Chance that is the same every time.
struct Dice(u64);
impl Dice { fn next(&mut self) -> f32 { self.0 = self.0.wrapping_mul(0x5851_f42d_4c95_7f2d).wrapping_add(0x1405_7b7e_f767_814f); let x = self.0 ^ (self.0 >> 29); ((x >> 20) & 0xff_ffff) as f32 / 0xff_ffff as f32 } }

/// What becomes of a thing that is hit: it breaks, it flies off as a whole, or nothing.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Way { Breaks, Flies, Stays }

struct Told { kind: &'static str, health: f32, way: Way, pieces: Vec<(String, Mat4, f32, f32)> }

const NAMED: [(&str, &[&str], f32, Way); 7] = [
    ("pottery", &["pottery", "vase", "flower_pot", "ceramic", "amphora", "claypot", "planter_", "_pot_"], 5.0, Way::Breaks),
    ("glass", &["wine_bottle", "glassbottle", "glass_bottle", "beer_bottle", "_jar"], 1.0, Way::Breaks),
    ("wood", &["fruit_box", "fruit_container", "wooden_crate", "wood_crate", "bar_stool", "wood_chair", "wood_bucket", "stool01"], 60.0, Way::Breaks),
    ("plastic", &["traffic_cone", "drink_container_cup", "milk_crate", "plastic_box", "wet_floor", "plasticbottle", "hard_hat", "garbage_can_1", "balloon"], 0.0, Way::Flies),
    ("metal", &["drink_container_can", "spray_paint_can", "paint_can", "metalcan", "metal_bucket", "watering_can"], 0.0, Way::Flies),
    ("cardboard", &["food_container", "cardboard_box", "pizzabox", "sodacup", "shoe0"], 0.0, Way::Flies),
    ("food", &["italy_food_", "food_melon"], 5.0, Way::Breaks),
];

/// What a model says about how it breaks, or what its name suggests. `brush`: a pane or a wall of the map itself.
fn told(source: &mut Models, m: &Model, class: &str) -> Told {
    let d = text::kv3(m.data["m_modelInfo"]["m_keyValueText"].text()); let base = d["prop_data"]["base"].text().to_lowercase(); let name = m.name.to_lowercase();
    let mut pieces = vec![];
    for p in d["break_list"].list() {
        let f = p["model"].text().replace('\\', "/"); if f.is_empty() || source.get(&f).is_none() { continue; }
        let v = |k: &str| { let l = p[k].floats(); if l.len() > 2 { vec3(l[0], l[1], l[2]) } else { Vec3::ZERO } }; let a = v("offset_rotation");
        let at = Mat4::from_translation(v("offset")) * Mat4::from_rotation_z(a.y.to_radians()) * Mat4::from_rotation_y(a.x.to_radians()) * Mat4::from_rotation_x(a.z.to_radians());
        pieces.push((f, at, p["random_spawn_chance"].number().unwrap_or(1.0) as f32, p["fadetime"].number().unwrap_or(10.0) as f32));
    }
    let health = d["prop_data"]["health"].number().unwrap_or(0.0) as f32; let first = base.split('.').next().unwrap_or("");
    let kind = match first { "glass" => "glass", "pottery" => "pottery", "wooden" => "wood", "metal" => "metal", "plastic" | "plasticsmall" => "plastic", "cardboard" => "cardboard", "item" => if name.contains("food") || name.contains("fruit") { "food" } else { "cardboard" }, "stone" | "concrete" => "stone", "cloth" => "cloth", "door" => if name.contains("wood") { "wood" } else { "metal" }, _ => "" };
    if matches!(class, "func_door" | "func_door_rotating" | "func_movelinear") { return Told { kind: if name.contains("wood") { "wood" } else { "metal" }, health: 1e9, way: Way::Stays, pieces }; } // the walls that slide away stay whole
    if class == "func_breakable" { return Told { kind: "glass", health: 1.0, way: Way::Breaks, pieces }; }
    if !kind.is_empty() {
        let way = if !pieces.is_empty() || kind == "glass" || kind == "pottery" { Way::Breaks } else if first == "door" || base.contains("large") || class.starts_with("prop_door") { Way::Stays } else { Way::Flies };
        let health = if first == "door" { 1e9 } else if health > 0.0 { health } else { match kind { "glass" => 1.0, "pottery" | "food" => 5.0, "wood" => 60.0, "stone" => 90.0, _ => 40.0 } };
        return Told { kind, health, way, pieces };
    }
    let part = name.rsplit('/').next().unwrap_or(&name);
    match NAMED.iter().find(|n| n.1.iter().any(|w| part.contains(w))) { Some(n) => Told { kind: n.0, health: n.2, way: n.3, pieces }, None => Told { kind: if name.contains("wood") { "wood" } else if name.contains("glass") { "glass" } else { "metal" }, health: 100.0, way: if pieces.is_empty() { Way::Stays } else { Way::Breaks }, pieces } }
}

/// Cells around points strewn over a thing: what lies in one of them is one piece. Flat things are cut across their thickness, wood along its grain.
fn cells(lo: Vec3, hi: Vec3, on: &[Vec3], kind: &str, dice: &mut Dice) -> Vec<Arc<Vec<Vec4>>> {
    let s = hi - lo; let thin = (0..3).min_by(|a, b| s[*a].total_cmp(&s[*b])).unwrap(); let long = (0..3).max_by(|a, b| s[*a].total_cmp(&s[*b])).unwrap(); let flat = s[thin] < s[long] * 0.12;
    let (a, b) = ((thin + 1) % 3, (thin + 2) % 3); let area = s[a] * s[b];
    let n = if flat { ((area / 0.045) as usize).clamp(9, 46) } else { match kind { "wood" => 11, "food" => 5, _ => 9 + (s.max_element() * 6.0) as usize }.min(16) };
    let mut points: Vec<Vec3> = vec![];
    for _ in 0..n * 30 { if points.len() == n { break; }
        let p = if flat || on.is_empty() { let mut p = lo + s * vec3(dice.next(), dice.next(), dice.next()); if flat { p[thin] = (lo[thin] + hi[thin]) * 0.5; } p } else { on[(dice.next() * (on.len() - 1) as f32) as usize] };
        let least = if flat { (area / n as f32).sqrt() * (0.35 + 0.4 * dice.next()) } else { s.max_element() * 0.12 };
        if points.iter().all(|q| q.distance(p) > least) { points.push(p); }
    }
    let mut stretch = Vec3::ONE; if flat { stretch[thin] = 0.0; } if !flat && matches!(kind, "wood" | "metal") { stretch[long] = 0.16; }
    (0..points.len()).map(|i| Arc::new((0..points.len()).filter(|j| *j != i).map(|j| { let (p, q) = (points[i], points[j]); let n = (q - p) * stretch; let l = n.length().max(1e-6); (n / l).extend((n.dot(p + q) * 0.5) / l) }).collect())).collect()
}

/// Places of a model's corners, in metres with Y up, and three of them for every triangle.
fn shape(m: &Model) -> Vec<Vec3> {
    let mut out = vec![];
    for x in &m.meshes { for d in x.draws.iter().filter(|d| !crate::convert::map::hidden(&d.material)) {
        let Ok((index, span)) = x.corners(d) else { continue }; if index.is_empty() { continue; } let Some((v, f)) = x.find(d, "POSITION", 0) else { continue }; let Ok((p, _)) = v.floats(f, &span) else { continue };
        out.extend(index.iter().filter_map(|i| p.get(*i as usize + d.base - span.start)).map(|p| SWAP.transform_point3(vec3(p[0], p[1], p[2]))));
    } } out
}

#[derive(Default)]
pub struct Objects { models: Vec<Value>, known: HashMap<(String, String, [u8; 3], bool), Option<usize>>, list: Vec<Value>, parts: Vec<Item>, shapes: Vec<f32> }
impl Objects {
    fn part(&mut self, m: &Arc<Model>, place: Mat4, skin: &str, tint: Vec3, fade: Option<Fade>, clip: Option<(Arc<Vec<Vec4>>, f32)>) -> usize {
        self.list.push(json!({ "piece": 1 })); let object = self.list.len() as u32;
        for x in &m.meshes { self.parts.push(Item { name: String::new(), mesh: x.clone(), model: m.clone(), only: None, place, skin: skin.into(), tint, fade, object, clip: clip.clone() }); } object as usize
    }
    /// Notes a thing and gives it its number, if it is one that can break or move. `always`: whatever it is.
    pub fn add(&mut self, source: &mut Models, m: &Arc<Model>, class: &str, skin: &str, tint: Vec3, place: Mat4, fade: Option<Fade>, always: bool, more: Value) -> u32 {
        let key = (m.name.clone(), skin.to_string(), (tint * 31.0).round().to_array().map(|x| x as u8), always);
        let model = if let Some(k) = self.known.get(&key) { *k } else {
            let mut t = told(source, m, class); let (lo, hi, n) = size(m);
            let k = if n == 0 || t.way == Way::Stays && !always { None } else {
                let corners = shape(m); let (a, b) = corners.iter().fold((Vec3::MAX, Vec3::MIN), |(a, b), p| (a.min(*p), b.max(*p))); let _ = (lo, hi);
                // A single piece that does not lie where the thing does: the thing falls over as a whole.
                if t.pieces.len() == 1 && (b - a).min_element() > (b - a).max_element() * 0.12 || t.pieces.len() == 1 && t.kind != "glass" { let c = source.get(&t.pieces[0].0).map(|m| shape(&m)).unwrap_or_default(); let (x, y) = c.iter().fold((Vec3::MAX, Vec3::MIN), |(a, b), p| (a.min(*p), b.max(*p))); if c.is_empty() || ((x + y) * 0.5).distance((a + b) * 0.5) > 0.1 { t.pieces.clear(); if t.kind != "glass" { t.way = Way::Flies; } } }
                let mut dice = Dice(m.name.bytes().fold(7, |h: u64, c| h.wrapping_mul(1_099_511_628_211) ^ c as u64)); let mut pieces = vec![];
                if t.way == Way::Breaks && !corners.is_empty() {
                    let s = b - a; let pane = t.kind == "glass" && s.min_element() < s.max_element() * 0.12;
                    // The game's pieces mostly lie around their own middle, and nothing says where they belong. Then the thing itself is cut up.
                    let lost = t.pieces.len() > 1 && t.pieces.iter().all(|p| source.get(&p.0).is_none_or(|m| { let c = shape(&m); let (x, y) = c.iter().fold((Vec3::MAX, Vec3::MIN), |(a, b), p| (a.min(*p), b.max(*p))); c.is_empty() || ((x + y) * 0.5).length() < 0.012 }) && p.1.w_axis.truncate().length() < 0.5);
                    if t.pieces.is_empty() || lost || pane && t.pieces.len() < 4 {
                        // Of a pane the game has a single piece, whose glass is cracked.
                        let from = t.pieces.first().filter(|_| pane).and_then(|p| source.get(&p.0)).filter(|m| { let c = shape(m); let (x, y) = c.iter().fold((Vec3::MAX, Vec3::MIN), |(a, b), p| (a.min(*p), b.max(*p))); !c.is_empty() && x.distance(a) < 0.12 && y.distance(b) < 0.12 && !m.meshes.iter().flat_map(|x| &x.draws).any(|d| d.material.contains("glass_plate_shatter")) }).unwrap_or(m.clone());
                        for c in cells(a, b, &corners, t.kind, &mut dice) { let id = self.part(&from, Mat4::IDENTITY, skin, tint, fade, Some((c, if pane { 0.0 } else { match t.kind { "pottery" => 0.007, "glass" => 0.004, "food" => 0.006, "stone" => 0.012, "metal" => 0.0015, _ => 0.003 } }))); pieces.push(json!([id, 1.0, if pane { 12.0 } else { 20.0 }])); }
                    } else { for (f, at, chance, stay) in &t.pieces { if let Some(p) = source.get(f) { let id = self.part(&p, *at, skin, tint, fade, None); pieces.push(json!([id, chance, stay.max(12.0)])); } } }
                }
                let first = self.shapes.len() / 9; if corners.len() <= 3 * 9000 { for p in &corners { self.shapes.extend(p.to_array()); } } let two = |v: Vec3| v.to_array().map(|x| (x as f64 * 1e4).round() / 1e4);
                self.models.push(json!({ "name": m.name, "kind": t.kind, "health": t.health, "way": match t.way { Way::Breaks => "breaks", Way::Flies => "flies", Way::Stays => "stays" }, "lo": two(a), "hi": two(b), "tri": [first, self.shapes.len() / 9 - first], "pieces": pieces }));
                Some(self.models.len() - 1)
            };
            self.known.insert(key, k); k
        };
        let Some(model) = model else { return 0 };
        let w = SWAP * place * SWAP.inverse(); let mut o = json!({ "m": model, "p": w.to_cols_array_2d().iter().flat_map(|c| c[..3].iter().map(|x| (*x as f64 * 1e5).round() / 1e5).collect::<Vec<_>>()).collect::<Vec<f64>>() });
        if let (Value::Object(o), Value::Object(m)) = (&mut o, more) { o.extend(m); }
        self.list.push(o); self.list.len() as u32
    }
    /// The pieces, which lie hidden among the rest of the map until they are needed.
    pub fn pieces(&mut self) -> Vec<Item> { std::mem::take(&mut self.parts) }
    /// Writes the shapes, and says everything else. How large the pieces are is known by now.
    pub fn finish(mut self, laid: &Laid, out: &Path) -> Result<Value> {
        let mut boxes: HashMap<u32, (Vec3, Vec3)> = HashMap::new();
        for (r, o) in laid.ranges.iter().zip(&laid.own).filter(|x| *x.1 > 0) { let f = |i: usize| vec3(r[i].as_f64().unwrap_or(0.0) as f32, r[i + 1].as_f64().unwrap_or(0.0) as f32, r[i + 2].as_f64().unwrap_or(0.0) as f32); let b = boxes.entry(*o).or_insert((Vec3::MAX, Vec3::MIN)); b.0 = b.0.min(f(3)); b.1 = b.1.max(f(6)); }
        for (i, o) in self.list.iter_mut().enumerate().filter(|x| x.1.get("piece").is_some()) { if let Some((a, b)) = boxes.get(&(i as u32 + 1)) { *o = json!({ "piece": 1, "c": ((*a + *b) * 0.5).to_array(), "h": ((*b - *a) * 0.5).to_array() }); } }
        std::fs::write(out.join("objects.bin"), self.shapes.iter().flat_map(|x| x.to_le_bytes()).collect::<Vec<u8>>())?;
        // Which of the pieces of the map belong to whom.
        let own: Vec<[u32; 2]> = laid.own.iter().enumerate().filter(|x| *x.1 > 0).map(|(i, o)| [i as u32, *o]).collect();
        Ok(json!({ "models": self.models, "list": self.list, "own": own }))
    }
}

/// What a door sounds like when it is opened, while it moves, once it is open and once it is shut: names of sound events.
pub fn noises(class: &str, of: &dyn Fn(&str) -> String) -> Option<Value> {
    let keys = match class { "prop_door_rotating" => ["soundunlockedoverride", "soundmoveoverride", "soundopenoverride", "soundcloseoverride"], "func_door" | "func_door_rotating" => ["", "noise1", "noise2", "startclosesound"], _ => return None };
    let mut l = keys.map(|k| if k.is_empty() { String::new() } else { of(k) }); if class.starts_with("func") && l[3].is_empty() { l[3] = l[2].clone(); } l.iter().any(|x| !x.is_empty()).then(|| json!(l))
}

/// Things of a map's author that the game keeps track of.
pub const CLASSES: [&str; 13] = ["func_door", "func_door_rotating", "func_movelinear", "prop_dynamic", "prop_dynamic_override", "prop_physics", "prop_physics_override", "prop_physics_multiplayer", "prop_door_rotating", "func_breakable", "func_brush", "func_button", "func_physbox"];

/// Cuts off everything beyond some planes. Corners in between are mixed from their neighbours. Models are hollow: with a thickness the piece also gets an inner side, and walls where it was cut.
pub fn clip(v: Vec<[u32; 12]>, i: Vec<u32>, planes: &[Vec4], thick: f32) -> (Vec<[u32; 12]>, Vec<u32>) {
    let at = |x: &[u32; 12]| vec3(f32::from_bits(x[0]), f32::from_bits(x[1]), f32::from_bits(x[2]));
    let mix = |a: &[u32; 12], b: &[u32; 12], t: f32| { let mut o = if t < 0.5 { *a } else { *b }; for k in [0, 1, 2, 5, 6] { o[k] = (f32::from_bits(a[k]) * (1.0 - t) + f32::from_bits(b[k]) * t).to_bits(); }
        for k in [3, 4, 8, 9, 11] { let mut w = 0; for s in 0..4 { let c = |x: u32| if k < 5 { (x >> (8 * s)) as u8 as i8 as f32 } else { (x >> (8 * s)) as u8 as f32 }; let m = c(a[k]) * (1.0 - t) + c(b[k]) * t; w |= if k < 5 { m.round() as i32 as u8 as u32 } else { m.round() as u32 & 255 } << (8 * s); } o[k] = if k == 3 { w & 0xff_ffff | o[3] & 0xff00_0000 } else { w }; } o };
    let (mut out, mut index) = (vec![], vec![]);
    for t in i.chunks_exact(3) {
        let mut l: Vec<[u32; 12]> = t.iter().map(|k| v[*k as usize]).collect();
        for p in planes { if l.is_empty() { break; } let d: Vec<f32> = l.iter().map(|x| p.truncate().dot(at(x)) - p.w).collect(); if d.iter().all(|d| *d <= 0.0) { continue; }
            let n = l.len(); let mut o = Vec::with_capacity(n + 1); for a in 0..n { let b = (a + 1) % n; if d[a] <= 0.0 { o.push(l[a]); } if (d[a] <= 0.0) != (d[b] <= 0.0) { o.push(mix(&l[a], &l[b], d[a] / (d[a] - d[b]))); } } l = o; }
        if l.len() < 3 { continue; } let first = out.len() as u32; out.extend(&l); for k in 1..l.len() as u32 - 1 { index.extend([first, first + k, first + k + 1]); }
        if thick <= 0.0 { continue; }
        let pack = |n: Vec3, w: u32| { let f = |x: f32| (x * 127.0).round() as i32 as u32 & 0xff; f(n.x) | f(n.y) << 8 | f(n.z) << 16 | w & 0xff00_0000 }; let way = |x: &[u32; 12]| vec3((x[3] as u8 as i8) as f32, ((x[3] >> 8) as u8 as i8) as f32, ((x[3] >> 16) as u8 as i8) as f32).normalize_or(Vec3::Y);
        let deeper = |x: &[u32; 12], n: Option<Vec3>, far: f32| { let mut o = *x; let w = way(x); let p = at(x) - w * far; o[0] = p.x.to_bits(); o[1] = p.y.to_bits(); o[2] = p.z.to_bits(); o[3] = pack(n.unwrap_or(-w), x[3]); o };
        let inner = out.len() as u32; out.extend(l.iter().map(|x| deeper(x, None, thick))); for k in 1..l.len() as u32 - 1 { index.extend([inner, inner + k + 1, inner + k]); }
        for a in 0..l.len() { let b = (a + 1) % l.len(); let Some(p) = planes.iter().find(|p| [a, b].iter().all(|k| (p.truncate().dot(at(&l[*k])) - p.w).abs() < 2e-5)) else { continue }; let n = Some(p.truncate().normalize_or(Vec3::Y)); let f = out.len() as u32; out.extend([deeper(&l[a], n, 0.0), deeper(&l[b], n, 0.0), deeper(&l[a], n, thick), deeper(&l[b], n, thick)]); index.extend([f, f + 2, f + 1, f + 1, f + 2, f + 3]); }
    }
    (out, index)
}

/// How something is turned that the game describes by three angles.
pub fn turned(a: Vec3) -> Quat { Quat::from_rotation_z(a.y.to_radians()) * Quat::from_rotation_y(a.x.to_radians()) * Quat::from_rotation_x(a.z.to_radians()) }
