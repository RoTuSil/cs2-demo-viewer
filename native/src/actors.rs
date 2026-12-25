//! Players, what they wear and carry, and the weapons that lie about.
use crate::action::{hands_at, Laid, actions_at, bare_muzzle, left_hand, thrown};
use crate::anim::{Bone, Rig, RigInfo, Skeleton, Xf, rest, Motion};
use crate::collide::Collision;
use crate::demo::{Demo, Item, Kill, State as Body, after, extra, flag, wrap};
use crate::gfx::{self, Block, Defines, Program, Programs, Screen, Stream, Wrap};
use crate::probes::Probes;
use crate::ragdoll::{Info, Plan, Push, Ragdoll};
use crate::recoil::{SCALE, TRACKING, punch_at};
use crate::scope::{Glass, Sight};
use crate::skins::{Coat, Skin, Skins};
use crate::store::{Attach, Later, MeshInfo, Model, ModelInfo, Ref, State, Sticker, Store, Tex};
use crate::world::{Camera, Drawing, UNIT, World, to_world};
use anyhow::{Context, Result};
use glam::{Mat4, Quat, Vec3, Vec4, vec3, vec4};
use memmap2::Mmap;
use serde::Deserialize;
use serde_json::Value;
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::path::Path;
use std::rc::{Rc, Weak};
use std::sync::Arc;
use std::time::{Duration, Instant};

/// How far the left and the right one of two guns are held out to their sides before a camera on the chest, in metres: from there both are as far from the middle.
const APART: (f32, f32) = (0.12, 0.035);
const ROWS: usize = 160; const BONES: usize = 128; // bodies and weapons per picture, bones per body
/// Attachment points use the game's axes, converted models have theirs turned: this turns them back.
const AXES: Mat4 = Mat4::from_cols(vec4(0.0, 1.0, 0.0, 0.0), vec4(0.0, 0.0, 1.0, 0.0), vec4(1.0, 0.0, 0.0, 0.0), Vec4::W);
// Ways to fall and to flinch, by the part of the body that was hit (numbered as in the game).
const DEATHS: [&[&str]; 9] = [&["death_chest_a", "death_chest_b"], &["death_chest_a", "death_chest_b"], &["death_chest_a", "death_chest_b"], &["death_gut_a", "death_gut_b"], &["death_rshoulder"], &["death_rshoulder"], &["death_rknee_a", "death_rknee_b"], &["death_rknee_a", "death_rknee_b"], &["death_chest_a", "death_chest_b"]];
const FLINCH: [&str; 9] = ["chest", "head", "chest", "stomach", "arm_left", "arm_right", "leg_left", "leg_right", "head"];
const STRUCK: [&str; 9] = ["spine_2", "head_0", "spine_2", "pelvis", "arm_upper_l", "arm_upper_r", "leg_upper_l", "leg_upper_r", "head_0"];
const TEAM: [[f32; 3]; 2] = [[0.745, 0.366, 0.048], [0.105, 0.328, 0.672]]; // linear colours of T and CT

/// Clips that all weapons of a kind share.
fn common(hold: &str, k: &str) -> Option<&'static str> {
    Some(match (hold, k) {
        ("grenade", "draw") => "draw_grenade", ("grenade", "pin") => "pullpin_grenade", ("grenade", "throw") => "throw_overhand_grenade", ("grenade", "throw_low") => "throw_underhand_grenade", ("c4", "draw") => "draw_c4", ("c4", "plant") => "planting",
        ("knife", "hit" | "miss") => "swing_knife", ("knife", "hit2" | "miss2") => "swing2_knife", ("knife", "stab_hit" | "stab_miss") => "stab_knife", ("knife", "back") => "back_knife", ("knife", "stab_back") => "stab_back_knife", _ => return None,
    })
}
/// The clip for something the hands do, standing or crouched.
fn clip_of(sk: &Skeleton, hold: &str, own: &str, low: bool, k: &str) -> String {
    let c = common(hold, k);
    let n = c.map_or_else(|| format!("{own}/{k}"), Into::into);
    if !low { return n; }
    let d = match n.as_str() {
        "planting" => "planting_crouch".to_string(), "throw_overhand_grenade" => "crouch_throw_far_grenade".into(), "throw_underhand_grenade" => "crouch_throw_near_grenade".into(),
        _ if c.is_some() => match n.rsplit_once('_') { Some((a, b @ ("knife" | "grenade" | "c4"))) => format!("{a}_crouch_{b}"), _ => n.clone() }, _ => format!("{n}_crouch"),
    };
    if sk.clips.contains_key(&d) { d } else { n }
}

// ---- things that can be drawn --------------------------------------------------------------

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Kind { Rigid, Skinned, Parts }

/// Where one copy is: a row of bones or a matrix, the colour of its team, and the light around it.
#[repr(C)]
#[derive(Clone, Copy)]
struct Copy1 { row: f32, damp: [f32; 3], mark: [f32; 4], matrix: Mat4 }

struct Stick { list: Vec<Vec<f32>>, places: Vec<[f32; 4]>, infos: Vec<Rc<Later<Sticker>>>, pictures: RefCell<Option<(Vec<Option<Tex>>, Option<Tex>)>>, ready: Cell<bool> }

/// One mesh with one material, and all its copies in this picture.
struct Piece { geo: Rc<crate::store::Geometry>, kind: Kind, view: bool, two: bool, tex: [Option<Tex>; 4], coat: Option<Coat>, skin: RefCell<(Option<Rc<Skin>>, State)>, stick: Option<Rc<Stick>>, digits: Option<[f32; 6]>, list: RefCell<Vec<Copy1>>, /// Copies that only cast a shadow: the body the camera looks out of.
    dark: RefCell<Vec<Copy1>>, depth: RefCell<[Option<(u32, Rc<Program>)>; 2]>, made: RefCell<Option<(u32, Rc<Program>, Block)>>, /// Of a bare arm: the bones of both forearms that only turn about them, where the elbows are at rest, and the ways to the wrists.
    wrung: [f32; 24] }

/// A body and gloves as they fit each other: whether the arm ends in the glove, and the meshes that had to be changed.
type Pair = (bool, [Vec<Option<Rc<crate::store::Geometry>>>; 2]);
struct Twist { i: usize, other: usize, up: usize, w: f32, rest: Quat, before: Mat4, after: Mat4 }
struct Fit { src: Vec<usize>, k: Vec<Mat4>, still: Mat4, hang: Option<usize>, silencer: Option<usize>, muzzle: Option<usize>, left: Option<usize>, far: Option<usize>, spare: Vec<usize> }

const DEPTH: &str = include_str!("../shaders/depth.frag");
/// What is to be seen of a picture that holds nothing but depth: bodies or hands from the sun, or everything through the camera.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Dark { Bodies, Hands, Eyes }

/// Half the width of the flash at a muzzle, in metres. The game's own is a handful of flames of one to three centimetres with short streaks; only large calibres have more.
pub fn flash_size(eq: i32, quiet: bool) -> f32 { if quiet { return 0.02; } match eq { 309 | 310 | 311 => 0.10, 4 | 10 | 201..=204 => 0.085, 300.. => 0.07, 101..=199 => 0.055, _ => 0.05 } }

/// Pieces that go together: a body, a pair of gloves, a weapon.
pub struct Set { pieces: Vec<Piece>, src: Vec<usize>, k: Vec<Mat4>, twists: Vec<Twist>, root: Mat4, model: Option<Rc<Model>>, fits: RefCell<HashMap<*const Skeleton, Rc<Fit>>>, used: Cell<u64>, settled: Cell<bool>, pub hold: String, pub clips: String, pub view_clips: String, body: &'static str, knife: bool }
impl Set {
    fn new(pieces: Vec<Piece>) -> Set { Set { pieces, src: vec![], k: vec![], twists: vec![], root: Mat4::IDENTITY, model: None, fits: Default::default(), used: Cell::new(0), settled: Cell::new(false), hold: String::new(), clips: String::new(), view_clips: String::new(), body: "", knife: false } }
    fn attach(&self) -> Option<&Attach> { self.model.as_ref()?.info.attach.as_ref() }
}

#[derive(Deserialize)]
struct ViewInfo { #[serde(flatten)] rig: RigInfo, parts: HashMap<String, RigInfo> }
#[derive(Deserialize)]
struct Pack { #[serde(flatten)] rig: RigInfo, parts: HashMap<String, RigInfo>, view: ViewInfo, ragdoll: Option<Info>, agents: HashMap<String, ModelInfo>, weapons: HashMap<String, ModelInfo>, textures: Vec<Value> }

/// How a player has been moving, carried on from picture to picture.
#[derive(Clone, Debug)]
pub struct Stride { tick: f64, pub phase: f32, /// How often the weapon has swung up and down.
    pub swing: f32, pub speed: f32, angle: f32, air: f32, up: bool, jump_at: f64, land_at: f64, turn: f32, yaw: f32, height: f32, climb: f32, climbing: f32, ladder: bool, low: f32, pub step: bool, pub landed: bool, pub left: bool, pub at: [f32; 3], pub team: u8 }
impl Default for Stride { fn default() -> Stride { Stride { tick: 0.0, phase: 0.0, swing: 0.0, speed: 0.0, angle: 0.0, air: 0.0, up: false, jump_at: -1e9, land_at: -1e9, turn: 0.0, yaw: 0.0, height: 0.0, climb: 0.0, climbing: 0.0, ladder: false, low: 0.0, step: false, landed: false, left: false, at: [0.0; 3], team: 0 } } }

struct Fall { body: Ragdoll, local: Vec<Xf>, used: u64 }
pub struct Seen { pub slot: usize, pub team: u8, pub dead: bool, pub at: Vec3 }
struct Outfit { key: String, model: Rc<Model>, gloves: Option<Rc<Model>>, paint: Option<Coat> }
#[derive(Clone, Copy)]
struct Flash { at: Vec4, turn: f32, glare: f32 }
/// Something a demo shows and that has to be there before it plays.
enum Want { Weapon(i32, Option<Item>, u8), Look(f64, usize, u8) }

/// What hands do for a camera on the head or the chest: only knives, grenades and the bomb move as in the first person, or everything does, or nothing.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, serde::Serialize, serde::Deserialize)]
pub enum Arms { #[default] Some, First, Third }

pub struct Actors {
    pack: Pack, bin: Arc<Mmap>, pictures: Arc<Mmap>, shared: RefCell<HashMap<usize, Weak<crate::store::Slot>>>, own: RefCell<HashMap<String, Rc<Model>>>, pub store: Store, pub skins: Skins,
    rig: Rig, hands: Rig, camera_bone: Option<usize>, arms: HashMap<String, Option<Rc<RefCell<Rig>>>>, plan: Option<Rc<Plan>>, falls: HashMap<(usize, i64), Fall>,
    sets: HashMap<String, Rc<Set>>, fits: HashMap<(String, String), Option<Rc<Pair>>>, pub state: Vec<Option<Stride>>, stamp: u64, row: usize, rows_sent: usize, data: Vec<f32>, bones: u32, vao: u32, volume: i32, muzzle: Option<Vec3>, low: bool, left: bool,
    pub muzzles: HashMap<usize, Vec3>, pub tip: Option<Vec3>, pub seen: Vec<Seen>, flash: Option<Flash>, flash_with: (Rc<Program>, Block), screen: Screen, pub flash_picture: Option<Tex>, ghost: Rc<Program>, only_dark: bool, /// What is put in place now belongs to the body one looks out of and is drawn in front of the map, like the hands of the first person.
    front: bool, headless: bool, /// Whose head the camera sits in while the whole body is to be seen, and where that head is and how it is turned.
    pub within: Option<usize>, /// Whether that camera is worn on the chest, and whether hands are held up before it.
    pub gun: Mat4, /// Whose movements the hands show to a camera on the body, and where the arms of the first person were put just now: seen from there, how much of them it is, and how far they turn with the camera.
    pub whose: Arms, /// How much hands with something light do of what the body does.
    pub loose: f32, borrowed: Option<(Xf, f32, f32, Option<([crate::carry::Way; 2], f32)>)>, pub worn: bool, pub lifts: bool, /// How much stronger than in the game a shot throws their hands.
    pub kick: f32, /// The same for the gun and the arms of that body.
    pub push: f32, /// How far the gun of that body is up at its eye.
    pub aimed: f32, /// How far shots lift the muzzle on top of that.
    pub flip: f32, /// The same for everybody who is seen from outside; one is as in the game.
    pub third: f32, /// The glass of the scope that this player looks through.
    pub glass: Option<Glass>, /// Whose bodies are asked for, and how far each of their bones has gone from where it is at rest.
    pub marked: Option<usize>, pub hold: Option<crate::marks::Hold>, pub wanted: Vec<usize>, pub bodies: HashMap<usize, Vec<Mat4>>, mirrored: bool, /// How wet whatever is placed next is, and all players, by slot.
    wet: [f32; 3], /// What the meter of a Zeus shows.
    meter: [f32; 2], pub damp: Vec<crate::weather::Soak>, white: u32, black: u32, flat: u32, spare: Instant, pub waiting: bool, pub eyes: Option<usize>, pub drawn: usize, later: Option<(String, Rc<Vec<Want>>)>,
}

const VERTEX: &str = include_str!("../shaders/actor.vert");
const FRAGMENT: &str = include_str!("../shaders/actor.frag");

/// Where on a body at rest a camera is worn, in metres: at the collar, high enough to look over the gun.
const CHEST: Vec3 = vec3(0.12, 1.76, 0.09);
/// For `--grips`: how the bodies' clips move the gun in the hands.
pub fn grips(home: &Path) -> Result<()> { let dir = home.join("cache/models"); let pack: Pack = serde_json::from_slice(&std::fs::read(dir.join("models.json"))?)?; let bin = Arc::new(unsafe { Mmap::map(&std::fs::File::open(dir.join("models.bin"))?)? }); if std::env::args().any(|a| a == "parts") {
        // How far guns move by themselves in the clips of their parts, on top of what the hand does.
        let mut l: Vec<_> = pack.parts.iter().collect(); l.sort_by(|a, b| a.0.cmp(b.0)); for (k, i) in l { let sk = Skeleton::new(i.clone(), bin.clone()); let far: Vec<String> = sk.strays("weapon").into_iter().chain(sk.strays("weapon_offset").into_iter().map(|x| (format!("{} (offset)", x.0), x.1, x.2))).into_iter().filter(|x| x.1 > 0.3 || x.2 > 1.0).map(|x| format!("{} {:.0} cm {:.0} deg", x.0, x.1, x.2)).collect(); if !far.is_empty() { println!("{k}: {}", far.join(", ")); } } return Ok(());
    }
    let sk = Skeleton::new(pack.rig, bin); if std::env::args().any(|a| a == "course") { Rig::course(sk, &std::env::args().skip_while(|a| a != "course").skip(1).collect::<Vec<_>>()); } else if std::env::args().any(|a| a == "fire") { Rig::check(sk); } else { sk.grips(); } Ok(()) }
fn no_scale(m: Mat4) -> [f32; 12] { let (a, b, c) = (m.row(0), m.row(1), m.row(2)); [a.x, a.y, a.z, a.w, b.x, b.y, b.z, b.w, c.x, c.y, c.z, c.w] }

/// Helper bones turn with a share of another bone's twist, as the models' own rules say: the end of the forearm follows the hand,
/// the top of the upper arm and thigh stays behind. Without them the skin at the wrist would wring.
fn twist_rules(bones: &[Bone], sk: &Skeleton, k: &[Mat4], g: &[Mat4]) -> Vec<Twist> {
    let find = |l: &[Bone], n: &str| l.iter().position(|b| b.name.eq_ignore_ascii_case(n));
    bones.iter().enumerate().filter_map(|(i, b)| {
        let n = b.name.to_lowercase();
        let (stem, one) = n.strip_suffix("_twist1").map(|s| (s, true)).or_else(|| n.strip_suffix("_twist").map(|s| (s, false)))?;
        let side = stem.rsplit('_').next()?;
        let (from, w) = match &stem[..stem.len() - side.len()] { "arm_lower_" => (format!("hand_{side}"), if one { 1.0 } else { 0.5 }), "arm_upper_" | "leg_upper_" => (stem.to_string(), if one { -0.5 } else { -1.0 }), "head_" if !one => (stem.to_string(), 0.5), _ => return None };
        let (mine, other) = (find(bones, &from)?, find(&sk.bones, &from)?);
        let up = usize::try_from(sk.bones[other].parent).ok()?;
        if !bones.get(usize::try_from(bones[mine].parent).ok()?)?.name.eq_ignore_ascii_case(&sk.bones[up].name) { return None; }
        let before = k[i] * g[i];
        Some(Twist { i, other, up, w, rest: Quat::from_array(bones[mine].r), before, after: before.inverse() * k[i] })
    }).collect()
}

/// The game's pitch, yaw and roll as a turn in our axes.
fn angles(p: f32, y: f32, r: f32) -> Quat {
    let ((sp, cp), (sy, cy), (sr, cr)) = ((p.to_radians() / 2.0).sin_cos(), (y.to_radians() / 2.0).sin_cos(), (r.to_radians() / 2.0).sin_cos());
    Quat::from_xyzw(cr * sp * cy + sr * cp * sy, cr * cp * sy - sr * sp * cy, sr * cp * cy - cr * sp * sy, cr * cp * cy + sr * sp * sy)
}
fn coat(i: &Item) -> Coat { Coat { kit: i.kit, seed: i.seed, wear: i.wear } }

impl Actors {
    pub fn load(home: &Path, store: Store, programs: &mut Programs) -> Result<Actors> {
        let dir = home.join("cache/models");
        let map = |n: &str| -> Result<Arc<Mmap>> { Ok(Arc::new(unsafe { Mmap::map(&std::fs::File::open(dir.join(n)).context(tr!("There are no model files", "모델 파일이 없습니다"))?)? })) };
        let (bin, pictures) = (map("models.bin")?, map("textures.bin")?);
        let mut pack: Pack = serde_json::from_slice(&std::fs::read(dir.join("models.json"))?).context("models.json")?;
        let empty = || RigInfo::empty();
        let (body, hands) = (Skeleton::new(std::mem::replace(&mut pack.rig, empty()), bin.clone()), Skeleton::new(std::mem::replace(&mut pack.view.rig, empty()), bin.clone()));
        let bones = gfx::create(gl::TEXTURE_2D);
        let mut vao = 0;
        unsafe {
            gl::TextureStorage2D(bones, 1, gl::RGBA32F, (BONES * 3) as i32, ROWS as i32);
            gl::CreateVertexArrays(1, &mut vao);
            for (at, n, kind, norm, offset, from) in [(0, 3, gl::FLOAT, 0, 0, 0), (1, 4, gl::BYTE, 1, 12, 0), (2, 4, gl::BYTE, 1, 16, 0), (3, 2, gl::FLOAT, 0, 20, 0), (15, 2, gl::FLOAT, 0, 28, 0), (4, 4, gl::UNSIGNED_BYTE, 0, 28, 0), (5, 4, gl::UNSIGNED_BYTE, 1, 32, 0), (6, 1, gl::UNSIGNED_BYTE, 0, 19, 0),
                (14, 1, gl::FLOAT, 0, 0, 1), (7, 3, gl::FLOAT, 0, 4, 1), (13, 4, gl::FLOAT, 0, 16, 1), (9, 4, gl::FLOAT, 0, 32, 1), (10, 4, gl::FLOAT, 0, 48, 1), (11, 4, gl::FLOAT, 0, 64, 1), (12, 4, gl::FLOAT, 0, 80, 1)] {
                gl::EnableVertexArrayAttrib(vao, at); gl::VertexArrayAttribFormat(vao, at, n, kind, norm, offset); gl::VertexArrayAttribBinding(vao, at, from);
            }
            gl::VertexArrayBindingDivisor(vao, 1, 1);
        }
        gfx::reading(bones, false, false, Wrap::Clamp, 0.0);
        let flash = programs.get(include_str!("../shaders/flash.vert"), include_str!("../shaders/flash.frag"), &Defines::new())?;
        let ghost = programs.get(VERTEX, include_str!("../shaders/xray.frag"), &Defines::from([("SKINNED".into(), 1)]))?;
        Ok(Actors {
            plan: pack.ragdoll.take().map(|i| Plan::new(i, &body.bones)), camera_bone: hands.bones.iter().position(|b| b.name == "camera"), rig: Rig::new(body), hands: Rig::new(hands).glued(), skins: Skins::new(programs)?, store, pack, bin, pictures, shared: Default::default(), own: Default::default(), arms: HashMap::new(), falls: HashMap::new(),
            fits: Default::default(), only_dark: false, front: false, headless: false, within: None, third: 1.0, gun: Mat4::IDENTITY, whose: Arms::Some, loose: 1.0, borrowed: None, worn: false, lifts: std::env::var_os("LOW").is_none(), kick: 1.0, push: 0.0, aimed: 0.0, flip: 0.0, glass: None, marked: None, hold: None, wanted: vec![], bodies: HashMap::new(), mirrored: false, wet: [0.0; 3], meter: [0.9, 1.0], damp: vec![], sets: HashMap::new(), state: vec![], stamp: 1, row: 0, rows_sent: 0, data: vec![0.0; BONES * 12 * ROWS], bones, vao, volume: -1, muzzle: None, low: false, left: false, muzzles: HashMap::new(), tip: None, seen: vec![], flash: None, flash_with: (flash.clone(), flash.block()), screen: Screen::new(), flash_picture: None, ghost,
            white: gfx::solid([255; 4]), black: gfx::solid([0, 0, 0, 255]), flat: gfx::solid([128, 128, 160, 255]), spare: Instant::now(), waiting: false, eyes: None, drawn: 0, later: None,
        })
    }

    // ---- models and sets -------------------------------------------------------------------

    fn packed(&self, n: usize) -> Tex {
        if let Some(t) = self.shared.borrow().get(&n).and_then(Weak::upgrade) { return t; }
        let t = self.store.packed(&self.pictures, &self.pack.textures[n]);
        self.shared.borrow_mut().insert(n, Rc::downgrade(&t));
        t
    }

    /// Agents and weapons that every demo needs, from the shared pack.
    fn common(&self, agent: bool, key: &str) -> Option<Rc<Model>> {
        let name = format!("{}{key}", if agent { "a" } else { "" });
        if let Some(m) = self.own.borrow().get(&name) { return Some(m.clone()); }
        let info = if agent { &self.pack.agents } else { &self.pack.weapons }.get(key)?;
        let read = |l: &[MeshInfo]| l.iter().filter_map(|m| self.store.geometry(m, &self.bin).ok()).collect::<Vec<_>>();
        let m = Rc::new(Model { key: key.into(), meshes: read(&info.meshes), view: read(&info.view), info: info.clone() });
        self.own.borrow_mut().insert(name, m.clone());
        Some(m)
    }

    fn piece(&self, geo: &Rc<crate::store::Geometry>, kind: Kind, view: bool) -> Piece {
        let tex = ["color", "normal", "ao", "metal"].map(|k| match geo.info.mat.tex.get(k)? { Some(Ref::Number(n)) if *n >= 0 => Some(self.packed(*n as usize)), Some(Ref::Name { name, srgb }) => Some(self.store.texture(name, *srgb, 1024)), _ => None });
        let on = |v: &Value| v.as_bool().unwrap_or(v.as_f64().is_some_and(|x| x != 0.0));
        Piece { two: on(&geo.info.mat.two), geo: geo.clone(), kind, view, tex, coat: None, skin: Default::default(), stick: None, digits: None, list: Default::default(), dark: Default::default(), depth: Default::default(), made: Default::default(), wrung: [-9.0; 24] }
    }

    fn set(&mut self, key: String, make: impl FnOnce(&Actors) -> Set) -> Rc<Set> {
        let s = if let Some(s) = self.sets.get(&key) { s.clone() } else { let s = Rc::new(make(self)); self.sets.insert(key, s.clone()); s };
        s.used.set(self.stamp);
        if !s.settled.get() { self.tend(&s); }
        s
    }

    /// Paint and stickers come later than the model they belong to.
    fn tend(&mut self, s: &Set) {
        let mut open = false;
        for p in &s.pieces {
            if let Some(c) = &p.coat { if p.skin.borrow().1 == State::Waiting { let r = self.skins.get(&self.store, c, &p.geo.info.mat.name); open |= r.1 == State::Waiting; *p.skin.borrow_mut() = r; } }
            let Some(k) = &p.stick else { continue };
            if k.ready.get() { continue; }
            if k.infos.iter().any(|i| i.state.get() == State::Waiting) { open = true; continue; }
            let mut l = k.pictures.borrow_mut();
            let l = l.get_or_insert_with(|| (k.infos.iter().map(|i| i.value.get().map(|x| self.store.texture(&x.color, true, 512))).collect(), k.infos.iter().find_map(|i| i.value.get()?.scratches.as_ref()).map(|n| self.store.texture(n, false, 512))));
            if l.0.iter().flatten().chain(&l.1).all(|t| t.settled()) { k.ready.set(true); } else { open = true; }
        }
        s.settled.set(!open);
    }

    /// Meshes that follow a skeleton. `bind` is for skeletons that rest in another pose than the model.
    fn body(&mut self, key: String, model: &Rc<Model>, name: &str, view: bool, bind: bool, paint: Option<&Coat>, fitted: Option<(&Pair, usize)>) -> Rc<Set> {
        let paint = paint.filter(|p| p.kit != 0);
        let key = paint.map_or(key.clone(), |p| format!("{key}|{}.{}.{}", p.kit, p.seed, p.wear));
        self.set(key, |a| {
            let (bones, sk) = (&model.info.bones, if view { &a.hands.sk } else { &a.rig.sk });
            let (g, mut src, mut from, mut k) = (rest(bones), Vec::<usize>::new(), Vec::<usize>::new(), Vec::<Mat4>::new());
            for (i, b) in bones.iter().enumerate() {
                // Bones the clips do not know (twist and cloth helpers) ride on the nearest ancestor that is animated.
                let (own, up) = (sk.bones.iter().position(|x| x.name == b.name), usize::try_from(b.parent).ok());
                src.push(own.or(up.map(|u| src[u])).unwrap_or(0)); from.push(if own.is_some() || up.is_none() { i } else { from[up.unwrap()] });
                k.push(if bind { g[from[i]].inverse() } else { sk.back[src[i]] * g[i] * b.inv.map_or_else(|| g[i].inverse(), |m| Mat4::from_cols_array(&m)) });
            }
            let find = |n: String| bones.iter().position(|b| b.name.eq_ignore_ascii_case(&n)).map_or(-9.0, |i| i as f32); let mut wrung = [-9.0f32; 24]; let still = |i: f32| bones[i as usize].inv.map_or(g[i as usize], |m| Mat4::from_cols_array(&m).inverse()).w_axis.truncate();
            if !view { for (s, side) in ["L", "R"].iter().enumerate() {
                let l = ["", "_TWIST", "_TWIST1"].map(|end| find(format!("arm_lower_{side}{end}"))); let hand = find(format!("hand_{side}")); if hand < 0.0 || l.iter().any(|i| *i < 0.0) { continue; }
                let (a, b) = (still(l[0]), still(hand)); let long = a.distance(b).max(1e-3); wrung[s * 4..s * 4 + 3].copy_from_slice(&l); wrung[8 + s * 4..12 + s * 4].copy_from_slice(&a.extend(1.0 / long).to_array()); wrung[16 + s * 4..20 + s * 4].copy_from_slice(&((b - a) / long).extend(0.0).to_array());
            } }
            let pieces = model.meshes.iter().chain(&model.view).filter(|m| m.info.name.starts_with(name)).enumerate().map(|(i, m)| { let m = fitted.and_then(|(f, which)| f.1[which][i].as_ref()).unwrap_or(m); let mut p = a.piece(m, Kind::Skinned, view); if fitted.map_or(m.info.mat.name.starts_with("bare_arm"), |(f, which)| f.0 && which == 0) { p.wrung = wrung; } if fitted.is_some_and(|(f, which)| f.0 && which == 1) { p.two = true; } if m.info.mat.name.starts_with("glove") { p.coat = paint.cloned(); } p }).collect(); // not the bare arm that comes with some gloves
            Set { twists: twist_rules(bones, sk, &k, &g), src, k, ..Set::new(pieces) }
        })
    }

    /// The weapon as this item looks: which body, which knife, which paint.
    pub fn weapon(&mut self, eq: i32, item: Option<&Item>, view: bool, team: u8) -> Option<Rc<Set>> {
        let base = if eq == 405 && team == 2 { 1405 } else { eq };
        let special = eq == 405 && item.is_some_and(|i| ![0, 42, 59].contains(&i.def));
        let mut model = self.common(false, &base.to_string())?;
        let (hold, mut name) = (model.info.hold.clone().unwrap_or_default(), base.to_string());
        let (mut clips, mut view_clips, mut waiting) = (model.info.clips.clone().unwrap_or_default(), name.clone(), special);
        if let (true, Some(m)) = (special, item.and_then(|i| self.store.model(&format!("def-{}", i.def)))) {
            name = m.key.clone(); waiting = false;
            if let Some(k) = m.key.split('/').rev().nth(1).filter(|k| k.starts_with("knife_")) { clips = k.into(); }
            if self.hands.sk.clips.contains_key(&format!("{clips}/idle")) { view_clips = clips.clone(); }
            model = m;
        }
        // The paint of a special knife waits for its model; it does not fit the default one.
        let kit = item.filter(|i| i.kit != 0 && !waiting);
        let legacy = match (item.map_or(0, |i| i.mesh), kit) { (0, Some(k)) => self.skins.legacy(&self.store, k.kit), (m, _) => m == 2 };
        let has = |n: &str| model.meshes.iter().any(|m| m.info.name == n);
        let body = if legacy { if has("body_legacy") { "body_legacy" } else { "" } } else if has("body_hd") { "body_hd" } else { "" };
        let stuck = item.filter(|i| !i.stickers.is_empty() && !waiting && model.info.attach.as_ref().is_some_and(|a| !a.stickers.is_empty()));
        let key = format!("{}|{name}|{body}|{}|{}", if view { 'v' } else { 'w' }, kit.map_or(String::new(), |k| format!("{}.{}.{}", k.kit, k.seed, k.wear)), stuck.map_or(String::new(), |i| format!("{:?}", i.stickers)));
        Some(self.set(key, |a| {
            let stick = stuck.map(|i| { let at = &model.info.attach.as_ref().unwrap().stickers; let list: Vec<Vec<f32>> = i.stickers.iter().take(5).cloned().collect(); Rc::new(Stick { places: at.get(body).or(at.values().next()).cloned().unwrap_or_default(), infos: list.iter().map(|s| a.store.sticker(s.first().map_or(0, |x| *x as i32))).collect(), list, pictures: Default::default(), ready: Cell::new(false) }) });
            let pieces = model.meshes.iter().filter(|m| body.is_empty() || m.info.name == body || !matches!(m.info.name.as_str(), "body_hd" | "body_legacy")).map(|m| {
                let mut p = a.piece(m, Kind::Parts, view);
                p.coat = kit.map(coat); if m.info.uv2.as_f64().is_some_and(|x| x != 0.0) || m.info.uv2 == Value::Bool(true) { p.stick = stick.clone(); }
                p
            }).collect();
            Set { root: model.info.root.map_or(Mat4::IDENTITY, |m| Mat4::from_cols_array(&m)), model: Some(model.clone()), hold, clips, view_clips, body, knife: eq == 405, ..Set::new(pieces) }
        }))
    }

    /// Brings a gun that has just been put into a row of bones up to the eye, and the arms with it. Returns where it hangs now.
    #[allow(clippy::too_many_arguments)]
    fn bring(&mut self, row: usize, hang: Mat4, s: &Sight, glass: (Vec3, f32), root: Mat4, g: &mut [Xf], sk: &Skeleton, dot: bool) -> Mat4 {
        let (to, seen) = s.raise(hang, glass, dot); self.glass = Some(seen); self.shift(row, to * hang.inverse(), root, g, sk); to
    }
    /// Moves a gun that has just been put into a row of bones, and the arms with it.
    fn shift(&mut self, row: usize, by: Mat4, root: Mat4, g: &mut [Xf], sk: &Skeleton) {
        for m in self.data[row * BONES * 12..(row + 1) * BONES * 12].chunks_mut(12).filter(|m| m.iter().any(|x| *x != 0.0)) { let old = Mat4::from_cols_array(&[m[0], m[4], m[8], 0.0, m[1], m[5], m[9], 0.0, m[2], m[6], m[10], 0.0, m[3], m[7], m[11], 1.0]); m.copy_from_slice(&no_scale(by * old)); }
        self.muzzle = self.muzzle.map(|p| by.transform_point3(p));
        let (_, q, t) = (root.inverse() * by * root).to_scale_rotation_translation(); sk.carry(g, Xf { q, t });
    }

    /// The same for one of two guns and the arm that holds it. `bones`: which parts of the row belong to that gun.
    fn shift_one(&mut self, row: usize, by: Mat4, root: Mat4, g: &mut [Xf], sk: &Skeleton, left: bool, bones: &[usize]) {
        for i in bones { let at = (row * BONES + i) * 12; let m = &mut self.data[at..at + 12]; if m.iter().all(|x| *x == 0.0) { continue; } let old = Mat4::from_cols_array(&[m[0], m[4], m[8], 0.0, m[1], m[5], m[9], 0.0, m[2], m[6], m[10], 0.0, m[3], m[7], m[11], 1.0]); m.copy_from_slice(&no_scale(by * old)); }
        if self.left == left { self.muzzle = self.muzzle.map(|p| by.transform_point3(p)); }
        let (_, q, t) = (root.inverse() * by * root).to_scale_rotation_translation(); if let Some(a) = sk.arms.get(!left as usize) { sk.carry_by(g, Xf { q, t }, &[*a]); }
    }

    /// Kill counter and charm, hung on a weapon that has just been placed at `matrix`.
    fn extras(&mut self, set: &Set, item: Option<&Item>, matrix: Mat4, view: bool) {
        let (Some(a), Some(item), v) = (set.attach().cloned(), item, if view { 'v' } else { 'w' }) else { return };
        if let (Some(st), Some(spot)) = (item.st, a.counter.get(set.body).or(a.counter.values().next())) {
            if let Some(m) = self.store.model(if set.knife { "counter-knife" } else { "counter" }) {
                let s = self.set(format!("{v}|st|{}|{st}", set.knife), |a| {
                    let digits = format!("{:>6}", st.min(999999));
                    Set::new(m.meshes.iter().map(|x| { let mut p = a.piece(x, Kind::Rigid, view); if x.info.mat.name.contains("display") { let mut d = digits.bytes().map(|c| if c == b' ' { 0.0 } else { (c - b'0') as f32 + 1.0 }); p.digits = Some(std::array::from_fn(|_| d.next().unwrap_or(0.0))); } p }).collect())
                });
                self.place(&s, matrix * Mat4::from_cols_array(spot) * AXES);
            }
        }
        if let (Some(id), Some(hook)) = (item.charm.first(), a.charm) {
            let Some(m) = self.store.model(&format!("charm-{id}")) else { return };
            // The ring stays on the weapon; the charm itself always hangs straight down. The player's place for it counts
            // from the weapon's origin; without one it hangs where the model says.
            let at = |i: usize| item.charm.get(i).copied().unwrap_or(0.0);
            let own = to_world(at(1), at(2), at(3));
            let p = matrix.transform_point3(if own != Vec3::ZERO { own } else { Mat4::from_cols_array(&hook).w_axis.truncate() });
            let s = self.set(format!("{v}|ch|{}", m.key), |a| Set::new(m.meshes.iter().map(|x| a.piece(x, Kind::Rigid, view)).collect()));
            self.place(&s, Mat4::from_translation(p) * Mat4::from_rotation_y(matrix.z_axis.x.atan2(matrix.z_axis.z)));
        }
    }

    // ---- placing ---------------------------------------------------------------------------

    fn put(&self, p: &Piece, row: usize, matrix: Mat4, mark: [f32; 3]) { if self.only_dark { &p.dark } else { &p.list }.borrow_mut().push(Copy1 { row: row as f32, damp: if p.geo.info.mat.name.ends_with("chargemeter") { [self.meter[0], self.meter[1], 0.0] } else { self.wet }, mark: [mark[0], mark[1], mark[2], (self.volume + 1) as f32 + if self.front { 512.0 } else { 0.0 }], matrix }); }
    fn place(&self, set: &Set, matrix: Mat4) { for p in &set.pieces { self.put(p, 0, matrix, [0.0; 3]); } }

    /// An empty case, in metres.
    pub fn shell(&mut self, probes: &Probes, name: &str, at: Vec3, turn: f32, tumble: f32) {
        let Some(m) = self.store.model(&format!("shell-{name}")) else { return };
        self.volume = probes.at(at + vec3(0.0, 0.05, 0.0));
        let s = self.set(format!("w|shell|{name}"), |a| Set::new(m.meshes.iter().map(|q| a.piece(q, Kind::Rigid, false)).collect()));
        self.place(&s, Mat4::from_translation(at) * Mat4::from_rotation_x(tumble) * Mat4::from_rotation_y(turn) * Mat4::from_rotation_z(tumble * 0.6));
    }
    /// Asks for a model ahead of time.
    pub fn warm(&self, key: &str) { self.store.model(key); }

    /// Lays a loose weapon model (dropped bomb, grenade in flight) at a game position.
    pub fn drop(&mut self, probes: &Probes, eq: i32, p: [f32; 3], spin: f32) {
        self.volume = probes.at(to_world(p[0], p[1], p[2]) + vec3(0.0, 0.1, 0.0));
        let Some(w) = self.weapon(eq, None, false, 0) else { return };
        self.arm(&w, Mat4::from_translation(to_world(p[0], p[1], p[2])) * Mat4::from_rotation_x(spin) * Mat4::from_rotation_y(spin * 0.7), None, None, false);
    }

    /// Weapons nobody holds, tumbling and lying as they did in the match.
    pub fn lying(&mut self, probes: &Probes, demo: &Demo, tick: f64) {
        let from = demo.round_at(tick).map_or(0.0, |r| r.k);
        for (n, l) in demo.lying.iter().enumerate() {
            if l.k > tick { break; }
            if l.end <= tick || l.k < from - demo.rate * 200.0 || l.path.is_empty() { continue; }
            let (j, eq) = (after(&l.path, tick).saturating_sub(1), demo.eq(l.w));
            if eq == 0 { continue; }
            let (a, b) = (&l.path[j], l.path.get(j + 1).filter(|b| b.k - l.path[j].k <= 8.0));
            let u = b.map_or(0.0, |b| ((tick - a.k) / (b.k - a.k)) as f32);
            let e = b.map_or(a.s, |b| b.s);
            let q = angles(a.s[3], a.s[4], a.s[5]).slerp(angles(e[3], e[4], e[5]), u);
            let p = to_world(a.s[0], a.s[1], a.s[2]).lerp(to_world(e[0], e[1], e[2]), u);
            self.volume = probes.at(p + vec3(0.0, 0.1, 0.0));
            if let Some(w) = self.weapon(eq, demo.item_lying(n).as_deref(), false, 0) { self.arm(&w, Mat4::from_rotation_translation(q, p), None, None, false); }
        }
    }

    /// The skeleton of a weapon's moving parts: `key` is the name its clips are kept under.
    fn parts_rig(&mut self, view: bool, key: &str) -> Option<Rc<RefCell<Rig>>> {
        let k = format!("{}{key}", if view { 'v' } else { 'w' });
        if let Some(r) = self.arms.get(&k) { return r.clone(); }
        // Bodies in the game do not show how the hammer of the revolver is drawn back. The hands before the camera do, with the same parts.
        let r = if view { &self.pack.view.parts } else { &self.pack.parts }.get(key).map(|i| { let mut i = i.clone(); if !view && key == "pistol_revolver" { if let Some(v) = self.pack.view.parts.get("10") { i.borrow(v, &["prepare"]); } } Rc::new(RefCell::new(Rig::new(Skeleton::new(i, self.bin.clone())))) });
        self.arms.insert(k, r.clone());
        r
    }

    /// Draws a weapon part by part. `matrix` is where the model's origin goes; with a rig, it is the hand's weapon bone,
    /// and the magazine, slide and so on follow the clips. Returns where charm and counter hang.
    fn arm(&mut self, set: &Set, matrix: Mat4, rig: Option<&Rc<RefCell<Rig>>>, actions: Option<&[Laid]>, bare: bool) -> Mat4 {
        self.muzzle = None;
        let row = self.row;
        if row >= ROWS { return matrix; }
        self.row += 1;
        let none = vec![];
        let bones = set.model.as_ref().map_or(&none, |m| &m.info.bones);
        let start = row * BONES * 12;
        let mut write = |i: usize, m: Option<Mat4>| self.data[start + i * 12..start + i * 12 + 12].copy_from_slice(&m.map_or([0.0; 12], no_scale));
        let base;
        if let Some(rig) = rig {
            let mut rig = rig.borrow_mut();
            let fit = set.fits.borrow_mut().entry(Rc::as_ptr(&rig.sk)).or_insert_with(|| {
                // A bone can be called like the skeleton itself, which stands first: the bottle of a molotov is.
                let names = |n: &str| rig.sk.bones.iter().rposition(|b| b.name == n);
                let (g, top, own_top) = (rest(bones), names("weapon").unwrap_or(0), bones.iter().position(|x| x.name == "weapon").unwrap_or(0));
                let (mut src, mut from) = (Vec::<usize>::new(), Vec::<usize>::new());
                for (i, b) in bones.iter().enumerate() { let (own, up) = (names(&b.name), usize::try_from(b.parent).ok()); src.push(own.or(up.map(|u| src[u])).unwrap_or(top)); from.push(if own.is_some() { i } else { up.map_or(own_top, |u| from[u]) }); }
                Rc::new(Fit { k: from.iter().map(|f| g[*f].inverse()).collect(), src, still: rig.sk.back[top], hang: bones.iter().position(|b| b.name == "weapon_offset"), silencer: names("silencer"), muzzle: names("muzzle").or(names("muzzle_r")), left: names("muzzle_l"), far: names("muzzle2"), spare: ["shell1", "shell2", "shell3", "shell4"].into_iter().filter_map(names).collect() })
            }).clone();
            let actions = actions.unwrap_or(&[]);
            rig.start_rest();
            // Where a shot takes the whole gun is in the place of the bone that holds it already, and the hands went with it: here only the slide, the bolt and the hammer count. The same goes for the hammer that is drawn back.
            let held: Vec<usize> = rig.sk.bones.iter().enumerate().filter(|(i, b)| *i == 0 || matches!(b.name.as_str(), "weapon" | "weapon_offset")).map(|b| b.0).collect();
            for x in actions {
                let low = self.low.then(|| format!("{}_crouch", x.kind)).filter(|k| rig.sk.clips.contains_key(k)); let was: Vec<_> = if x.kind.starts_with("shoot") || x.kind == "prepare" { held.iter().map(|i| (*i, rig.a.q[*i], rig.a.t[*i])).collect() } else { vec![] };
                rig.over(low.as_deref().unwrap_or(x.kind), x.t, x.w, false, false); for (i, q, t) in was { rig.a.q[i] = q; rig.a.t[i] = t; }
            }
            if bare && !actions.iter().any(|x| x.kind.starts_with("silencer")) { rig.off.extend(fit.silencer); }
            if !actions.iter().any(|x| x.kind.starts_with("reload")) { rig.off.extend(&fit.spare); }
            rig.solve(0.0);
            let still = matrix * fit.still;
            let mut hang = matrix;
            let told = std::env::var_os("PARTS").is_some(); let top = rig.sk.bones.iter().rposition(|b| b.name == "weapon").unwrap_or(0);
            let gone = |mut b: i32| { while b >= 0 { if rig.off.contains(&(b as usize)) { return true; } b = rig.sk.bones[b as usize].parent; } false };
            for (i, b) in bones.iter().enumerate() {
                let m = still * rig.g[fit.src[i]].matrix() * fit.k[i];
                let d = (rig.g[fit.src[i]].t - rig.g[top].t).length(); if told { if d > 0.3 { eprintln!("PART {} {} {:.2} {}", set.body, b.name, d, actions.iter().map(|a| a.kind).collect::<Vec<_>>().join("+")); } }
                if fit.hang == Some(i) { hang = m; }
                // What the hands do not need just now, the clips put away some metres off, where only the game's own camera does not see it.
                write(i, (b.name != "elite_holster" && d < 0.9 && (rig.off.is_empty() || !gone(fit.src[i] as i32))).then_some(m));
            }
            self.muzzle = if self.left && fit.left.is_some() { fit.left } else if !bare && fit.far.is_some() { fit.far } else { fit.muzzle }.map(|e| still.transform_point3(rig.g[e].t));
            base = hang;
        } else {
            base = if actions.is_some() { matrix * set.root } else { matrix };
            for (i, b) in bones.iter().enumerate() { write(i, (!bare || b.name != "silencer").then_some(base)); }
            if bones.is_empty() { write(0, Some(base)); }
        }
        for p in &set.pieces { self.put(p, row, Mat4::IDENTITY, [0.0; 3]); }
        base
    }

    /// Writes the bones of one body into the next free row and adds its meshes.
    fn dress(&mut self, set: &Set, g: &[Xf], root: Mat4, mark: [f32; 3]) {
        let row = self.row;
        if row >= ROWS || set.pieces.is_empty() { return; }
        self.row += 1;
        let start = row * BONES * 12;
        // Whoever looks out of a head must not see it from within: it shrinks to a point on the neck.
        let gone = |b: usize| self.headless && self.rig.sk.within(b, self.rig.sk.head); let neck = root.transform_point3(g[self.rig.sk.head].t);
        for (i, (b, k)) in set.src.iter().zip(&set.k).enumerate().take(BONES) { let m = if gone(*b) { [1e-3, 0.0, 0.0, neck.x, 0.0, 1e-3, 0.0, neck.y, 0.0, 0.0, 1e-3, neck.z] } else { no_scale(root * g[*b].matrix() * *k) }; self.data[start + i * 12..start + i * 12 + 12].copy_from_slice(&m); }
        for t in set.twists.iter().filter(|t| !(self.headless && self.rig.sk.within(set.src[t.i], self.rig.sk.head))) {
            // Turn of the bone against its parent, measured from rest, about the parent's long axis.
            let d = g[t.up].q.conjugate() * g[t.other].q * t.rest.conjugate();
            let a = 2.0 * d.x.atan2(d.w); let a = if a > std::f32::consts::PI { a - std::f32::consts::TAU } else if a < -std::f32::consts::PI { a + std::f32::consts::TAU } else { a };
            if self.front && t.w == 1.0 && std::env::var_os("WRIST").is_some() { println!("wrist {} turned by {:.0}", self.rig.sk.bones[t.other].name, a.to_degrees()); }
            let m = root * g[set.src[t.i]].matrix() * t.before * Mat4::from_rotation_x(a * t.w) * t.after;
            self.data[start + t.i * 12..start + t.i * 12 + 12].copy_from_slice(&no_scale(m));
        }
        for p in &set.pieces { self.put(p, row, Mat4::IDENTITY, mark); }
    }

    /// To be called before everything is put in place, once for every camera.
    pub fn begin(&mut self, fresh: bool) {
        if fresh { self.row = 0; self.rows_sent = 0; self.stamp += 1; self.spare = Instant::now() + Duration::from_millis(5); }
        self.tip = None; self.hold = None; self.glass = None; self.flash = None; self.muzzles.clear(); self.waiting = false;
        for s in self.sets.values() { for p in &s.pieces { p.list.borrow_mut().clear(); p.dark.borrow_mut().clear(); } }
    }

    /// Poses everybody at a tick. `hide` is the slot whose eyes the camera uses.
    /// `look` is told where the eyes of the player `within` are, how the head is turned, and where a camera on their chest is; it says where a scope has to be, if they look through one.
    pub fn update(&mut self, demo: &Demo, tick: f64, time: f32, hide: Option<usize>, probes: &Probes, hit: Option<&Collision>, look: &mut dyn FnMut(Vec3, Quat, Vec3) -> (Option<Sight>, Option<Camera>)) {
        self.seen.clear(); self.bodies.clear();
        if self.state.len() < demo.players.len() { self.state.resize(demo.players.len(), None); }
        for slot in 0..demo.players.len() {
            let Some((o, dead)) = demo.body(tick, slot).filter(|(o, dead)| o.team >= 2 && (o.alive || dead.is_some())) else { self.state[slot] = None; continue };
            self.stride(demo, tick, slot, &o, dead.is_some());
            self.only_dark = Some(slot) == hide && dead.is_none();
            self.player(demo, tick, slot, &o, dead, time, probes, hit, look); self.wet = [0.0; 3];
            if std::mem::take(&mut self.only_dark) || self.within == Some(slot) { self.seen.pop(); }
        }
    }

    /// Agent and gloves of a player: the ones in the demo, or the team's default while they load.
    fn outfit(&self, demo: &Demo, tick: f64, slot: usize, team: u8) -> Option<Outfit> {
        let (look, side) = (demo.look_at(slot, tick), if team == 2 { "t" } else { "ct" });
        let own = look.as_ref().filter(|l| !l.agent.is_empty()).and_then(|l| self.store.model(&l.agent));
        let g = look.as_ref().and_then(|l| l.gloves.as_ref());
        let (key, model) = match own { Some(m) => (m.key.clone(), m), None => (side.to_string(), self.common(true, side)?) };
        Some(Outfit { key, model, gloves: g.and_then(|g| self.store.model(&format!("def-{}", g.def))), paint: g.map(|g| Coat { kit: g.kit, seed: g.seed, wear: g.wear }) })
    }

    /// The meshes of body and gloves as they fit each other, those that had to be changed, and whether the arm ends in the glove. Worked out once for every pair.
    fn fit(&mut self, f: &Outfit) -> Option<Rc<Pair>> {
        let key = (f.key.clone(), f.gloves.as_ref().map_or(String::new(), |g| g.key.clone())); if let Some(x) = self.fits.get(&key) { return x.clone(); }
        let (g, of) = f.gloves.as_ref().map_or((&f.model, "thirdperson_default_gloves"), |g| (g, "worldmodel")); let pick = |m: &Rc<Model>, n: &str| -> Vec<Rc<crate::store::Geometry>> { m.meshes.iter().chain(&m.view).filter(|m| m.info.name.starts_with(n)).cloned().collect() };
        let (a, b) = (pick(&f.model, "thirdperson_body"), pick(g, of)); fn kind<'a>(m: &'a Model, l: &'a [Rc<crate::store::Geometry>]) -> Option<crate::cuffs::Kind<'a>> { Some(crate::cuffs::Kind { bones: &m.info.bones, parts: l.iter().map(|g| g.raw.as_ref().map(|(v, i)| crate::cuffs::Part { v, i })).collect::<Option<_>>()? }) }
        let made = kind(&f.model, &a).zip(kind(g, &b)).and_then(|(x, y)| crate::cuffs::fit(&x, &y)).map(|x| { let new = |l: &[Rc<crate::store::Geometry>], v: Vec<Option<Vec<crate::store::Vertex>>>| l.iter().zip(v).map(|(g, v)| v.map(|v| crate::store::altered(g, v))).collect::<Vec<_>>(); Rc::new((x.inside, [new(&a, x.arm), new(&b, x.glove)])) });
        self.fits.insert(key, made.clone()); made
    }

    /// What a player wears, from outside or through their own eyes: body or sleeves, and gloves.
    fn wardrobe(&mut self, f: &Outfit, view: bool) -> [Rc<Set>; 2] {
        let v = if view { "v" } else { "" };
        let fit = if view { None } else { self.fit(f) }; let pair = if fit.is_some() { f.gloves.as_ref().map_or("|own".into(), |g| format!("|{}", g.key)) } else { String::new() }; let who = if fit.is_some() { format!("|{}", f.key) } else { String::new() }; let fit = fit.as_deref();
        let body = if view { self.body(format!("vs|{}", f.key), &f.model, "firstperson_sleeves", true, true, None, None) } else { self.body(format!("b|{}{pair}", f.key), &f.model, "thirdperson_body", false, false, None, fit.map(|x| (x, 0))) };
        let gloves = if let Some(g) = &f.gloves { self.body(format!("{v}g|{}{who}", g.key), g, if view { "viewmodel" } else { "worldmodel" }, view, true, f.paint.as_ref(), fit.map(|x| (x, 1))) } else { self.body(format!("{v}d|{}", f.key), &f.model, if view { "firstperson_default_gloves" } else { "thirdperson_default_gloves" }, view, view, None, fit.map(|x| (x, 1))) };
        [body, gloves]
    }

    // ---- getting ready ---------------------------------------------------------------------

    fn wants(&self, demo: &Demo) -> Vec<Want> {
        let (mut uses, mut looks) = (HashMap::<(i32, i32, u8, usize), Want>::new(), HashMap::<String, Want>::new());
        // Where somebody's things were swapped, the same item can look different on everybody.
        let changed = demo.swapped(); let some = |p: usize| if changed { p } else { 99 };
        for (p, l) in demo.holds.iter().enumerate() { for h in l { if let Some(o) = demo.sample(h.k, p).filter(|o| o.team > 1) { let eq = demo.eq(o.weapon); if eq != 0 { uses.entry((eq, h.i, if eq == 405 { o.team } else { 0 }, some(p))).or_insert_with(|| Want::Weapon(eq, demo.item_at(p, h.k).map(|i| (*i).clone()), o.team)); } } } }
        for (n, l) in demo.lying.iter().enumerate() { let eq = demo.eq(l.w); if eq != 0 { uses.entry((eq, l.i, 0, if changed { 100 + n } else { 99 })).or_insert_with(|| Want::Weapon(eq, demo.item_lying(n).map(|i| (*i).clone()), 0)); } }
        for w in &demo.weapons { if w.eq > 500 { uses.entry((w.eq, -1, 0, 99)).or_insert(Want::Weapon(w.eq, None, 0)); } }
        for (p, l) in demo.looks.iter().enumerate() { for e in l { for d in [0.0, 200.0] { if let Some(o) = demo.sample(e.k + d, p).filter(|o| o.team > 1) { looks.insert(format!("{}|{:?}|{}|{}", e.agent, e.gloves, o.team, some(p)), Want::Look(e.k + d, p, o.team)); } } } }
        uses.into_values().chain(looks.into_values()).collect()
    }

    fn want(&mut self, demo: &Demo, w: &Want) {
        match w {
            Want::Weapon(eq, item, team) => for view in [false, true] { if let Some(w) = self.weapon(*eq, item.as_ref(), view, *team) { self.extras(&w, item.as_ref(), Mat4::IDENTITY, view); } },
            Want::Look(tick, slot, team) => if let Some(f) = self.outfit(demo, *tick, *slot, *team) { self.wardrobe(&f, false); self.wardrobe(&f, true); },
        }
    }

    /// Asks for everything the demo shows: agents, gloves, knives, painted weapons, stickers, charms. Returns whether all of it is there.
    /// What arrives can ask for more: a knife's model comes first, then its paint.
    pub fn ask(&mut self, demo: &Demo) -> bool {
        self.begin(true);
        for w in self.wants(demo) { self.want(demo, &w); }
        self.begin(true);
        self.store.idle() && self.skins.idle() && self.sets.values().all(|s| s.settled.get() || s.used.get() + 2 < self.stamp)
    }

    /// Asks for what a later demo shows, a little at a time while this one plays. `at` counts how far it has come. Returns whether everything is there and could be drawn at once.
    pub fn ahead(&mut self, demo: &Demo, at: &mut usize, programs: &mut Programs, until: Instant) -> bool {
        const ROUNDS: usize = 6; // what arrives can ask for more
        if self.later.as_ref().is_none_or(|l| l.0 != demo.meta.id) { self.later = Some((demo.meta.id.clone(), Rc::new(self.wants(demo)))); return false; }
        let l = self.later.as_ref().unwrap().1.clone();
        while *at < l.len() * ROUNDS && Instant::now() < until { if *at % l.len() == 0 && *at > 0 && !self.store.idle() { return false; } self.want(demo, &l[*at % l.len()]); *at += 1; }
        if *at < l.len() * ROUNDS || !self.store.idle() || !self.skins.idle() { return false; }
        // The shaders for all of it, and the numbers they need.
        for p in self.sets.values().flat_map(|s| &s.pieces) { let bits = Actors::variant(p); if p.made.borrow().as_ref().is_none_or(|m| m.0 != bits) { if Instant::now() > until { return false; } if let Err(e) = self.make(p, bits, programs) { eprintln!("{e:#}"); return false; } } }
        true
    }

    /// Bodies and strides of another demo mean nothing in this one.
    pub fn fresh(&mut self) { self.falls.clear(); self.state.clear(); }

    /// Lets go of whatever `demo` does not show.
    pub fn only(&mut self, demo: Option<&Demo>) {
        self.begin(true);
        let now = self.stamp;
        if let Some(d) = demo { for w in self.wants(d) { self.want(d, &w); } }
        self.sets.retain(|_, s| s.used.get() == now);
        self.fits.retain(|_, f| f.as_ref().is_none_or(|f| f.1.iter().flatten().flatten().all(|g| Rc::strong_count(g) > 1)));
        self.begin(true); self.skins.sweep(); self.store.forget();
    }

    pub fn skins_idle(&self) -> bool { self.store.idle() && self.skins.idle() }

    /// Takes in what has arrived since the last picture.
    pub fn pump(&mut self, stream: &mut gfx::Stream, until: Option<Instant>, skins: usize) -> bool { let a = self.store.pump(until); let b = self.skins.pump(&self.store, stream, skins); a || b }

    // ---- players ---------------------------------------------------------------------------

    /// Speed, direction and phase of a player's stride, also for the one the camera looks through.
    fn stride(&mut self, demo: &Demo, tick: f64, slot: usize, o: &Body, dead: bool) {
        let st = self.state[slot].get_or_insert_with(|| Stride { yaw: o.yaw, height: o.z, ..Default::default() });
        let (rate, dt) = (demo.rate, ((tick - st.tick) / demo.rate) as f32);
        let jump = dt.abs() > 0.5;
        st.tick = tick; st.at = [o.x, o.y, o.z]; st.team = o.team;
        let (mut vx, mut vy) = (0.0, 0.0);
        if !dead { let d = rate / 16.0; if let (Some(a), Some(b)) = (demo.sample(tick - d, slot), demo.sample((tick + d).min(demo.last), slot)) { if a.alive && b.alive { vx = (b.x - a.x) * 8.0; vy = (b.y - a.y) * 8.0; } } }
        let (speed, k) = (vx.hypot(vy).min(300.0), if jump { 1.0 } else { 1.0 - (-dt.abs() * 14.0).exp() });
        st.speed += (speed - st.speed) * k; st.swing = (st.swing + dt.max(0.0) * st.speed / 320.0 / 0.22).rem_euclid(1000.0);
        if speed > 15.0 { st.angle += wrap(o.yaw - vy.atan2(vx).to_degrees() - st.angle) * k; }
        let up = o.has(flag::AIRBORNE);
        st.air += (up as i32 as f32 - st.air) * k;
        let (run, walk) = (((st.speed - 125.0) / 60.0).clamp(0.0, 1.0), st.speed / 112.0);
        // Cycles per second: each clip's length, and the speed at which its planted foot stands still on the ground.
        let gait = if o.duck > 0.5 { st.speed / 88.0 / 0.8 } else { walk + (st.speed / 205.0 / 0.733 - walk) * run };
        let before = st.phase;
        if !jump { st.phase = (st.phase + dt * gait).rem_euclid(1.0); }
        // A foot comes down twice per cycle. Walking, crouching and standing players are silent, as in the game.
        let up = !dead && up;
        let loud = !dead && !up && !o.has(flag::WALKING) && o.duck < 0.5 && st.speed > 115.0;
        if jump { st.jump_at = -1e9; st.land_at = -1e9; }
        let foot = |p: f32| (p * 2.0 + 0.5).floor() as i32 & 1;
        st.step = !jump && dt > 0.0 && loud && foot(before) != foot(st.phase);
        st.landed = !jump && dt > 0.0 && !dead && st.up && !up; st.left = !jump && dt > 0.0 && up && !st.up && o.z > st.low + 2.0;
        if !up { st.low = o.z; }
        if st.left { st.jump_at = tick; } if st.landed { st.land_at = tick; }
        if !jump && dt > 0.0 { st.turn += (wrap(o.yaw - st.yaw) / dt - st.turn) * (1.0 - (-dt * 10.0).exp()); }
        let climb = o.z - st.height; st.yaw = o.yaw; st.height = o.z;
        st.ladder = o.also(extra::LADDER) && !dead;
        if st.ladder && !jump && dt > 0.0 { st.climbing += (climb / dt - st.climbing) * k; st.climb = (st.climb + climb / 110.0).rem_euclid(1.0); }
        st.up = up;
    }

    #[allow(clippy::too_many_arguments)]
    #[allow(clippy::too_many_arguments)]
    fn player(&mut self, demo: &Demo, tick: f64, slot: usize, o: &Body, dead: Option<&Kill>, time: f32, probes: &Probes, hit: Option<&Collision>, look: &mut dyn FnMut(Vec3, Quat, Vec3) -> (Option<Sight>, Option<Camera>)) {
        let (rate, eq, item) = (demo.rate, demo.eq(o.weapon), demo.item_at(slot, tick)); let item = item.as_deref();
        let w = if eq != 0 { self.weapon(eq, item, false, o.team) } else { None };
        let (mut actions, mut parts) = (vec![], None);
        let key = dead.map(|d| (slot, d.k as i64));
        if let (Some(d), Some(hit)) = (dead, hit) { self.fall(demo, slot, d, hit); }
        let root;
        if let (Some(d), Some(f)) = (dead, key.and_then(|k| self.falls.get_mut(&k))) {
            // The body is where the physics put it, in world space already.
            f.used = self.stamp;
            let t = (tick - d.k) / rate;
            if !f.body.reach(hit.unwrap(), t, Some(self.spare.max(Instant::now() + Duration::from_millis(1)))) { self.waiting = true; }
            let of = &self.plan.as_ref().unwrap().of;
            for (i, b) in self.rig.sk.bones.iter().enumerate() { self.rig.g[i] = if let Some(p) = of.get(&i) { f.body.at(t, *p) } else if b.parent < 0 { f.local[i] } else { self.rig.g[b.parent as usize] * f.local[i] }; }
            root = Mat4::IDENTITY;
            self.volume = probes.at(self.rig.g[self.rig.sk.pelvis].t + vec3(0.0, 0.3, 0.0));
        } else {
            if let Some(d) = dead {
                let ways = DEATHS[if d.hs { 1 } else { demo.last_hurt(slot, d.k + 1.0, 64.0).map_or(0, |h| h.g) }.min(8)];
                self.rig.start(ways[(d.k as usize + slot) % ways.len()], ((tick - d.k) / rate) as f32, false);
                self.rig.solve(0.0);
            } else { let st = self.state[slot].clone().unwrap_or_default(); (actions, parts) = self.living(demo, tick, slot, o, &st, w.as_deref(), time); }
            let p = to_world(o.x, o.y, o.z);
            root = Mat4::from_translation(p) * Mat4::from_rotation_y(o.yaw.to_radians());
            self.volume = probes.at(p + vec3(0.0, 1.0, 0.0));
        }
        let mut g = std::mem::take(&mut self.rig.g); let sk = self.rig.sk.clone();
        if self.wanted.contains(&slot) { self.bodies.insert(slot, g.iter().zip(&sk.back).map(|(x, b)| root * x.matrix() * *b).collect()); }
        let (sight, camera) = if self.within == Some(slot) { let at = sk.eyes.map_or(g[sk.head].t + vec3(0.0, 0.06, 0.0), |(l, r)| (g[l].t + g[r].t) * 0.5); let chest = sk.chest.map_or(at, |i| (g[i].matrix() * sk.back[i]).transform_point3(CHEST)); look(root.transform_point3(at), Quat::from_mat4(&root) * g[sk.head].q, root.transform_point3(chest)) } else { (None, None) };
        // Arms of the first person belong to the picture, not to a body that shakes with every step: they go where the camera went.
        if let Some((e, much, turns, carried)) = self.borrowed.take().filter(|_| self.within == Some(slot) && dead.is_none()).filter(|_| camera.is_some()) {
            let camera = camera.unwrap(); let c = camera.view().inverse(); let (over, ahead) = (c.y_axis.truncate().normalize_or(Vec3::Y), -c.z_axis.truncate().normalize_or(Vec3::Z)); let there = Quat::from_mat3(&glam::Mat3::from_cols(over.cross(ahead), over, ahead));
            let body = Quat::from_mat4(&root); let was = Xf { q: body * e.q, t: root.transform_point3(e.t) }; let to = Xf { q: was.q.slerp(there, turns * much), t: was.t.lerp(camera.eye, 0.94 * much) };
            let come = to.matrix() * was.inverse().matrix() * root; let within = |x: Mat4| { let x = (root.inverse() * x).to_scale_rotation_translation(); Xf { q: x.1, t: x.2 } };
            // Each arm swings about its own shoulder; what is held goes with the right hand. To and fro is along the line of sight for the most part: what is held low and close would jump up and down in the picture otherwise. The nearer it is, the shorter its way.
            let by = match carried.filter(|_| sk.arms.len() == 2) {
                Some((ways, apart)) => { let right = ahead.cross(over); let own = [0, 1].map(|j| { let (at, w) = (come.transform_point3(g[sk.arms[j][0]].t), ways[j]); let q = w.quat(right, over, ahead); let far = come.transform_point3(g[sk.arms[j][2]].t) - camera.eye; Xf { q, t: at + w.shift(right, over, ahead.lerp(far.normalize_or(ahead), 0.75).normalize_or(ahead)) * (far.length() * 2.0).clamp(0.5, 1.1) - q * at } }); let left = Xf { q: crate::anim::mix(own[1].q, own[0].q, apart), t: own[1].t.lerp(own[0].t, apart) }; [left, own[1]].map(|x| within(x.matrix() * come)) }
                None => [within(come); 2] };
            for i in 0..g.len() { if Some(i) == sk.wpn || sk.arms.iter().any(|a| sk.within(i, a[0])) { g[i] = by[(sk.arms.len() < 2 || !sk.within(i, sk.arms[0][0])) as usize] * g[i]; } }
        }
        let damp = self.damp.get(slot).copied().unwrap_or_default();
        self.muzzle = None; self.meter = if eq == crate::zeus::ZEUS { crate::zeus::meter(demo, slot, tick) } else { [0.9, 1.0] }; self.wet = damp.dry_legs();
        if let (None, Some(w), Some(b)) = (dead, w.as_ref().filter(|_| !((500..=506).contains(&eq) && thrown(demo, slot, tick))), sk.wpn) {
            self.front = self.within == Some(slot); let row = self.row; let mut hang = self.arm(w, root * g[b].matrix(), parts.as_ref(), Some(if parts.is_some() { &actions } else { &[] }), bare_muzzle(demo, slot, tick));
            if eq == crate::zeus::ZEUS { self.muzzle = Some(hang.transform_point3(crate::zeus::FRONT)); }
            // Over its sights: they come up to the eye, and what a shot does to the gun starts from there.
            let mut held = (1.0, 1.0); let mut rear = None; if let (Some(s), Some(i), true) = (sight.filter(|s| s.irons), crate::irons::of(eq, w.body == "body_hd"), row < ROWS) {
                let l = crate::irons::held(eq); held = (1.0 - (1.0 - l.0) * s.much, 1.0 - (1.0 - l.1) * s.much); let own = hang.inverse() * root * g[b].matrix(); let (k, back) = (own * self.rig.kick.matrix() * own.inverse(), s.level(hang, &i)); let (_, q, t) = k.to_scale_rotation_translation(); let t = (t * s.much * held.1).clamp(Vec3::splat(-0.05), Vec3::splat(0.05)); rear = Some((i.rear, s.much)); let to = back * Mat4::from_rotation_translation(Quat::IDENTITY.slerp(q, s.much * held.0), t); self.shift(row, to * hang.inverse(), root, &mut g, &sk); hang = to;
            }
            // A shot throws the gun into the shoulder and its muzzle up; the arms go along.
            if self.front && (self.push > 0.0 || self.flip > 0.0 || eq == 6) && row < ROWS && crate::recoil::weight(eq) > 0.0 {
                if eq == 6 && std::env::var_os("HANDS").is_some() { if let Some(c) = &camera { let v = c.view(); let p: Vec<Vec3> = sk.arms.iter().map(|a| v.transform_point3(root.transform_point3(g[a[2]].t)) * 100.0).collect(); println!("hands {tick:.0} {:.1} {:.1} {:.1} | {:.1} {:.1} {:.1} {}", p[0].x, p[0].y, -p[0].z, p[1].x, p[1].y, -p[1].z, actions.iter().map(|a| format!("{}@{:.2}*{:.2}", a.kind, a.t, a.w)).collect::<Vec<_>>().join("+")); } }
                // On the chest they are not aimed along: each is held out on its own side, so that both frame the picture. While the hands need one another they come together.
                let apart = if self.worn { actions.iter().filter(|a| ["reload", "draw", "look"].iter().any(|k| a.kind.starts_with(k))).fold(1.0f32, |p, a| p * (1.0 - a.w.clamp(0.0, 1.0) * crate::irons::eased((a.t / 0.25).clamp(0.0, 1.0)))) } else { 0.0 };
                // Of two guns only the one that has just fired. How the two hang together says nothing about where they point.
                if eq == 6 { let ahead = crate::world::look_dir(o.yaw, o.pitch); let right = ahead.cross(Vec3::Y).normalize_or(Vec3::X); let over = right.cross(ahead);
                    for left in [false, true] {
                        let j = crate::recoil::jolt(demo, slot, tick, self.push, Some(left)); let up = j.rise + crate::recoil::flip(demo, slot, tick, self.flip, Some(left)); let side = right * apart * if left { -APART.0 } else { APART.1 }; if up == 0.0 && j.back == 0.0 && apart == 0.0 { continue; }
                        let bones: Vec<usize> = w.model.as_ref().map_or(vec![], |m| m.info.bones.iter().enumerate().filter(|b| b.1.name.ends_with(if left { "_l" } else { "_r" })).map(|b| b.0).collect()); let Some(h) = sk.arms.get(!left as usize).map(|a| root.transform_point3(g[a[2]].t)) else { continue }; let pivot = h - ahead * 0.10;
                        let q = Quat::from_axis_angle(over, -j.side.to_radians()) * Quat::from_axis_angle(right, up.to_radians()) * Quat::from_axis_angle(ahead, j.roll.to_radians());
                        self.shift_one(row, Mat4::from_translation(pivot - ahead * j.back + side) * Mat4::from_quat(q) * Mat4::from_translation(-pivot), root, &mut g, &sk, left, &bones);
                    }
                }
                let mut j = if eq == 6 { Default::default() } else { crate::recoil::jolt(demo, slot, tick, self.push, None) }; (j.back, j.rise, j.side, j.roll) = (j.back * held.1, j.rise * held.0, j.side * held.0, j.roll * held.0); let up = if eq == 6 { 0.0 } else { crate::recoil::flip(demo, slot, tick, self.flip, None) }; let (rear, near) = rear.unwrap_or((Vec3::ZERO, 0.0)); j.rise += up * (1.0 - near);
                if let Some(h) = sk.arms.get(1).map(|a| root.transform_point3(g[a[2]].t)).filter(|_| j.back != 0.0 || j.rise != 0.0 || up != 0.0) {
                    let way = |v: Vec3| hang.transform_vector3(v).normalize_or(v); let (ahead, over) = (way(Vec3::Z), way(Vec3::Y)); let right = ahead.cross(over).normalize_or(Vec3::X); let pivot = h - ahead * if (1..100).contains(&eq) { 0.10 } else { 0.24 };
                    let q = Quat::from_axis_angle(over, -j.side.to_radians()) * Quat::from_axis_angle(right, j.rise.to_radians()) * Quat::from_axis_angle(ahead, j.roll.to_radians());
                    let by = Mat4::from_translation(pivot - ahead * j.back) * Mat4::from_quat(q) * Mat4::from_translation(-pivot); self.shift(row, by, root, &mut g, &sk); hang = by * hang;
                    // Before the eye the rear sight stays where the cheek holds it, and only the front one jumps.
                    if up * near > 0.01 { let axis = hang.transform_vector3(Vec3::X).normalize_or(Vec3::X); let axis = if axis.dot(right) < 0.0 { -axis } else { axis }; let c = hang.transform_point3(rear); let by = Mat4::from_translation(c) * Mat4::from_quat(Quat::from_axis_angle(axis, (up * near * if (1..100).contains(&eq) { 0.8 } else { 0.5 }).to_radians())) * Mat4::from_translation(-c); self.shift(row, by, root, &mut g, &sk); hang = by * hang; }
                }
            }
            if let (Some(s), Some(glass), true) = (sight.filter(|s| !s.irons), crate::scope::glass(eq, w.body == "body_hd"), row < ROWS) {
                hang = self.bring(row, hang, &s, glass, root, &mut g, &sk, crate::scope::rifle(eq));
            }
            // `ARM=<slot>`: where wrist and elbow of the left arm are beside the gun: to its left, above it and along it, in centimetres.
            if std::env::var("ARM").is_ok_and(|s| s.parse() == Ok(slot)) { let b = hang.inverse(); let p: Vec<Vec3> = [2, 1, 0].iter().filter_map(|i| Some(b.transform_point3(root.transform_point3(g[sk.arms.first()?[*i]].t)) * 100.0)).collect(); let hand: Vec<String> = (0..g.len()).filter(|i| sk.arms.first().is_some_and(|a| *i != a[2] && sk.within(*i, a[2]))).map(|i| b.transform_point3(root.transform_point3(g[i].t)) * 100.0).map(|p| format!("{:.1} {:.1} {:.1}", p.x, p.y, p.z)).collect(); println!("arm {tick:.0} {:.1} {:.1} {:.1} {:.1} {:.1} {:.1} {:.1} {:.1} {:.1} {}", p[0].x, p[0].y, p[0].z, p[1].x, p[1].y, p[1].z, p[2].x, p[2].y, p[2].z, hand.join(" ")); }
            if self.within == Some(slot) { self.gun = hang; }
            if self.marked == Some(slot) { let arm = self.rig.sk.arms.iter().map(|a| (root.transform_point3(g[a[2]].t), root.transform_point3(g[a[1]].t))).collect::<Vec<_>>(); self.hold = crate::marks::Hold::new(hang, self.muzzle, &arm, Vec3::Y, eq == 6 && self.left, self.front); }
            self.extras(w, item, hang, false); self.front = false;
        }
        if let Some(m) = self.muzzle { self.muzzles.insert(slot, m); }
        self.wet = damp.all(); self.meter = [0.9, 1.0];
        if let Some(f) = self.outfit(demo, tick, slot, o.team) { for (n, x) in self.wardrobe(&f, false).into_iter().enumerate() {
            let mark = TEAM[(o.team - 2) as usize & 1];
            // Its shadow keeps the head.
            if self.within == Some(slot) { self.only_dark = true; self.dress(&x, &g, root, mark); self.only_dark = false; self.headless = true; self.front = dead.is_none(); }
            self.dress(&x, &g, root, mark); self.headless = false; self.front = false;
            if n == 0 && self.within == Some(slot) && std::env::var_os("TURNS").is_some() { let at = (self.row - 1) * BONES * 12; println!("{}", crate::cuffs::turns(&f.model.info.bones, |i| { let d = &self.data[at + i * 12..][..12]; Mat4::from_cols_array(&[d[0], d[1], d[2], d[3], d[4], d[5], d[6], d[7], d[8], d[9], d[10], d[11], 0.0, 0.0, 0.0, 1.0]).transpose() })); }
        } }
        self.seen.push(Seen { slot, team: o.team, dead: dead.is_some(), at: root.transform_point3(g[self.rig.sk.head].t) + vec3(0.0, 0.32, 0.0) });
        self.rig.g = g;
    }

    /// Pose of a player who is alive: movement, what the hands do, and what the moment does to them.
    #[allow(clippy::too_many_arguments)]
    fn living(&mut self, demo: &Demo, tick: f64, slot: usize, o: &Body, st: &Stride, w: Option<&Set>, time: f32) -> (Vec<Laid>, Option<Rc<RefCell<Rig>>>) {
        let (rate, sk, low) = (demo.rate, self.rig.sk.clone(), o.duck > 0.5);
        let (hold, own) = w.map_or(("rifle", ""), |w| (w.hold.as_str(), w.clips.as_str()));
        let clip = |k: &str| clip_of(&sk, hold, own, low, k);
        let shells = matches!(own, "rifle_nova" | "rifle_xm1014" | "rifle_sawedoff");
        let mut actions = if w.is_some() { actions_at(demo, slot, tick, &|k| sk.length(&clip(k)), &mut |k| if shells { sk.repeats(&clip(k)) } else { None }) } else { vec![] };
        for x in &mut actions { x.clip = clip(x.kind); }
        let hit = demo.last_hurt(slot, tick, rate * 0.6);
        let flinch = hit.map(|h| {
            let (mut part, mut side) = (*FLINCH.get(h.g).unwrap_or(&"chest"), "");
            if [502, 503].contains(&demo.eq(h.w)) { part = "molotov"; } else if part == "head" || part == "chest" { side = ["", "_left", "_right", "_rear"][h.side as usize]; }
            let kind = match hold { "grenade" | "c4" => "knife", h => h };
            (format!("flinch_{part}{side}{}", if kind == "rifle" { String::new() } else { format!("_{kind}") }), ((tick - h.k) / rate) as f32)
        });
        let since = |t: f64| if tick - t >= 0.0 && tick - t < rate * 2.0 { ((tick - t) / rate) as f32 } else { -1.0 };
        let defuse = if o.has(flag::DEFUSING) { let mut t = tick; for _ in 0..120 { if demo.sample(t - 4.0, slot).is_none_or(|p| !p.has(flag::DEFUSING)) { break; } t -= 4.0; } ((tick - t) / rate) as f32 } else { -1.0 };
        // An arm covers blinded eyes, also before a camera on the body. Not where the gun needs both hands: one in each, or one that is looked through.
        let shield = if defuse >= 0.0 || st.ladder || own == "pistol_elite" || matches!(hold, "c4") { 0.0 } else { crate::action::shields(demo, tick, slot, &actions) * crate::action::unscoped(demo, tick, slot) * if self.within == Some(slot) { 1.0 - self.aimed } else { 1.0 } };
        // Seen from the body itself, a shot is felt more.
        let felt = self.within == Some(slot) && (self.kick != 1.0 || self.push != 0.0); let strong: Option<Vec<Laid>> = felt.then(|| actions.iter().cloned().map(|mut x| { if x.kind.starts_with("shoot") { x.w *= crate::recoil::stronger(1.0 + 0.6 * self.push.min(2.0), x.t).max(0.0); } x }).collect());
        // Of a gun in each hand, the clip of the body moves the right one by itself.
        let parts = if own.is_empty() { None } else { let k = own.to_string(); self.parts_rig(false, &k) };
        self.rig.kick = parts.as_ref().filter(|_| own != "pistol_elite").map_or(Xf::default(), |p| { let mut p = p.borrow_mut(); let names: Vec<String> = actions.iter().filter(|x| x.kind.starts_with("shoot")).map(|x| { let c = format!("{}_crouch", x.kind); if low && p.sk.clips.contains_key(&c) { c } else { x.kind.to_string() } }).collect(); p.jolt(names.iter().map(String::as_str).zip(actions.iter().filter(|x| x.kind.starts_with("shoot"))).map(|(n, x)| (n, x.t, x.w))) });
        // For a camera on the body the gun is thrown as it is before the eyes of the first person, at the same pace, only not quite as far.
        if self.within == Some(slot) && self.push > 0.0 { if let Some(k) = w.map(|w| w.view_clips.clone()).filter(|_| own != "pistol_elite").and_then(|k| self.thrown_up(demo, tick, slot, &k)) { let full = k.times(crate::recoil::FIRST * self.push.max(1.0)); let u = self.push.min(1.0); let was = self.rig.kick; self.rig.kick = Xf { q: crate::anim::mix(was.q, full.q, u), t: was.t.lerp(full.t, u) }; } }
        let third = if self.within == Some(slot) { 1.0 } else { self.third }; if third != 1.0 { self.rig.kick = self.rig.kick.times(third); }
        self.rig.pose(&Motion { hold, folder: (!own.is_empty()).then_some(own), speed: st.speed, angle: st.angle, phase: st.phase, duck: o.duck, air: st.air, time, turn: st.turn, jump: since(st.jump_at), land: since(st.land_at), climb: if st.ladder { st.climb } else { -1.0 }, climbing: st.climbing, actions: strong.as_deref().unwrap_or(&actions), defuse, flash: shield, flinch });
        // The finger on the trigger and the wrist, too, move as those before the camera.
        let cocks = (own == "pistol_revolver").then(|| crate::action::cocks(demo, slot, tick)).flatten();
        if let Some(t) = cocks { let w = (t / 0.06).min(1.0); let hands = self.hands.sk.clone(); for (n, q) in hands.turned("10/prepare", t, "10/idle", &|n| { let n = n.to_lowercase(); n.ends_with("_r") && (n.contains("finger") || n.contains("thumb") || n == "hand_r") }) { if let Some(i) = sk.bones.iter().position(|b| b.name.eq_ignore_ascii_case(n)) { let q = if q.w < 0.0 { -q } else { q }; self.rig.a.q[i] = (self.rig.a.q[i] * Quat::IDENTITY.lerp(q, w)).normalize(); } } }
        // The gun goes up with the view and a little further, or it would sink out of the picture.
        let punch = punch_at(demo, slot, tick); let more = if felt { (crate::recoil::shove(demo, slot, tick).up * 1.25 - (punch.vx + punch.ax * SCALE * TRACKING) * 1.1) * (self.kick - 1.0).max(0.0) } else { 0.0 };
        self.rig.solve((o.pitch + punch.ax * SCALE * third - more).clamp(-80.0, 80.0));
        // `SHOWN=<slot>`: what this player's body is told to do at every tick that is drawn, and where that brings hand and head.
        if std::env::var("SHOWN").is_ok_and(|s| s.parse() == Ok(slot)) { let at = |n: &str| sk.bones.iter().position(|b| b.name.eq_ignore_ascii_case(n)).map_or(Vec3::ZERO, |i| self.rig.g[i].t * 100.0); println!("shown {tick:.1} {} phase {:.3} punch {:.2} pitch {:.1} duck {:.2} speed {:.0} muzzle up {:.1} hand {:.1} head {:.1} left {:.1}", actions.iter().map(|a| format!("{}@{:.3}*{:.2}", a.clip, a.t, a.w)).collect::<Vec<_>>().join("+"), st.phase, punch.ax * SCALE, o.pitch, o.duck, st.speed, sk.wpn.map_or(0.0, |w| (self.rig.g[w].q * Vec3::X).y.asin().to_degrees()), at("hand_r"), at("head_0"), at("hand_l")); }
        let mut looks = None;
        if let Some(w) = w.filter(|_| self.within == Some(slot) && self.lifts && self.whose != Arms::Third && defuse < 0.0) { let (g, worn) = (&self.rig.g, self.worn); let eyes = sk.eyes.map_or(g[sk.head].t + vec3(0.0, 0.06, 0.0), |(l, r)| (g[l].t + g[r].t) * 0.5);
            let eye = if worn { sk.chest.map_or(eyes, |i| (g[i].matrix() * sk.back[i]).transform_point3(CHEST)) } else { eyes }; looks = Some((w.view_clips.clone(), eye, o.pitch * if worn { 0.85 } else { 1.0 })); }
        // The body holds a knife, a grenade or the bomb beside its hips, out of sight, and takes them out from behind. Seen from the body the hands do what those of the first person do. The bomb is planted by the body.
        let small = if match self.whose { Arms::Some => matches!(hold, "knife" | "grenade" | "c4"), Arms::First => st.climbing.abs() < 5.0 || matches!(hold, "knife" | "grenade" | "c4"), Arms::Third => false } { 1.0 - actions.iter().filter(|a| a.kind.starts_with("plant")).map(|a| a.w).fold(0.0f32, f32::max).min(1.0) } else { 0.0 };
        if let Some((l, p)) = looks.and_then(|(k, eye, pitch)| self.peer(demo, tick, slot, st, &k, eye, pitch, (small, matches!(hold, "knife" | "grenade" | "c4")))) { self.low = false; self.left = left_hand(demo, slot, tick); return (l, p); }
        // Two guns lie in two hands: where, only the clip of standing still says.
        if parts.as_ref().is_some_and(|p| p.borrow().sk.clips.contains_key("idle")) { actions.insert(0, Laid { kind: "idle", t: 0.0, w: 1.0, clip: String::new() }); }
        if let Some(t) = cocks { actions.push(Laid { kind: "prepare", t, w: (t / 0.04).min(1.0), clip: String::new() }); }
        self.low = low; self.left = left_hand(demo, slot, tick);
        (actions, parts)
    }

    /// Where shots take the gun of the first person just now, seen from where it rests.
    fn thrown_up(&mut self, demo: &Demo, tick: f64, slot: usize, k: &str) -> Option<Xf> {
        let hs = self.hands.sk.clone(); let clip = |c: &str| format!("{k}/{c}"); if !hs.clips.contains_key(&clip("shoot")) || !hs.clips.contains_key(&clip("idle")) { return None; } let w = hs.wpn?;
        let l: Vec<Laid> = hands_at(demo, slot, tick, &|c| hs.length(&clip(c)), &mut |_| None).into_iter().filter(|x| x.kind.starts_with("shoot")).collect(); if l.is_empty() { return Some(Xf::default()); }
        self.hands.start(&clip("idle"), 0.0, true); self.hands.solve(0.0); let rest = self.hands.g[w]; for x in &l { self.hands.over(&clip(x.kind), x.t, x.w, false, false); } self.hands.solve(0.0); Some(rest.inverse() * self.hands.g[w])
    }

    /// Looking at one's own weapon: the game has no movement of the body for that, because nobody else sees it. For a camera on the body the arms of the first person take over, which have the very same bones, at the same place before that camera.
    /// `much`: how far they do so with whatever else the hands are at; for a knife, a grenade and the bomb.
    /// Returns what the parts of the weapon do, and the clips that say so.
    fn peer(&mut self, demo: &Demo, tick: f64, slot: usize, st: &Stride, k: &str, eye: Vec3, pitch: f32, (much, light): (f32, bool)) -> Option<(Vec<Laid>, Option<Rc<RefCell<Rig>>>)> {
        let hs = self.hands.sk.clone(); let clip = |c: &str| format!("{k}/{c}"); if (much == 0.0 && !hs.clips.contains_key(&clip("look"))) || !hs.clips.contains_key(&clip("idle")) { return None; }
        let mut l = hands_at(demo, slot, tick, &|c| hs.length(&clip(c)), &mut |c| if matches!(k, "201" | "202" | "204") { hs.repeats(&clip(c)) } else { None }); let u = l.iter().filter(|x| x.kind.starts_with("look")).map(|x| x.w).fold(much, f32::max).min(1.0); if u < 0.002 { return None; }
        let time = (tick / demo.rate) as f32; let empty = much > 0.0 && demo.sample(tick, slot).is_some_and(|o| o.ammo == 0 && !o.also(extra::RELOADING)) && hs.clips.contains_key(&clip("idle_empty")); self.hands.start(&clip(if empty { "idle_empty" } else { "idle" }), time, true); for x in &l { self.hands.over(&clip(x.kind), x.t, x.w, false, false); } self.hands.solve(0.0);
        let own = demo.view_of(slot); let turn = Quat::from_rotation_x(pitch.to_radians()); let (at, lean, _) = if much > 0.0 { Self::swing(demo, tick, slot, st, 1.0) } else { (Vec3::ZERO, Quat::IDENTITY, 0.0) }; let half = Quat::from_rotation_y(std::f32::consts::PI);
        let e = Xf { q: turn * half * lean * half.conjugate(), t: eye + turn * (vec3(-own[1] - at.x, own[3] + at.y, own[2] - at.z) * UNIT) }; let from = self.camera_bone.map_or(Vec3::ZERO, |c| self.hands.g[c].t);
        // Hands that both hold it stay together; so do those that pull a pin or turn the thing over. With something light before the camera on the chest, the picture comes after the hands, not along with them.
        let both = if k == "404" || k.starts_with("knife_push") { 1.0 } else { l.iter().filter(|x| ["pin", "charge", "throw", "look", "draw"].iter().any(|n| x.kind.starts_with(n))).map(|x| x.w).fold(0.0f32, f32::max).min(1.0) }; let apart = 1.0 - both;
        let carried = (self.worn && light && self.loose > 0.0).then(|| (crate::carry::arms(demo, tick, slot, crate::carry::Gait { phase: st.phase, speed: st.speed, duck: demo.sample(tick, slot).map_or(0.0, |o| o.duck), air: st.air }, apart, self.loose * u), apart));
        self.borrowed = Some((Xf { q: turn, t: eye }, u, if !self.worn { 0.92 } else if light { 0.8 - 0.3 * self.loose.min(1.5) } else { 0.35 }, carried));
        let sk = self.rig.sk.clone(); let w = sk.wpn?; let there = |n: &str| hs.bones.iter().position(|b| b.name.eq_ignore_ascii_case(n)).map(|i| { let x = self.hands.g[i]; e * Xf { q: x.q, t: x.t - from } });
        let some = |a: Xf, b: Xf| Xf { q: crate::anim::mix(a.q, b.q, u), t: a.t.lerp(b.t, u) }; let was = self.rig.g.clone(); let gun = there("wpn")?; let now = some(was[w], gun);
        for j in sk.arms.iter() {
            for i in 0..sk.bones.len() {
                if !sk.within(i, j[0]) { continue; } let Some(to) = there(&sk.bones[i].name) else { continue }; let up = sk.bones[i].parent.max(0) as usize;
                // The hand keeps to the gun, and the fingers to the hand, also on the way there.
                self.rig.g[i] = if i == j[2] { now * some(was[w].inverse() * was[i], gun.inverse() * to) } else if sk.within(i, j[2]) { let Some(over) = there(&sk.bones[up].name) else { continue }; self.rig.g[up] * some(was[up].inverse() * was[i], over.inverse() * to) } else { some(was[i], to) };
            }
        }
        self.rig.g[w] = now; let parts = self.parts_rig(true, k); if parts.is_some() { l.insert(0, Laid { kind: "idle", t: time, w: 1.0, clip: String::new() }); } Some((l, parts))
    }

    /// The fall of a dead player, started from the pose, the speed and the push of the moment they died.
    fn fall(&mut self, demo: &Demo, slot: usize, dead: &Kill, _hit: &Collision) {
        let (key, rate, at) = ((slot, dead.k as i64), demo.rate, dead.k - 1.0);
        let Some(plan) = self.plan.clone() else { return };
        if self.falls.contains_key(&key) { return; }
        let Some(p) = demo.sample(at, slot).filter(|p| p.alive) else { return };
        // Speed in metres per second along the world's axes.
        let push = demo.rags[slot].iter().find(|r| (r.k - dead.k).abs() < rate);
        let v = push.and_then(|r| r.v).or_else(|| demo.sample(at - rate / 16.0, slot).filter(|q| q.alive).map(|q| [(p.x - q.x) * 16.0, (p.y - q.y) * 16.0, (p.z - q.z) * 16.0])).unwrap_or([0.0; 3]);
        let speed = v[0].hypot(v[1]);
        let st = Stride { speed: speed.min(300.0), angle: if speed > 15.0 { p.yaw - v[1].atan2(v[0]).to_degrees() } else { 0.0 }, phase: self.state[slot].as_ref().map_or(0.0, |s| s.phase), air: p.has(flag::AIRBORNE) as i32 as f32, ..Default::default() };
        let eq = demo.eq(p.weapon);
        let w = if eq != 0 { self.weapon(eq, demo.item_at(slot, at).as_deref(), false, p.team) } else { None };
        self.living(demo, at, slot, &p, &st, w.as_deref(), (at / rate) as f32);
        let base = Xf { q: Quat::from_rotation_y(p.yaw.to_radians()), t: to_world(p.x, p.y, p.z) };
        let start: Vec<Xf> = self.rig.g.iter().map(|g| base * *g).collect();
        let force = push.map(|r| r.f).filter(|f| f.iter().any(|x| *x != 0.0)).unwrap_or_else(|| { // no push on record: away from whoever fired
            let (s, c) = p.yaw.to_radians().sin_cos();
            let mut d = [-c, -s, 0.1];
            if dead.a >= 0 && dead.a != slot as i32 { if let Some(q) = demo.sample(at, dead.a as usize) { let l = (p.x - q.x).hypot(p.y - q.y); if l > 0.0 { d[0] = (p.x - q.x) / l; d[1] = (p.y - q.y) / l; } } }
            d.map(|x| x * 16000.0)
        });
        let struck = STRUCK[if dead.hs { 1 } else { demo.last_hurt(slot, dead.k + 2.0, 8.0).map_or(0, |h| h.g) }.min(8)];
        let local = self.rig.sk.bones.iter().enumerate().map(|(i, b)| if b.parent < 0 { start[i] } else { start[b.parent as usize].inverse() * start[i] }).collect();
        let body = Ragdoll::new(plan.clone(), &start, &Push { velocity: to_world(v[0], v[1], v[2]), part: plan.by.get(struck).copied(), force: to_world(force[0], force[1], force[2]) });
        if self.falls.len() > 60 { if let Some(k) = self.falls.iter().min_by_key(|f| f.1.used).map(|f| *f.0) { self.falls.remove(&k); } }
        self.falls.insert(key, Fall { body, local, used: self.stamp });
    }

    /// Where a dead player's body lies, for the camera; nothing while they live.
    pub fn body_at(&self, slot: usize, dead: &Kill, t: f64) -> Option<Vec3> { let f = self.falls.get(&(slot, dead.k as i64))?; Some(f.body.at(t, *self.plan.as_ref()?.by.get("pelvis")?).t) }

    /// Name under which the first-person clips, and with them the sounds, of the weapon in a player's hands are kept.
    pub fn hand_key(&mut self, demo: &Demo, tick: f64, slot: usize) -> String {
        let Some(o) = demo.sample(tick, slot).filter(|o| o.alive) else { return String::new() };
        let eq = demo.eq(o.weapon);
        if eq == 0 { return String::new(); }
        self.weapon(eq, demo.item_at(slot, tick).as_deref(), Some(slot) == self.eyes, o.team).map_or(String::new(), |w| w.view_clips.clone())
    }
    pub fn view_clips(&self) -> Rc<Skeleton> { self.hands.sk.clone() }
    pub fn view_length(&self, clip: &str) -> f32 { self.hands.sk.length(clip) }

    /// How a weapon follows: it swings with the steps, `much` times as far as in the first person of the game, sinks back a little while running, and lags a tenth of a second behind the view.
    /// Returns the way to the right, up and back in inches, the lean, and what of the way to the right is lag.
    fn swing(demo: &Demo, tick: f64, slot: usize, st: &Stride, much: f32) -> (Vec3, Quat, f32) {
        let rate = demo.rate; let bob = { let w = |p: f32| 0.3 + 0.7 * (p * std::f32::consts::TAU).sin(); let run = ((st.speed - 90.0) / 125.0).clamp(0.0, 1.0); let air = 1.0 - 0.8 * st.air; let low = 1.9 * run * run * (3.0 - 2.0 * run); [st.speed * 0.00625 * 0.16 * air * w(st.swing) - low, st.speed * 0.00625 * 0.33 * air * w(st.swing * 0.5) - low] };
        let bob = bob.map(|b| b * much);
        let lag = demo.smooth(tick - rate * 0.1, slot).zip(demo.smooth(tick, slot)).map_or(Vec3::ZERO, |(a, b)| { let (dy, dp) = (wrap(b.1 - a.1).to_radians().clamp(-1.2, 1.2), (b.2 - a.2).to_radians().clamp(-1.2, 1.2)); vec3(dp.cos() * dy.sin(), dp.sin(), dp.cos() * dy.cos() - 1.0) * 1.6 }); // right, up, back
        (vec3(lag.x + bob[1] * 0.2, lag.y + bob[0] * 0.1, lag.z - bob[0] * 0.4), Quat::from_euler(glam::EulerRot::YXZ, (-bob[1] * 0.3).to_radians(), (bob[0] * 0.4).to_radians(), (-bob[0] * 0.5).to_radians()), lag.x)
    }

    /// Hands and weapon of the player whose eyes the camera uses.
    /// `sight`: where a scope has to be, if they aim with a rifle that has one.
    pub fn view(&mut self, demo: &Demo, tick: f64, slot: usize, camera: &Camera, probes: &Probes, sight: Option<Sight>) {
        self.eyes = Some(slot);
        let Some(o) = demo.sample(tick, slot).filter(|o| o.alive) else { return };
        let (eq, item, rate) = (demo.eq(o.weapon), demo.item_at(slot, tick), demo.rate); let item = item.as_deref();
        if eq == 0 || (o.has(flag::SCOPED) && ![307, 308].contains(&eq)) { return; }
        let Some(w) = self.weapon(eq, item, true, o.team) else { return };
        let (sk, k) = (self.hands.sk.clone(), w.view_clips.as_str());
        let clip = |c: &str| format!("{k}/{c}");
        if !sk.clips.contains_key(&clip("idle")) { return; }
        let (shells, time) = (matches!(k, "201" | "202" | "204"), (tick / rate) as f32);
        let idle = if o.ammo == 0 && !o.also(extra::RELOADING) && sk.clips.contains_key(&clip("idle_empty")) { "idle_empty" } else { "idle" };
        self.hands.start(&clip(idle), time, true);
        let mut actions = hands_at(demo, slot, tick, &|c| sk.length(&clip(c)), &mut |c| if shells { sk.repeats(&clip(c)) } else { None });
        for x in &actions { self.hands.over(&clip(x.kind), x.t, x.w, false, false); }
        self.volume = probes.at(camera.eye); self.meter = if eq == crate::zeus::ZEUS { crate::zeus::meter(demo, slot, tick) } else { [0.9, 1.0] }; self.wet = self.damp.get(slot).map_or([0.0; 3], |d| d.dry_legs());
        self.hands.solve(0.0);
        let mut g = std::mem::take(&mut self.hands.g);
        // The clips are authored around their own camera bone (or the origin); that point goes to the real camera.
        let world = camera.view().inverse();
        // The camera follows only part of the recoil. The gun points where the bullets go, so it climbs the rest of the way.
        let (kick, rest) = (punch_at(demo, slot, tick), (SCALE * (1.0 - TRACKING)).to_radians());
        let st = self.state.get(slot).cloned().flatten().unwrap_or_default();
        let (own, inch) = (demo.view_of(slot), UNIT); let (sway, lean, lag) = Self::swing(demo, tick, slot, &st, 1.0);
        let hold = (vec3(own[1], own[3], -own[2]) + sway) * inch;
        // Whoever plays left-handed sees everything the other way round.
        self.mirrored = demo.lefts.get(slot).copied().unwrap_or(false); let hold = if self.mirrored { vec3(hold.x - 2.0 * lag * inch, hold.y, hold.z) } else { hold };
        let world_ = if self.mirrored { world * Mat4::from_scale(vec3(-1.0, 1.0, 1.0)) } else { world }; let kick_ = if self.mirrored { -kick.ay } else { kick.ay };
        let root = world_ * Mat4::from_rotation_y(kick_ * rest) * Mat4::from_rotation_x(-kick.ax * rest) * Mat4::from_rotation_translation(lean, hold) * Mat4::from_rotation_y(std::f32::consts::PI) * Mat4::from_translation(self.camera_bone.map_or(Vec3::ZERO, |c| -g[c].t));
        let parts = self.parts_rig(true, k);
        if parts.is_some() { actions.insert(0, Laid { kind: idle, t: time, w: 1.0, clip: String::new() }); }
        let bare = bare_muzzle(demo, slot, tick);
        self.low = false; self.left = left_hand(demo, slot, tick);
        let row = self.row; let mut hang = self.arm(&w, root * g[sk.wpn.unwrap_or(0)].matrix(), parts.as_ref(), Some(&actions), bare);
        if let (Some(s), Some(glass), true) = (sight, crate::scope::glass(eq, w.body == "body_hd"), row < ROWS) { hang = self.bring(row, hang, &s, glass, root, &mut g, &sk, true); }
        if let Some(f) = self.outfit(demo, tick, slot, o.team) { for x in self.wardrobe(&f, true) { self.dress(&x, &g, root, [0.0; 3]); } }
        self.gun = hang;
        if eq == crate::zeus::ZEUS { self.muzzle = Some(hang.transform_point3(crate::zeus::FRONT)); }
        if self.marked == Some(slot) { let arm = sk.arms.iter().map(|a| (root.transform_point3(g[a[2]].t), root.transform_point3(g[a[1]].t))).collect::<Vec<_>>(); self.hold = crate::marks::Hold::new(hang, self.muzzle, &arm, world.transform_vector3(Vec3::Y), self.mirrored != (eq == 6 && self.left), true); }
        self.hands.g = g;
        if let Some(tip) = self.muzzle {
            // The same spot for the world's own lens: tracers start there.
            let (mut q, k) = (camera.view().transform_point3(tip), (camera.fov.to_radians() / 2.0).tan() / (camera.hands.to_radians() / 2.0).tan());
            q.x *= k; q.y *= k; self.tip = Some(world.transform_point3(q));
            // The flash of a shot, a new shape every time. Silencers hide all but a glimmer.
            if let Some(s) = demo.last_shot(slot, tick).filter(|s| s.w == o.weapon && eq < 400) {
                let since = ((tick - s.k) / rate) as f32;
                if since < 0.05 { let quiet = eq == 107 || ([9, 305].contains(&eq) && !bare); self.flash = Some(Flash { at: tip.extend(flash_size(eq, quiet) * (0.8 + (s.k as i64 * 7 % 5) as f32 * 0.1)), turn: (s.k * 2.4 % std::f64::consts::TAU) as f32, glare: if quiet { 0.4 } else { 0.85 } * (1.0 - since / 0.05) }); }
            }
        }
        self.extras(&w, item, hang, true); self.wet = [0.0; 3]; self.meter = [0.9, 1.0];
    }

    // ---- drawing ---------------------------------------------------------------------------

    /// Which variant of the shader a piece needs now, as bits.
    fn variant(p: &Piece) -> u32 {
        let normal = p.tex[1].as_ref().filter(|t| t.ready());
        let on = |b: bool, n: u32| (b as u32) << n;
        on(p.kind != Kind::Rigid, 0) | on(p.kind == Kind::Parts, 1) | on(p.view, 2) | on(p.geo.info.mat.cut.is_some_and(|c| c != 0.0), 3) | on(normal.is_some_and(|t| t.format.get() != "bc5"), 4) | on(p.skin.borrow().0.is_some(), 5) | on(p.stick.as_ref().is_some_and(|s| s.ready.get()), 6) | on(p.digits.is_some(), 7) | on(p.geo.info.mat.glow.is_some(), 8) | on(p.geo.info.mat.liquid.is_some(), 9) | on(p.geo.info.mat.clear.is_some(), 10) | on(p.geo.info.mat.name.ends_with("chargemeter"), 11)
    }

    fn defines(bits: u32) -> Defines { ["SKINNED", "PARTS", "VIEW", "MASK", "ROUGH_B", "COMPOSED", "STICKERS", "DISPLAY", "FLAME", "LIQUID", "CLEAR", "METER"].iter().enumerate().filter(|(i, _)| bits >> i & 1 != 0).map(|(_, n)| (n.to_string(), 1)).collect() }
    fn depth_defines(p: &Piece, bits: u32, eyes: bool) -> Defines { [("SKINNED", p.kind != Kind::Rigid), ("PARTS", p.kind == Kind::Parts), ("VIEW", eyes && p.view), ("FRONT", eyes && !p.view), ("MASK", bits & 8 != 0), ("METER", bits & 2048 != 0)].into_iter().filter(|x| x.1).map(|x| (x.0.to_string(), 1)).collect() }

    fn make(&self, p: &Piece, bits: u32, programs: &mut Programs) -> Result<()> {
        let mut d = Actors::defines(bits); if !p.view { d.insert("FRONT".into(), 1); }
        let program = programs.get(VERTEX, FRAGMENT, &d)?;
        let (mut b, m) = (program.block(), &p.geo.info.mat);
        b.set("uTint", if bits & 32 != 0 { &[1.0; 3] } else { &m.tint }); b.set("uCut", &[m.cut.unwrap_or(0.5)]); b.set("uRough", &[m.roughness.filter(|r| *r != 0.0).unwrap_or(0.6)]);
        if let Some(d) = &p.digits { b.set("uCell", d); } b.set("uWrung", &p.wrung[..8]); b.set("uElbow", &p.wrung[8..16]); b.set("uAlong", &p.wrung[16..]);
        if let Some(g) = &m.glow { b.set("uGlow", g); } if let Some(c) = m.clear { b.set("uClear", &[c]); }
        if let (Some(l), Some(x)) = (&m.liquid, &m.bottle) { b.set("uLiquid", l); b.set("uBottle", &x[..3]); b.set("uAxis", &x[3..]); }
        if let (Some(s), true) = (&p.stick, bits & 64 != 0) {
            let l = s.pictures.borrow(); let l = l.as_ref().unwrap();
            let (mut at, mut finish, mut tint, mut bias) = (vec![], vec![], vec![], vec![]);
            for i in 0..5 {
                let (e, x) = (s.list.get(i), s.infos.get(i).and_then(|x| x.value.get()));
                let v = |k: usize| e.and_then(|e| e.get(k)).copied().unwrap_or(0.0);
                let place = s.places.get(v(1) as usize).or(s.places.first()).filter(|_| x.is_some() && l.0.get(i).is_some_and(|t| t.as_ref().is_some_and(|t| t.ready())));
                at.extend(place.map_or([0.0; 4], |p| [p[0] + v(5), p[1] + v(6), p[2] / if v(3) != 0.0 { v(3) } else { 1.0 }, (p[3] + v(4)).to_radians()]));
                finish.extend([v(2), x.is_some_and(|x| x.holo) as i32 as f32, x.is_some_and(|x| x.metal) as i32 as f32, x.map_or(1.0, |x| x.scrape)]); tint.extend(x.map_or([1.0; 3], |x| x.tint)); bias.extend(x.map_or([1.0; 2], |x| x.bias));
            }
            b.set("uStick", &at); b.set("uFinish", &finish); b.set("uStickTint", &tint); b.set("uBias", &bias);
        }
        *p.made.borrow_mut() = Some((bits, program, b));
        Ok(())
    }

    /// Makes the shader of everything that is there, so that nothing has to wait for one when it first comes into view.
    pub fn compile(&self, programs: &mut Programs) -> Result<()> {
        // All begun first, so that the driver works on many at the same time.
        for p in self.sets.values().flat_map(|s| &s.pieces) { let bits = Actors::variant(p); if p.made.borrow().as_ref().is_none_or(|m| m.0 != bits) { programs.begin(VERTEX, FRAGMENT, &Actors::defines(bits))?; } if bits & 0x700 == 0 { for eyes in [false, true] { programs.begin(VERTEX, DEPTH, &Actors::depth_defines(p, bits, eyes))?; } } }
        for p in self.sets.values().flat_map(|s| &s.pieces) { let bits = Actors::variant(p); if p.made.borrow().as_ref().is_none_or(|m| m.0 != bits) { self.make(p, bits, programs)?; } }
        Ok(())
    }

    /// Hands the bones that were put in place to the graphics card.
    pub fn upload(&mut self) {
        if self.row > self.rows_sent {
            let (from, n) = (self.rows_sent, self.row - self.rows_sent);
            unsafe { gl::TextureSubImage2D(self.bones, 0, 0, from as i32, (BONES * 3) as i32, n as i32, gl::RGBA, gl::FLOAT, self.data[from * BONES * 12..].as_ptr() as *const _); }
            self.rows_sent = self.row;
        }
    }

    /// The depth alone of everything solid: from the sun, or ahead of the colours from the camera.
    pub fn dark(&mut self, stream: &mut Stream, programs: &mut Programs, what: Dark) -> Result<()> {
        let sets: Vec<Rc<Set>> = self.sets.values().filter(|s| s.used.get() == self.stamp).cloned().collect();
        unsafe { gl::BindVertexArray(self.vao); }
        let (mut program, eyes) = (0, what == Dark::Eyes);
        for p in sets.iter().flat_map(|s| &s.pieces) {
            // Nothing one can see through, and ahead of the colours nothing that is cut out either.
            let bits = Actors::variant(p); let cut = bits & 8 != 0;
            if bits & 0x700 != 0 || cut && eyes || !eyes && p.view != (what == Dark::Hands) { continue; }
            let mut l = p.list.borrow().clone(); if what == Dark::Bodies { l.extend(p.dark.borrow().iter().copied()); }
            if l.is_empty() { continue; }
            let slot = eyes as usize; let known = p.depth.borrow()[slot].clone();
            let prog = match known { Some((b, prog)) if b == bits => prog, _ => { let prog = programs.get(VERTEX, DEPTH, &Actors::depth_defines(p, bits, eyes))?; p.depth.borrow_mut()[slot] = Some((bits, prog.clone())); prog } };
            unsafe {
                if program != prog.id { gl::UseProgram(prog.id); program = prog.id; if let Some(u) = prog.unit("tBones") { gl::BindTextureUnit(u as u32, self.bones); } }
                if cut || eyes && !p.view && p.kind == Kind::Skinned { let mut b = prog.block(); b.set("uWrung", &p.wrung[..8]); b.set("uElbow", &p.wrung[8..16]); b.set("uAlong", &p.wrung[16..]); b.set("uCut", &[p.geo.info.mat.cut.unwrap_or(0.5)]); let at = stream.put(&b.bytes, 256); gl::BindBufferRange(gl::UNIFORM_BUFFER, 1, stream.id, at as isize, b.bytes.len() as isize); if let Some(u) = prog.unit("tColor") { gl::BindTextureUnit(u as u32, p.tex[0].as_ref().map_or(self.white, |t| t.or(self.white))); } }
                if p.two || !eyes || p.view && self.mirrored { gl::Disable(gl::CULL_FACE); } else { gl::Enable(gl::CULL_FACE); }
            }
            self.instances(stream, p, &l);
        }
        Ok(())
    }

    /// Where the joints of somebody were in the last picture.
    pub fn joints(&self, slot: usize) -> Option<Vec<Vec3>> { let b = self.bodies.get(&slot)?; Some(b.iter().zip(&self.rig.sk.back).map(|(m, k)| (*m * k.inverse()).w_axis.truncate()).collect()) }
    pub fn bone_names(&self) -> Vec<String> { self.rig.sk.bones.iter().map(|b| b.name.to_lowercase()).collect() }

    /// Everything put in place since `begin`. Players behind walls shine through when `ghosts` is set.
    pub fn draw(&mut self, d: &mut Drawing, world: &World, programs: &mut Programs, ghosts: bool) -> Result<()> {
        self.drawn = 0;
        self.upload();
        let sets: Vec<Rc<Set>> = self.sets.values().filter(|s| s.used.get() == self.stamp).cloned().collect();
        let mut list = vec![];
        for p in sets.iter().flat_map(|s| &s.pieces) {
            if p.list.borrow().is_empty() { continue; }
            let bits = Actors::variant(p);
            if p.made.borrow().as_ref().is_none_or(|m| m.0 != bits) { self.make(p, bits, programs)?; }
            // What one can see through comes after everything solid, and flames last.
            let pass = if bits & 0x100 != 0 { 2 } else if bits & 0x600 != 0 { 1 } else { 0 };
            list.push((p.made.borrow().as_ref().unwrap().1.id, p, pass));
        }
        list.sort_by_key(|x| (x.2, x.0));
        let light = world.light.as_ref().context("no light")?;
        unsafe { gl::BindVertexArray(self.vao); gl::Enable(gl::DEPTH_TEST); gl::DepthFunc(gl::LEQUAL); gl::DepthMask(1); gl::Disable(gl::BLEND); }
        if ghosts {
            unsafe { gl::UseProgram(self.ghost.id); gl::BindTextureUnit(self.ghost.unit("tBones").unwrap_or(0) as u32, self.bones); gl::DepthFunc(gl::GREATER); gl::DepthMask(0); gl::Enable(gl::BLEND); gl::BlendFuncSeparate(gl::SRC_ALPHA, gl::ONE_MINUS_SRC_ALPHA, gl::ONE, gl::ONE_MINUS_SRC_ALPHA); gl::Enable(gl::CULL_FACE); }
            for (_, p, _) in list.iter().filter(|x| x.1.kind == Kind::Skinned && !x.1.view) { self.instances(d.stream, p, &p.list.borrow()); }
            unsafe { gl::DepthFunc(gl::LEQUAL); gl::DepthMask(1); gl::Disable(gl::BLEND); }
        }
        let (mut program, mut layer) = (0, 0);
        for (id, p, pass) in &list {
            if *pass != layer { layer = *pass; unsafe { gl::Enable(gl::BLEND); if layer == 2 { gl::DepthMask(0); gl::BlendFunc(gl::ONE, gl::ONE); } else { gl::BlendFuncSeparate(gl::SRC_ALPHA, gl::ONE_MINUS_SRC_ALPHA, gl::ONE, gl::ONE_MINUS_SRC_ALPHA); } } }
            let made = p.made.borrow(); let (_, prog, block) = made.as_ref().unwrap();
            let skin = p.skin.borrow();
            unsafe {
                if program != *id { gl::UseProgram(*id); program = *id; }
                for (i, n) in prog.samplers.iter().enumerate() {
                    let own = |k: usize, d: u32| p.tex[k].as_ref().map_or(d, |t| t.or(d));
                    let t = match n.as_str() {
                        "tBones" => self.bones, "tColor" => skin.0.as_ref().map_or_else(|| own(0, self.white), |s| s.color), "tNormal" => own(1, self.flat), "tAo" => own(2, self.white), "tMetal" => skin.0.as_ref().map_or_else(|| own(3, self.black), |s| s.surface),
                        "tScratch" => p.stick.as_ref().and_then(|s| s.pictures.borrow().as_ref()?.1.as_ref().map(|t| t.or(self.white))).unwrap_or(self.white),
                        n if n.starts_with("tStick") => p.stick.as_ref().and_then(|s| s.pictures.borrow().as_ref()?.0.get((n.as_bytes()[6] - b'0') as usize)?.as_ref().map(|t| t.or(self.black))).unwrap_or(self.black),
                        n => light.texture(n),
                    };
                    gl::BindTextureUnit(i as u32, t);
                }
                let at = d.stream.put(&block.bytes, 256);
                gl::BindBufferRange(gl::UNIFORM_BUFFER, 1, d.stream.id, at as isize, block.bytes.len() as isize);
                if p.two { gl::Disable(gl::CULL_FACE); } else { gl::Enable(gl::CULL_FACE); }
                gl::FrontFace(if p.view && self.mirrored { gl::CW } else { gl::CCW });
            }
            self.instances(d.stream, p, &p.list.borrow());
        }
        unsafe { gl::FrontFace(gl::CCW); if layer > 0 { gl::Disable(gl::BLEND); gl::DepthMask(1); } }
        Ok(())
    }

    fn instances(&mut self, stream: &mut Stream, p: &Piece, l: &[Copy1]) {
        let bytes = unsafe { std::slice::from_raw_parts(l.as_ptr() as *const u8, std::mem::size_of_val(l)) };
        let at = stream.put(bytes, 16);
        unsafe {
            gl::VertexArrayVertexBuffer(self.vao, 0, p.geo.vertices, 0, 36); gl::VertexArrayVertexBuffer(self.vao, 1, stream.id, at as isize, size_of::<Copy1>() as i32); gl::VertexArrayElementBuffer(self.vao, p.geo.indices);
            gl::DrawElementsInstanced(gl::TRIANGLES, p.geo.count, gl::UNSIGNED_INT, std::ptr::null(), l.len() as i32);
        }
        self.drawn += 1;
    }

    /// The flash at the end of the camera's own barrel, over everything that is solid.
    pub fn draw_flash(&mut self, d: &mut Drawing) {
        let Some(f) = self.flash else { return };
        let (p, block) = &self.flash_with;
        let mut b = block.clone();
        b.set("uAt", &f.at.to_array()); b.set("uTurn", &[f.turn]); b.set("uGlare", &[f.glare]);
        let at = d.stream.put(&b.bytes, 256);
        unsafe {
            gl::UseProgram(p.id); gl::BindBufferRange(gl::UNIFORM_BUFFER, 1, d.stream.id, at as isize, b.bytes.len() as isize);
            if let Some(u) = p.unit("tPicture") { gl::BindTextureUnit(u as u32, self.flash_picture.as_ref().map_or(self.black, |t| t.or(self.black))); }
            gl::Enable(gl::DEPTH_TEST); gl::DepthMask(0); gl::Disable(gl::CULL_FACE); gl::Enable(gl::BLEND); gl::BlendFunc(gl::ONE, gl::ONE);
        }
        self.screen.square();
        unsafe { gl::DepthMask(1); gl::Disable(gl::BLEND); }
    }

    pub fn sizes(&self) -> (usize, usize) { (self.sets.len(), self.skins.count()) }
}
