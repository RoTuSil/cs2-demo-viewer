//! From light to picture, in the game's order: exposure, bloom, tone curve, bloom laid over, colour table.
use crate::gfx::{self, Block, Defines, Program, Programs, Screen, Stream, Target};
use crate::world::{World, list};
use anyhow::Result;
use serde_json::Value;
use std::collections::HashMap;
use std::rc::Rc;

/// A flashbang in somebody's eyes: which one, the strength of the white and of the picture burnt in, and that picture.
struct Glare { of: (usize, u64, bool), at: f64, light: [f32; 2], fresh: bool, burnt: Option<Target> }

struct Pane { scene: Target, mixed: Option<Target>, levels: Vec<[Target; 2]>, meter: Target, eye: [Target; 2], fresh: bool, source: u32, bloom: u32, /// The light that spreads around lamps, and whether there is any in this picture.
    star: Option<[Target; 3]>, starry: bool }

pub struct Post { passes: HashMap<&'static str, (Rc<Program>, Block)>, panes: HashMap<&'static str, Pane>, glares: HashMap<&'static str, Glare>, screen: Screen, none: u32, blank: u32, lens: Vec<Target>, /// Pictures that are seen through a bent lens.
    bends: HashMap<&'static str, crate::bodycam::Lens>, /// Contrast, colour, warmth, dark corners; grain and its seed. All zero: as in the game.
    pub real: bool, /// Several pictures are being laid over each other: how strong the noise of the sensor would be, and its seed. They get none, it is put over the finished one (`noise`).
    pub calm: Option<(f32, f32)>, /// Which of several pictures that are laid over each other this is, as an angle, and by how much less each of them has to do for soft edges.
    pub many: [f32; 2], pub look: [f32; 6], /// Samples per pixel of the scenes.
    pub samples: i32 }

impl Post {
    pub fn bend(&mut self, name: &'static str, l: Option<crate::bodycam::Lens>) { match l { Some(l) => { self.bends.insert(name, l); } None => { self.bends.remove(name); } } }
    /// How much larger the middle of the picture becomes through a bent lens.
    pub fn grown(&self, name: &str) -> f32 { self.bends.get(name).map_or(1.0, |l| (l.tan / l.up).max(1.0)) }
    /// Half the angle of the lens, the tangent its picture is taken from, and the shape of the picture; without a lens the first two are nothing.
    pub fn lens_of(&self, name: &str, aspect: f32) -> [f32; 3] { self.bends.get(name).map_or([0.0, 0.0, aspect], |l| [l.up, l.tan, aspect]) }
    /// The noise that a picture out of several gets in the end: that of the sensor, the grain, and the seed.
    pub fn noise(&self, name: &str) -> [f32; 3] { let (much, seed) = self.calm.unwrap_or((1.0, 1.0)); [if self.real { much } else { 0.0 }, self.look[4].max(if self.bent(name) { 0.32 } else { 0.0 }), seed] }
    pub fn bent(&self, name: &str) -> bool { self.bends.contains_key(name) }
    /// Takes the picture as it is, for something that is drawn into another one.
    pub fn keep(&mut self, name: &str, from: Option<u32>) { let p = self.panes.get_mut(name).unwrap(); p.source = from.unwrap_or(p.scene.color); }
    pub fn picture(&self, name: &str) -> Option<u32> { self.panes.get(name).map(|p| p.source).filter(|s| *s != 0) }
    /// Blurs what does not lie at a distance from the camera. `hands`: whether one's own hands and gun blur too. `glass`: where the glass of a scope is, which shows a sharp picture. `soft`: how much everything else blurs however far away it is, as a share of the height. Returns the picture that comes out.
    pub fn focus(&mut self, stream: &mut Stream, name: &str, from: u32, (far, wide): (f32, f32), hands: bool, glass: [f32; 4], soft: f32) -> u32 {
        let (w, h, depth) = { let s = &self.panes[name].scene; (s.w, s.h, s.depth) };
        if !self.lens.iter().any(|t| t.w == w && t.h == h) { if self.lens.len() > 2 { self.lens.clear(); } self.lens.push(Target::new(w, h, gl::RGBA16F, true, false)); }
        Post::still(); let to = self.lens.iter().find(|t| t.w == w && t.h == h).unwrap();
        self.run(stream, "lens", &[("uFocus", &[far, wide * h as f32, if hands { crate::lens::HANDS } else { 0.0 }]), ("uGlass", &glass), ("uSoft", &[soft * h as f32]), ("uMany", &self.many)], &[("tScene", from), ("tDepth", depth)], Some(to)); to.color
    }
    pub fn new(programs: &mut Programs) -> Result<Post> {
        let mut passes = HashMap::new();
        for (n, f) in [("meter", include_str!("../shaders/meter.frag")), ("adapt", include_str!("../shaders/adapt.frag")), ("bright", include_str!("../shaders/bright.frag")), ("blur", include_str!("../shaders/blur.frag")), ("join", include_str!("../shaders/join.frag")), ("final", include_str!("../shaders/final.frag")), ("lens", include_str!("../shaders/lens.frag")), ("flare", include_str!("../shaders/flare.frag")), ("streak", include_str!("../shaders/streak.frag"))] {
            let p = programs.get(include_str!("../shaders/post.vert"), f, &Defines::new())?;
            passes.insert(n, (p.clone(), p.block()));
        }
        Ok(Post { calm: None, many: [0.0, 1.0], real: false, passes, panes: HashMap::new(), glares: HashMap::new(), screen: Screen::new(), none: gfx::solid([0, 0, 0, 255]), blank: gfx::volume(gl::RGBA8, gl::RGBA, [1; 3], &[0; 4], true), lens: vec![], bends: HashMap::new(), look: [0.0; 6], samples: 4 })
    }

    /// The picture a scene is drawn into. Its depth is kept for the smoke.
    pub fn pane(&mut self, name: &'static str, w: i32, h: i32) -> &Target {
        if self.panes.get(name).is_none_or(|p| p.scene.w != w || p.scene.h != h || p.scene.samples != self.samples) {
            let small = |d: i32| { let t = || Target::new((w + d - 1) / d, (h + d - 1) / d, gl::RGBA16F, true, false); [t(), t()] };
            let one = || Target::new(1, 1, gl::RGBA16F, false, false);
            self.panes.insert(name, Pane { scene: Target::scene(w, h, self.samples), mixed: None, levels: [4, 8, 16, 32].map(small).into(), meter: Target::new(64, 64, gl::RGBA16F, true, true), eye: [one(), one()], fresh: true, source: 0, bloom: 0, star: None, starry: false });
        }
        &self.panes[name].scene
    }

    /// Where the scene and the smoke come together.
    pub fn mixed(&mut self, name: &str) -> &Target { let p = self.panes.get_mut(name).unwrap(); let (w, h) = (p.scene.w, p.scene.h); p.mixed.get_or_insert_with(|| Target::new(w, h, gl::RGBA16F, true, false)) }
    pub fn mix(&self, name: &str) -> &Target { self.panes[name].mixed.as_ref().unwrap() }
    pub fn scene(&self, name: &str) -> &Target { &self.panes[name].scene }

    fn run(&self, stream: &mut Stream, pass: &str, set: &[(&str, &[f32])], textures: &[(&str, u32)], to: Option<&Target>) {
        let (p, block) = &self.passes[pass];
        let mut b = block.clone();
        for (k, v) in set { b.set(k, v); }
        let at = stream.put(&b.bytes, 256);
        unsafe {
            if let Some(t) = to { t.bind(); }
            gl::UseProgram(p.id); gl::BindBufferRange(gl::UNIFORM_BUFFER, 1, stream.id, at as isize, b.bytes.len() as isize);
            for (n, t) in textures { if let Some(u) = p.unit(n) { gl::BindTextureUnit(u as u32, *t); } }
        }
        self.screen.draw();
    }

    fn still() { unsafe { gl::Disable(gl::DEPTH_TEST); gl::Disable(gl::BLEND); gl::Disable(gl::CULL_FACE); gl::DepthMask(0); } }

    /// Works out exposure and bloom, and leaves the last pass to `finish`. `seconds` below zero: the eye is already used to the light.
    pub fn prepare(&mut self, stream: &mut Stream, name: &str, from: Option<u32>, world: &World, seconds: f32, over: &mut dyn FnMut(&mut Stream, (u32, u32, u32))) {
        Post::still();
        let mut p = self.panes.remove_entry(name).unwrap();
        let (mood, q) = (&world.mood, &mut p.1);
        q.source = from.unwrap_or(q.scene.color);
        let limits = if self.real { vec![0.16, 3.0, 1.6, 2.2] } else { let l = list(mood.get("exposure")); if l.len() < 4 { vec![0.8, 1.2, 1.0, 1.0] } else { l } };
        self.run(stream, "meter", &[], &[("tScene", q.source)], Some(&q.meter));
        unsafe { gl::GenerateTextureMipmap(q.meter.color); }
        self.run(stream, "adapt", &[("uLimits", &limits), ("uEasy", &if self.real { [0.62, 0.86] } else { [0.0; 2] }), ("uStep", &[if q.fresh { -1.0 } else { seconds }])], &[("tMeter", q.meter.color), ("tBefore", q.eye[0].color)], Some(&q.eye[1]));
        q.eye.swap(0, 1); q.fresh = false; q.bloom = self.none;
        // What shines by itself comes now that it is known how bright the picture will be: it is not to change that.
        over(stream, (q.source, q.scene.depth, q.eye[0].color)); Post::still();
        let b = &mood["bloom"];
        let g = |k: &str| b.get(k).and_then(Value::as_f64).unwrap_or(0.0) as f32;
        let most = g("add").max(g("screen")).max(g("blur"));
        if most > 0.0 && q.scene.h >= 64 {
            let (l, w, t) = (&q.levels, list(b.get("weights")), list(b.get("tints")));
            let part = |i: usize| [0, 1, 2].map(|c| w.get(i).unwrap_or(&0.2) * t.get(i * 3 + c).unwrap_or(&1.0));
            self.run(stream, "bright", &[("uBloom", &[g("from"), g("width"), 0.0, 0.0])], &[("tScene", q.source), ("tExposure", q.eye[0].color)], Some(&l[0][0]));
            for i in 0..4 {
                if i > 0 { self.run(stream, "blur", &[("uDir", &[0.0, 0.0])], &[("tFrom", l[i - 1][0].color)], Some(&l[i][0])); }
                self.run(stream, "blur", &[("uDir", &[1.0, 0.0])], &[("tFrom", l[i][0].color)], Some(&l[i][1]));
                self.run(stream, "blur", &[("uDir", &[0.0, 1.0])], &[("tFrom", l[i][1].color)], Some(&l[i][0]));
            }
            self.run(stream, "join", &[("uWide", &part(4)), ("uOwn", &part(3))], &[("tFrom", l[2][0].color), ("tWide", l[3][0].color)], Some(&l[2][1]));
            self.run(stream, "join", &[("uWide", &[1.0; 3]), ("uOwn", &part(2))], &[("tFrom", l[1][0].color), ("tWide", l[2][1].color)], Some(&l[1][1]));
            let own = [0, 1, 2].map(|c| (part(0)[c] + part(1)[c]) * most);
            self.run(stream, "join", &[("uWide", &[most; 3]), ("uOwn", &own)], &[("tFrom", l[0][0].color), ("tWide", l[1][1].color)], Some(&l[0][1]));
            q.bloom = l[0][1].color;
        }
        self.panes.insert(p.0, p.1);
    }

    /// Lets the light of lamps spread into a plus, once exposure is known. Without any, what was there for it is given back.
    pub fn stars(&mut self, stream: &mut Stream, name: &str, stars: Option<(&mut crate::stars::Stars, &[f32], f32)>) {
        let bent = self.bends.get(name).map_or([0.0; 3], |l| [l.up, l.tan, 0.0]); let mut p = self.panes.remove_entry(name).unwrap(); let q = &mut p.1; let Some((s, list, much)) = stars else { q.star = None; q.starry = false; self.panes.insert(p.0, p.1); return }; q.starry = !list.is_empty(); if !q.starry { self.panes.insert(p.0, p.1); return; }
        // Cut out at half the size; spread at a size that is enough for something so soft.
        let (w, h) = ((q.scene.w / 2).max(8), (q.scene.h / 2).max(8)); let aspect = q.scene.w as f32 / q.scene.h as f32; let low = h.min(450); let wide = ((low as f32 * aspect).round() as i32).max(8);
        if q.star.as_ref().is_none_or(|t| t[0].w != w || t[0].h != h || t[1].h != low) { let one = |w, h, mips| Target::new(w, h, gl::R11F_G11F_B10F, true, mips); q.star = Some([one(w, h, false), one(wide, low, true), one(wide, low, false)]); }
        let t = q.star.as_ref().unwrap(); t[0].bind(); unsafe { gl::ClearColor(0.0, 0.0, 0.0, 1.0); gl::Clear(gl::COLOR_BUFFER_BIT); } s.draw(stream, list, (q.source, q.scene.depth, q.eye[0].color)); Post::still();
        self.run(stream, "flare", &[("uBent", &[bent[0], bent[1], aspect, 0.0])], &[("tFrom", t[0].color)], Some(&t[1])); unsafe { gl::GenerateTextureMipmap(t[1].color); }
        self.run(stream, "streak", &[("uHow", &[much, aspect, 0.0, 0.0])], &[("tFrom", t[1].color)], Some(&t[2])); self.panes.insert(p.0, p.1);
    }

    /// Says what a flashbang does to the next pictures: who sees it since when and from where, the tick, and how strong the white and the burnt-in picture are.
    pub fn glare(&mut self, name: &'static str, of: Option<((usize, f64, bool), f64, [f32; 2])>) {
        let Some(((slot, k, pov), tick, light)) = of else { if let Some(g) = self.glares.get_mut(name) { g.light = [0.0; 2]; } return };
        let of = (slot, k.to_bits(), pov); let g = self.glares.entry(name).or_insert(Glare { of, at: tick, light, fresh: true, burnt: None });
        if g.of != of || tick < g.at { (g.of, g.at, g.fresh) = (of, tick, true); } g.light = light;
    }
    pub fn forget_glares(&mut self) { self.glares.clear(); }

    /// Draws the finished picture into whatever target and viewport are set.
    pub fn finish(&mut self, stream: &mut Stream, name: &str, world: &World, scope: f32, aspect: f32, height: f32) {
        if let Some((key, mut g)) = self.glares.remove_entry(name) {
            if g.light != [0.0; 2] {
                if g.fresh { // like the game, the first picture after the flash is the one that stays in the eyes
                    let (mut to, mut view) = (0, [0; 4]); unsafe { gl::GetIntegerv(gl::DRAW_FRAMEBUFFER_BINDING, &mut to); gl::GetIntegerv(gl::VIEWPORT, view.as_mut_ptr()); }
                    if g.burnt.as_ref().is_none_or(|b| b.w != view[2] || b.h != view[3]) { g.burnt = Some(Target::new(view[2].max(1), view[3].max(1), gl::RGBA8, true, false)); }
                    g.burnt.as_ref().unwrap().bind(); self.last(stream, name, world, (scope, aspect, height), None); g.fresh = false;
                    unsafe { gl::BindFramebuffer(gl::FRAMEBUFFER, to as u32); gl::Viewport(view[0], view[1], view[2], view[3]); }
                }
                self.last(stream, name, world, (scope, aspect, height), g.burnt.as_ref().map(|b| (b.color, g.light))); self.glares.insert(key, g); return;
            }
            self.glares.insert(key, g);
        }
        self.last(stream, name, world, (scope, aspect, height), None);
    }
    fn last(&self, stream: &mut Stream, name: &str, world: &World, (scope, aspect, height): (f32, f32, f32), glare: Option<(u32, [f32; 2])>) {
        Post::still(); let (burnt, light) = glare.unwrap_or((self.none, [0.0; 2]));
        let (p, mood) = (&self.panes[name], &world.mood);
        let t = |k: &str, d: f32| mood["tone"].get(k).and_then(Value::as_f64).map_or(d, |x| x as f32);
        let g = |k: &str| mood["bloom"].get(k).and_then(Value::as_f64).unwrap_or(0.0) as f32;
        let most = g("add").max(g("screen")).max(g("blur")).max(1e-5);
        let size = if world.lut != 0 { mood["table"].as_f64().unwrap_or(0.0) as f32 } else { 0.0 };
        // The cheap sensor of a camera on somebody's chest: harder, paler, with dark corners and noise.
        let bent = self.bends.get(name).map_or([0.0; 3], |l| [l.up, l.tan, aspect]); let mut look = self.look; if bent[0] > 0.0 { look[0] += 0.28; look[1] -= 0.24; look[2] -= 0.10; look[4] = look[4].max(0.32); if look[5] == 0.0 { look[5] = (std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0.0, |d| (d.as_millis() / 41 % 977) as f32)).max(1.0); } }
        if self.calm.is_some() { look[4] = 0.0; }
        let star = p.star.as_ref().filter(|_| p.starry).map(|t| t[2].color); self.run(stream, "final", &[("uStar", &[star.is_some() as i32 as f32]), ("uBent", &bent), ("uLook", &look[..4]), ("uMore", &look[4..]), ("uScope", &[scope, aspect, height]), ("uGlare", &light), ("uWhite", &world.white()), ("uReal", &[if self.real { self.calm.map_or(1.0, |_| 1e-6) } else { 0.0 }, aspect, self.calm.map_or_else(|| std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0.0, |d| (d.as_millis() / 41 % 977) as f32), |c| c.1), height]), ("uTable", &[size]), ("uCurveA", &[t("a", 0.15), t("b", 0.5), t("c", 0.1), t("d", 0.2)]), ("uCurveB", &[t("e", 0.02), t("f", 0.3), t("white", 4.0), t("bias", 0.0)]), ("uShare", &[g("add") / most, g("screen") / most, g("blur") / most])],
            &[("tScene", p.source), ("tBloom", p.bloom), ("tExposure", p.eye[0].color), ("tBurnt", burnt), ("tStar", star.unwrap_or(self.none)), ("tTable", if world.lut != 0 { world.lut } else { self.blank })], None);
    }
}
