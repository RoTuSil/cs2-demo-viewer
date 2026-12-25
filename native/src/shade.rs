//! Shadows that players and weapons cast, and how dark corners are. The map's own shadows are baked; whatever moves is drawn from the sun once per picture.
use crate::actors::Actors;
use crate::gfx::{self, Block, Defines, Program, Programs, Screen, Stream, Target, Wrap};
use crate::world::{Camera, World};
use anyhow::Result;
use glam::{Vec3, camera};
use std::rc::Rc;

const SIZE: i32 = 2048;
/// Half the width of what each of the three pictures covers, in metres: around the camera, further away, and the hands alone.
const WIDE: [f32; 3] = [7.5, 34.0, 0.62];
/// Where the shaders find the two pictures, whatever else they use.
pub const MOVING: u32 = 30; pub const CORNERS: u32 = 31; pub const DISTANCE: u32 = 29; /// The same picture of depths, to be read as it is.
pub const BLOCKS: u32 = 23;

struct Pane { name: &'static str, far: Target, raw: Target, soft: Target }
pub struct Shade { plain_: u32, depth: u32, fbo: [u32; 3], distances: (Rc<Program>, Block), corners: (Rc<Program>, Block), soften: (Rc<Program>, Block), panes: Vec<Pane>, screen: Screen, open: u32 }

impl Shade {
    pub fn new(programs: &mut Programs) -> Result<Shade> {
        let depth = gfx::create(gl::TEXTURE_2D_ARRAY); let mut fbo = [0; 3];
        unsafe {
            gl::TextureStorage3D(depth, 1, gl::DEPTH_COMPONENT24, SIZE, SIZE, 3); gfx::reading(depth, true, false, Wrap::Clamp, 0.0);
            gl::TextureParameteri(depth, gl::TEXTURE_COMPARE_MODE, gl::COMPARE_REF_TO_TEXTURE as i32); gl::TextureParameteri(depth, gl::TEXTURE_COMPARE_FUNC, gl::LEQUAL as i32);
            gl::CreateFramebuffers(3, fbo.as_mut_ptr());
            for (i, f) in fbo.iter().enumerate() { gl::NamedFramebufferTextureLayer(*f, gl::DEPTH_ATTACHMENT, depth, 0, i as i32); gl::NamedFramebufferDrawBuffer(*f, gl::NONE); }
        }
        let post = include_str!("../shaders/post.vert"); let one = |p: Rc<Program>| { let b = p.block(); (p, b) };
        let mut plain_ = 0; unsafe { gl::CreateSamplers(1, &mut plain_); for (k, v) in [(gl::TEXTURE_COMPARE_MODE, gl::NONE), (gl::TEXTURE_MIN_FILTER, gl::NEAREST), (gl::TEXTURE_MAG_FILTER, gl::NEAREST), (gl::TEXTURE_WRAP_S, gl::CLAMP_TO_EDGE), (gl::TEXTURE_WRAP_T, gl::CLAMP_TO_EDGE)] { gl::SamplerParameteri(plain_, k, v as i32); } }
        Ok(Shade { plain_, depth, fbo, distances: one(programs.get(post, include_str!("../shaders/distances.frag"), &Defines::new())?), corners: one(programs.get(post, include_str!("../shaders/corners.frag"), &Defines::new())?), soften: one(programs.get(post, include_str!("../shaders/soften.frag"), &Defines::new())?), panes: vec![], screen: Screen::new(), open: gfx::solid([255; 4]) })
    }

    /// Draws players and weapons from the sun and tells the map's shaders where to look. Without sun there is nothing to do.
    pub fn cast(&mut self, stream: &mut Stream, actors: &mut Actors, world: &mut World, programs: &mut Programs, eye: &Camera, hands: bool) -> Result<()> {
        let light = world.light.as_ref().unwrap(); let sun = light.sun;
        let strong = world.over.iter().find(|o| o.0 == "uSunColor").map_or(light.sun_color.iter().copied().fold(0.0, f32::max), |o| o.1.iter().copied().fold(0.0, f32::max));
        let on = strong > 0.03 && sun.y > 0.0; let mut all = vec![];
        actors.upload();
        unsafe { gl::DepthMask(1); gl::Disable(gl::SCISSOR_TEST); gl::Disable(gl::BLEND); gl::Enable(gl::DEPTH_TEST); gl::DepthFunc(gl::LEQUAL); }
        for (i, wide) in WIDE.iter().enumerate() {
            let middle = eye.eye + match i { 0 => eye.dir * 4.5, 1 => vec_flat(eye.dir) * 24.0, _ => eye.dir * 0.38 };
            let high = if i == 2 { 2.0 } else { 60.0 };
            let turn = camera::rh::view::look_to_mat4(Vec3::ZERO, -sun, if sun.y > 0.99 { Vec3::Z } else { Vec3::Y });
            // In whole steps of a texel, or the edges of shadows would crawl along with the camera.
            let (at, step) = (turn.transform_point3(middle), 2.0 * wide / SIZE as f32); let (x, y) = ((at.x / step).round() * step, (at.y / step).round() * step);
            let lens = camera::rh::proj::opengl::orthographic(x - wide, x + wide, y - wide, y + wide, -at.z - high, -at.z + high);
            all.push((lens * turn).to_cols_array());
            if !on || i == 2 && !hands { continue; }
            unsafe { gl::ClearNamedFramebufferfv(self.fbo[i], gl::DEPTH, 0, &1.0); gl::BindFramebuffer(gl::FRAMEBUFFER, self.fbo[i]); gl::Viewport(0, 0, SIZE, SIZE); gl::Enable(gl::POLYGON_OFFSET_FILL); gl::PolygonOffset(1.4, 2.0); }
            let mut f = light.frame.clone(); f.set("projectionMatrix", &lens.to_cols_array()); f.set("viewMatrix", &turn.to_cols_array());
            let b = stream.put(&f.bytes, 256); unsafe { gl::BindBufferRange(gl::UNIFORM_BUFFER, 0, stream.id, b as isize, f.bytes.len() as isize); }
            actors.dark(stream, programs, if i == 2 { crate::actors::Dark::Hands } else { crate::actors::Dark::Bodies })?; if i < 2 { let real = world.real; world.cast_dress(stream, programs, &(lens * turn), if i == 0 { 20.0 } else { 60.0 }, real)?; }
        }
        unsafe { gl::Disable(gl::POLYGON_OFFSET_FILL); gl::BindTextureUnit(MOVING, self.depth); gl::BindTextureUnit(BLOCKS, self.depth); gl::BindSampler(BLOCKS, self.plain_); }
        world.moving = (all.concat(), on);
        Ok(())
    }

    /// Works out the corners of a picture from the samples of its depth, which have to be there already. The shaders read the result from then on.
    pub fn corners(&mut self, stream: &mut Stream, name: &'static str, depth: u32, (w, h): (i32, i32), eye: &Camera) {
        let (hw, hh) = ((w + 1) / 2, (h + 1) / 2);
        if !self.panes.iter().any(|p| p.name == name && p.raw.w == hw && p.raw.h == hh) { self.panes.retain(|p| p.name != name); self.panes.push(Pane { name, far: Target::new(hw, hh, gl::R32F, false, false), raw: Target::new(hw, hh, gl::RG16F, false, false), soft: Target::new(hw, hh, gl::RG16F, false, false) }); }
        let p = self.panes.iter().find(|p| p.name == name).unwrap(); let (a, b) = ((eye.fov.to_radians() * 0.5).tan(), (eye.hands.to_radians() * 0.5).tan());
        unsafe { gl::Disable(gl::DEPTH_TEST); gl::DepthMask(0); gl::Disable(gl::BLEND); gl::Disable(gl::CULL_FACE); }
        for (to, (prog, block), from, set) in [(&p.far, &self.distances, depth, None), (&p.raw, &self.corners, p.far.color, Some([a * eye.aspect, a, b * eye.aspect, b])), (&p.soft, &self.soften, p.raw.color, None)] {
            to.bind(); let mut k = block.clone(); if let Some(l) = set { k.set("uLens", &l); }
            let at = stream.put(&k.bytes, 256);
            unsafe { gl::UseProgram(prog.id); gl::BindBufferRange(gl::UNIFORM_BUFFER, 1, stream.id, at as isize, k.bytes.len() as isize); gl::BindTextureUnit(0, from); }
            self.screen.draw();
        }
        unsafe { gl::Enable(gl::DEPTH_TEST); gl::DepthMask(1); gl::BindTextureUnit(CORNERS, p.soft.color); gl::BindTextureUnit(DISTANCE, p.far.color); }
    }
    /// Something to read while no corners are known.
    pub fn plain(&self) { unsafe { gl::BindTextureUnit(CORNERS, self.open); gl::BindTextureUnit(DISTANCE, self.open); gl::BindTextureUnit(MOVING, self.depth); gl::BindTextureUnit(BLOCKS, self.depth); gl::BindSampler(BLOCKS, self.plain_); } }
}
fn vec_flat(d: Vec3) -> Vec3 { glam::vec3(d.x, 0.0, d.z).normalize_or(Vec3::Z) }
impl Drop for Shade { fn drop(&mut self) { unsafe { gl::DeleteFramebuffers(3, self.fbo.as_ptr()); } gfx::drop_textures(&[self.depth, self.open]); } }
