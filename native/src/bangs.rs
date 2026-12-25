//! The light of flashbangs. What each of them can see is drawn once, in all directions, so that the walls opposite turn white and whatever lies behind a corner stays dark.
use crate::gfx::{self, Programs, Wrap};
use crate::world::World;
use anyhow::Result;
use glam::{Mat4, Vec3, camera, vec3};

/// Where the shaders find what flashbangs see, how many of them light one picture, and the nearest and farthest that they see. The last two stand in the shader as well.
pub const SEEN: u32 = 25; pub const MOST: usize = 2;
const SIZE: i32 = 768; const NEAR: f32 = 0.08; const FAR: f32 = 90.0;
/// How long the light lasts, in seconds, and how strong it is.
pub const LASTS: f32 = 0.3; const STRONG: f32 = 170.0;

/// Which flashbang it is, where it went off and how long ago.
#[derive(Clone, Copy, Debug)]
pub struct Bang { pub k: f64, pub at: Vec3, pub since: f32 }

#[derive(Default)]
pub struct Bangs { depth: u32, plain: u32, of: [Option<(f64, Vec3)>; MOST], map: String }

impl Bangs {
    /// Tells the map's shaders about the flashbangs of this moment, and draws what a new one sees.
    pub fn light(&mut self, world: &mut World, programs: &mut Programs, now: &[Bang]) -> Result<()> {
        world.bangs = [glam::Vec4::ZERO; MOST]; if self.map != world.name { self.map = world.name.clone(); self.of = [None; MOST]; }
        if self.plain == 0 { self.plain = Bangs::cubes(1, 1); }
        if world.light.is_some() { for b in now.iter().filter(|b| b.since < LASTS).take(MOST) {
            let me = Some((b.k, b.at));
            // A place that nobody needs at the moment is drawn anew.
            let i = match self.of.iter().position(|o| *o == me) { Some(i) => i, None => { let i = (0..MOST).find(|i| !now.iter().any(|n| self.of[*i] == Some((n.k, n.at)))).unwrap_or(0); let t = std::time::Instant::now(); self.draw(i, b.at, world, programs)?; if std::env::var_os("LAPS").is_some() { let a = t.elapsed(); unsafe { gl::Finish(); } eprintln!("  flashbang: {:.1} ms, {:.1} with the graphics card", a.as_secs_f64() * 1e3, t.elapsed().as_secs_f64() * 1e3); } self.of[i] = me; i } };
            // As bright as it gets for a moment, then gone quickly.
            let left = 1.0 - ((b.since - 0.03).max(0.0) / (LASTS - 0.03)); world.bangs[i] = b.at.extend(STRONG * left * left * left);
        } }
        unsafe { gl::BindTextureUnit(SEEN, if self.depth != 0 { self.depth } else { self.plain }); }
        Ok(())
    }
    fn cubes(size: i32, count: i32) -> u32 {
        let t = gfx::create(gl::TEXTURE_CUBE_MAP_ARRAY);
        unsafe { gl::TextureStorage3D(t, 1, gl::DEPTH_COMPONENT24, size, size, count * 6); gl::TextureParameteri(t, gl::TEXTURE_COMPARE_MODE, gl::COMPARE_REF_TO_TEXTURE as i32); gl::TextureParameteri(t, gl::TEXTURE_COMPARE_FUNC, gl::LEQUAL as i32); }
        gfx::reading(t, true, false, Wrap::Clamp, 0.0); t
    }
    fn draw(&mut self, i: usize, at: Vec3, world: &World, programs: &mut Programs) -> Result<()> {
        if self.depth == 0 { self.depth = Bangs::cubes(SIZE, MOST as i32); unsafe { gl::Enable(gl::TEXTURE_CUBE_MAP_SEAMLESS); } }
        let to: Mat4 = camera::rh::proj::opengl::perspective(90f32.to_radians(), 1.0, NEAR, FAR);
        let ways = [(Vec3::X, -Vec3::Y), (-Vec3::X, -Vec3::Y), (Vec3::Y, Vec3::Z), (-Vec3::Y, -Vec3::Z), (Vec3::Z, -Vec3::Y), (-Vec3::Z, -Vec3::Y)];
        let mut fbo = 0; unsafe { gl::CreateFramebuffers(1, &mut fbo); gl::NamedFramebufferDrawBuffer(fbo, gl::NONE); }
        let mut end = Ok(());
        for (n, (dir, up)) in ways.into_iter().enumerate() {
            unsafe { gl::NamedFramebufferTextureLayer(fbo, gl::DEPTH_ATTACHMENT, self.depth, 0, (i * 6 + n) as i32); }
            end = world.paint_depth(programs, fbo, SIZE, to, camera::rh::view::look_to_mat4(at, dir, up), true); if end.is_err() { break; }
        }
        unsafe { gl::DeleteFramebuffers(1, &fbo); } end
    }
}
/// Where the light of a flashbang comes from: a little above the ground it may lie on.
pub fn source(at: Vec3) -> Vec3 { at + vec3(0.0, 0.12, 0.0) }
impl Drop for Bangs { fn drop(&mut self) { gfx::drop_textures(&[self.depth, self.plain]); } }
