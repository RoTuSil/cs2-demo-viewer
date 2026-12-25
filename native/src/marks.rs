//! What tells of a kill: a picture that floats in the world itself, beside the muzzle or over the wrist of whoever made it, and moves along with them.
//! The pictures are the game's own outlines, kept as fields of distances, so that they are sharp at any size. Nothing is written there.
use crate::lang::Says;
use crate::demo::{Demo, Kill, after};
use crate::gfx::{Cards, Defines, Programs, Stream};
use crate::world::Camera;
use anyhow::{Result, ensure};
use glam::{Mat4, Vec2, Vec3, vec2};
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, PartialEq, Debug, Default, Serialize, Deserialize)]
pub enum Way { #[default] Gun, Wrist, Off }
pub const WAYS: [(Way, Says, Says); 3] = [
    (Way::Gun, Says("Beside the gun", "총 옆면"), Says("A 3D icon stands beside the gun near the muzzle. Only while a gun is held.", "총구 가까운 옆면에 입체 아이콘이 수직으로 나란히 뜹니다. 총을 들고 있을 때만 나옵니다.")), (Way::Wrist, Says("Above the wrist", "손목 위"), Says("A 3D icon floats above the supporting wrist and moves with the arm. Only while a gun is held.", "총을 받친 손목 위에 입체 아이콘이 떠서 팔과 함께 움직입니다. 총을 들고 있을 때만 나옵니다.")), (Way::Off, Says("Off", "끄기"), Says("Only the kill feed shows them.", "킬로그에만 나옵니다.")),
];

/// The game's outlines, in the order of the layers of the texture.
pub const ICONS: [&str; 7] = ["teamcounter/killtype_default", "teamcounter/killtype_headshot", "teamcounter/killtype_blast", "teamcounter/killtype_burn", "teamcounter/killtype_shock", "teamcounter/killtype_slash", "kill_5"];
pub const SIDE: usize = 512;
/// Where it is in the picture while a scope fills it: low in the glass, out of the way of whatever is aimed at.
const CLEAR: Vec2 = vec2(0.24, -0.46);
/// How long it is to be seen, in seconds.
const LASTS: f32 = 2.3;

/// A kill that is still fresh. `t`: seconds since, `n`: how many it makes in this round.
#[derive(Clone, Copy, Debug)]
pub struct Mark { way: Way, size: f32, open: f32, icon: usize, ink: Vec3, n: usize, t: f32 }
impl Mark {
    /// `since`: how long ago a tick was for whoever watches; slow motion takes its time.
    pub fn of(d: &Demo, me: usize, tick: f64, (way, size, open): (Way, f32, f32), since: &dyn Fn(f64) -> f32) -> Option<Mark> {
        if way == Way::Off { return None; }
        let team = |x: i32, k: f64| d.sample(k - 1.0, x.max(0) as usize).map(|o| o.team); let mine = |k: &&Kill| k.a == me as i32 && k.v != k.a && k.v >= 0 && team(k.a, k.k) != team(k.v, k.k);
        let l = &d.kills[..after(&d.kills, tick)]; let k = l.iter().rev().take_while(|k| tick - k.k < 6.0 * d.rate).find(mine)?; let t = since(k.k); if !(0.0..LASTS).contains(&t) { return None; }
        let from = d.round_at(k.k).map_or(0.0, |r| r.k); let n = l.iter().filter(|x| x.k >= from && x.k <= k.k).filter(mine).count(); let eq = d.eq(k.w);
        // White for what is special, a light grey for the rest.
        let (white, grey) = (Vec3::ONE, Vec3::splat(0.60));
        let (icon, ink) = if n >= 5 { (6, white) } else if k.hs { (1, white) } else if eq == crate::zeus::ZEUS { (4, white) } else if matches!(eq, 502 | 503) { (3, grey) } else if (500..=506).contains(&eq) { (2, grey) } else if eq == 405 { (5, white) } else { (0, grey) };
        Some(Mark { way, size: size.clamp(0.4, 2.5), open: open.clamp(0.0, 90.0).to_radians(), icon, ink, n, t })
    }
}

/// The end of a gun and the way it points, what stands upright for whoever sees it, and the wrist beside it. `right`: it is held in the left hand, so that its right side is the one to be seen.
/// `front`: it is drawn before everything else, like the hands of the first person.
#[derive(Clone, Copy, Debug)]
pub struct Hold { pub tip: Vec3, pub ahead: Vec3, pub up: Vec3, pub right: bool, pub wrist: Option<Vec3>, pub front: bool }

impl Hold {
    /// `gun`: from the gun's own space, in which it points along z. `arms`: hand and elbow, left and right. Nothing for what has no barrel.
    pub fn new(gun: Mat4, tip: Option<Vec3>, arms: &[(Vec3, Vec3)], up: Vec3, right: bool, front: bool) -> Option<Hold> {
        Some(Hold { tip: tip?, ahead: gun.transform_vector3(Vec3::Z).normalize_or(Vec3::Z), up: up.normalize_or(Vec3::Y), right, wrist: arms.first().map(|(hand, elbow)| hand.lerp(*elbow, 0.22) + up * 0.085), front })
    }
}

/// Whether a weapon is a gun; the Zeus is one here.
pub fn gun(eq: i32) -> bool { (1..400).contains(&eq) || eq == crate::zeus::ZEUS }

pub struct Marks { cards: Cards, icons: u32, frame: u32 }
impl Marks {
    pub fn new(home: &std::path::Path, programs: &mut Programs) -> Result<Marks> {
        let b = std::fs::read(home.join("cache/fx/marks.bin"))?; ensure!(b.len() == SIDE * SIDE * 2 * ICONS.len(), "marks.bin");
        let cards = Cards::new(programs, include_str!("../shaders/mark.vert"), include_str!("../shaders/mark.frag"), &Defines::new(), &[("iPos", 4), ("iAxis", 4), ("iFrame", 4), ("iColor", 4), ("iShape", 4), ("iLook", 4)])?;
        let mut frame = 0; unsafe { gl::CreateFramebuffers(1, &mut frame); } Ok(Marks { cards, icons: crate::gfx::fields(SIDE as i32, ICONS.len() as i32, &b), frame })
    }

    /// Paints it over a finished picture, as part of the scene: what comes after makes it shine and bends it like everything else.
    pub fn draw(&self, stream: &mut Stream, m: &Mark, hold: Option<&Hold>, c: &Camera, (color, depth, light): (u32, u32, u32), (w, h): (i32, i32), (aimed, grown): (f32, f32)) {
        let t = m.t; let ahead = c.dir.normalize(); let side = ahead.cross(Vec3::Y).normalize_or(Vec3::X); let up = side.cross(ahead); let (sin, cos) = c.roll.to_radians().sin_cos(); let (side, up) = (side * cos + up * sin, up * cos - side * sin);
        let front = hold.is_none_or(|h| h.front); let fov = if front { c.hands } else { c.fov }; let tan = vec2(c.aspect, 1.0) * (fov.to_radians() / 2.0).tan();
        // While a scope fills the picture there is no gun to be seen: then it stands upright low in the glass.
        let k = hold.map_or(1.0, |_| aimed * aimed * (3.0 - 2.0 * aimed)); let deep = 0.5; let glass = c.eye + (side * CLEAR.x * tan.x + up * CLEAR.y * tan.y + ahead) * deep; let least = 0.056 * deep * tan.y;
        let (mut place, mut to, mut rise, mut half) = (glass, -ahead, up, least);
        if let Some(h) = hold {
            // Upright, along the barrel, a little way off the side that is turned to the eye and close behind the muzzle.
            let level = h.ahead - h.up * h.ahead.dot(h.up); let short = (0.5 - level.length()).max(0.0) * 2.0; let view = ahead - h.up * ahead.dot(h.up); let level = (level + view * short).normalize_or(ahead);
            let out = h.up.cross(level) * if h.right { -1.0 } else { 1.0 }; let far = (h.tip - c.eye).dot(ahead).max(0.05); let own = if front { 0.026f32.min(0.046 * far * tan.y / grown.powf(0.8)) } else { 0.026f32.max(0.036 * far * tan.y) };
            let (at, face) = if m.way == Way::Wrist { let at = h.wrist.unwrap_or(h.tip); (at, (c.eye - at).normalize_or(-ahead)) } else { (h.tip - h.ahead * 0.055 + out * (0.047 + (own - 0.026).max(0.0) * 0.6), out) };
            let face = (face - h.up * face.dot(h.up)).normalize_or(-ahead); let face = if face.dot(c.eye - at) < 0.0 { -face } else { face };
            // Quite along the gun it would be seen from its edge only, as the eye is right behind it: it opens towards the eye as far as is wished.
            let eye = c.eye - at; let eye = (eye - h.up * eye.dot(h.up)).normalize_or(face); let seen = std::f32::consts::FRAC_PI_2 - face.dot(eye).clamp(-1.0, 1.0).acos(); let aside = (face - eye * face.dot(eye)).normalize_or(face);
            let face = if seen < m.open { (eye * m.open.sin() + aside * m.open.cos()).normalize_or(face) } else { face };
            place = at.lerp(glass, k); to = face.lerp(-ahead, k).normalize_or(-ahead); rise = h.up.lerp(up, k).normalize_or(up); half = own + (least - own) * k;
        }
        let half = half * m.size; let right = rise.cross(to).normalize_or(side); let rise = to.cross(right).normalize_or(up);
        let gone = ((LASTS - t) / 0.28).clamp(0.0, 1.0); let size = half * (1.0 + 0.85 * (-t * 19.0).exp() * (t * 21.0).cos()) * (0.55 + 0.45 * gone * (2.0 - gone));
        let (flash, glint) = ((-t * 11.0).exp(), -2.2 + (t - 0.28) / 0.55 * 4.4); let much = (t / 0.05).min(1.0) * gone;
        let l = [place.x, place.y, place.z, size, right.x, right.y, right.z, if front { 1.0 } else { 0.0 }, rise.x, rise.y, rise.z, glint, m.ink.x, m.ink.y, m.ink.z, much, m.icon as f32, m.n.min(5) as f32, flash, 0.0, if k > 0.3 { 1.0 } else { 0.0 }, 0.0, 0.0, 0.0];
        unsafe { gl::NamedFramebufferTexture(self.frame, gl::COLOR_ATTACHMENT0, color, 0); gl::BindFramebuffer(gl::FRAMEBUFFER, self.frame); gl::Viewport(0, 0, w, h); gl::Disable(gl::DEPTH_TEST); gl::DepthMask(0); gl::Disable(gl::CULL_FACE); gl::Enable(gl::BLEND); gl::BlendFunc(gl::ONE, gl::ONE_MINUS_SRC_ALPHA); }
        self.cards.draw(stream, &l, &|n| match n { "tIcons" => self.icons, "tDepth" => depth, _ => light });
        unsafe { gl::Disable(gl::BLEND); }
    }
}
impl Drop for Marks { fn drop(&mut self) { unsafe { gl::DeleteFramebuffers(1, &self.frame); gl::DeleteTextures(1, &self.icons); } } }
