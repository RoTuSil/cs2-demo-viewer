//! Particles drawn with the game's own pictures (still ones, filmed ones, and streaks that lie along a direction),
//! and marks on walls and floors: bullet holes, blood and scorched ground.
use crate::gfx::{self, Cards, Defines, Over, Programs, Screen, Stream, Wrap, see_through};
use crate::store::{Store, Tex};
use crate::world::{Drawing, Light};
use anyhow::Result;
use glam::{Quat, Vec3};
use serde::Deserialize;
use std::collections::{BTreeMap, HashMap};

#[derive(Deserialize)]
pub struct SheetInfo { pub texture: String, pub sequences: Vec<Vec<[f32; 8]>> }
#[derive(Deserialize, Clone)]
pub struct DecalInfo { color: String, normal: Option<String>, size: f32, #[serde(default)] vary: f32 }
#[derive(Deserialize)]
pub struct Info { pub sheets: HashMap<String, SheetInfo>, #[serde(default)] pub decals: BTreeMap<String, Vec<DecalInfo>>, #[serde(default)] pub zap: Option<crate::zeus::Zap> }

/// Numbers that look random and are always the same for the same moment.
pub fn hash(a: f64, b: f64, c: f64) -> f32 { let s = (a * 127.1 + b * 311.7 + c * 74.7).sin() * 43758.5453; (s - s.floor()) as f32 }

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
#[repr(usize)]
#[allow(dead_code)] // the shader counts them in this order
pub enum Kind { Puff, Steam, Burst, Mist, Spray, Spark, Beam, Flash, Flare, Blue, Crackle, Glow }
const KINDS: [(&str, &str); 12] = [("puff", ""), ("steam", ""), ("burst", ""), ("mist", ""), ("spray", "BLOOD"), ("spark", "GLOWING"), ("beam", "GLOWING"), ("flash", "GLOWING"), ("flare", "GLOWING"), ("blue", "GLOWING"), ("crackle", "GLOWING"), ("glow", "GLOWING")]; // in the order they are drawn

/// How a particle lies (along `axis`, or facing the camera), whether the scene lights it, and where its film stands.
#[derive(Clone, Copy)]
pub struct Look { pub lit: f32, pub axis: Vec3, pub seq: usize, pub play: f32 }
impl Default for Look { fn default() -> Look { Look { lit: 1.0, axis: Vec3::ZERO, seq: 0, play: 0.0 } } }

struct Sheet { picture: Tex, frames: u32, starts: Vec<(usize, usize)>, list: Vec<[f32; 17]> }
pub struct Sprites { cards: Vec<Cards>, sheets: Vec<Option<Sheet>>, none: u32 }

impl Sprites {
    pub fn new(info: &Info, store: &Store, programs: &mut Programs) -> Result<Sprites> {
        let cards = ["", "BLOOD", "GLOWING"].iter().map(|d| {
            let mut m = Defines::new(); if !d.is_empty() { m.insert(d.to_string(), 1); }
            Cards::new(programs, include_str!("../shaders/sprite.vert"), include_str!("../shaders/sprite.frag"), &m, &[("iPos", 3), ("iSize", 4), ("iColor", 4), ("iAxis", 3), ("iFrame", 3)])
        }).collect::<Result<_>>()?;
        let sheets = KINDS.iter().map(|(k, d)| {
            let s = info.sheets.get(*k)?;
            let rows: Vec<f32> = s.sequences.iter().flatten().flatten().copied().collect();
            if rows.is_empty() { return None; }
            let (mut starts, mut n) = (vec![], 0);
            for q in &s.sequences { starts.push((n, q.len())); n += q.len(); }
            Some(Sheet { picture: store.texture(&s.texture, *d != "BLOOD", 2048), frames: gfx::numbers(2, n as i32, &rows), starts, list: vec![] })
        }).collect();
        Ok(Sprites { cards, sheets, none: gfx::solid([0; 4]) })
    }
    pub fn picture(&self, k: Kind) -> Option<Tex> { self.sheets[k as usize].as_ref().map(|s| s.picture.clone()) }
    pub fn begin(&mut self) { for s in self.sheets.iter_mut().flatten() { s.list.clear(); } }

    /// One particle. Sizes are half widths in metres.
    #[allow(clippy::too_many_arguments)]
    pub fn add(&mut self, kind: Kind, p: Vec3, w: f32, h: f32, roll: f32, c: [f32; 3], a: f32, look: Look) {
        let Some(s) = &mut self.sheets[kind as usize] else { return };
        if a <= 0.002 || a.is_nan() { return; }
        let ((from, n), x) = (s.starts[look.seq % s.starts.len()], look.axis);
        let f = look.play.clamp(0.0, 1.0) * (n - 1) as f32; let i = f as usize;
        s.list.push([p.x, p.y, p.z, w, h, roll, look.lit, c[0], c[1], c[2], a, x.x, x.y, x.z, (from + i) as f32, (from + (i + 1).min(n - 1)) as f32, f.fract()]);
    }

    pub fn draw(&mut self, d: &mut Drawing, light: &Light) {
        see_through(Over::Premultiplied);
        let eye = d.camera.eye;
        for (s, (_, define)) in self.sheets.iter_mut().zip(KINDS) {
            let Some(s) = s.as_mut().filter(|s| !s.list.is_empty()) else { continue };
            if define != "GLOWING" { let far = |s: &[f32; 17]| (Vec3::new(s[0], s[1], s[2]) - eye).length_squared(); s.list.sort_by(|a, b| far(b).total_cmp(&far(a))); }
            let (picture, frames) = (s.picture.or(self.none), s.frames);
            self.cards[match define { "" => 0, "BLOOD" => 1, _ => 2 }].draw(d.stream, s.list[..s.list.len().min(1400)].as_flattened(), &|n| match n { "tPicture" => picture, "tFrames" => frames, n => light.texture(n) });
        }
    }
}

// ---- marks ---------------------------------------------------------------------------------

const SIZE: i32 = 256;
#[derive(Clone, Copy)]
struct Choice { layer: usize, size: f32, vary: f32 }
/// A mark on a surface: `pick` chooses one of the pictures of its group.
pub struct Mark { pub at: Vec3, pub n: Vec3, pub roll: f32, pub group: &'static str, pub pick: f32, pub fade: f32, pub scale: f32, pub base: f32 }

pub struct Decals { groups: HashMap<String, Vec<Choice>>, wanted: Vec<(Tex, Option<Tex>)>, color: u32, normal: u32, cards: Cards, copy: Cards, flat: u32, list: Vec<f32>, key: u64 }

impl Decals {
    pub fn new(info: &Info, store: &Store, programs: &mut Programs) -> Result<Decals> {
        let (mut index, mut wanted, mut groups) = (HashMap::<String, usize>::new(), vec![], HashMap::new());
        for (name, options) in &info.decals {
            groups.insert(name.clone(), options.iter().map(|o| Choice { size: o.size, vary: o.vary, layer: *index.entry(o.color.clone()).or_insert_with(|| { wanted.push((store.texture(&o.color, true, 512), o.normal.as_ref().map(|n| store.texture(n, false, 256)))); wanted.len() - 1 }) }).collect());
        }
        let array = |inner: u32| { let id = gfx::create(gl::TEXTURE_2D_ARRAY); unsafe { gl::TextureStorage3D(id, 9, inner, SIZE, SIZE, wanted.len().max(1) as i32); } gfx::reading(id, true, true, Wrap::Clamp, 0.0); id };
        Ok(Decals {
            color: array(gl::RGBA16F), normal: array(gl::RGBA8), groups, cards: Cards::new(programs, include_str!("../shaders/decal.vert"), include_str!("../shaders/decal.frag"), &Defines::new(), &[("iPos", 3), ("iTurn", 4), ("iLook", 4)])?,
            copy: Cards::new(programs, include_str!("../shaders/post.vert"), include_str!("../shaders/copy.frag"), &Defines::new(), &[])?, flat: gfx::solid([128, 128, 128, 255]), list: vec![], key: 0, wanted,
        })
    }

    pub fn has(&self, group: &str) -> bool { self.groups.contains_key(group) }

    /// Puts the pictures into one array once all of them have arrived.
    pub fn pump(&mut self, stream: &mut Stream, screen: &Screen) {
        if self.wanted.is_empty() || !self.wanted.iter().all(|w| w.0.settled() && w.1.as_ref().is_none_or(|n| n.settled())) { return; }
        let mut frame = 0;
        unsafe { gl::CreateFramebuffers(1, &mut frame); gl::BindFramebuffer(gl::FRAMEBUFFER, frame); gl::Viewport(0, 0, SIZE, SIZE); gl::Disable(gl::DEPTH_TEST); gl::Disable(gl::BLEND); gl::Disable(gl::CULL_FACE); gl::DepthMask(0); gl::UseProgram(self.copy.program.id); }
        for (i, (c, n)) in self.wanted.iter().enumerate() {
            for (to, from, flag) in [(self.color, c.or(0), 0.0), (self.normal, n.as_ref().map_or(self.flat, |n| n.or(self.flat)), 1.0)] {
                if from == 0 { continue; }
                let mut b = self.copy.block.clone(); b.set("uNormal", &[flag]);
                let at = stream.put(&b.bytes, 256);
                unsafe { gl::NamedFramebufferTextureLayer(frame, gl::COLOR_ATTACHMENT0, to, 0, i as i32); gl::BindBufferRange(gl::UNIFORM_BUFFER, 1, stream.id, at as isize, b.bytes.len() as isize); gl::BindTextureUnit(0, from); }
                screen.draw();
            }
        }
        unsafe { gl::GenerateTextureMipmap(self.color); gl::GenerateTextureMipmap(self.normal); gl::DeleteFramebuffers(1, &frame); gl::DepthMask(1); }
        self.wanted.clear();
    }

    /// Takes over a list of marks; `key` changes when the list does.
    pub fn set(&mut self, key: u64, marks: &mut dyn FnMut() -> Vec<Mark>) {
        if key == self.key { return; }
        self.key = key; self.list.clear();
        let l = marks();
        for d in &l[l.len().saturating_sub(700)..] {
            let Some(g) = self.groups.get(d.group).filter(|g| !g.is_empty()) else { continue };
            let o = g[(d.pick * g.len() as f32) as usize % g.len()];
            let q = Quat::from_rotation_arc(Vec3::Z, d.n) * Quat::from_rotation_z(d.roll);
            self.list.extend([d.at.x, d.at.y, d.at.z, q.x, q.y, q.z, q.w, (o.size + o.vary * (d.pick * 7.0).fract()) * 0.0127 * d.scale, o.layer as f32, d.fade, d.base]);
        }
    }

    pub fn draw(&self, d: &mut Drawing) {
        if self.list.is_empty() || !self.wanted.is_empty() { return; }
        see_through(Over::Doubled);
        unsafe { gl::Enable(gl::POLYGON_OFFSET_FILL); gl::PolygonOffset(-2.0, -10.0); }
        self.cards.draw(d.stream, &self.list, &|n| if n == "tColor" { self.color } else { self.normal });
        unsafe { gl::Disable(gl::POLYGON_OFFSET_FILL); }
    }
}
