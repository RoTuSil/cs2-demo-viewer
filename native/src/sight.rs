//! When one player came into another's view, and who made it happen: tells a shot at a corner where nobody is yet from one at somebody seen, and a peek from a wait.
use crate::collide::Collision;
use crate::world::to_world;
use glam::Vec3;
use serde::Deserialize;

/// The last seconds before a kill, a sample for every tick: where both were, where the killer looked, and when they fired.
#[derive(Deserialize, Default, Clone, Debug)]
#[serde(default)]
pub struct Approach {
    /// Tick of the first sample.
    pub f: f64, /// The killer: x, y, z, height of the eyes, yaw, pitch.
    #[serde(deserialize_with = "crate::library::none")] pub a: Vec<[f32; 6]>, /// The victim: x, y, z, height of the eyes.
    #[serde(deserialize_with = "crate::library::none")] pub v: Vec<[f32; 4]>, /// Ticks of the killer's shots.
    #[serde(deserialize_with = "crate::library::none")] pub s: Vec<f64>, /// Everybody else the killer could have fired at, at each of those shots.
    #[serde(deserialize_with = "crate::library::none")] pub o: Vec<Vec<[f32; 4]>>,
}

impl Approach {
    /// The same out of a demo that has been taken apart already, for the player `a` who killed `v` at a tick.
    pub fn of(d: &crate::demo::Demo, a: usize, v: usize, k: f64) -> Approach {
        let mut w = Approach { f: (k - 3.0 * d.rate).round(), ..Default::default() }; let high = |s: &crate::demo::State| 64.0 - 18.0 * s.duck; let mut t = w.f;
        while t <= k { if let (Some(p), Some(q)) = (d.sample(t, a), d.sample(t.min(k - 1.0), v)) { w.a.push([p.x, p.y, p.z, high(&p), p.yaw, p.pitch]); w.v.push([q.x, q.y, q.z, high(&q)]); } t += 1.0; }
        let team = d.sample(k - 1.0, a).map_or(0, |s| s.team);
        for e in &d.fire[crate::demo::after(&d.fire, w.f - 1.0)..crate::demo::after(&d.fire, k + 1.0)] { if e.p == a { w.s.push(e.k); w.o.push((0..d.players.len()).filter(|i| *i != a && *i != v).filter_map(|i| d.sample(e.k, i)).filter(|s| s.alive && s.team != team).map(|s| [s.x, s.y, s.z, high(&s)]).collect()); } }
        w
    }
}

/// Why nothing can be said of a kill.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Why { /// The victim was never in view: the walls are not those of the demo, or the bullet found a gap.
    Never, /// They were in view all the time.
    Always, Unknown }

/// What came of it, in seconds.
#[derive(Clone, Copy, Debug, Default)]
pub struct Sight { /// From the moment the victim came into view until the kill.
    pub seen: f32, /// From that moment until the first shot of the spray or tap that killed; below zero, it was fired before anybody was there.
    pub shot: f32, /// How long nothing had been seen before that.
    pub hidden: f32, /// Whether it was the killer who came out.
    pub own: bool, /// How fast the killer went then, in the game's units a second.
    pub speed: f32, /// Degrees between where the first shot went and where the victim died.
    pub off: f32, /// Whether the killer had somebody else in view when the first shot fell.
    pub other: bool }
impl Sight {
    /// Nobody fires within a tenth of a second at what they see: that shot was meant for a place where somebody was expected. Who keeps firing at a place for long is not meant.
    pub fn prefire(&self) -> bool { (-0.8..=0.1).contains(&self.shot) && self.seen <= 1.0 && self.hidden >= 0.25 && self.off <= 15.0 && !self.other }
    /// Coming out and killing at once.
    pub fn peek(&self) -> bool { self.own && self.speed >= 60.0 && self.seen <= 0.4 && self.hidden >= 0.25 }
}

/// Whether this can be seen through.
fn clear_stuff(kind: &str) -> bool { ["glass", "window", "grate", "chain", "railing", "ventslat", "passbullet", "water", "foliage", "audioblocker"].iter().any(|k| kind.contains(k)) }

/// Whether anything of a player at `v` can be seen from an eye.
pub fn open(walls: &Collision, eye: Vec3, v: &[f32; 4]) -> bool {
    let h = v[3] / 64.0; let base = to_world(v[0], v[1], v[2]); let to = base - eye; let side = Vec3::new(-to.z, 0.0, to.x).normalize_or_zero() * 0.0254;
    // Head, chest, both shoulders and a knee, in the game's units.
    [(62.0 * h, 0.0), (48.0 * h, 0.0), (52.0 * h, 12.0), (52.0 * h, -12.0), (20.0 * h, 0.0)].iter().any(|(up, off)| {
        let p = base + Vec3::Y * up * 0.0254 + side * *off; let d = p - eye; let far = d.length(); if far < 0.3 { return true; } let dir = d / far;
        // Looking on behind whatever one can see through.
        let (mut from, mut left) = (eye, far); for _ in 0..4 { match walls.ray(from, dir, left) { None => return true, Some(h) if clear_stuff(h.kind) => { let on = h.dist + 0.03; from += dir * on; left -= on; if left <= 0.0 { return true; } } Some(_) => return false } } false
    })
}

/// `k`: the tick of the kill.
pub fn look(walls: &Collision, w: &Approach, k: f64, rate: f64) -> Result<Sight, Why> {
    let n = w.a.len().min(w.v.len()); if n < 8 { return Err(Why::Unknown); }
    let eye = |i: usize| { let a = &w.a[i]; to_world(a[0], a[1], a[2] + a[3]) }; let last = ((k - w.f) as usize).min(n - 1);
    let s = |t: f64| (t * rate).round().max(1.0) as usize;
    // Backwards from the kill to where the view was blocked for longer than a post takes to pass.
    let (mut first, mut blind) = (last + 1, 0); let mut i = last + 1;
    while i > 0 { i -= 1; if open(walls, eye(i), &w.v[i]) { first = i; blind = 0; } else { blind += 1; if first <= last && blind > s(0.12) || first > last && blind > s(0.15) { break; } } }
    if first > last { return Err(Why::Never); } if i == 0 && blind == 0 { return Err(Why::Always); }
    // How long there had been nothing before.
    let mut j = first; while j > 0 && !open(walls, eye(j - 1), &w.v[j - 1]) { j -= 1; }
    let hidden = (first - j) as f32 / rate as f32;
    let (b, a) = (first.saturating_sub(s(0.1)), (first + s(0.03)).min(last)); let (by_me, by_them) = (open(walls, eye(a), &w.v[b]), open(walls, eye(b), &w.v[a]));
    let across = |p: Vec3, q: Vec3, l: Vec3| { let d = q - p; (d - l * d.dot(l)).length() }; let line = (to_world(w.v[first][0], w.v[first][1], w.v[first][2]) - eye(first)).normalize_or_zero(); let v = |i: usize| to_world(w.v[i][0], w.v[i][1], w.v[i][2]);
    let own = if by_me != by_them { by_me } else { across(eye(b), eye(a), line) > across(v(b), v(a), line) };
    let speed = { let (p, q) = (&w.a[b], &w.a[a]); (q[0] - p[0]).hypot(q[1] - p[1]) / ((a - b).max(1) as f32 / rate as f32) };
    // The spray or the tap that killed: shots that follow each other quickly.
    let shots: Vec<usize> = (0..w.s.len()).filter(|i| w.s[*i] <= k + 1.0).collect(); let mut one = *shots.last().ok_or(Why::Unknown)?; if k - w.s[one] > 0.3 * rate { return Err(Why::Unknown); }
    while one > 0 && w.s[one] - w.s[one - 1] <= 0.3 * rate { one -= 1; }
    let at = ((w.s[one] - w.f).max(0.0) as usize).min(last); let p = &w.a[at]; let (yaw, pitch) = (p[4].to_radians(), p[5].to_radians());
    let dir = to_world(yaw.cos() * pitch.cos(), yaw.sin() * pitch.cos(), -pitch.sin()).normalize_or_zero(); let to = (to_world(w.v[last][0], w.v[last][1], w.v[last][2] + 50.0) - eye(at)).normalize_or_zero();
    Ok(Sight { seen: ((k - w.f) as f32 - first as f32) / rate as f32, shot: ((w.s[one] - w.f) as f32 - first as f32) / rate as f32, hidden, own, speed, off: dir.dot(to).clamp(-1.0, 1.0).acos().to_degrees(), other: w.o.get(one).is_some_and(|l| l.iter().any(|o| open(walls, eye(at), o))) })
}
