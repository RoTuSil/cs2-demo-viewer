//! The blur of whatever moves in a film: several moments within the time the shutter is open, laid over each other. How many it takes depends on how much moves, and what the camera alone does between two of them is filled in afterwards (`fill.frag`).
use crate::demo::Demo;
use crate::gfx::{Block, Defines, Program, Programs, Screen, Stream, Target};
use crate::world::{Camera, look_dir, to_world};
use anyhow::Result;
use glam::{Mat3, Mat4, Quat, Vec3};
use std::rc::Rc;

/// So few moments do where hardly anything moves.
const LEAST: usize = 4;
/// So many it was for every picture before: the most there are, by the strength of the blur from 0 to 1.
pub fn most(blur: f32) -> usize { if blur > 0.0 { (4.0 + blur * 12.0) as usize } else { 1 } }

/// For tests: how many moments (`FILM_N`), how finely each is drawn (`FILM_SCALE`), and whether gaps are filled (`FILM_FILL=0`).
pub fn told(what: &str) -> Option<f32> { std::env::var(what).ok()?.parse().ok() }

/// How many moments the picture from tick `a` to tick `b` needs so that nothing seems to stand in several places. `wide`: how many dots of the picture one radian is in its middle; `high`: how many it has from top to bottom.
/// `body`: the camera shows hands and a gun from near.
#[allow(clippy::too_many_arguments)]
pub fn count(most: usize, demo: &Demo, slot: usize, (a, b): (f64, f64), camera: &Camera, wide: f32, high: f32, body: bool) -> usize {
    if most <= LEAST { return most; } let long = ((b - a) / demo.rate).max(0.0) as f32; let dot = high / 2160.0; // as fine on every size
    // What the camera does is filled in between the moments, so they may lie farther apart.
    let turn = demo.smooth(a, slot).zip(demo.smooth(b, slot)).map_or(0.0, |(p, q)| look_dir(p.1, p.2).angle_between(look_dir(q.1, q.2))); let own = demo.velocity(slot, b); let mut need = (turn + own.length() * long / 2.5) * wide / (42.0 * dot);
    // A gun that has just been fired is thrown about faster than anything else.
    if body { let shot = demo.last_shot(slot, b + demo.rate * 0.02).map_or(9.0, |s| ((a - s.k) / demo.rate) as f32); if shot < 0.10 { return most; } if shot < 0.24 { need = need.max(most as f32 * 0.65); }
        if demo.acts.get(slot).is_some_and(|l| l[..crate::demo::after(l, b)].last().is_some_and(|x| a - x.k < demo.rate * 0.45)) { need = need.max(most as f32 * 0.5); } }
    // Others who run past.
    for s in (0..demo.players.len()).filter(|s| *s != slot || !body) { let Some(o) = demo.sample(b, s) else { continue }; let to = to_world(o.x, o.y, o.z + 40.0) - camera.eye; let far = to.length().max(0.6); if to.dot(camera.dir) < far * 0.25 { continue; }
        let way = if o.alive { let v = demo.velocity(s, b); let n = to / far; (v - n * v.dot(n)).length() * 1.4 } else if demo.kills.iter().any(|k| k.v == s as i32 && k.k <= b && b - k.k < demo.rate * 0.9) { 4.0 } else { 0.0 };
        need = need.max(way * long / far * wide / (6.0 * dot)); }
    (need.ceil() as usize).clamp(LEAST, most)
}

/// Where within a dot of the picture a moment looks, from -0.5 to 0.5 each way: laid over each other they are as sharp as one picture that is drawn much larger.
pub fn within(j: usize) -> [f32; 2] { let part = |mut i: usize, b: usize| { let (mut f, mut r) = (1.0f32, 0.0f32); while i > 0 { f /= b as f32; r += f * (i % b) as f32; i /= b; } r }; [part(j + 1, 2) - 0.5, part(j + 1, 3) - 0.5] }

/// Where the camera was at a moment of the film.
struct Stood { scene: usize, at: f64, eye: Vec3, turn: Quat }
pub struct Blur { last: Option<Stood>, program: Rc<Program>, block: Block, grain: (Rc<Program>, Block), screen: Screen }
impl Blur {
    pub fn new(programs: &mut Programs) -> Result<Blur> { let p = programs.get(include_str!("../shaders/post.vert"), include_str!("../shaders/fill.frag"), &Defines::new())?;
        // The same noise as in the last step of a single picture.
        let g = programs.get(include_str!("../shaders/post.vert"), "in vec2 vUv; out vec4 outColor; uniform sampler2D tFrom; uniform vec3 uNoise;\nfloat dice(float seed) { vec3 g = fract(vec3(gl_FragCoord.xyx + mod(seed * 17.31, 511.0)) * vec3(0.1031, 0.1030, 0.0973)); g += dot(g, g.yzx + 33.33 + fract(seed * 0.137)); return fract((g.x + g.y) * g.z) - 0.5; }\nvoid main() { vec3 c = texture(tFrom, vUv).rgb; float y = dot(c, vec3(0.333)); c += dice(uNoise.z) * 0.028 * uNoise.x * (1.0 - y) * smoothstep(0.0, 0.2, y + 0.05); c += dice(uNoise.z) * uNoise.y * 0.2 * (1.0 - 0.6 * dot(c, vec3(0.2126, 0.7152, 0.0722))); outColor = vec4(c, 1.0); }", &Defines::new())?;
        Ok(Blur { last: None, block: p.block(), program: p, grain: (g.clone(), g.block()), screen: Screen::new() })
    }
    /// The finished picture out of all moments, with the noise that belongs to it.
    pub fn done(&self, stream: &mut Stream, from: u32, to: &Target, noise: [f32; 3]) {
        let mut b = self.grain.1.clone(); b.set("uNoise", &noise); let o = stream.put(&b.bytes, 256); to.bind();
        unsafe { gl::Disable(gl::DEPTH_TEST); gl::DepthMask(0); gl::Disable(gl::CULL_FACE); gl::Disable(gl::BLEND); gl::UseProgram(self.grain.0.id); gl::BindBufferRange(gl::UNIFORM_BUFFER, 1, stream.id, o as isize, b.bytes.len() as isize); if let Some(u) = self.grain.0.unit("tFrom") { gl::BindTextureUnit(u as u32, from); } }
        self.screen.draw(); unsafe { gl::DepthMask(1); }
    }
    /// Whether the picture before belongs to the same scene.
    pub fn follows(&self, scene: usize, at: f64) -> bool { self.last.as_ref().is_some_and(|l| l.scene == scene && at > l.at && at - l.at < 0.1) }
    /// Fills the gap around one moment. `step`: how long it stands for, in seconds of the film. Returns whether there was anything to do.
    #[allow(clippy::too_many_arguments)]
    pub fn fill(&mut self, stream: &mut Stream, (scene, at, step): (usize, f64, f64), c: &Camera, bent: [f32; 3], from: u32, depth: u32, to: &Target) -> bool {
        let turn = Quat::from_mat3(&Mat3::from_mat4(c.view().inverse())).normalize(); let was = self.last.replace(Stood { scene, at, eye: c.eye, turn });
        let Some(was) = was.filter(|w| w.scene == scene && at > w.at && at - w.at < 0.1) else { return false }; let part = (step / (at - was.at)) as f32 * 0.5;
        let q = was.turn.inverse() * turn; let (axis, angle) = (if q.w < 0.0 { -q } else { q }).to_axis_angle(); let way = turn.inverse() * (c.eye - was.eye); if angle > 0.6 || way.length() > 1.5 { return false; } // it jumped
        let p = c.projection(); let then = |s: f32| (p * Mat4::from_quat(Quat::from_axis_angle(axis, -angle * s)) * Mat4::from_translation(-way * s) * p.inverse()).to_cols_array();
        let mut b = self.block.clone(); b.set("uThen", &then(-part)); b.set("uNext", &then(part)); b.set("uBent", &bent); let o = stream.put(&b.bytes, 256); to.bind();
        unsafe { gl::Disable(gl::DEPTH_TEST); gl::DepthMask(0); gl::Disable(gl::CULL_FACE); gl::Disable(gl::BLEND); gl::UseProgram(self.program.id); gl::BindBufferRange(gl::UNIFORM_BUFFER, 1, stream.id, o as isize, b.bytes.len() as isize); }
        for (n, t) in [("tFrom", from), ("tDepth", depth)] { if let Some(u) = self.program.unit(n) { unsafe { gl::BindTextureUnit(u as u32, t); } } }
        self.screen.draw(); unsafe { gl::DepthMask(1); } true
    }
}
