//! Looking through a gun's scope from inside the head. The gun comes up to the eye, the arms go with it, and the glass at the rear end of the scope shows what the shooter sees, everything as large as in the game.
use crate::demo::{Demo, flag};
use crate::gfx::{self, Block, Defines, Program, Programs, Screen, Stream};
use crate::world::Camera;
use anyhow::Result;
use glam::{Mat3, Mat4, Quat, Vec3, vec3};
use std::rc::Rc;

/// The picture in the glass reaches this far to all sides, seen from the eye: a tangent, more than the widest glass, whose rim bends in what lies further out.
pub const WIDE: f32 = 0.37;
/// Whoever aims looks at less: the angle of view, from top to bottom, with the eye at the scope.
pub const NARROW: f32 = 52.0;
/// How much of the picture's height the glass can take.
pub fn part() -> f32 { WIDE / (NARROW / 2.0).to_radians().tan() }
/// The same for a rifle's scope in the game's own view, where the glass shows what is behind it as large as around it.
pub const SHARE: f32 = 0.76;
/// Where a camera on the chest has the scope of whoever aims: metres to its right and below it.
const BESIDE: [f32; 2] = [0.045, 0.014];
/// AUG and SG 553: the game does not hide them while they are aimed, but brings their scope up to the eye.
pub fn rifle(eq: i32) -> bool { matches!(eq, 307 | 308) }

/// The glass at the rear end of a scope, in the gun's own space: its middle, and half its width. `fine`: the newer of a gun's two bodies. `--lenses` lists them.
pub fn glass(eq: i32, fine: bool) -> Option<(Vec3, f32)> {
    Some(match (eq, fine) {
        (306, true) => (vec3(0.0, 0.1781, 0.0613), 0.0173), (309, true) => (vec3(0.0, 0.2917, 0.0460), 0.0160), (310, true) => (vec3(0.0, 0.3892, 0.3433), 0.0172), (311, true) => (vec3(0.0, 0.2292, 0.2757), 0.0160),
        (306, _) => (vec3(0.0033, 0.1785, 0.0609), 0.0177), (309, _) => (vec3(-0.0008, 0.2842, 0.0544), 0.0182), (310, _) => (vec3(-0.0015, 0.3977, 0.3399), 0.0173), (311, _) => (vec3(0.0006, 0.2198, 0.2497), 0.0221),
        (307, true) => (vec3(-0.0019, 0.1538, 0.1148), 0.0128), (307, _) => (vec3(-0.0016, 0.1544, 0.1139), 0.0165), (308, true) => (vec3(-0.0011, 0.1615, -0.0181), 0.0113), (308, _) => (vec3(-0.0004, 0.1617, -0.0294), 0.0107),
        _ => return None,
    })
}
/// How far from the glass the eye is. Where the glass lies deep in the tube, `r` is small for how wide the tube is, and the eye stays further off.
fn relief(at: Vec3, r: f32) -> f32 { if at.z == 0.2757 { 0.072 } else { (r * 3.6).clamp(0.045, 0.08) } }

/// How far a player's gun has come up to their eye, from 0 to 1. Worked out anew for every moment, so that it is the same however one gets there.
/// `eyes`: in the game's own view, with its speeds: 10 up and 8 down a second.
/// `how`: for guns whose scope is all they have to aim over, when they are aimed besides.
pub fn raised(demo: &Demo, tick: f64, slot: usize, eyes: bool, how: crate::irons::Aim, length: &dyn Fn(&str) -> f32) -> f32 {
    let (up, down) = if eyes { (0.1, 0.125) } else { (0.18, 0.16) };
    let Some(eq) = demo.sample(tick, slot).filter(|o| o.alive).map(|o| demo.eq(o.weapon)).filter(|e| glass(*e, true).is_some()) else { return 0.0 };
    let on = |t: f64| demo.sample(t, slot).is_some_and(|o| o.alive && demo.eq(o.weapon) == eq && (o.has(flag::SCOPED) || crate::irons::glassy(eq) && crate::irons::on(demo, t, slot, how, length)));
    let n = (demo.rate * 0.4).ceil(); let mut t = tick.floor() - n; let mut a = if on(t) { 1.0f32 } else { 0.0 };
    while t < tick { let next = (t + 1.0).min(tick); let dt = ((next - t) / demo.rate) as f32; a = (a + if on(t) { dt / up } else { -dt / down }).clamp(0.0, 1.0); t = next; }
    a * a * (3.0 - 2.0 * a)
}

/// How far the camera of a head or a chest is at the scope: `raised`, only that it comes back slowly when the gun is changed for something else.
pub fn eye(demo: &Demo, tick: f64, slot: usize, how: crate::irons::Aim, length: &dyn Fn(f64, &str) -> f32) -> f32 {
    crate::irons::leaving(demo, tick, slot, (0.18, 0.16), &|t| demo.sample(t, slot).is_some_and(|o| { let eq = demo.eq(o.weapon); o.alive && glass(eq, true).is_some() && (o.has(flag::SCOPED) || crate::irons::glassy(eq) && crate::irons::on(demo, t, slot, how, &|c| length(t, c))) }))
}

/// How far the gun trails behind a turn, to the left and down, in degrees: its far end is heavy and hangs on a spring, so it comes late, swings past and settles.
/// Worked out from the last half second alone, so that it is the same whenever a moment is looked at.
pub fn trailing(demo: &Demo, tick: f64, slot: usize) -> [f32; 2] {
    const QUICK: f32 = 15.0; const STIFF: f32 = 0.42; const STEPS: usize = 26; const STEP: f32 = 0.02; const LATE: f32 = 0.024; const MOST: f32 = 2.3;
    let look = |i: usize| demo.smooth(tick - (i as f32 * STEP) as f64 * demo.rate, slot).map(|s| (s.1, s.2)); let Some(mut now) = look(0) else { return [0.0; 2] };
    let swing = QUICK * (1.0 - STIFF * STIFF).sqrt(); let (mut sum, mut all) = ([0.0f32; 2], 0.0);
    for i in 0..STEPS {
        let Some(then) = look(i + 1) else { break }; let t = (i as f32 + 0.5) * STEP; let w = (-STIFF * QUICK * t).exp() * (swing * t).sin(); all += w;
        let turn = [(now.0 - then.0 + 540.0).rem_euclid(360.0) - 180.0, now.1 - then.1]; for k in 0..2 { if turn[k].abs() < 60.0 { sum[k] += w * turn[k] / STEP; } } now = then;
    }
    sum.map(|s| MOST * (s / all.max(1e-3) * LATE / MOST).tanh())
}

/// Where a scope has to be: the eye behind it, the way it points, the way up, how far it has come there, and how far a shot throws it back.
#[derive(Clone, Copy)]
pub struct Sight { /// Where the camera is, and where the glass has to be from there if that is not right before the eye.
    cam: Vec3, away: Option<(Vec3, Vec3)>, pub eye: Vec3, pub dir: Vec3, pub up: Vec3, pub much: f32, pub kick: f32, /// Whether it is over the iron sights that they aim.
    pub irons: bool, /// How far the gun is turned off that line, about the sight or the glass that is next to the eye.
    tilt: Quat, /// Colour of the dot in a rifle's scope: that of the player's crosshair.
    pub dot: [f32; 3] }
impl Sight {
    /// `eye`: the camera in the head. `aim`: the way the player looks in the game. `step`: how often the gun has swung with the steps so far, and the speed. `loose`: how much of all that movement there is.
    #[allow(clippy::too_many_arguments)]
    pub fn new(demo: &Demo, tick: f64, slot: usize, eye: Vec3, aim: &Camera, much: f32, step: (f32, f32), loose: f32) -> Sight {
        let right = aim.dir.cross(aim.up()).normalize_or(Vec3::X); let up = right.cross(aim.dir);
        // The gun is heavy: it follows a turn a moment later, sways with every step, and drifts a little with the breath. The eye stays, so the far end of the scope wanders in the near one.
        let turn = trailing(demo, tick, slot); let walk = (step.1 / 110.0).min(1.5); let (a, b, t) = ((step.0 * std::f32::consts::PI).sin(), (step.0 * std::f32::consts::TAU + 0.8).sin(), (tick / demo.rate) as f32);
        let way = [turn[0] + 0.55 * walk * a + 0.07 * (t * 0.83).sin(), turn[1] + 0.32 * walk * b + 0.09 * (t * 1.27).sin()].map(|d| (d * loose).to_radians()); let place = [way[0] * 0.055 + 0.0009 * walk * a * loose, way[1] * 0.055 + 0.0007 * walk * b * loose];
        let kick = demo.last_shot(slot, tick).map_or(0.0, |s| { let t = ((tick - s.k) / demo.rate) as f32; 0.007 * (t / 0.015).min(1.0) * (-t / 0.075).exp() });
        let dir = (aim.dir + right * way[0].tan() + up * way[1].tan()).normalize(); let up = Quat::from_axis_angle(dir, (loose * (0.5 * walk * a - 0.25 * turn[0])).to_radians()) * up; let right = dir.cross(up).normalize_or(Vec3::X);
        Sight { cam: eye, away: None, eye: eye + right * place[0] + up * place[1], dir, up: right.cross(dir), much, kick, irons: false, tilt: Quat::IDENTITY, dot: demo.crosses.get(slot).copied().flatten().unwrap_or_default().color[..3].iter().map(|c| (*c as f32 / 255.0).powf(2.2) * 2.6 + 0.02).collect::<Vec<_>>().try_into().unwrap() }
    }
    /// For a camera on the chest: the gun is at the shooter's eye, so the camera has the scope beside it, to the right and a little below, and looks at the glass from an angle.
    pub fn beside(mut self) -> Sight { let right = self.dir.cross(self.up).normalize_or(Vec3::X); self.away = Some((self.dir, right * BESIDE[0] - self.up * BESIDE[1])); self }
    /// Lets a shot throw it `kick` times as far as it does in the game.
    pub fn felt(mut self, demo: &Demo, tick: f64, slot: usize, kick: f32) -> Sight {
        let s = crate::recoil::shove(demo, slot, tick); let more = (kick - 1.0).max(0.0); let right = self.dir.cross(self.up).normalize_or(Vec3::X); let q = Quat::from_axis_angle(right, (s.up * more * 0.3).to_radians()) * Quat::from_axis_angle(self.dir, (s.roll * more * 0.4).to_radians());
        self.kick = (self.kick * kick + s.back * more * 0.3).min(0.05); self.dir = q * self.dir; self.up = q * self.up; self
    }
    /// Lets recoil, breath and steps move the gun before the eye. A scope shows nothing any more once it is turned far off the eye, so it turns less.
    pub fn shaken(mut self, s: &crate::irons::Shake) -> Sight {
        let turn = |r: Vec3, u: Vec3, d: Vec3, up: f32, right: f32, roll: f32| Quat::from_axis_angle(u, -right.to_radians()) * Quat::from_axis_angle(r, up.to_radians()) * Quat::from_axis_angle(d, roll.to_radians()); let right = self.dir.cross(self.up).normalize_or(Vec3::X); let part = if self.irons { 1.0 } else { 0.4 };
        self.eye += right * s.place.x + self.up * s.place.y; self.kick = (self.kick + s.place.z).min(0.06); let q = turn(right, self.up, self.dir, s.way.x, s.way.y, s.way.z); self.dir = q * self.dir; self.up = q * self.up; if let Some((d, a)) = &mut self.away { *d = q * *d; *a = q * *a; }
        self.tilt = turn(q * right, self.up, self.dir, s.tilt[0] * part, s.tilt[1] * part, 0.0); self
    }
    /// The same gun with its iron sights: the line over them goes through the eye and points where the player aims.
    pub fn level(&self, hang: Mat4, i: &crate::irons::Iron) -> Mat4 {
        let flip = Mat4::from_scale(vec3(if hang.determinant() < 0.0 { -1.0 } else { 1.0 }, 1.0, 1.0)); let (hang, rear, front) = (hang * flip, flip.transform_point3(i.rear), flip.transform_point3(i.front));
        let turn = self.tilt * Quat::from_mat3(&Mat3::from_cols(self.up.cross(self.dir), self.up, self.dir)) * Quat::from_rotation_arc((front - rear).normalize(), Vec3::Z); let q = Quat::from_mat4(&hang).slerp(turn, self.much);
        let place = hang.transform_point3(rear).lerp(self.eye + self.dir * (i.far - self.kick), self.much); Mat4::from_rotation_translation(q, place - q * rear) * flip
    }
    /// The gun, which hangs at `hang`, on its way to the eye, with the glass at `at`.
    pub fn raise(&self, hang: Mat4, (at, r): (Vec3, f32), dot: bool) -> (Mat4, Glass) {
        // Whoever plays left-handed holds the mirror image of the gun.
        let flip = Mat4::from_scale(vec3(if hang.determinant() < 0.0 { -1.0 } else { 1.0 }, 1.0, 1.0)); let (hang, at) = (hang * flip, flip.transform_point3(at));
        let turn = self.tilt * Quat::from_mat3(&Mat3::from_cols(self.up.cross(self.dir), self.up, self.dir)); let q = Quat::from_mat4(&hang).slerp(turn, self.much);
        // From the eye to the glass, with all that makes the gun sway before it.
        // The eye does not come so close that it would look past the edge of what the glass shows.
        let far = relief(at, r); let seen = self.eye - self.cam + self.dir * (far - self.kick.min(far * if self.away.is_some() { 0.22 } else { 1.0 }));
        let to = self.cam + match self.away { Some((dir, aside)) => dir * ((r * 7.4).clamp(0.095, 0.135) - self.kick) + aside + (self.eye - self.cam) * 1.5, None => seen };
        let place = hang.transform_point3(at).lerp(to, self.much);
        // Until the gun is up, the shooter does not see much in it.
        let eye = if self.away.is_some() { place - seen - self.up * (1.0 - self.much) * 0.04 } else { self.cam };
        (Mat4::from_rotation_translation(q, place - q * at) * flip, Glass { eye, at: place - q * Vec3::Z * 0.002, right: q * -Vec3::X, up: q * Vec3::Y, ahead: q * Vec3::Z, r, dot: dot.then_some(self.dot) })
    }
}

/// The glass where it is now, seen by the eye behind it.
#[derive(Clone, Copy)]
pub struct Glass { /// The eye that looks through it.
    eye: Vec3, pub at: Vec3, right: Vec3, up: Vec3, ahead: Vec3, r: f32, dot: Option<[f32; 3]> }
impl Glass {
    /// Where it is in the picture: its middle and how far it reaches to the side and up, all from 0 to 1.
    /// `hands`: seen through the lens for hands.
    pub fn spot(&self, c: &Camera, hands: bool) -> [f32; 4] {
        let m = if hands { c.hands() } else { c.projection() } * c.view(); let p = |v: Vec3| { let q = m * v.extend(1.0); [q.x / q.w * 0.5 + 0.5, q.y / q.w * 0.5 + 0.5] }; if (self.at - c.eye).dot(c.dir) < 0.012 { return [0.0; 4]; }
        let o = p(self.at); let half = [p(self.at + self.right * self.r), p(self.at + self.up * self.r)].iter().fold(0.0f32, |a, b| a.max((b[0] - o[0]).hypot((b[1] - o[1]) / c.aspect))); [o[0], o[1], half, half * c.aspect]
    }
}

/// Draws the picture into the glass.
pub struct Scope { program: Rc<Program>, block: Block, screen: Screen }
impl Scope {
    pub fn new(programs: &mut Programs) -> Result<Scope> { let p = programs.get(include_str!("../shaders/scope.vert"), include_str!("../shaders/scope.frag"), &Defines::new())?; Ok(Scope { block: p.block(), program: p, screen: Screen::new() }) }
    /// `blur`: from 0 to 1, for a shooter who moves. `hands`: in the game's own view, where the glass is seen through the lens for hands and only shows what is behind it.
    pub fn draw(&self, stream: &mut Stream, g: &Glass, picture: u32, blur: f32, hands: Option<f32>) {
        let mut b = self.block.clone(); b.set("uMiddle", &g.at.extend(g.r).to_array()); b.set("uRight", &g.right.to_array()); b.set("uUp", &g.up.to_array()); b.set("uAhead", &g.ahead.to_array()); b.set("uFront", &[1.0]); b.set("uEye", &g.eye.to_array()); b.set("uLook", &[WIDE, blur, g.dot.is_some() as i32 as f32]); b.set("uDot", &g.dot.unwrap_or_default()); if let Some(aspect) = hands { b.set("uThrough", &[aspect / SHARE, 1.0 / SHARE]); }
        let at = stream.put(&b.bytes, 256);
        unsafe {
            gl::UseProgram(self.program.id); gl::BindBufferRange(gl::UNIFORM_BUFFER, 1, stream.id, at as isize, b.bytes.len() as isize); if let Some(u) = self.program.unit("tPicture") { gl::BindTextureUnit(u as u32, picture); }
            gl::Enable(gl::DEPTH_TEST); gl::DepthFunc(gl::LEQUAL); gl::DepthMask(1); gl::Disable(gl::BLEND); gl::Disable(gl::CULL_FACE);
        }
        self.screen.square(); gfx::mark("glass");
    }
}
