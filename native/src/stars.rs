//! Light of lamps that spreads into a plus, as in the small lens of a camera that somebody wears.
//! Where lamps are is found in the shape of the map while it is read. The graphics card then cuts their light out of the finished picture, so whatever stands before a lamp takes its light away, puts it where the lens has it (`flare.frag`), and spreads every spot of it along four edges (`streak.frag`).
use crate::gfx::{Cards, Defines, Programs, Stream};
use crate::world::{Camera, World};
use anyhow::Result;
use glam::Vec3;
use std::collections::HashMap;

/// How strong it can be, as a setting.
pub const RANGE: (f32, f32) = (0.0, 2.0);
/// So many lamps at once, and how far away they still count, in metres.
const MOST: usize = 96; const FAR: f32 = 75.0;

/// A lamp of the map: the box around what shines, and how much more of it spreads than of others.
#[derive(Clone, Copy, Debug)]
pub struct Shine { pub lo: Vec3, pub hi: Vec3, pub much: f32 }

/// Whether a material that shines by itself belongs to a lamp, and not to a window, a screen or a sign.
pub fn lamp(name: &str, glow: &[f32]) -> bool {
    let n = name.to_lowercase(); let any = |l: &[&str]| l.iter().any(|w| n.contains(w));
    glow.iter().take(3).fold(0.0f32, |a, b| a.max(*b)) > 0.3 && any(&["light", "lamp", "bulb", "lantern", "candle", "sconce", "fixture", "chandelier", "emitter", "signal", "ceiling_fan", "glow_white"]) && !any(&["window", "sign_", "skylight", "exit", "monitor", "screen", "daylight", "lights_trans"])
}

/// Puts triangles that hang together, or nearly so, into one lamp each.
pub fn gather(l: &[[Vec3; 3]]) -> Vec<Shine> {
    fn root(p: &mut [usize], mut i: usize) -> usize { while p[i] != i { p[i] = p[p[i]]; i = p[i]; } i }
    let (mut known, mut up, mut boxes) = (HashMap::<[i32; 3], usize>::new(), Vec::<usize>::new(), vec![]);
    for t in l { let mut first = None; for v in t { let key = (*v * 500.0).round().as_ivec3().to_array(); let n = up.len(); let i = *known.entry(key).or_insert(n); if i == n { up.push(n); boxes.push((*v, *v)); } let r = root(&mut up, i); match first { None => first = Some(r), Some(f) => { let f = root(&mut up, f); if f != r { up[r] = f; } } } } }
    for i in 0..up.len() { let r = root(&mut up, i); let b = boxes[i]; boxes[r] = (boxes[r].0.min(b.0), boxes[r].1.max(b.1)); }
    let mut all: Vec<Shine> = (0..up.len()).filter(|i| up[*i] == *i).map(|i| Shine { lo: boxes[i].0, hi: boxes[i].1, much: 1.0 }).collect();
    // The parts of one lamp lie within a few centimetres of each other.
    loop { all.sort_by(|a, b| a.lo.x.total_cmp(&b.lo.x)); let n = all.len(); let mut out: Vec<Shine> = Vec::with_capacity(n);
        for s in all { let near = out.iter_mut().rev().take(400).find(|o| (s.lo - Vec3::splat(0.05)).cmple(o.hi).all() && (s.hi + Vec3::splat(0.05)).cmpge(o.lo).all()); match near { Some(o) => { o.lo = o.lo.min(s.lo); o.hi = o.hi.max(s.hi); } None => out.push(s) } }
        all = out; if all.len() == n { return all; } }
}

/// Where the light is in a lamp of the dress: its middle, how large the bulb is that is drawn into it (none for a tube, whose glass is bright enough), and for a tube the way from its middle to one end.
#[derive(Clone, Copy, Debug)]
pub struct Bulb { pub at: Vec3, pub size: f32, pub long: Vec3 }

/// Finds the light of the lamps that were hung into a map. Two of the game's lamps have nothing that shines: one is a pierced ball above its handle, one a shade over an empty socket. What is drawn into those joins the lamps that spread.
pub fn bulbs(info: &serde_json::Value, shines: &mut Vec<Shine>) -> Vec<Bulb> {
    let has = |n: &str| info["materials"].as_array().is_some_and(|m| m.iter().any(|m| m["name"].as_str() == Some(n))); let own = shines.clone();
    info["lamps"].as_array().into_iter().flatten().map(|l| crate::world::list(Some(l))).filter(|l| l.len() == 11).map(|l| {
        let (at, n) = (Vec3::new(l[0], l[1], l[2]), Vec3::new(l[3], 0.0, l[5]).normalize_or_zero()); if l[10] > 1.5 { return Bulb { at, size: 0.0, long: Vec3::ZERO }; } // a string of bulbs that shine
        if let Some((i, s)) = own.iter().enumerate().filter(|(_, s)| at.clamp(s.lo, s.hi).distance(at) < 0.4).min_by(|(_, a), (_, b)| at.distance((a.lo + a.hi) * 0.5).total_cmp(&at.distance((b.lo + b.hi) * 0.5))) {
            let size = s.hi - s.lo; let wide = size.x.hypot(size.z); let tube = wide > 0.4 && wide > size.y * 3.0; shines[i].much = if tube { 1.4 } else { 1.25 }; return Bulb { at: (s.lo + s.hi) * 0.5, size: if tube { 0.0 } else { (size.min_element() * 0.5).min(0.09) }, long: if tube { Vec3::Y.cross(n) * wide * 0.5 } else { Vec3::ZERO } };
        }
        let (out, up, size, much) = if has("lamp_diffuse") { (0.03, 0.48, 0.15, 1.8) } else if has("lamp_01") { (-0.095, -0.09, 0.055, 1.25) } else { (0.0, 0.0, 0.05, 1.0) }; let at = at + n * out + Vec3::Y * up;
        shines.push(Shine { lo: at - Vec3::splat(size), hi: at + Vec3::splat(size), much }); Bulb { at, size, long: Vec3::ZERO }
    }).collect()
}

pub struct Stars { cards: Cards }
impl Stars {
    pub fn new(programs: &mut Programs) -> Result<Stars> { Ok(Stars { cards: Cards::new(programs, include_str!("../shaders/star.vert"), include_str!("../shaders/star.frag"), &Defines::new(), &[("iPos", 4), ("iAxis", 4)])? }) }
    /// The lamps that may be in a picture, the nearest first, and the sun; `clear`: how much of it the weather lets through.
    pub fn list(world: &World, c: &Camera, clear: f32) -> Vec<f32> {
        let own = world.shines.iter().chain(world.dress.iter().filter(|_| world.dressed).flat_map(|d| d.shines.iter()));
        let mut l: Vec<(f32, Vec3, Vec3, f32)> = own.filter_map(|s| { let (at, half) = ((s.lo + s.hi) * 0.5, (s.hi - s.lo) * 0.5); let d = at - c.eye; let far = d.length(); (far < FAR && d.dot(c.dir) > 0.1 * far).then_some((far, at, half, s.much)) }).collect(); l.sort_by(|a, b| a.0.total_cmp(&b.0)); l.truncate(MOST);
        let mut out: Vec<f32> = l.iter().flat_map(|(far, at, half, much)| [at.x, at.y, at.z, 0.0, half.x, half.y, half.z, ((FAR - far) / 15.0).clamp(0.0, 1.0) * much]).collect();
        if let Some(s) = world.light.as_ref().filter(|s| clear > 0.02 && s.sun_color.iter().any(|c| *c > 0.0) && s.sun.dot(c.dir) > 0.1) { out.extend([s.sun.x, s.sun.y, s.sun.z, 1.0, 0.0, 0.0, 0.0, clear]); }
        out
    }
    /// Draws the light of the lamps alone, each where it is in the scene; where two lie over one another the brighter one counts.
    pub fn draw(&mut self, stream: &mut Stream, list: &[f32], (scene, depth, light): (u32, u32, u32)) {
        unsafe { gl::Disable(gl::DEPTH_TEST); gl::DepthMask(0); gl::Disable(gl::CULL_FACE); gl::Enable(gl::BLEND); gl::BlendEquation(gl::MAX); gl::BlendFunc(gl::ONE, gl::ONE); }
        self.cards.draw(stream, list, &|n| match n { "tScene" => scene, "tDepth" => depth, _ => light }); unsafe { gl::BlendEquation(gl::FUNC_ADD); gl::Disable(gl::BLEND); }
    }
}
