//! Sound found by following rays through the solid shape of the map. From the ears rays go out in all directions and are thrown back from wall to wall. Every place they reach is asked whether it can see
//! the source of a sound: what comes back tells how loud, how late and from where its echoes arrive, how long the place rings, and which way sound finds around a corner when a wall is in between.
//! All strengths are kept for three bands: around 200, 1000 and 5000 hertz.
use crate::collide::Collision;
use glam::{Vec3, vec3};
use std::sync::Arc;

pub type Bands = [f32; 3];
const SPEED: f32 = 343.0;
const RAYS: usize = 160; const BOUNCES: usize = 7;
/// Echoes are gathered by how late they are, in seconds. What comes after the last of these is left to the reverberation.
pub const ECHOES: usize = 8; pub const UNTIL: [f32; ECHOES] = [0.008, 0.015, 0.024, 0.036, 0.051, 0.070, 0.094, 0.125];

/// What a surface swallows of every band, and what gets through a wall of it.
#[derive(Clone, Copy)]
struct Stuff { eats: Bands, lets: Bands }
fn stuff(name: &str) -> Option<Stuff> {
    let has = |l: &[&str]| l.iter().any(|k| name.contains(k));
    // Fences and the like are nothing to sound.
    if has(&["passbullets", "chainlink", "ladder", "grate", "water", "railing", "blocklight_blocklos"]) && !name.contains("blocksound") { return None; }
    Some(if has(&["carpet", "cloth", "grass", "dirt", "sand", "mud", "foliage", "gravel", "snow", "upholstery", "rubber"]) { Stuff { eats: [0.12, 0.38, 0.58], lets: [0.25, 0.06, 0.01] } }
        else if has(&["wood", "cardboard", "paper", "plastic", "ceiling"]) { Stuff { eats: [0.14, 0.12, 0.16], lets: [0.50, 0.22, 0.07] } }
        else if has(&["glass", "window"]) { Stuff { eats: [0.16, 0.07, 0.05], lets: [0.55, 0.30, 0.16] } }
        else if has(&["metal", "vent", "computer"]) { Stuff { eats: [0.07, 0.06, 0.08], lets: [0.42, 0.14, 0.05] } }
        else { Stuff { eats: [0.03, 0.05, 0.09], lets: [0.22, 0.05, 0.008] } })
}

#[derive(Clone, Copy)]
struct Node { lo: Vec3, hi: Vec3, /// The first child or the first triangle.
    at: u32, /// Triangles in a leaf, nothing in a branch.
    n: u32 }
/// The map as rays see it: its triangles in a tree of boxes.
pub struct Space { pub name: String, tri: Arc<Vec<[Vec3; 3]>>, kinds: Arc<Vec<u8>>, stuff: Vec<Option<Stuff>>, order: Vec<u32>, nodes: Vec<Node> }
struct Met { dist: f32, n: Vec3, stuff: Stuff }

impl Space {
    pub fn new(name: &str, walls: &Collision) -> impl FnOnce() -> Space + Send + 'static {
        let (name, tri, kinds, stuff) = (name.to_string(), walls.tri.clone(), walls.kinds.clone(), walls.names.iter().map(|n| stuff(n)).collect::<Vec<_>>());
        move || {
            let mut order: Vec<u32> = (0..tri.len() as u32).filter(|i| stuff.get(kinds[*i as usize] as usize).is_some_and(|s| s.is_some())).collect();
            let boxes: Vec<(Vec3, Vec3)> = tri.iter().map(|t| (t[0].min(t[1]).min(t[2]), t[0].max(t[1]).max(t[2]))).collect(); let mut nodes = vec![Node { lo: Vec3::ZERO, hi: Vec3::ZERO, at: 0, n: 0 }];
            let mut todo = vec![(0usize, 0usize, order.len())];
            while let Some((me, a, b)) = todo.pop() {
                let (mut lo, mut hi, mut cl, mut ch) = (Vec3::MAX, Vec3::MIN, Vec3::MAX, Vec3::MIN); for i in &order[a..b] { let (l, h) = boxes[*i as usize]; lo = lo.min(l); hi = hi.max(h); let c = (l + h) * 0.5; cl = cl.min(c); ch = ch.max(c); }
                nodes[me] = Node { lo, hi, at: a as u32, n: (b - a) as u32 }; if b - a <= 4 { continue; }
                // Split where the two halves have the least surface to be hit, tried at eleven places across the longest side.
                let wide = ch - cl; let axis = if wide.x > wide.y && wide.x > wide.z { 0 } else if wide.y > wide.z { 1 } else { 2 }; if wide[axis] < 1e-5 { continue; }
                const PARTS: usize = 12; let part = |i: u32| { let (l, h) = boxes[i as usize]; ((((l[axis] + h[axis]) * 0.5 - cl[axis]) / wide[axis] * PARTS as f32) as usize).min(PARTS - 1) };
                let mut bins = [(Vec3::MAX, Vec3::MIN, 0usize); PARTS]; for i in &order[a..b] { let k = part(*i); let (l, h) = boxes[*i as usize]; bins[k].0 = bins[k].0.min(l); bins[k].1 = bins[k].1.max(h); bins[k].2 += 1; }
                let cost = |l: &[(Vec3, Vec3, usize)]| { let (mut lo, mut hi, mut n) = (Vec3::MAX, Vec3::MIN, 0); for b in l { lo = lo.min(b.0); hi = hi.max(b.1); n += b.2; } if n == 0 { 0.0 } else { let d = hi - lo; (d.x * d.y + d.y * d.z + d.z * d.x) * n as f32 } };
                let best = (1..PARTS).map(|k| (cost(&bins[..k]) + cost(&bins[k..]), k)).min_by(|a, b| a.0.total_cmp(&b.0)).unwrap().1;
                let mut mid = a; for i in a..b { if part(order[i]) < best { order.swap(i, mid); mid += 1; } } if mid == a || mid == b { mid = (a + b) / 2; }
                let first = nodes.len(); nodes.push(nodes[me]); nodes.push(nodes[me]); nodes[me].at = first as u32; nodes[me].n = 0; todo.push((first, a, mid)); todo.push((first + 1, mid, b));
            }
            Space { name, tri, kinds, stuff, order, nodes }
        }
    }

    /// Goes through everything in the way up to `reach`. `any`: the first thing that is found is enough.
    fn walk(&self, from: Vec3, dir: Vec3, mut reach: f32, any: bool) -> Option<(u32, f32)> {
        if self.order.is_empty() { return None; } let inv = dir.recip(); let mut stack = [0u32; 64]; let mut top = 1; let mut best = None;
        while top > 0 {
            top -= 1; let n = &self.nodes[stack[top] as usize]; let (a, b) = ((n.lo - from) * inv, (n.hi - from) * inv); let (near, far) = (a.min(b).max_element(), a.max(b).min_element()); if !(near <= far && far >= 0.0 && near < reach) { continue; }
            if n.n == 0 { if top + 2 > stack.len() { continue; } let (l, r) = (n.at, n.at + 1); let c = |i: u32| { let n = &self.nodes[i as usize]; ((n.lo + n.hi) * 0.5 - from).dot(dir) }; if c(l) < c(r) { stack[top] = r; stack[top + 1] = l; } else { stack[top] = l; stack[top + 1] = r; } top += 2; continue; }
            for i in &self.order[n.at as usize..(n.at + n.n) as usize] {
                let v = &self.tri[*i as usize]; let (e, g) = (v[1] - v[0], v[2] - v[0]); let p = dir.cross(g); let det = e.dot(p); if det.abs() < 1e-10 { continue; }
                let q = from - v[0]; let u = q.dot(p) / det; if !(0.0..=1.0).contains(&u) { continue; } let r = q.cross(e); let w = dir.dot(r) / det; if w < 0.0 || u + w > 1.0 { continue; }
                let d = g.dot(r) / det; if d > 0.004 && d < reach { reach = d; best = Some((*i, d)); if any { return best; } }
            }
        }
        best
    }
    fn meet(&self, from: Vec3, dir: Vec3, reach: f32) -> Option<Met> {
        let (i, dist) = self.walk(from, dir, reach, false)?; let v = &self.tri[i as usize]; let n = (v[1] - v[0]).cross(v[2] - v[0]).normalize_or_zero();
        Some(Met { dist, n: if n.dot(dir) > 0.0 { -n } else { n }, stuff: self.stuff[self.kinds[i as usize] as usize]? })
    }
    fn sees(&self, a: Vec3, b: Vec3) -> bool { let d = b - a; let l = d.length(); l < 0.02 || self.walk(a, d / l, l - 0.01, true).is_none() }

    /// What gets through all walls between two places.
    fn through(&self, a: Vec3, b: Vec3) -> Bands {
        let d = b - a; let l = d.length(); let dir = d / l.max(1e-4); let (mut at, mut left, mut inside) = (0.0, [1.0f32; 3], None::<f32>);
        for _ in 0..12 {
            let Some(m) = self.meet(a + dir * at, dir, l - at) else { break }; at += m.dist + 0.004;
            // Into a wall and out of it again count as one; the thicker, the less is left.
            match inside.take() { None => { inside = Some(at); for (k, x) in left.iter_mut().enumerate() { *x *= m.stuff.lets[k]; } } Some(from) => { let thick = (at - from).min(6.0); if thick > 0.35 { for (k, x) in left.iter_mut().enumerate() { *x *= (-(thick - 0.35) * [0.7, 1.3, 2.2][k]).exp(); } } } }
            if left[0] < 0.002 { return [0.0; 3]; }
        }
        left
    }
}

/// The way over the roofs: how long it is, the first and the last edge it bends around, how many edges there are, and how far those two are apart.
struct Over { long: f32, first: Vec3, last: Vec3, edges: usize, apart: f32 }
impl Space {
    /// A string pulled tight over everything that stands between two places. Seen from the sky, so nothing where a hall has no opening is known here; whether both ends get up to it has to be asked.
    fn over(&self, a: Vec3, b: Vec3) -> Option<Over> {
        let flat = vec3(b.x - a.x, 0.0, b.z - a.z); let wide = flat.length(); if wide < 1.0 || self.order.is_empty() { return None; } let top = self.nodes[0].hi.y + 2.0; let n = (wide / 0.8).ceil().clamp(6.0, 72.0) as usize;
        let mut line: Vec<(f32, f32)> = vec![(0.0, a.y)];
        for i in 0..=n { let x = wide * (i as f32 / n as f32).clamp(0.15 / wide, 1.0 - 0.15 / wide); let p = vec3(a.x, top, a.z) + flat * (x / wide); let y = self.walk(p, Vec3::NEG_Y, top - self.nodes[0].lo.y + 4.0, false).map_or(f32::MIN, |m| top - m.1 + 0.25); if y > a.y + (b.y - a.y) * x / wide - 40.0 { line.push((x, y)); } }
        line.push((wide, b.y)); let mut hull: Vec<(f32, f32)> = vec![];
        for p in line { while hull.len() > 1 { let (u, v) = (hull[hull.len() - 2], hull[hull.len() - 1]); if (v.1 - u.1) * (p.0 - u.0) <= (p.1 - u.1) * (v.0 - u.0) { hull.pop(); } else { break; } } hull.push(p); }
        let long = hull.windows(2).map(|w| (w[1].0 - w[0].0).hypot(w[1].1 - w[0].1)).sum(); let edges = hull.len() - 2; if edges == 0 { return None; } let at = |p: (f32, f32)| vec3(a.x, p.1, a.z) + flat * (p.0 / wide);
        Some(Over { long, first: at(hull[1]), last: at(hull[hull.len() - 2]), edges, apart: hull[hull.len() - 2].0 - hull[1].0 })
    }
}

/// A place that a ray from the ears has reached.
struct Reach { at: Vec3, n: Vec3, long: f32, left: Bands, dir: Vec3 }
/// What is known of the surroundings of a pair of ears.
pub struct Ears { pub at: Vec3, reach: Vec<Reach>, /// Places in the open air that the ears can see, with how far away they are.
    air: Vec<(Vec3, f32)>, /// Seconds until the place has gone quiet, for each band.
    pub rings: Bands, /// How much of the sky is open, and from which side most of it is.
    pub sky: f32, pub way: Vec3 }

/// Directions spread evenly over a sphere, the same every time: what is heard must not flicker.
fn spread(i: usize, n: usize) -> Vec3 { let y = 1.0 - 2.0 * (i as f32 + 0.5) / n as f32; let r = (1.0 - y * y).max(0.0).sqrt(); let a = i as f32 * 2.399_963_2; vec3(a.cos() * r, y, a.sin() * r) }
fn dice(i: usize, k: usize) -> f32 { let mut x = (i as u32).wrapping_mul(0x9E37_79B1) ^ (k as u32).wrapping_mul(0x85EB_CA77); x ^= x >> 15; x = x.wrapping_mul(0xC2B2_AE3D); x ^= x >> 13; (x >> 8) as f32 / 16777216.0 }

impl Ears {
    pub fn new(space: &Space, at: Vec3) -> Ears {
        let (mut reach, mut air, mut open, mut way) = (Vec::with_capacity(RAYS * BOUNCES), vec![], 0, Vec3::ZERO); let (mut long, mut steps, mut kept) = (0.0f32, 0.0f32, [0.0f32; 3]); let mut up = 0;
        for i in 0..RAYS {
            let first = spread(i, RAYS); if first.y > 0.0 { up += 1; } let (mut p, mut d, mut far, mut left) = (at, first, 0.0, [1.0f32; 3]);
            for b in 0..BOUNCES {
                let Some(m) = space.meet(p, d, 160.0) else { if b == 0 { if first.y > 0.0 { open += 1; way += first; } for t in [2.0, 6.0, 14.0] { air.push((at + first * t, t)); } } long += 14.0; steps += 1.0; break };
                if b == 0 { for t in [0.3, 0.6, 0.93] { air.push((at + first * m.dist * t, m.dist * t)); } }
                far += m.dist; p += d * m.dist + m.n * 0.012; long += m.dist; steps += 1.0;
                // The air takes the high notes away on long ways.
                let air = [0.0003, 0.0011, 0.0085].map(|k: f32| (-k * m.dist).exp()); for k in 0..3 { left[k] *= (1.0 - m.stuff.eats[k]) * air[k]; kept[k] += (1.0 - m.stuff.eats[k]) * air[k]; }
                reach.push(Reach { at: p, n: m.n, long: far, left, dir: first });
                // Smooth walls throw most of it back like a mirror, the rest goes anywhere.
                let mirror = d - m.n * 2.0 * d.dot(m.n); let any = (m.n + spread((dice(i, b * 3 + 1) * 509.0) as usize, 509) * 0.999).normalize_or(m.n); d = if dice(i, b * 3 + 2) < 0.55 { mirror } else { any };
            }
        }
        // By the mean way between two walls and what is left after each (Eyring). What flies off into the sky is lost.
        let mean = long / steps.max(1.0); let rings = kept.map(|k| { let a = (k / steps.max(1.0)).clamp(0.02, 0.985); (13.8 * mean / (SPEED * -a.ln())).clamp(0.12, 5.5) });
        Ears { at, reach, air, rings, sky: open as f32 / up.max(1) as f32, way: way.normalize_or_zero() }
    }
}

/// One group of echoes: how late, how loud, how much of its high notes is left, and where from.
#[derive(Clone, Copy, Default, Debug)]
pub struct Echo { pub late: f32, /// How long the group lasts.
    pub wide: f32, pub loud: f32, pub cut: f32, pub from: Vec3 }
/// How a sound gets from its source to the ears.
#[derive(Clone, Copy, Debug)]
pub struct Path { /// How much of it arrives straight on or around a corner, up to which pitch, and from where it seems to come.
    pub straight: f32, pub cut: f32, pub from: Vec3, pub echoes: [Echo; ECHOES], /// How much goes into the reverberation.
    pub rings: f32, /// How open the way over the roofs is, from 0 to 1.
    pub open: f32 }

/// The pitch at which a simple filter has to begin, so that the middle band comes out this much weaker than the low one.
fn cut(b: Bands) -> f32 { if b[0] <= 1e-6 { return 400.0; } let mid = (b[1] / b[0]).clamp(0.02, 0.9999); let high = (b[2] / b[0]).clamp(0.004, 0.9999); let of = |r: f32, f: f32| f / (1.0 / (r * r) - 1.0).sqrt(); (of(mid, 1000.0) * of(high, 5000.0)).sqrt().clamp(180.0, 20000.0) }

/// What is left of a sound that comes over the roofs, by the rule engineers use for walls beside roads (ISO 9613-2): the longer the detour against the wavelength the less, but never less than a seventeenth.
/// Whoever stands inside hears it through a window or a door, around one corner more. `loud`: a shot is so far above everything else that half of the loss in decibels is all that an ear makes of it.
fn roofs(space: &Space, ears: &Ears, source: Vec3, loud: bool) -> Option<(Bands, Vec3)> {
    let far = (source - ears.at).length().max(0.1); let o = space.over(ears.at, source)?; let mut part = [1.0f32; 3]; let mut from = o.first - ears.at;
    let mut corner = |more: f32| for (k, f) in [200.0, 1000.0, 5000.0].into_iter().enumerate() { part[k] *= (1.0f32 / (3.0 + 20.0 * more.max(0.0) * f / SPEED)).sqrt().max(0.1) * 1.4; };
    if !space.sees(ears.at, o.first) { let (n, q) = ears.air.iter().map(|(q, t)| (t + q.distance(o.first), *q)).filter(|(n, _)| *n < o.long + 25.0).min_by(|a, b| a.0.total_cmp(&b.0)).filter(|(_, q)| space.sees(*q, o.first)).or_else(|| { let mut l: Vec<(f32, Vec3)> = ears.air.iter().map(|(q, t)| (t + q.distance(o.first), *q)).collect(); l.sort_by(|a, b| a.0.total_cmp(&b.0)); l.into_iter().take(120).find(|(_, q)| space.sees(*q, o.first)) })?; corner(n - ears.at.distance(o.first)); from = q - ears.at; }
    if !space.sees(o.last, source) { let mut best: Option<f32> = None; for i in 0..48 { let d = spread(i, 48); let t = space.meet(source, d, 40.0).map_or(12.0, |m| m.dist); for u in [0.5, 0.93] { let q = source + d * t * u; let n = t * u + q.distance(o.last); if best.is_none_or(|b| n < b) && space.sees(q, o.last) { best = Some(n); } } } corner(best? - source.distance(o.last)); }
    let more = (o.long - far).max(0.0); let mut b = [0.0; 3];
    for (k, f) in [200.0f32, 1000.0, 5000.0].into_iter().enumerate() { let wave = SPEED / f; let twice = if o.edges > 1 { let e = (5.0 * wave / o.apart.max(0.3)).powi(2); (1.0 + e) / (1.0 / 3.0 + e) } else { 1.0 }; let left = (1.0 / (3.0 + 20.0 / wave * twice * more)).sqrt().max(if o.edges > 1 { 0.056 } else { 0.1 }); b[k] = (left * part[k].min(1.0) * (far / o.long).sqrt()).powf(if loud { 0.45 } else { 1.0 }); }
    Some((b, from.normalize_or_zero()))
}

/// Works out the path of one sound. `own`: it is made by the listener, whose own ears hear it straight on whatever stands around. `loud`: it is a shot or an explosion.
pub fn path(space: &Space, ears: &Ears, source: Vec3, own: bool, loud: bool) -> Path {
    let d = source - ears.at; let far = d.length().max(0.1); let mut p = Path { straight: 1.0, cut: 20000.0, from: d / far, echoes: Default::default(), rings: 0.0, open: 0.0 };
    if !own && !space.sees(ears.at, source) {
        let mut b = space.through(ears.at, source); let mut from = d / far;
        // The shortest way by some place that sees both, or by two of them around two corners. The longer the detour against the wavelength, the less of it bends around (Maekawa).
        let mut l: Vec<(f32, Vec3)> = ears.air.iter().map(|(q, t)| (t + q.distance(source), *q)).collect(); l.sort_by(|a, b| a.0.total_cmp(&b.0));
        let way = l.iter().take(260).find(|(_, q)| space.sees(*q, source)).map(|(n, q)| (*n, *q, 1)).or_else(|| {
            let mut open: Vec<(Vec3, f32)> = vec![]; for i in 0..64 { let d = spread(i, 64); let t = space.meet(source, d, 60.0).map_or(18.0, |m| m.dist); for u in [0.5, 0.93] { open.push((source + d * t * u, t * u)); } }
            let mut l: Vec<(f32, u16, u16)> = Vec::with_capacity(open.len() * ears.air.len()); for (i, (q, t)) in ears.air.iter().enumerate() { for (j, (o, u)) in open.iter().enumerate() { l.push((t + q.distance(*o) + u, i as u16, j as u16)); } }
            let most = 300.min(l.len()); if most == 0 { return None; } if most < l.len() { l.select_nth_unstable_by(most, |a, b| a.0.total_cmp(&b.0)); } l.truncate(most); l.sort_by(|a, b| a.0.total_cmp(&b.0));
            l.iter().find(|(_, i, j)| space.sees(ears.air[*i as usize].0, open[*j as usize].0)).map(|(n, i, _)| (*n, ears.air[*i as usize].0, 2))
        });
        let mut spill = [0.34, 0.15, 0.04]; // what always gets over roofs and through windows: a shot three houses away is dull, but it is heard
        if let Some((long, q, corners)) = way {
            let more = (long - far).max(0.0) / corners as f32; let bend = [200.0, 1000.0, 5000.0].map(|f: f32| (1.0 / (3.0 + 20.0 * 2.0 * more * f / SPEED).sqrt()).powi(corners) * (far / long).sqrt()); let share = bend[0] / (bend[0] + b[0] + spill[0] * 0.3).max(1e-5); from = from.lerp((q - ears.at).normalize_or(from), share).normalize_or(from); for k in 0..3 { b[k] = (b[k] * b[k] + bend[k] * bend[k]).sqrt(); }
        }
        // Close by, a wall is a wall.
        let away = ((far - 6.0) / 20.0).clamp(0.0, 1.0); for k in 0..3 { spill[k] *= away; b[k] = b[k].max(spill[k]); }
        // Where the sky is open above both, it also comes over the roofs. In halls and tunnels it does not.
        if let Some((o, up)) = roofs(space, ears, source, loud) { let (w, v) = (o[1] * o[1], b[1] * b[1]); from = (from * v + up * w).normalize_or(from); for k in 0..3 { b[k] = (b[k] * b[k] + o[k] * o[k]).sqrt().min(1.0); } if loud { p.open = ((o[1] - 0.06) / 0.18).clamp(0.0, 1.0); } }
        p.straight = b[0].min(1.0); p.cut = cut(b); p.from = from;
    }
    let mut sum = [([0.0f32; 3], 0.0f32, Vec3::ZERO); ECHOES]; let mut late = 0.0f32;
    for r in &ears.reach {
        let to = source - r.at; let l = to.length().max(0.6); let c = r.n.dot(to / l); if c <= 0.02 { continue; } let e = 4.0 / RAYS as f32 * c / (l * l); if e * r.left[0] < 1e-7 || !space.sees(r.at, source) { continue; }
        let t = ((r.long + l - if own { 0.0 } else { far }) / SPEED).max(0.0005); let e = r.left.map(|x| x * e);
        match UNTIL.iter().position(|u| t < *u) { Some(i) => { let s = &mut sum[i]; for k in 0..3 { s.0[k] += e[k]; } s.1 += t * e[1]; s.2 += r.dir * e[1]; } None => late += e[1] }
    }
    for (i, (o, s)) in p.echoes.iter_mut().zip(sum).enumerate() { if s.0[1] > 0.0 { *o = Echo { late: s.1 / s.0[1], wide: UNTIL[i] - if i > 0 { UNTIL[i - 1] } else { 0.002 }, loud: s.0[0].sqrt(), cut: cut(s.0.map(f32::sqrt)), from: s.2 / s.0[1] }; } }
    // Rays end after a few walls; what they would still have brought follows from how fast the place goes quiet.
    let early: f32 = sum.iter().map(|s| s.0[1]).sum(); p.rings = (late * 1.35 + early * 0.05).sqrt().max(p.straight * if p.straight < 1.0 { 0.12 } else { 0.0 }); p
}
