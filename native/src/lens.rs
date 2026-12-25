//! The lens of the camera while a demo is watched: what is sharp, and how much the rest blurs.
use crate::lang::Says;
use crate::demo::Demo;
use crate::stage::{Cam, Stage};
use crate::world::{Camera, to_world};
use glam::Vec3;
use serde::{Deserialize, Serialize};
use std::path::Path;

/// What the lens is set to.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum On { #[default] Aim, Player, Fixed }
pub const WAYS: [(On, Says, Says); 3] = [(On::Aim, Says("Crosshair", "조준점"), Says("The focus follows whatever is in the middle of the picture.", "화면 가운데에 있는 것에 초점이 따라갑니다.")), (On::Player, Says("Player", "선수"), Says("Focuses on the player you are watching. Good for third person and the free camera.", "보고 있는 선수에게 초점을 맞춥니다. 3인칭과 자유 시점에 어울립니다.")), (On::Fixed, Says("Fixed", "직접"), Says("Keeps the focus at a set distance.", "정한 거리에 초점을 둡니다."))];

/// How far away one's own hands count, in metres: they are drawn in front of everything and have no distance of their own.
pub const HANDS: f32 = 0.5;

/// `much`: from 0 to 1. `far`: metres, for a distance of one's own. `quick`: how fast the focus follows. `hands`: whether one's own gun blurs too. `gun`: whether the focus goes to it while it is looked at.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Lens { pub on: bool, pub way: On, pub much: f32, pub far: f32, pub quick: f32, pub hands: bool, pub gun: bool }
impl Default for Lens { fn default() -> Lens { Lens { on: false, way: On::Aim, much: 0.45, far: 8.0, quick: 0.5, hands: false, gun: true } } }
const FILE: &str = "lens.json";
impl Lens {
    pub fn read(home: &Path) -> Lens { std::fs::read(home.join(FILE)).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default() }
    pub fn write(&self, home: &Path) { if let Ok(b) = serde_json::to_vec_pretty(self) { let _ = std::fs::write(home.join(FILE), b); } }

    /// How far away that is which should be sharp, in metres.
    fn wanted(&self, stage: &Stage, d: &Demo, tick: f64, slot: usize, cam: Cam, c: &Camera) -> f32 {
        if self.way == On::Fixed { return self.far; }
        if self.way == On::Player && matches!(cam, Cam::Chase | Cam::Free) { if let Some(o) = d.sample(tick, slot) { return c.eye.distance(to_world(o.x, o.y, o.z + 50.0)); } }
        let way = match (cam, stage.aim) { (Cam::Head | Cam::Body, Some(a)) => (a - c.eye).normalize_or(c.dir), _ => c.dir }; let mut far = stage.collision.as_ref().and_then(|w| w.ray(c.eye, way, 80.0)).map_or(80.0, |h| h.dist);
        for p in 0..d.players.len() {
            if p == slot && matches!(cam, Cam::Eyes | Cam::Head | Cam::Body) { continue; } let Some(o) = d.sample(tick, p).filter(|o| o.alive) else { continue };
            // Players are posts, a little wider than they are, so that the focus does not slip off them.
            let foot = to_world(o.x, o.y, o.z); let flat = Vec3::new(way.x, 0.0, way.z); let n = flat.length_squared(); if n < 1e-4 { continue; }
            let t = (foot - c.eye).dot(flat) / n; if t < 0.4 || t > far { continue; } let at = c.eye + way * t; let high = 1.9 - 0.45 * o.duck;
            if (at.x - foot.x).hypot(at.z - foot.z) < 0.42 && at.y > foot.y - 0.1 && at.y < foot.y + high { far = t; }
        }
        far.max(0.6)
    }

    /// Sets the stage's lens for the next picture. `now` is where it stands; it takes a moment to move. Returns whether it still does.
    pub fn set(&self, stage: &mut Stage, d: &Demo, tick: f64, slot: usize, cam: Cam, c: &Camera, now: &mut Option<f32>, dt: f32) -> bool {
        if !self.on || self.much <= 0.0 { stage.focus = None; *now = None; return false; }
        let want = self.wanted(stage, d, tick, slot, cam, c); let pace = 1.5 + 22.0 * self.quick * self.quick; let u = 1.0 - (-dt * pace).exp();
        let at = match *now { Some(n) if self.way != On::Fixed => (n.ln() + (want.ln() - n.ln()) * u).exp(), _ => want };
        *now = Some(at);
        // Whoever looks at their gun has it sharp, and so close to the lens everything behind it blurs more. It is worked out from the moment alone, so that it is the same whenever that is seen.
        let shown = cam == Cam::Eyes || matches!(cam, Cam::Head | Cam::Body) && stage.actors.whose != crate::actors::Arms::Third;
        let g = if self.gun && shown { stage.admires(d, slot, tick, (3.2 / pace as f64).clamp(0.15, 1.2)) } else { 0.0 };
        stage.focus = Some(((at.ln() + (HANDS.ln() - at.ln()) * g).exp(), self.much * 0.024 * (1.0 + 0.5 * g))); stage.focus_hands = self.hands; (at / want - 1.0).abs() > 0.01
    }
}
