//! Holds a parsed demo: what everybody did at every tick, and everything that happened.
use anyhow::{Context, Result, bail};
use serde::Deserialize;
use serde_json::Value;
use std::collections::HashMap;
use std::io::{BufReader, Read, Write};
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};

pub const RECORD: usize = 28;
pub const STREAM_VERSION: u32 = 11; // what the parsers write

pub mod flag { pub const PRESENT: u8 = 1; pub const ALIVE: u8 = 2; pub const AIRBORNE: u8 = 8; pub const SCOPED: u8 = 16; pub const WALKING: u8 = 32; pub const DEFUSING: u8 = 64; pub const HELMET: u8 = 128; }
pub mod extra { pub const BOMB: u8 = 4; pub const KIT: u8 = 8; pub const RELOADING: u8 = 32; pub const LADDER: u8 = 128; }

/// First index whose tick is greater than `tick` in a list sorted by tick.
pub fn after<T: At>(list: &[T], tick: f64) -> usize { list.partition_point(|e| e.k() <= tick) }
pub trait At { fn k(&self) -> f64; }

fn no() -> i32 { -1 }

/// Anything that happened. Which parts are filled in depends on the kind.
#[derive(Deserialize, serde::Serialize, Clone, Debug, Default)]
#[serde(default)]
pub struct Event {
    pub t: String, pub k: f64, #[serde(default = "no")] pub p: i32, #[serde(default = "no")] pub a: i32, pub v: Who, pub w: Value, pub s: Value, pub id: Value, pub i: i32, pub g: Value, pub d: f32, pub h: f32, pub x: f32, pub y: f32, pub z: i32, pub f: [f32; 3], pub at: [f32; 3], pub c: [f32; 3],
    pub pos: [f32; 3], pub path: Vec<[f32; 4]>, pub pts: Vec<[f32; 3]>, pub kind: String, pub hs: bool, pub wall: bool, pub smoke: bool, pub noscope: bool, pub blind: bool, pub fa: bool, pub names: Vec<String>, pub win: i32, pub why: i32, pub limit: f64, pub rate: f64, pub site: Value, pub off: Value,
    #[serde(rename = "eq")] pub eq: i32, pub name: String, pub steam: String, pub bot: bool, pub slot: i32, pub def: i32, pub kit: i32, pub mesh: i32, pub model: String, pub seed: i32, pub wear: f32, pub stickers: Vec<Vec<f32>>, pub st: Option<i32>, pub charm: Vec<f32>, pub agent: String, pub gloves: Option<Gloves>, pub text: String,
}
impl At for Event { fn k(&self) -> f64 { self.k } }
impl Event {
    pub fn weapon(&self) -> usize { self.w.as_u64().unwrap_or(0) as usize }
    pub fn numbers(&self) -> Vec<f32> { self.s.as_array().map(|l| l.iter().map(|x| x.as_f64().unwrap_or(0.0) as f32).collect()).unwrap_or_default() }
    pub fn part(&self) -> usize { self.g.as_u64().unwrap_or(0) as usize }
    pub fn key(&self) -> String { match &self.id { Value::String(s) => s.clone(), v => v.to_string() } }
}

#[derive(Deserialize, serde::Serialize, Clone, Debug, Default, PartialEq)]
#[serde(default)]
pub struct Gloves { pub def: i32, pub kit: i32, pub seed: i32, pub wear: f32 }

/// Whom something happened to; for a falling body its speed stands in the same place.
#[derive(Clone, Copy, Debug)]
pub struct Who { pub slot: i32, pub speed: Option<[f32; 3]> }
impl Default for Who { fn default() -> Who { Who { slot: -1, speed: None } } }
impl serde::Serialize for Who { fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> { match self.speed { Some(v) => v.serialize(s), None => self.slot.serialize(s) } } }
impl<'de> Deserialize<'de> for Who {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Who, D::Error> {
        let v = Value::deserialize(d)?;
        Ok(Who { slot: v.as_i64().unwrap_or(-1) as i32, speed: v.as_array().filter(|l| l.len() == 3).map(|l| [0, 1, 2].map(|i| l[i].as_f64().unwrap_or(0.0) as f32)) })
    }
}

/// Skin details of a weapon or a pair of gloves.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Item { pub def: i32, pub kit: i32, pub mesh: i32, pub seed: i32, pub wear: f32, pub stickers: Vec<Vec<f32>>, pub st: Option<i32>, pub charm: Vec<f32> }

#[derive(Clone, Debug, Default)]
pub struct Player { pub name: String, pub steam: String, pub bot: bool }
#[derive(Clone, Debug, Default)]
pub struct Weapon { pub eq: i32, pub name: String }
#[derive(Clone, Debug, Default)]
pub struct Round { pub k: f64, pub n: usize, pub limit: f64, pub live: Option<f64>, pub end: Option<f64>, pub win: i32, pub why: i32, pub planted: Option<f64>, pub site: String }
impl At for Round { fn k(&self) -> f64 { self.k } }
#[derive(Clone, Copy, Debug)]
pub struct Mark { pub k: f64, pub i: i32 }
impl At for Mark { fn k(&self) -> f64 { self.k } }
#[derive(Clone, Debug)]
pub struct Look { pub k: f64, pub agent: String, pub gloves: Option<Gloves> }
impl At for Look { fn k(&self) -> f64 { self.k } }
#[derive(Clone, Debug)]
pub struct Bag { pub k: f64, pub w: Vec<usize> }
impl At for Bag { fn k(&self) -> f64 { self.k } }
#[derive(Clone, Copy, Debug)]
pub struct Kick { pub k: f64, pub x: f32, pub y: f32, pub h: bool }
impl At for Kick { fn k(&self) -> f64 { self.k } }
#[derive(Clone, Copy, Debug)]
pub struct Rest { pub k: f64, pub s: [f32; 6] }
impl At for Rest { fn k(&self) -> f64 { self.k } }
/// A weapon nobody holds, from when it was let go to when somebody took it.
#[derive(Clone, Debug)]
pub struct Lying { pub w: usize, pub i: i32, pub k: f64, pub end: f64, pub path: Vec<Rest> }
#[derive(Clone, Copy, Debug)]
pub struct Shot { pub k: f64, pub w: usize, pub p: usize, /// How far off the aim it went, in degrees, where that is known.
    pub off: [f32; 2] }
impl At for Shot { fn k(&self) -> f64 { self.k } }
#[derive(Clone, Copy, Debug)]
pub struct Rag { pub k: f64, pub f: [f32; 3], pub v: Option<[f32; 3]> }
/// A hit taken, with the side it came from: 0 front, 1 left, 2 right, 3 behind.
#[derive(Clone, Copy, Debug)]
pub struct Hurt { pub k: f64, pub a: i32, pub v: i32, pub w: usize, pub g: usize, pub d: f32, pub side: u8 }
impl At for Hurt { fn k(&self) -> f64 { self.k } }
#[derive(Clone, Debug)]
pub struct Kill { pub k: f64, pub a: i32, pub v: i32, pub s: i32, pub w: usize, pub hs: bool, pub wall: bool, pub smoke: bool, pub noscope: bool, pub blind: bool }
impl At for Kill { fn k(&self) -> f64 { self.k } }
#[derive(Clone, Debug, Default)]
pub struct Blaze { pub list: Vec<(f64, Vec<[f32; 3]>)>, pub end: f64 }

struct Chunk { n: usize, slots: usize, ticks: Vec<i32>, data: Vec<u8> }

/// State of one player at one moment.
#[derive(Clone, Copy, Debug, Default)]
pub struct State { pub x: f32, pub y: f32, pub z: f32, pub yaw: f32, pub pitch: f32, pub hp: u8, pub armor: u8, pub weapon: usize, pub flags: u8, pub extra: u8, pub team: u8, pub alive: bool, pub flash: f32, pub ammo: u8, pub reserve: u8, pub money: u16, pub duck: f32 }
impl State { pub fn has(&self, bit: u8) -> bool { self.flags & bit != 0 } pub fn also(&self, bit: u8) -> bool { self.extra & bit != 0 } }

#[derive(Clone, Debug, Default)]
pub struct Meta { pub id: String, pub file: PathBuf, pub name: String, pub game: String, pub map: String, pub date: i64, pub size: u64 }

#[derive(Default)]
pub struct Demo {
    /// What players have set up for themselves, as far as the demo tells: hands, their side, and the crosshair.
    pub views: Vec<Option<[f32; 4]>>, pub lefts: Vec<bool>, pub crosses: Vec<Option<crate::own::Cross>>,
    pub meta: Meta, pub map: String, pub rate: f64, chunks: Vec<Chunk>, pub frames: usize, pub first: f64, pub last: f64, pub players: Vec<Player>, pub weapons: Vec<Weapon>, pub rounds: Vec<Round>, pub items: HashMap<i32, std::sync::Arc<Item>>, /// What is to be seen instead of some of it.
    pub swaps: std::sync::RwLock<crate::swaps::Swaps>, pub holds: Vec<Vec<Mark>>, pub looks: Vec<Vec<Look>>, pub bags: Vec<Vec<Bag>>,
    pub acts: Vec<Vec<crate::action::Act>>, pub hurts: Vec<Vec<Hurt>>, pub rags: Vec<Vec<Rag>>, pub lying: Vec<Lying>, pub zooms: Vec<Vec<Mark>>, pub kicks: Vec<Vec<Kick>>, pub shots: Vec<Vec<Shot>>, pub fire: Vec<Shot>, pub kills: Vec<Kill>, pub blinds: Vec<Vec<Blind>>, pub blazes: Vec<Blaze>, pub other: HashMap<String, Vec<Event>>, pub error: String,
}

/// A time without sight after a flashbang, in ticks and seconds. How long it is, the server has worked out from the angle, the distance and whatever was in between. `first`: when the first of several began that ran into each other.
#[derive(Clone, Copy, Debug)]
pub struct Blind { pub k: f64, pub end: f64, pub s: f64, pub first: f64 }
/// Until the white is complete, in seconds, and how long before the end it begins to fade. Both from the game's client.
const BUILD_UP: f64 = 0.17 / 1.8;
const CERTAIN: f64 = 3.0;
impl Blind {
    /// How strong the white is, and the picture that the flash has burnt in.
    fn light(&self, tick: f64, rate: f64) -> [f32; 2] {
        let t = (tick - self.k) / rate; let left = (self.s - t).max(0.0);
        if self.first == self.k && t < BUILD_UP { return [(t / BUILD_UP) as f32; 2]; }
        [(left / CERTAIN).min(1.0).powi(2) as f32, (left / self.s).min(1.0) as f32]
    }
}

fn slot<T: Default>(v: &mut Vec<T>, i: usize) -> &mut T { if v.len() <= i { v.resize_with(i + 1, T::default); } &mut v[i] }

/// How far reading has come, seen from other threads.
#[derive(Default)]
pub struct Progress { pub rounds: AtomicU32, pub stop: AtomicBool }

impl Demo {
    /// Reads a demo from the cache, or lets the parser read the game's file and keeps the result for the next time.
    pub fn load(home: &Path, meta: Meta, progress: &Progress) -> Result<Demo> {
        let (ready, done) = (crate::library::parsed(home, &meta.id), crate::library::to_parse(home, &meta.id));
        let own = { let (home, meta) = (home.to_path_buf(), meta.clone()); std::thread::spawn(move || crate::own::read(&home, &meta)) };
        let mut d = Demo { map: meta.map.clone(), rate: if meta.game == "csgo" { 128.0 } else { 64.0 }, ..Default::default() };
        let mut open = Opened::default();
        if let Some(f) = ready.and_then(|p| std::fs::File::open(p).ok()) {
            d.read(&mut BufReader::with_capacity(1 << 20, f), None, &mut open, progress)?;
        } else {
            std::fs::create_dir_all(done.parent().unwrap())?;
            // The current parser reads CS2 demos. Where it cannot, the last version that read both games may still know an old one.
            let list: &[&str] = if meta.game == "csgo" { &["parse-csgo.exe"] } else { &["parse-cs2.exe", "parse-csgo.exe"] };
            for (i, exe) in list.iter().enumerate() {
                let part = done.with_extension(format!("{}.part", std::process::id()));
                let mut child = Command::new(home.join("bin").join(exe)).arg(&meta.file).stdout(Stdio::piped()).stderr(Stdio::null()).creation_flags(0x0800_0000).spawn().with_context(|| trf!("{exe} could not be started", "{exe}을 실행하지 못했습니다"))?;
                let mut out = std::fs::File::create(&part)?;
                let r = d.read(&mut BufReader::with_capacity(1 << 20, child.stdout.take().unwrap()), Some(&mut out), &mut open, progress);
                if r.is_err() { let _ = child.kill(); }
                let status = child.wait()?;
                drop(out);
                if status.success() && r.is_ok() { if let Err(e) = std::fs::rename(&part, &done) { let _ = std::fs::remove_file(&part); if !done.is_file() { return Err(e.into()); } } break; } // somebody else may have been faster
                let _ = std::fs::remove_file(&part);
                r?;
                if status.code() == Some(4) && d.frames == 0 && i + 1 < list.len() { continue; }
                if d.frames == 0 { bail!(tr!("This demo cannot be read", "읽을 수 없는 데모입니다")); }
                d.error = tr!("The demo could not be read to the end", "데모를 끝까지 읽지 못했습니다").into();
                break;
            }
        }
        if d.frames == 0 { bail!(tr!("There is nothing to play in this demo", "재생할 내용이 없는 데모입니다")); }
        d.meta = meta;
        d.finish(open);
        let own = own.join().unwrap_or_default();
        for p in &d.players { let o = own.get(&p.steam); d.views.push(o.and_then(|o| o.view)); d.lefts.push(o.is_some_and(|o| o.left)); d.crosses.push(o.and_then(|o| crate::own::Cross::parse(&o.cross))); }
        d.read_swaps(home); Ok(d)
    }

    /// Only what a parsed demo says by itself, for looking through many of them. Nothing, where it has not been parsed.
    pub fn plain(home: &Path, meta: Meta) -> Option<Demo> {
        let f = std::fs::File::open(crate::library::parsed(home, &meta.id)?).ok()?; let mut d = Demo { map: meta.map.clone(), rate: if meta.game == "csgo" { 128.0 } else { 64.0 }, ..Default::default() }; let mut open = Opened::default();
        d.read(&mut BufReader::with_capacity(1 << 20, f), None, &mut open, &Default::default()).ok()?; if d.frames == 0 { return None; } d.meta = meta; d.finish(open); Some(d)
    }

    fn read(&mut self, from: &mut dyn Read, mut copy: Option<&mut std::fs::File>, open: &mut Opened, progress: &Progress) -> Result<()> {
        let mut head = [0u8; 8];
        loop {
            match from.read_exact(&mut head) { Ok(()) => {} Err(e) if e.kind() == std::io::ErrorKind::UnexpectedEof => return Ok(()), Err(e) => return Err(e.into()) }
            if progress.stop.load(Ordering::Relaxed) { bail!(tr!("Stopped", "그만두었습니다")); }
            let (kind, n) = (u32::from_le_bytes(head[..4].try_into()?), u32::from_le_bytes(head[4..].try_into()?) as usize);
            let mut b = vec![0u8; n];
            from.read_exact(&mut b)?;
            if let Some(f) = copy.as_mut() { f.write_all(&head)?; f.write_all(&b)?; }
            match kind {
                2 => {
                    let w = |i: usize| i32::from_le_bytes(b[i * 4..i * 4 + 4].try_into().unwrap());
                    let (n, slots) = (w(0) as usize, w(1) as usize);
                    let ticks: Vec<i32> = (0..n).map(|i| w(2 + i)).collect();
                    if n == 0 { continue; }
                    if self.frames == 0 { self.first = ticks[0] as f64; }
                    self.last = ticks[n - 1] as f64; self.frames += n;
                    self.chunks.push(Chunk { n, slots, data: b.split_off(8 + 4 * n), ticks });
                }
                1 => { 
                    // One event of a kind nobody knows is no reason to refuse the demo.
                    match serde_json::from_slice::<Vec<Event>>(&b) { Ok(l) => for e in l { self.event(e, open); }, Err(_) => for v in serde_json::from_slice::<Vec<Value>>(&b).context("events")? { match serde_json::from_value(v.clone()) { Ok(e) => self.event(e, open), Err(e) => eprintln!("event left out: {e}: {v}") } } } progress.rounds.store(self.rounds.len() as u32, Ordering::Relaxed); }
                3 => if let Ok(Value::Object(s)) = serde_json::from_slice(&b) { if let Some(e) = s.get("error").and_then(Value::as_str) { self.error = e.into(); } },
                _ => {}
            }
        }
    }

    fn event(&mut self, e: Event, open: &mut Opened) {
        let p = e.p.max(0) as usize;
        match e.t.as_str() {
            "map" => { self.map = e.name; if e.rate.round() > 0.0 { self.rate = e.rate.round(); } return; }
            "weapon" => { *slot(&mut self.weapons, e.id.as_u64().unwrap_or(0) as usize) = Weapon { eq: e.eq, name: e.name }; return; }
            "player" => { *slot(&mut self.players, e.slot.max(0) as usize) = Player { name: e.name, steam: e.steam, bot: e.bot }; return; }
            "item" => { self.items.insert(e.id.as_i64().unwrap_or(0) as i32, std::sync::Arc::new(Item { def: e.def, kit: e.kit, mesh: e.mesh, seed: e.seed, wear: e.wear, stickers: e.stickers, st: e.st, charm: e.charm })); return; }
            "hold" => { slot(&mut self.holds, p).push(Mark { k: e.k, i: e.i }); return; }
            "look" => { slot(&mut self.looks, p).push(Look { k: e.k, agent: e.agent, gloves: e.gloves }); return; }
            "inv" => { slot(&mut self.bags, p).push(Bag { k: e.k, w: e.w.as_array().map(|l| l.iter().map(|x| x.as_u64().unwrap_or(0) as usize).collect()).unwrap_or_default() }); return; }
            "round" => {
                // Restarts before the first live round replace each other.
                let rate = self.rate;
                if let Some(l) = self.rounds.last_mut() { if l.end.is_none() && e.k - l.k < rate * 5.0 { l.k = e.k; return; } if l.end.is_none() && l.live.is_none() { self.rounds.pop(); } }
                let n = self.rounds.len() + 1;
                self.rounds.push(Round { k: e.k, n, limit: if e.limit > 20.0 && e.limit < 600.0 { e.limit } else { 115.0 }, ..Default::default() });
                return;
            }
            "live" => { if let Some(r) = self.rounds.last_mut() { r.live.get_or_insert(e.k); } return; }
            "round_end" => { if let Some(r) = self.rounds.last_mut() { if r.end.is_none() { r.end = Some(e.k); r.win = e.win; r.why = e.why; } } return; }
            "planted" => if let Some(r) = self.rounds.last_mut() { r.planted = Some(e.k); r.site = match &e.site { Value::String(s) => s.clone(), _ => String::new() }; },
            "act" => { crate::action::chain(slot(&mut self.acts, p), &e); return; }
            "rag" => { slot(&mut self.rags, p).push(Rag { k: e.k, f: e.f, v: e.v.speed }); return; }
            "lay" => {
                let s = e.numbers(); let s: [f32; 6] = std::array::from_fn(|i| s.get(i).copied().unwrap_or(0.0));
                let at = *open.lays.entry(e.key()).or_insert_with(|| { self.lying.push(Lying { w: e.weapon(), i: e.i, k: e.k, end: f64::INFINITY, path: vec![] }); self.lying.len() - 1 });
                self.lying[at].path.push(Rest { k: e.k, s });
                return;
            }
            "lay_end" => { if let Some(i) = open.lays.remove(&e.key()) { self.lying[i].end = e.k; } return; }
            "zoom" => { slot(&mut self.zooms, p).push(Mark { k: e.k, i: e.z }); return; }
            "kick" => { slot(&mut self.kicks, p).push(Kick { k: e.k, x: e.x, y: e.y, h: e.h != 0.0 }); return; }
            "hurt" => { slot(&mut self.hurts, e.v.slot.max(0) as usize).push(Hurt { k: e.k, a: e.a, v: e.v.slot, w: e.weapon(), g: e.part(), d: e.d, side: 0 }); return; }
            "fire" => { let s = Shot { k: e.k, w: e.weapon(), p, off: [e.x, e.y] }; slot(&mut self.shots, p).push(s); self.fire.push(s); return; }
            "kill" => { self.kills.push(Kill { k: e.k, a: e.a, v: e.v.slot, s: e.s.as_i64().unwrap_or(-1) as i32, w: e.weapon(), hs: e.hs, wall: e.wall, smoke: e.smoke, noscope: e.noscope, blind: e.blind }); return; }
            "burn" => { let i = *open.fires.entry(e.key()).or_insert_with(|| { self.blazes.push(Blaze::default()); self.blazes.len() - 1 }); self.blazes[i].list.push((e.k, e.pts)); return; }
            "fire_end" => { if let Some(&i) = open.fires.get(&e.key()) { self.blazes[i].end = e.k; } return; }
            // From CS2 the parser hears of every flashbang twice, from the game and from the thing itself that disappears.
            "flash" => if self.other.get("flash").is_some_and(|l| l.iter().rev().take(4).any(|x| x.id == e.id && (x.k - e.k).abs() < 8.0)) { return; },
            "nade" => { let l = self.other.entry("nade".into()).or_default(); let i = l.partition_point(|x| x.k <= e.k); l.insert(i, e); return; }
            _ => {}
        }
        self.other.entry(e.t.clone()).or_default().push(e);
    }

    /// Finds every time somebody could not see: what is left of it is written with every frame.
    fn blinded(&self) -> Vec<Vec<Blind>> {
        let (mut out, mut was): (Vec<Vec<Blind>>, Vec<(f64, f64)>) = (vec![], vec![]);
        for c in &self.chunks { for i in 0..c.n { let k = c.ticks[i] as f64; for p in 0..c.slots {
            let b = &c.data[(i * c.slots + p) * RECORD..]; let v = if b[19] & flag::ALIVE != 0 { b[21] as f64 / 25.0 } else { 0.0 };
            let (t, w) = std::mem::replace(slot(&mut was, p), (k, v)); if v == 0.0 && w == 0.0 { continue; }
            let l = slot(&mut out, p); let due = w - (k - t) / self.rate;
            if v == 0.0 { if let Some(b) = l.last_mut() { b.end = b.end.min(k); } }
            else if w == 0.0 || (v - due).abs() > 0.1 { let first = if w > 0.0 { l.last().map_or(k, |b| b.first) } else { k }; if let Some(b) = l.last_mut() { b.end = b.end.min(k); } l.push(Blind { k, end: k + v * self.rate, s: v, first }); }
        } } }
        out
    }
    /// What a player sees of a flashbang at a tick: when it began, how white everything is, and how strong the picture is that it burnt in.
    pub fn glare(&self, tick: f64, slot: usize) -> Option<(f64, [f32; 2])> {
        let l = self.blinds.get(slot)?; let b = l[..l.partition_point(|b| b.k <= tick)].last().filter(|b| tick < b.end)?;
        Some((b.first, b.light(tick, self.rate)))
    }

    /// What can be known once all of it is there.
    fn finish(&mut self, _: Opened) {
        self.blinds = self.blinded();
        let n = self.players.len();
        for v in [self.holds.len(), self.looks.len()] { debug_assert!(v <= n.max(v)); }
        self.holds.resize_with(n.max(self.holds.len()), Vec::new); self.looks.resize_with(n.max(self.looks.len()), Vec::new); self.bags.resize_with(n.max(self.bags.len()), Vec::new); self.acts.resize_with(n.max(self.acts.len()), Vec::new);
        self.hurts.resize_with(n.max(self.hurts.len()), Vec::new); self.rags.resize_with(n.max(self.rags.len()), Vec::new); self.zooms.resize_with(n.max(self.zooms.len()), Vec::new); self.kicks.resize_with(n.max(self.kicks.len()), Vec::new); self.shots.resize_with(n.max(self.shots.len()), Vec::new);
        let mut acts = std::mem::take(&mut self.acts);
        if !acts.iter().flatten().any(|a| a.s != 0) { acts = acts.iter().enumerate().map(|(p, l)| crate::action::recover(self, p, l)).collect(); }
        for (p, l) in acts.iter_mut().enumerate() { crate::action::settle(self, p, l); }
        self.acts = acts;
        let mut hurts = std::mem::take(&mut self.hurts);
        for h in hurts.iter_mut().flatten() {
            if let (true, Some(me), Some(them)) = (h.a >= 0, self.sample(h.k, h.v.max(0) as usize), self.sample(h.k, h.a.max(0) as usize)) {
                let d = wrap((them.y - me.y).atan2(them.x - me.x).to_degrees() - me.yaw);
                h.side = if d.abs() > 135.0 { 3 } else if d.abs() < 45.0 { 0 } else if d > 0.0 { 1 } else { 2 };
            }
        }
        self.hurts = hurts;
    }

    // ---- demos that are being written ------------------------------------------------------

    /// The number of the thing somebody holds, and of a weapon they carry, as far as it was seen in their hands.
    pub fn holding(&self, slot: usize, tick: f64) -> i32 { self.holds.get(slot).and_then(|l| l[..after(l, tick)].last()).map_or(-1, |m| m.i) }
    pub fn owned(&self, slot: usize, tick: f64, w: usize) -> i32 { self.holds.get(slot).and_then(|l| l[..after(l, tick)].iter().rev().take(40).find(|m| self.sample(m.k + 1.0, slot).is_some_and(|o| o.weapon == w)).map(|m| m.i)).unwrap_or(-1) }

    /// The beginning of a demo that goes on in another way from a tick: all that has happened since the round began, and whatever had begun by then.
    pub fn branch(src: &Demo, to: f64, id: String) -> Demo {
        let from = src.round_at(to).map_or(src.first, |r| r.k).min(to); fn cut<T: At + Clone>(l: &[T], to: f64) -> Vec<T> { l[..after(l, to)].to_vec() } let all = |l: &Vec<Vec<Mark>>| l.iter().map(|l| cut(l, to)).collect::<Vec<_>>();
        let mut d = Demo { views: src.views.clone(), lefts: src.lefts.clone(), crosses: src.crosses.clone(), meta: Meta { id, ..src.meta.clone() }, map: src.map.clone(), rate: src.rate, first: from, last: from, players: src.players.clone(), weapons: src.weapons.clone(), items: src.items.clone(), swaps: std::sync::RwLock::new(src.swaps.read().unwrap().clone()),
            rounds: cut(&src.rounds, to).into_iter().filter(|r| r.k >= from).map(|mut r| { if r.end.is_some_and(|e| e > to) { r.end = None; r.win = 0; } if r.planted.is_some_and(|p| p > to) { r.planted = None; } r }).collect(),
            holds: all(&src.holds), zooms: all(&src.zooms), looks: src.looks.iter().map(|l| cut(l, to)).collect(), bags: src.bags.iter().map(|l| cut(l, to)).collect(), acts: src.acts.iter().map(|l| cut(l, to)).collect(), hurts: src.hurts.iter().map(|l| cut(l, to)).collect(), rags: src.rags.iter().map(|l| l.iter().filter(|r| r.k <= to).cloned().collect()).collect(), kicks: src.kicks.iter().map(|l| cut(l, to)).collect(), shots: src.shots.iter().map(|l| cut(l, to)).collect(), blinds: src.blinds.clone(),
            lying: src.lying.iter().filter(|l| l.k <= to).cloned().collect(), fire: cut(&src.fire, to), kills: cut(&src.kills, to), blazes: src.blazes.iter().filter(|b| b.list.first().is_some_and(|f| f.0 <= to)).cloned().collect(), other: src.other.iter().map(|(k, l)| (k.clone(), l.iter().filter(|e| e.k <= to).cloned().collect())).collect(), ..Default::default() };
        let n = d.players.len(); for (i, l) in d.acts.iter_mut().enumerate() { let m = l.len(); let _ = i; for a in l.iter_mut() { if a.end.is_some_and(|e| e > to) { a.end = None; } if a.last.is_some_and(|x| x >= m) { a.last = None; } } } for l in [&mut d.holds, &mut d.zooms] { l.resize_with(n, Vec::new); } d.acts.resize_with(n, Vec::new); d.hurts.resize_with(n, Vec::new); d.kicks.resize_with(n, Vec::new); d.shots.resize_with(n, Vec::new); d.rags.resize_with(n, Vec::new); d.looks.resize_with(n, Vec::new); d.bags.resize_with(n, Vec::new);
        for i in src.frame_at(from)..=src.frame_at(to) { let (c, k) = src.at(i); let rows: Vec<[u8; RECORD]> = (0..n).map(|s| if s < c.slots { c.data[(k * c.slots + s) * RECORD..][..RECORD].try_into().unwrap() } else { [0; RECORD] }).collect(); d.frame(c.ticks[k], &rows); }
        d
    }
    /// One in which nothing has happened yet.
    pub fn blank(meta: Meta, names: Vec<String>, weapons: Vec<i32>) -> Demo {
        let n = names.len(); let mut d = Demo { map: meta.map.clone(), rate: 64.0, meta, views: vec![None; n], lefts: vec![false; n], crosses: (0..n).map(|_| None).collect(), players: names.into_iter().enumerate().map(|(i, name)| Player { name, steam: format!("own{i}"), bot: true }).collect(), weapons: weapons.into_iter().map(|eq| Weapon { eq, name: crate::library::gun(eq).into() }).collect(), ..Default::default() };
        d.frame(0, &vec![[0; RECORD]; n]); d.finish(Opened::default()); d.blinds.resize_with(n, Vec::new); d
    }
    /// Adds the state of everybody at the next tick.
    pub fn frame(&mut self, tick: i32, rows: &[[u8; RECORD]]) {
        if self.chunks.last().is_none_or(|c| c.n >= 512) { self.chunks.push(Chunk { n: 0, slots: rows.len(), ticks: vec![], data: vec![] }); } if self.frames == 0 { self.first = tick as f64; }
        let c = self.chunks.last_mut().unwrap(); c.n += 1; c.ticks.push(tick); for r in rows { c.data.extend_from_slice(r); } self.frames += 1; self.last = tick as f64;
    }
    /// Takes over what happened in another demo between two ticks, as far as it was done by those who still do as there.
    pub fn follow(&mut self, src: &Demo, a: f64, b: f64, who: &dyn Fn(usize) -> bool) {
        fn new<T: At + Clone>(l: &[T], a: f64, b: f64) -> &[T] { &l[after(l, a)..after(l, b)] }
        for s in 0..self.players.len() { if !who(s) { continue; } let get = |l: &Vec<Vec<Mark>>| l.get(s).map_or(vec![], |l| new(l, a, b).to_vec()); self.holds[s].extend(get(&src.holds)); self.zooms[s].extend(get(&src.zooms));
            if let Some(l) = src.looks.get(s) { self.looks[s].extend_from_slice(new(l, a, b)); } if let Some(l) = src.bags.get(s) { self.bags[s].extend_from_slice(new(l, a, b)); } if let Some(l) = src.acts.get(s) { let me = self.acts[s].len(); let at = after(l, a); let shift = me as i64 - at as i64; let move_ = |x: Option<usize>| x.map(|x| (x as i64 + shift).max(0) as usize); let l: Vec<_> = new(l, a, b).iter().cloned().map(|mut x| { x.first = move_(x.first); x.last = move_(x.last); x }).collect(); if let (Some(f), Some(p)) = (l.first(), self.acts[s].last_mut()) { p.end = Some(f.k); } self.acts[s].extend(l); }
            if let Some(l) = src.kicks.get(s) { self.kicks[s].extend_from_slice(new(l, a, b)); } if let Some(l) = src.shots.get(s) { self.shots[s].extend_from_slice(new(l, a, b)); } if let Some(l) = src.hurts.get(s) { self.hurts[s].extend(new(l, a, b).iter().filter(|h| h.a < 0 || who(h.a as usize))); } if let Some(l) = src.rags.get(s) { self.rags[s].extend(l.iter().filter(|r| r.k > a && r.k <= b)); } }
        let by = |p: i32| p < 0 || who(p as usize); self.fire.extend(new(&src.fire, a, b).iter().filter(|f| who(f.p))); self.kills.extend(new(&src.kills, a, b).iter().filter(|k| by(k.a) && by(k.v)).cloned()); self.lying.extend(src.lying.iter().filter(|l| l.k > a && l.k <= b).cloned()); self.blazes.extend(src.blazes.iter().filter(|x| x.list.first().is_some_and(|f| f.0 > a && f.0 <= b)).cloned());
        for (k, l) in &src.other { if matches!(k.as_str(), "score" | "chat" | "step") { continue; } let l = &l[after(l, a)..after(l, b)]; if !l.is_empty() { self.other.entry(k.clone()).or_default().extend(l.iter().filter(|e| by(e.p)).cloned()); } }
    }
    /// The exact variant of what somebody has just begun to do.
    pub fn newest(&mut self, slot: usize, tick: f64) { let mut l = std::mem::take(&mut self.acts[slot]); for i in (0..l.len()).rev().take_while(|i| l[*i].k >= tick).collect::<Vec<_>>() { crate::action::settle_one(self, slot, &mut l, i); } self.acts[slot] = l; }

    /// Writes all of it down the way a parser does.
    pub fn write(&self, f: &Path) -> Result<()> {
        use serde_json::json; let mut l: Vec<Value> = vec![json!({ "t": "map", "k": 0, "name": self.map, "rate": self.rate })];
        for (i, w) in self.weapons.iter().enumerate() { l.push(json!({ "t": "weapon", "k": 0, "id": i, "eq": w.eq, "name": w.name })); } for (i, p) in self.players.iter().enumerate() { l.push(json!({ "t": "player", "k": 0, "slot": i, "name": p.name, "steam": p.steam, "bot": p.bot })); }
        for (i, x) in &self.items { l.push(json!({ "t": "item", "k": 0, "id": i, "def": x.def, "kit": x.kit, "mesh": x.mesh, "seed": x.seed, "wear": x.wear, "stickers": x.stickers, "st": x.st, "charm": x.charm })); }
        for r in &self.rounds { l.push(json!({ "t": "round", "k": r.k, "limit": r.limit })); if let Some(k) = r.live { l.push(json!({ "t": "live", "k": k })); } if let Some(k) = r.planted { l.push(json!({ "t": "planted", "k": k, "site": r.site })); } if let Some(k) = r.end { l.push(json!({ "t": "round_end", "k": k, "win": r.win, "why": r.why })); } }
        for p in 0..self.players.len() {
            for x in &self.holds[p] { l.push(json!({ "t": "hold", "k": x.k, "p": p, "i": x.i })); } for x in &self.zooms[p] { l.push(json!({ "t": "zoom", "k": x.k, "p": p, "z": x.i })); } for x in &self.kicks[p] { l.push(json!({ "t": "kick", "k": x.k, "p": p, "x": x.x, "y": x.y, "h": x.h as i32 })); } for x in &self.bags[p] { l.push(json!({ "t": "inv", "k": x.k, "p": p, "w": x.w })); }
            for x in &self.looks[p] { l.push(json!({ "t": "look", "k": x.k, "p": p, "agent": x.agent, "gloves": x.gloves })); } for x in &self.acts[p] { let mut e = json!({ "t": "act", "k": x.k, "p": p, "s": x.s }); if let Some(h) = x.h { e["h"] = json!(h); } if x.off { e["off"] = json!(true); } l.push(e); }
            for x in &self.hurts[p] { l.push(json!({ "t": "hurt", "k": x.k, "a": x.a, "v": x.v, "w": x.w, "g": x.g, "d": x.d })); } for x in &self.rags[p] { l.push(json!({ "t": "rag", "k": x.k, "p": p, "f": x.f, "v": x.v })); }
        }
        for x in &self.fire { l.push(json!({ "t": "fire", "k": x.k, "p": x.p, "w": x.w, "x": x.off[0], "y": x.off[1] })); } for x in &self.kills { l.push(json!({ "t": "kill", "k": x.k, "a": x.a, "v": x.v, "s": x.s, "w": x.w, "hs": x.hs, "wall": x.wall, "smoke": x.smoke, "noscope": x.noscope, "blind": x.blind })); }
        for (i, x) in self.lying.iter().enumerate() { for q in &x.path { l.push(json!({ "t": "lay", "id": i, "k": q.k, "i": x.i, "w": x.w, "s": q.s })); } if x.end.is_finite() { l.push(json!({ "t": "lay_end", "id": i, "k": x.end })); } } for (i, x) in self.blazes.iter().enumerate() { for q in &x.list { l.push(json!({ "t": "burn", "id": format!("b{i}"), "k": q.0, "pts": q.1 })); } if x.end > 0.0 { l.push(json!({ "t": "fire_end", "id": format!("b{i}"), "k": x.end })); } }
        let plain = serde_json::to_value(Event::default())?; for e in self.other.values().flatten() { if e.t == "planted" { continue; } let mut v = serde_json::to_value(e)?; if let Some(m) = v.as_object_mut() { m.retain(|k, x| k == "t" || k == "k" || plain.get(k) != Some(x)); } l.push(v); }
        // In the order in which it happened; what begins a round comes before what happens in it.
        let first = |v: &Value| match v["t"].as_str().unwrap_or("") { "map" => 0, "weapon" | "player" | "item" => 1, "round" => 2, "live" => 3, "round_end" => 9, _ => 5 }; l.sort_by(|a, b| a["k"].as_f64().unwrap_or(0.0).total_cmp(&b["k"].as_f64().unwrap_or(0.0)).then(first(a).cmp(&first(b))));
        let part = f.with_extension("part"); let mut out = std::io::BufWriter::new(std::fs::File::create(&part)?); let mut put = |kind: u32, b: &[u8]| -> Result<()> { out.write_all(&kind.to_le_bytes())?; out.write_all(&(b.len() as u32).to_le_bytes())?; out.write_all(b)?; Ok(()) };
        for c in l.chunks(4000) { put(1, &serde_json::to_vec(c)?)?; } for c in &self.chunks { let mut b = vec![]; b.extend((c.n as i32).to_le_bytes()); b.extend((c.slots as i32).to_le_bytes()); for t in &c.ticks { b.extend(t.to_le_bytes()); } b.extend_from_slice(&c.data); put(2, &b)?; } out.flush()?; drop(out); std::fs::rename(&part, f)?; Ok(())
    }

    pub fn events(&self, kind: &str) -> &[Event] { self.other.get(kind).map_or(&[], |v| v) }
    pub fn eq(&self, w: usize) -> i32 { self.weapons.get(w).map_or(0, |w| w.eq) }

    fn at(&self, i: usize) -> (&Chunk, usize) { let (mut i, mut c) = (i, i / 512); if self.chunks.get(c).is_none_or(|x| x.n != 512 && i % 512 >= x.n) { c = 0; while i >= self.chunks[c].n { i -= self.chunks[c].n; c += 1; } return (&self.chunks[c], i); } (&self.chunks[c], i % 512) }

    /// Index of the last frame at or before a tick.
    fn frame_at(&self, tick: f64) -> usize {
        let c = self.chunks.partition_point(|c| c.ticks[0] as f64 <= tick).saturating_sub(1);
        let i = self.chunks[c].ticks.partition_point(|t| *t as f64 <= tick).saturating_sub(1);
        c * 512 + i // all but the last chunk hold 512 frames
    }

    /// State of one player at a (fractional) tick, or nothing when they are not in the game.
    pub fn sample(&self, tick: f64, slot: usize) -> Option<State> {
        let i = self.frame_at(tick);
        let (c, k) = self.at(i);
        if slot >= c.slots { return None; }
        let r = (k * c.slots + slot) * RECORD;
        let b = &c.data[r..r + RECORD];
        let flags = b[19];
        if flags & flag::PRESENT == 0 { return None; }
        let f = |b: &[u8], i: usize| f32::from_le_bytes(b[i * 4..i * 4 + 4].try_into().unwrap());
        let h = |b: &[u8], i: usize| u16::from_le_bytes(b[i * 2..i * 2 + 2].try_into().unwrap());
        let mut o = State { x: f(b, 0), y: f(b, 1), z: f(b, 2), hp: b[16], armor: b[17], weapon: b[18] as usize, flags, extra: b[20], team: b[20] & 3, alive: flags & flag::ALIVE != 0, flash: b[21] as f32 / 25.0, ammo: b[22], reserve: b[23], money: h(b, 12), duck: b[26] as f32 / 255.0, yaw: 0.0, pitch: 0.0 };
        let (mut yaw, mut pitch) = (h(b, 6) as f32, h(b, 7) as f32);
        // Blend towards the next frame, unless the player respawned or was moved.
        if i + 1 < self.frames {
            let (d, m) = self.at(i + 1);
            let (t0, t1) = (c.ticks[k] as f64, d.ticks[m] as f64);
            if slot < d.slots && t1 - t0 <= 16.0 {
                let s = (m * d.slots + slot) * RECORD;
                let (n, u) = (&d.data[s..s + RECORD], ((tick - t0) / (t1 - t0)).clamp(0.0, 1.0) as f32);
                if n[19] & 3 == flags & 3 {
                    let (x, y, z) = (f(n, 0), f(n, 1), f(n, 2));
                    if ((x - o.x).abs() + (y - o.y).abs() + (z - o.z).abs()) < 30.0 * (t1 - t0) as f32 + 8.0 { o.x += (x - o.x) * u; o.y += (y - o.y) * u; o.z += (z - o.z) * u; }
                    yaw += h(n, 6).wrapping_sub(h(b, 6)) as i16 as f32 * u; pitch += h(n, 7).wrapping_sub(h(b, 7)) as i16 as f32 * u;
                    o.duck += (n[26] as f32 / 255.0 - o.duck) * u;
                }
            }
        }
        o.yaw = yaw / 65536.0 * 360.0;
        let p = pitch.rem_euclid(65536.0); o.pitch = if p >= 32768.0 { p - 65536.0 } else { p } / 65536.0 * 360.0;
        Some(o)
    }

    /// When a player's magazine comes out and when it is in again.
    pub fn reloading(&self, slot: usize) -> Vec<(f64, bool)> {
        let (mut out, mut was) = (vec![], false);
        for c in self.chunks.iter().filter(|c| slot < c.slots) { for k in 0..c.n { let b = &c.data[(k * c.slots + slot) * RECORD..]; let on = b[19] & flag::ALIVE != 0 && b[20] & extra::RELOADING != 0; if on != was { was = on; out.push((c.ticks[k] as f64, on)); } } }
        out
    }

    /// Place and view of a player on a curve through the ticks around a moment instead of straight lines between them: the camera follows it without a jerk at every tick.
    pub fn smooth(&self, tick: f64, slot: usize) -> Option<([f32; 3], f32, f32)> {
        let i = self.frame_at(tick); if i == 0 || i + 2 >= self.frames { return self.sample(tick, slot).map(|o| ([o.x, o.y, o.z], o.yaw, o.pitch)); }
        let t = |i: usize| { let (c, k) = self.at(i); c.ticks[k] as f64 }; let ts = [t(i - 1), t(i), t(i + 1), t(i + 2)];
        let s: Vec<State> = ts.iter().filter_map(|t| self.sample(*t, slot)).collect(); let near = |a: &State, b: &State| (a.x - b.x).abs() + (a.y - b.y).abs() + (a.z - b.z).abs() < 60.0;
        if s.len() < 4 || ts[3] - ts[0] > 12.0 || s.windows(2).any(|w| w[0].alive != w[1].alive || !near(&w[0], &w[1])) { return self.sample(tick, slot).map(|o| ([o.x, o.y, o.z], o.yaw, o.pitch)); }
        let u = ((tick - ts[1]) / (ts[2] - ts[1]).max(1e-6)).clamp(0.0, 1.0) as f32; let step = |a: usize| (ts[a + 1] - ts[a]) as f32;
        // Slopes that never overshoot: a flick ends where it ended.
        let one = |p: [f32; 4]| { let h = [step(0), step(1), step(2)]; let d = [(p[1] - p[0]) / h[0], (p[2] - p[1]) / h[1], (p[3] - p[2]) / h[2]]; let m = |a: f32, b: f32| if a * b <= 0.0 { 0.0 } else { 2.0 * a * b / (a + b) }; let (a, b) = (m(d[0], d[1]) * h[1], m(d[1], d[2]) * h[1]); let (u2, u3) = (u * u, u * u * u); (2.0 * u3 - 3.0 * u2 + 1.0) * p[1] + (u3 - 2.0 * u2 + u) * a + (3.0 * u2 - 2.0 * u3) * p[2] + (u3 - u2) * b };
        let turn = |f: &dyn Fn(&State) -> f32| { let mut l = [f(&s[0]), 0.0, 0.0, 0.0]; for k in 1..4 { l[k] = l[k - 1] + ((f(&s[k]) - f(&s[k - 1]) + 540.0).rem_euclid(360.0) - 180.0); } one(l) };
        let of = |f: &dyn Fn(&State) -> f32| one([f(&s[0]), f(&s[1]), f(&s[2]), f(&s[3])]);
        Some(([of(&|o| o.x), of(&|o| o.y), of(&|o| o.z)], turn(&|o| o.yaw).rem_euclid(360.0), turn(&|o| o.pitch)))
    }

    /// How a player has set up the hands in front of the camera: angle of view, and how far they are to the right, ahead and up, in the game's units.
    pub fn view_of(&self, slot: usize) -> [f32; 4] { self.views.get(slot).copied().flatten().unwrap_or([60.0, 1.0, 1.0, -1.0]) }

    /// Like `sample`, but a dead player stays where they fell until the next round; then the kill comes with it.
    pub fn body(&self, tick: f64, slot: usize) -> Option<(State, Option<&Kill>)> {
        let o = self.sample(tick, slot)?;
        if o.alive { return Some((o, None)); }
        let from = self.round_at(tick).map_or(0.0, |r| r.k);
        let kill = self.kills[..after(&self.kills, tick)].iter().rev().take_while(|k| k.k >= from).find(|k| k.v == slot as i32);
        Some((kill.and_then(|k| self.sample(k.k - 2.0, slot)).unwrap_or(o), kill))
    }

    pub fn round_at(&self, tick: f64) -> Option<&Round> { self.rounds.get(after(&self.rounds, tick).saturating_sub(1)) }
    /// How far a player's scope is zoomed in: 1 or 2.
    pub fn zoom(&self, slot: usize, tick: f64) -> i32 { self.zooms.get(slot).and_then(|l| l[..after(l, tick)].last()).map_or(1, |m| m.i.max(1)) }
    pub fn carried(&self, slot: usize, tick: f64) -> &[usize] { self.bags.get(slot).and_then(|l| l[..after(l, tick)].last()).map_or(&[], |b| &b.w) }
    /// Skin details of the weapon in a player's hands.
    pub fn last_hurt(&self, slot: usize, tick: f64, ticks: f64) -> Option<&Hurt> { let l = self.hurts.get(slot)?; l[..after(l, tick)].last().filter(|h| tick - h.k < ticks) }
    pub fn last_shot(&self, slot: usize, tick: f64) -> Option<&Shot> { let l = self.shots.get(slot)?; l[..after(l, tick)].last() }

    /// Speed of a player in metres per second, in the axes of the scene.
    pub fn velocity(&self, slot: usize, k: f64) -> glam::Vec3 {
        let n = 4.0;
        match (self.sample(k - n, slot), self.sample(k, slot)) { (Some(a), Some(b)) => glam::vec3(b.y - a.y, b.z - a.z, b.x - a.x) * (0.0254 * self.rate / n) as f32, _ => glam::Vec3::ZERO }
    }
}

#[derive(Default)]
struct Opened { lays: HashMap<String, usize>, fires: HashMap<String, usize> }

/// An angle in degrees between -180 and 180.
pub fn wrap(a: f32) -> f32 { (a + 540.0).rem_euclid(360.0) - 180.0 }
