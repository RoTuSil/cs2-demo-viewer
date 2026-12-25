//! The lamps that the finest quality hangs into a map: what each of them can see is drawn once, so that their light stops at walls, and the ones that matter for a picture are picked anew every time.
use crate::gfx::{self, Programs, Wrap};
use crate::weather::Weather;
use crate::world::{Camera, World};
use anyhow::Result;
use glam::{Mat4, Vec3, camera, vec3};

const SIZE: i32 = 512;
/// Where the shaders find what lamps can see, and how many of them light one picture.
pub const SEEN: u32 = 26; pub const MOST: usize = 8;

/// Where a lamp is, where it shines, its colour, how far it reaches, whether it hangs inside (1), outside (0) or on a string between houses (2), and the way into its picture.
struct Lamp { bulb: crate::stars::Bulb, at: Vec3, dir: Vec3, color: Vec3, reach: f32, kind: f32, into: Mat4 }
#[derive(Default)]
pub struct Lamps { of: String, list: Vec<Lamp>, depth: u32, done: usize, plain: u32, /// The lamps of this picture: places with how strong they are, for whatever flies around them.
    pub near: Vec<(Vec3, f32)> }

/// How dark the weather makes it, from 0 to 1.
pub fn gloom(w: &Weather) -> f32 { if w.on { (w.dark * 2.4 + w.clouds * 0.14 + w.rain * 0.22 + w.thunder * 0.1 + w.sand * 0.15 + w.fog * 0.1).min(1.0) } else { 0.0 } }
/// From here on the lamps outside are lit.
pub const DUSK: f32 = 0.12;

impl Lamps {
    /// Draws what some more lamps see, a few with every picture.
    pub fn prepare(&mut self, world: &World, programs: &mut Programs, some: usize) -> Result<()> {
        let Some(d) = world.dress.as_deref().filter(|_| world.dressed) else { return Ok(()) };
        if self.of != world.name || self.list.len() != d.hung.len() {
            self.of = world.name.clone(); self.done = 0; gfx::discard(&[std::mem::take(&mut self.depth)], &[]);
            self.list = d.hung.iter().enumerate().map(|(i, l)| {
                let (at, dir) = (vec3(l[0], l[1], l[2]), vec3(l[3], l[4], l[5]).normalize()); let up = if dir.y.abs() > 0.98 { Vec3::Z } else { Vec3::Y };
                Lamp { bulb: d.bulbs.get(i).copied().unwrap_or(crate::stars::Bulb { at, size: 0.0, long: Vec3::ZERO }), at, dir, color: vec3(l[6], l[7], l[8]), reach: l[9], kind: l[10], into: camera::rh::proj::opengl::perspective(152f32.to_radians(), 1.0, 0.34, l[9]) * camera::rh::view::look_to_mat4(at, dir, up) }
            }).collect();
            if self.list.is_empty() { return Ok(()); }
            self.depth = gfx::create(gl::TEXTURE_2D_ARRAY);
            unsafe {
                gl::TextureStorage3D(self.depth, 1, gl::DEPTH_COMPONENT16, SIZE, SIZE, self.list.len() as i32); gfx::reading(self.depth, true, false, Wrap::Clamp, 0.0);
                gl::TextureParameteri(self.depth, gl::TEXTURE_COMPARE_MODE, gl::COMPARE_REF_TO_TEXTURE as i32); gl::TextureParameteri(self.depth, gl::TEXTURE_COMPARE_FUNC, gl::LEQUAL as i32);
            }
        }
        for _ in 0..some {
            if self.done >= self.list.len() { break; } let l = &self.list[self.done]; let mut fbo = 0;
            unsafe { gl::CreateFramebuffers(1, &mut fbo); gl::NamedFramebufferTextureLayer(fbo, gl::DEPTH_ATTACHMENT, self.depth, 0, self.done as i32); gl::NamedFramebufferDrawBuffer(fbo, gl::NONE); }
            // The lamp itself must not stand in its own light.
            let up = if l.dir.y.abs() > 0.98 { Vec3::Z } else { Vec3::Y };
            let r = world.paint_depth(programs, fbo, SIZE, camera::rh::proj::opengl::perspective(152f32.to_radians(), 1.0, 0.34, l.reach), camera::rh::view::look_to_mat4(l.at, l.dir, up), true);
            unsafe { gl::DeleteFramebuffers(1, &fbo); } r?; self.done += 1;
        }
        Ok(())
    }

    /// Picks the lamps that light this picture and tells the map's shaders about them. Outside they go on when it gets dark; inside they are always on, but hardly show by day.
    pub fn choose(&mut self, world: &mut World, w: &Weather, eye: &Camera, time: f64) {
        self.near.clear(); let none = world.dress.is_none() || !world.dressed || self.of != world.name; world.lamps.clear();
        if !none {
            let gloom = gloom(w); let (out, inner) = (((gloom - DUSK) / 0.5).clamp(0.0, 1.0), 0.45 + 0.55 * gloom);
            // Nearest first; what lies behind the camera counts for less.
            let mut l: Vec<(f32, usize)> = self.list[..self.done].iter().enumerate().filter(|(_, l)| l.kind == 1.0 || out > 0.0).map(|(i, l)| { let d = l.at - eye.eye; (d.length() * if d.dot(eye.dir) < -l.reach { 2.5 } else { 1.0 }, i) }).filter(|l| l.0 < 70.0).collect(); l.sort_by(|a, b| a.0.total_cmp(&b.0));
            // The last ones fade out before others take their place.
            let end = l.get(MOST).map_or(70.0, |l| l.0);
            for (d, i) in l.into_iter().take(MOST) {
                let l = &self.list[i]; let fade = ((end - d) / (end * 0.18)).clamp(0.0, 1.0); let much = if l.kind == 1.0 { inner } else { out } * fade * if l.kind == 2.0 { 1.25 } else { 1.0 }; if much <= 0.01 { continue; }
                // Now and then one of them flickers.
                let bad = i % 11 == 7 && l.kind != 2.0; let much = if bad { let u = (time * 0.37 + i as f64).fract() as f32; if u > 0.93 { much * if (time * 23.0).fract() < 0.5 { 0.25 } else { 0.9 } } else { much } } else { much };
                let c = l.color * much * 5.5; world.lamps.push(LampLight { bulb: l.bulb, at: l.at.extend(l.reach).to_array(), way: l.dir.extend(i as f32).to_array(), color: c.extend(much).to_array(), into: l.into.to_cols_array() }); self.near.push((l.at, much));
            }
        }
        if self.plain == 0 { let t = gfx::create(gl::TEXTURE_2D_ARRAY); unsafe { gl::TextureStorage3D(t, 1, gl::DEPTH_COMPONENT16, 1, 1, 1); gl::TextureParameteri(t, gl::TEXTURE_COMPARE_MODE, gl::COMPARE_REF_TO_TEXTURE as i32); } gfx::reading(t, true, false, Wrap::Clamp, 0.0); self.plain = t; }
        unsafe { gl::BindTextureUnit(SEEN, if self.depth != 0 { self.depth } else { self.plain }); }
    }
}
/// One lamp as the shaders take it.
pub struct LampLight { pub bulb: crate::stars::Bulb, pub at: [f32; 4], pub way: [f32; 4], pub color: [f32; 4], pub into: [f32; 16] }
impl Drop for Lamps { fn drop(&mut self) { gfx::drop_textures(&[self.depth, self.plain]); } }
