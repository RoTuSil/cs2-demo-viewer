//! Small pictures of skins, knives, gloves and agents for lists: the game's own, read when they are first seen and brought to one size.
use crate::gfx::{self, Defines, Program, Programs, Screen, Target};
use crate::store::{Store, Tex};
use anyhow::Result;
use std::cell::RefCell;
use std::collections::HashMap;
use std::num::NonZeroU32;
use std::rc::Rc;

const W: i32 = 224; const H: i32 = 168; const MOST: usize = 500;
#[derive(Default)]
pub struct Icons { made: HashMap<String, Option<(egui::TextureId, Target)>>, coming: HashMap<String, Tex>, asked: RefCell<Vec<String>>, program: Option<Rc<Program>>, screen: Option<Screen> }

impl Icons {
    /// The picture of that name. Nothing until it is there; asking is enough to make it come.
    pub fn get(&self, name: &str) -> Option<egui::TextureId> { match self.made.get(name) { Some(p) => p.as_ref().map(|p| p.0), None => { if !self.coming.contains_key(name) { self.asked.borrow_mut().push(name.into()); } None } } }
    /// Whether the game has no such picture.
    pub fn missing(&self, name: &str) -> bool { matches!(self.made.get(name), Some(None)) }

    /// Reads what was asked for and takes in what has arrived. Returns whether more is on its way.
    pub fn work(&mut self, store: &Store, programs: &mut Programs, painter: &mut egui_glow::Painter) -> Result<bool> {
        let asked = std::mem::take(&mut *self.asked.borrow_mut());
        if self.made.len() > MOST && !asked.is_empty() { self.made.clear(); }
        for n in asked { if self.coming.len() >= 32 { break; } if self.made.contains_key(&n) || self.coming.contains_key(&n) { continue; } if store.assets.files.locate(&n).is_none() { self.made.insert(n, None); } else { let t = store.texture(&n, false, 256); self.coming.insert(n, t); } }
        let done: Vec<String> = self.coming.iter().filter(|(_, t)| t.settled()).map(|(n, _)| n.clone()).take(12).collect(); if done.is_empty() { return Ok(!self.coming.is_empty()); }
        if self.program.is_none() { self.program = Some(programs.get(include_str!("../shaders/post.vert"), "in vec2 vUv; out vec4 outColor; uniform sampler2D tFrom; void main() { vec4 c = texture(tFrom, vUv); outColor = vec4(c.rgb * c.a, c.a); }", &Defines::new())?); }
        let p = self.program.clone().unwrap(); let screen = self.screen.get_or_insert_with(Screen::new);
        for n in done {
            let t = self.coming.remove(&n).unwrap(); if !t.ready() { self.made.insert(n, None); continue; }
            let to = Target::new(W, H, gl::RGBA8, true, false); to.bind();
            unsafe { gl::Disable(gl::DEPTH_TEST); gl::Disable(gl::BLEND); gl::Disable(gl::CULL_FACE); gl::Disable(gl::SCISSOR_TEST); gl::ColorMask(1, 1, 1, 1); gl::UseProgram(p.id); gl::BindTextureUnit(p.unit("tFrom").unwrap_or(0) as u32, t.or(0)); }
            screen.draw(); let id = NonZeroU32::new(to.color).map(|c| painter.register_native_texture(egui_glow::glow::NativeTexture(c))); self.made.insert(n, id.map(|id| (id, to)));
        }
        unsafe { gl::BindFramebuffer(gl::FRAMEBUFFER, 0); } let _ = gfx::solid;
        Ok(!self.coming.is_empty())
    }
}
