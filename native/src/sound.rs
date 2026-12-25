//! Shots, steps, hands, grenades and the bomb, each heard from where it is.
use crate::acoustics::{self, ECHOES, Ears, Path as Way, Space};
use crate::action::hand_sounds;
use crate::actors::Actors;
use crate::collide::{Collision, Ground};
use crate::demo::{Demo, after};
use crate::things::Things;
use crate::world::{Camera, UNIT, to_world};
use anyhow::{Context, Result};
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use glam::{Vec3, vec3};
use serde::Deserialize;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex};

#[derive(Deserialize, Clone, Default)]
struct Step { f: Vec<String>, v: f32 }
#[derive(Deserialize, Default)]
struct Steps { ct: HashMap<String, Step>, t: HashMap<String, Step>, land: HashMap<String, Step>, curve: Vec<[f32; 2]>, jump: Option<String> }
#[derive(Deserialize)]
struct Info { list: HashMap<String, Vec<String>>, steps: Steps, hands: HashMap<String, Vec<(f32, String, i32)>>, moves: HashMap<String, Step>, #[serde(default)] guns: HashMap<String, Gun>, #[serde(default)] hits: HashMap<String, Vec<Layer>>, #[serde(default)] doors: HashMap<String, Layer> }

/// A recording as it lies in memory: 16 bits, one or two channels.
pub struct Clip { pub data: Vec<i16>, pub channels: usize, pub rate: f32 }

fn read(file: &Path) -> Result<Clip> {
    let b = std::fs::read(file)?;
    if b.starts_with(b"RIFF") {
        let (mut p, mut how) = (12, (1, 44100.0));
        while p + 8 <= b.len() {
            let n = u32::from_le_bytes(b[p + 4..p + 8].try_into()?) as usize; let d = &b[p + 8..(p + 8 + n).min(b.len())];
            if &b[p..p + 4] == b"fmt " { how = (u16::from_le_bytes([d[2], d[3]]) as usize, u32::from_le_bytes(d[4..8].try_into()?) as f32); }
            if &b[p..p + 4] == b"data" { return Ok(Clip { data: d.chunks_exact(2).map(|c| i16::from_le_bytes([c[0], c[1]])).collect(), channels: how.0, rate: how.1 }); }
            p += 8 + n + (n & 1);
        }
        anyhow::bail!("no sound in {}", file.display());
    }
    use symphonia::core::{codecs::audio::AudioDecoderOptions, formats::{TrackType, probe::Hint}, io::MediaSourceStream};
    let mut format = symphonia::default::get_probe().probe(&Hint::new(), MediaSourceStream::new(Box::new(std::io::Cursor::new(b)), Default::default()), Default::default(), Default::default())?;
    let track = format.default_track(TrackType::Audio).context("no track")?;
    let (id, params) = (track.id, track.codec_params.as_ref().and_then(|p| p.audio()).context("no codec")?.clone());
    let mut decoder = symphonia::default::get_codecs().make_audio_decoder(&params, &AudioDecoderOptions::default())?;
    let (mut clip, mut part) = (Clip { data: vec![], channels: 1, rate: 44100.0 }, Vec::<i16>::new());
    while let Ok(Some(packet)) = format.next_packet() {
        if packet.track_id != id { continue; }
        if let Ok(a) = decoder.decode(&packet) { clip.channels = a.spec().channels().count(); clip.rate = a.spec().rate() as f32; part.resize(a.samples_interleaved(), 0); a.copy_to_slice_interleaved(&mut part); clip.data.extend_from_slice(&part); }
    }
    Ok(clip)
}

// ---- mixing --------------------------------------------------------------------------------

/// How a sound gets softer with the distance: not at all, by a simple rule, or along a curve of the game, whose distances are in its units.
#[derive(Clone)]
enum Falls { Not, Soon(f32, f32), Along(Arc<Vec<[f32; 2]>>) }
impl Falls {
    fn at(&self, far: f32) -> f32 {
        match self { Falls::Not => 1.0, Falls::Soon(r, k) => r / (r + k * (far.clamp(*r, 200.0) - r)),
            Falls::Along(c) => { let u = far / UNIT; let i = c.partition_point(|p| p[0] <= u); if i == 0 { return c.first().map_or(1.0, |p| p[1]); } let a = c[i - 1]; c.get(i).map_or(a[1], |b| a[1] + (b[1] - a[1]) * (u - a[0]) / (b[0] - a[0]).max(1e-3)) } }
    }
    /// For what comes back from walls. Its loudness was set by the simple rule, and stays there.
    fn echo(&self, far: f32) -> f32 { match self { Falls::Along(_) => Falls::Soon(5.0, 1.1).at(far), f => f.at(far) } }
}
/// How far a shot or an explosion carries, how much of it walls take, and what is heard of it from afar besides.
#[derive(Deserialize, Clone, Default)]
#[serde(default)]
struct Gun { v: f32, curve: Vec<[f32; 2]>, block: f32, far: Option<Far> }
#[derive(Deserialize, Clone, Default)]
#[serde(default)]
struct Far { f: Vec<String>, v: f32, curve: Vec<[f32; 2]>, block: f32 }
// `NAMES=1`: every sound that starts gets written down, with how loud it arrives before walls.
thread_local! { static NAMES: bool = std::env::var_os("NAMES").is_some(); /// `SOLO=1`: only what comes from the player themself.
    static SOLO: bool = std::env::var_os("SOLO").is_some(); }
/// One of the sounds a bullet makes in somebody, `delay` seconds after it.
#[derive(Deserialize, Clone, Default)]
#[serde(default)]
struct Layer { f: Vec<String>, v: f32, curve: Vec<[f32; 2]>, block: f32, delay: f64 }
/// Seconds from the plant until the bomb is about to go off; a second later it does. Older games gave it more time.
fn fuse(demo: &Demo) -> f64 { let l = demo.events("exploded"); demo.rounds.iter().filter_map(|r| { let p = r.planted?; let e = l.get(after(l, p))?; Some((e.k - p) / demo.rate - 1.0) }).find(|s| (30.0..50.0).contains(s)).unwrap_or(40.0) }
/// How many beeps there have been by a second after the plant. The pause until the next is the game's own: a second at first, 0.15 of one at the end.
fn beeps(t: f64, fuse: f64) -> usize { let (mut n, mut at) = (0, 1.0); while at <= t && at < fuse { n += 1; at += (0.1 + 0.9 * (1.0 - at / fuse)).max(0.15); } n }
struct Voice { clip: Arc<Clip>, at: f64, gain: f32, place: Option<Vec3>, falls: Falls, /// How much of what a traced way takes away counts, and how much comes back from walls.
    block: f32, echo: f32, /// Whose gun it is, so that a burst does not pile up. 0: nobody's.
    who: u32, /// Goes from 1 to 0 when it has to make room, and how loud it was just now.
    fade: f32, leaves: bool, heard: f32, past: [f32; 64], n: usize, ears: [Ear; 2], back: f32, dull: f32, near: f32, fresh: bool, id: u64, /// The way it takes through the map, if that is followed with rays.
    route: Option<Box<Route>> }
/// What one ear hears of a voice: how late, and how much the head dampens it.
#[derive(Clone, Copy, Default)]
struct Ear { delay: f32, open: f32, x: f32, y: f32 }
enum Say { Route(u64, Box<Way>), Room([f32; 3], f32, Vec3), Play(Box<Voice>), Listen(Vec3, Vec3), Loud(f32), Quiet, Bed(usize, Option<Arc<Clip>>, f32, f32), Pace(f32), Music(Option<(Arc<Clip>, f64, f32)>) }
/// Something that goes on in the background, over and over: rain and wind. `dull` tells how much of it a roof keeps out.
#[derive(Default)]
struct Bed { clip: Option<Arc<Clip>>, at: f64, want: f32, gain: f32, dull: f32, now: f32, low: [f32; 2] }

/// What rays have found out about a voice, turned into sound: how much arrives straight on and how dull, and its echoes, taken from what was played a moment ago.
struct Route { way: Way, past: Vec<f32>, at: usize, gain: f32, soft: f32, low: f32, taps: [Tap; ECHOES], send: f32, fresh: bool }
#[derive(Clone, Copy, Default)]
struct Tap { late: [f32; 3], gain: [f32; 2], soft: f32, low: [f32; 2] }
impl Route { fn new(way: Way) -> Route { Route { way, past: vec![], at: 0, gain: 0.0, soft: 1.0, low: 0.0, taps: Default::default(), send: 0.0, fresh: true } } }
/// How strongly a simple filter follows, for a pitch it is to let through.
fn follow(cut: f32, rate: f32) -> f32 { 1.0 - (-std::f32::consts::TAU * cut / rate).exp() }

/// The long tail of a room: eight delays that feed each other. How long it rings is set for low, middle and high notes.
struct Hall { lines: Vec<Vec<f32>>, at: [usize; 8], low: [f32; 8], rings: [f32; 3], now: [f32; 3], quiet: f32, before: (Vec<f32>, usize) }
impl Hall {
    fn new() -> Hall { Hall { lines: vec![], at: [0; 8], low: [0.0; 8], rings: [0.6, 0.6, 0.4], now: [0.6, 0.6, 0.4], quiet: 9.0, before: (vec![], 0) } }
    fn render(&mut self, wet: &[f32], mix: &mut [[f32; 2]], rate: f32) {
        const LONG: [f32; 8] = [0.0297, 0.0353, 0.0411, 0.0437, 0.0531, 0.0593, 0.0677, 0.0743];
        if self.lines.is_empty() { self.lines = LONG.iter().map(|l| vec![0.0; (l * rate) as usize]).collect(); self.before.0 = vec![0.0; (0.06 * rate) as usize]; }
        if wet.iter().any(|x| x.abs() > 1e-6) { self.quiet = 0.0; } else { self.quiet += wet.len() as f32 / rate; if self.quiet > 7.0 { return; } }
        for (n, r) in self.now.iter_mut().zip(self.rings) { *n += (r - *n) * 0.02; }
        // How much is left after one round of each delay, and how much duller it is.
        let keep = LONG.map(|l| 10f32.powf(-3.0 * l / self.now[1].max(0.05))); let soft = LONG.map(|l| { let high = 10f32.powf(-3.0 * l / self.now[2].max(0.04)) / 10f32.powf(-3.0 * l / self.now[1].max(0.05)); (high.clamp(0.05, 0.98) * 1.25).min(0.99) }); let level = (1.0 - keep.iter().map(|k| k * k).sum::<f32>() / 8.0).sqrt() * 0.95;
        for (m, w) in mix.iter_mut().zip(wet) {
            let x = { let (b, i) = &mut self.before; let old = b[*i]; b[*i] = *w; *i = (*i + 1) % b.len(); old } * level; let mut out = [0.0f32; 8]; let mut sum = 0.0;
            for i in 0..8 { let v = self.lines[i][self.at[i]]; self.low[i] += (v - self.low[i]) * soft[i]; out[i] = self.low[i] * keep[i]; sum += out[i]; }
            for i in 0..8 { self.lines[i][self.at[i]] = out[i] - sum * 0.25 + if i & 1 == 0 { x } else { -x }; self.at[i] = (self.at[i] + 1) % self.lines[i].len(); }
            m[0] += (out[0] + out[2] - out[5] - out[7]) * 0.5; m[1] += (out[1] + out[3] - out[4] - out[6]) * 0.5;
        }
    }
}

/// Follows the sounds that are playing with rays, on a thread of its own or, for films, right where it is asked.
struct Tracer { space: Arc<Space>, ears: Option<Ears>, eye: Vec3, going: Vec<(u64, Option<Vec3>, f32, bool)>, orders: Sender<Say> }
enum Ask { Listen(Vec3), Voice(Box<Voice>), Quiet }
/// Where a sound of one's own comes from: the weapon in front of the chest.
fn own(eye: Vec3) -> Vec3 { eye - vec3(0.0, 0.25, 0.0) }
impl Tracer {
    fn hear(&mut self) -> bool {
        if self.ears.as_ref().is_some_and(|e| e.at.distance_squared(self.eye) < 0.12) { return false; } let e = Ears::new(&self.space, self.eye); let _ = self.orders.send(Say::Room(e.rings, e.sky, e.way)); self.ears = Some(e); true
    }
    fn voice(&mut self, mut v: Box<Voice>) {
        self.hear(); let e = self.ears.as_ref().unwrap(); let p = acoustics::path(&self.space, e, v.place.unwrap_or(own(e.at)), v.place.is_none(), v.block < 1.0); v.route = Some(Box::new(Route::new(p)));
        let long = v.clip.data.len() as f32 / v.clip.channels as f32 / v.clip.rate; if long > 0.25 { self.going.push((v.id, v.place, long, v.block < 1.0)); } let _ = self.orders.send(Say::Play(v));
    }
    /// Some time has gone by: whatever still sounds is looked at again from where the ears are now, the nearest first.
    fn pass(&mut self, seconds: f32) {
        self.going.retain_mut(|g| { g.2 -= seconds; g.2 > 0.12 }); if !self.hear() || self.going.is_empty() { return; } let e = self.ears.as_ref().unwrap();
        let far = |g: &(u64, Option<Vec3>, f32, bool)| g.1.map_or(0.0, |p| p.distance_squared(e.at)); self.going.sort_by(|a, b| far(a).total_cmp(&far(b)));
        for g in self.going.iter().take(8) { let p = acoustics::path(&self.space, e, g.1.unwrap_or(own(e.at)), g.1.is_none(), g.3); let _ = self.orders.send(Say::Route(g.0, Box::new(p))); }
    }
    fn run(mut self, asks: Receiver<Ask>) {
        let mut last = std::time::Instant::now(); let mut heard = false;
        loop {
            match asks.recv_timeout(std::time::Duration::from_millis(60)) { Ok(Ask::Listen(e)) => { self.eye = e; heard = true; } Ok(Ask::Voice(v)) => self.voice(v), Ok(Ask::Quiet) => self.going.clear(), Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {} Err(_) => return }
            let gone = last.elapsed().as_secs_f32(); if gone > 0.07 && std::mem::take(&mut heard) { last = std::time::Instant::now(); self.pass(gone); }
        }
    }
}
enum Rays { Thread(Sender<Ask>), Here(Box<Tracer>) }

/// Puts all voices together. It runs on its own thread and gets its orders through a channel.
pub struct Mixer { orders: Receiver<Say>, voices: Vec<Voice>, rate: f32, eye: Vec3, dir: Vec3, loud: f32, now_loud: f32, level: f32, live: Arc<AtomicUsize>, mix: Vec<[f32; 2]>, beds: [Bed; 3], /// How fast sounds play: slower, and so lower, in slow motion.
    pace: f32, now_pace: f32, /// A piece of music, where it is, and how loud. Nothing dampens it.
    music: Option<(Arc<Clip>, f64, f32)>, hall: Hall, wet: Vec<f32>, /// From where, and how much, rain and wind come in.
    sky: (f32, Vec3) }

const HEAD: f32 = 0.0875 / 343.0; // seconds sound takes across half a head

/// How many sounds may play at once, and how many shots of one gun: what comes on top takes the place of the faintest, or of the oldest shot, and is never left out itself.
/// Far more than there should ever be: only if the mixer has come to a halt is anything refused.
const ROOM: usize = 160;
const MOST: usize = 44; const SHOTS: usize = 3;
impl Mixer {
    pub fn busy(&self) -> usize { self.voices.len() }
    fn admit(&mut self, v: Voice) {
        if v.who != 0 && self.voices.iter().filter(|o| o.who == v.who && !o.leaves).count() >= SHOTS { if let Some(o) = self.voices.iter_mut().find(|o| o.who == v.who && !o.leaves) { o.leaves = true; } }
        if self.voices.iter().filter(|o| !o.leaves).count() >= MOST { if let Some(o) = self.voices.iter_mut().filter(|o| !o.leaves).min_by(|a, b| a.heard.total_cmp(&b.heard)) { o.leaves = true; } }
        self.voices.push(v);
    }
    /// Fills `out` with pairs of left and right.
    pub fn render(&mut self, out: &mut [[f32; 2]]) {
        while let Ok(o) = self.orders.try_recv() { match o { Say::Route(id, w) => if let Some(r) = self.voices.iter_mut().find(|v| v.id == id).and_then(|v| v.route.as_mut()) { r.way = *w; }, Say::Room(r, s, w) => { self.hall.rings = r; self.sky = (s, w); } Say::Play(v) => self.admit(*v), Say::Listen(e, d) => { self.eye = e; self.dir = d; } Say::Loud(l) => self.loud = l, Say::Quiet => { self.voices.clear(); for b in &mut self.beds { b.want = 0.0; } }
            Say::Pace(p) => self.pace = p, Say::Music(m) => self.music = m.map(|(c, s, g)| { let at = s * c.rate as f64; (c, at, g) }),
            Say::Bed(i, clip, gain, dull) => { let b = &mut self.beds[i]; if let Some(c) = clip { if b.clip.as_ref().is_none_or(|o| !Arc::ptr_eq(o, &c)) { b.at = 0.0; b.clip = Some(c); } } b.want = gain; b.dull = dull; } } }
        let right = self.dir.cross(Vec3::Y).normalize_or(Vec3::X);
        let (mut mix, mut wet) = (std::mem::take(&mut self.mix), std::mem::take(&mut self.wet));
        for block in out.chunks_mut(64) {
            mix.clear(); mix.resize(block.len(), [0.0; 2]); wet.clear(); wet.resize(block.len(), 0.0);
            self.now_pace += (self.pace - self.now_pace) * 0.04;
            for v in &mut self.voices { v.render(&mut mix, &mut wet, self.rate / self.now_pace, self.eye, self.dir, right); }
            self.hall.render(&wet, &mut mix, self.rate); let lean = self.sky.1.dot(right) * (1.0 - self.sky.0).powi(2) * 0.75;
            for b in &mut self.beds { b.render(&mut mix, self.rate, lean); }
            // The same as a compressor at -14 dB with a ratio of 8 and a soft knee: many shots at once stay below clipping.
            let (rise, fall) = (1.0 - (-1.0 / (0.003 * self.rate)).exp(), 1.0 - (-1.0 / (0.15 * self.rate)).exp());
            for (o, m) in block.iter_mut().zip(&mix) {
                self.now_loud += (self.loud - self.now_loud) * 0.002;
                let (l, r) = (m[0] * self.now_loud, m[1] * self.now_loud);
                let peak = l.abs().max(r.abs());
                self.level += (peak - self.level) * if peak > self.level { rise } else { fall };
                let db = 20.0 * self.level.max(1e-5).log10();
                let over = db + 14.0; // the knee is 30 dB wide
                let cut = if over < -15.0 { 0.0 } else if over > 15.0 { over * 0.875 } else { 0.875 * (over + 15.0).powi(2) / 60.0 };
                let k = 10f32.powf((7.35 - cut) / 20.0);
                *o = [(l * k).clamp(-1.0, 1.0), (r * k).clamp(-1.0, 1.0)];
            }
            if let Some((c, at, gain)) = &mut self.music {
                let n = c.data.len() / c.channels; let step = (c.rate / self.rate) as f64;
                for o in block.iter_mut() { let i = *at as usize; if i + 1 >= n { break; } let u = at.fract() as f32; for (k, o) in o.iter_mut().enumerate() { let k = k.min(c.channels - 1); let (a, b) = (c.data[i * c.channels + k] as f32, c.data[(i + 1) * c.channels + k] as f32); *o = (*o + (a + (b - a) * u) / 32768.0 * *gain).clamp(-1.0, 1.0); } *at += step; }
            }
        }
        self.mix = mix; self.wet = wet; let tail = (self.rate * 0.14) as usize;
        self.voices.retain(|v| (v.at as usize) * v.clip.channels < v.clip.data.len() || v.n < if v.route.is_some() { tail } else { 64 });
        self.live.store(self.voices.len(), Ordering::Relaxed);
    }
}

impl Bed {
    fn render(&mut self, mix: &mut [[f32; 2]], rate: f32, lean: f32) {
        let side = [1.0 - lean.max(0.0), 1.0 + lean.min(0.0)];
        let Some(c) = self.clip.clone().filter(|_| self.want > 0.0 || self.gain > 1e-4) else { return };
        let (n, step) = (c.data.len() / c.channels, (c.rate / rate) as f64); if n < 2 { return; }
        for m in mix {
            self.gain += (self.want - self.gain) * 0.00006; self.now += (self.dull - self.now) * 0.00006;
            let (i, u) = (self.at as usize % n, self.at.fract() as f32); let j = (i + 1) % n; self.at += step; if self.at >= n as f64 { self.at -= n as f64; }
            let soft = 1.0 - (-std::f32::consts::TAU * (350.0 + 9000.0 * (1.0 - self.now).powi(2)) / rate).exp();
            for (k_, o) in m.iter_mut().enumerate() { let k = k_.min(c.channels - 1); let s = |i: usize| c.data[i * c.channels + k] as f32 / 32768.0; let x = s(i) + (s(j) - s(i)) * u; self.low[k] += (x - self.low[k]) * if c.channels == 1 { soft * 0.5 } else { soft }; *o += (x + (self.low[k] - x) * self.now.min(1.0).sqrt()) * self.gain * side[k_]; }
        }
    }
}

impl Voice {
    fn sample(&self, i: usize, c: usize) -> f32 { self.clip.data.get(i * self.clip.channels + c).copied().unwrap_or(0) as f32 / 32768.0 }
    fn next(&mut self, step: f64) -> [f32; 2] {
        let (i, u) = (self.at as usize, self.at.fract() as f32);
        let of = |c: usize| { let (a, b) = (self.sample(i, c), self.sample(i + 1, c)); let p = if i > 0 { self.sample(i - 1, c) } else { a }; let n = self.sample(i + 2, c); a + 0.5 * u * (b - p + u * (2.0 * p - 5.0 * a + 4.0 * b - n + u * (3.0 * (a - b) + n - p))) };
        let r = if self.clip.channels > 1 { [of(0), of(1)] } else { [of(0); 2] };
        self.at += step;
        r
    }

    fn render(&mut self, mix: &mut [[f32; 2]], wet: &mut [f32], rate: f32, eye: Vec3, dir: Vec3, right: Vec3) {
        let step = (self.clip.rate / rate) as f64; let n = mix.len() as f32;
        if self.leaves && self.fade <= 0.0 { self.at = self.clip.data.len() as f64; }
        let ended = self.at as usize * self.clip.channels >= self.clip.data.len(); let gone = if self.leaves { 1.0 / (0.09 * rate) } else { 0.0 }; let mut top = 0.0f32;
        if ended { self.n += mix.len(); } else { self.n = 0; }
        let mut route = self.route.take(); let far = self.place.map_or(1.0, |p| p.distance(eye));
        let mut to = [Tap::default(); ECHOES]; let mut go = (0.0, 0.0, 0.0); let mut loud = 0.0;
        if let Some(r) = &mut route {
            if r.past.is_empty() { r.past = vec![0.0; ((0.135 * rate) as usize).next_power_of_two()]; }
            // The game lets sounds carry further than they would; echoes follow half of that.
            let fall = self.falls.echo(far); loud = self.gain * self.echo * if self.place.is_some() { (fall * far.max(1.0)).sqrt() } else { 0.42 };
            for (t, e) in to.iter_mut().zip(&r.way.echoes) { let side = e.from.dot(right) * 0.85; let g = e.loud.min(0.9); *t = Tap { late: [-0.27, 0.06, 0.31].map(|u| ((e.late + u * e.wide) * rate).clamp(1.0, (r.past.len() - 2) as f32)), gain: [g * (0.5 - 0.5 * side).sqrt(), g * (0.5 + 0.5 * side).sqrt()], soft: follow(e.cut, rate), low: [0.0; 2] }; }
            let b = self.block * (1.0 - 0.55 * r.way.open); go = (1.0 - (1.0 - r.way.straight) * b, follow(r.way.cut.max(1.0).powf(b) * 20000f32.powf(1.0 - b), rate), r.way.rings.min(0.8));
            if r.fresh { r.fresh = false; r.taps = to; (r.gain, r.soft, r.send) = go; }
            // While something sounds its echoes get louder or softer, but not later: that would change their pitch.
            for (t, w) in r.taps.iter_mut().zip(&to) { if t.gain[0] + t.gain[1] < 1e-4 { t.late = w.late; } }
        }
        let k = (mix.len() as f32 / rate / 0.05).min(1.0); let slide = |a: f32, b: f32| (b - a) * k / n;
        let play = |r: &mut Option<Box<Route>>, s: f32, m: &mut [f32; 2], w: &mut f32| if let Some(r) = r {
            let mask = r.past.len() - 1; r.at = (r.at + 1) & mask; r.past[r.at] = s * loud;
            for (t, g) in r.taps.iter_mut().zip(&to) { for i in 0..2 { t.gain[i] += slide(t.gain[i], g.gain[i]); } if t.gain[0] + t.gain[1] < 1e-5 { continue; } /* a group of echoes is many small ones, not one: three of them, one turned over, keep it from sounding like a tube */ let q = |i: usize| r.past[r.at.wrapping_sub(t.late[i] as usize) & mask]; let q = [q(0), q(1), q(2)]; for (i, x) in [q[0] * 0.62 - q[1] * 0.58 + q[2] * 0.53, q[0] * 0.55 + q[1] * 0.6 - q[2] * 0.58].into_iter().enumerate() { t.low[i] += (x - t.low[i]) * t.soft; m[i] += t.low[i] * t.gain[i]; } }
            r.send += slide(r.send, go.2); *w += s * loud * r.send;
        };
        let Some(place) = self.place else { let g = self.gain; for (m, w) in mix.iter_mut().zip(wet) { let s = self.next(step); self.fade = (self.fade - gone).max(0.0); let s = s.map(|x| x * self.fade); top = top.max(s[0].abs()); m[0] += s[0] * g; m[1] += s[1] * g; play(&mut route, (s[0] + s[1]) * 0.5, m, w); } self.heard = (self.heard * 0.985).max(top * g * 1.5); self.route = route; return };
        // A sound that comes around a corner is heard from the corner.
        let place = if let Some(r) = &route { eye + r.way.from * far } else { place };
        // A round head: the far ear hears later and duller, and whatever is behind sounds a little muffled.
        let d = place - eye; let far = d.length(); let to = if far > 1e-3 { d / far } else { dir };
        let near = self.gain * self.falls.at(far);
        let (side, behind) = (to.dot(right), (-to.dot(dir)).max(0.0) * 0.45);
        let want = [-side, side].map(|c| { let a = c.clamp(-1.0, 1.0).acos(); (HEAD * rate * (1.0 + if a < std::f32::consts::FRAC_PI_2 { -a.cos() } else { a - std::f32::consts::FRAC_PI_2 }), 1.05 + 0.95 * (a * 1.2).cos()) });
        if self.fresh { for (e, w) in self.ears.iter_mut().zip(want) { e.delay = w.0; e.open = w.1; } self.near = near; self.back = behind; self.fresh = false; }
        let slope = [0, 1].map(|i| ((want[i].0 - self.ears[i].delay) / n, (want[i].1 - self.ears[i].open) / n)); let (dn, db) = ((near - self.near) / n, (behind - self.back) / n);
        let (w, soft) = (2.0 * HEAD * 2.0 * rate, 1.0 - (-std::f32::consts::TAU * 4500.0 / rate).exp());
        for (m, hall) in mix.iter_mut().zip(wet) {
            let s = self.next(step); self.fade = (self.fade - gone).max(0.0); let s = (s[0] + s[1]) * 0.5 * self.fade; top = top.max(s.abs()); play(&mut route, s, m, hall);
            self.dull += (s - self.dull) * soft; self.back += db; self.near += dn;
            let mut x = (s + (self.dull - s) * self.back) * self.near; if let Some(r) = &mut route { r.gain += slide(r.gain, go.0); r.soft += slide(r.soft, go.1); r.low += (x - r.low) * r.soft; x = r.low * r.gain; }
            self.past.copy_within(0..63, 1); self.past[0] = x;
            for (i, e) in self.ears.iter_mut().enumerate() {
                e.delay += slope[i].0; e.open += slope[i].1;
                let p = e.delay.clamp(0.0, 61.0); let k = p as usize; let x = self.past[k] + (self.past[k + 1] - self.past[k]) * p.fract();
                // (1 + open * s / 2w) / (1 + s / 2w), made digital
                let y = ((1.0 + e.open * w) * x + (1.0 - e.open * w) * e.x - (1.0 - w) * e.y) / (1.0 + w);
                e.x = x; e.y = y; m[i] += y;
            }
        }
        self.heard = (self.heard * 0.985).max(top * near * route.as_ref().map_or(1.0, |r| r.gain)); self.route = route;
    }
}

// ---- what is to be heard -------------------------------------------------------------------

type Kept = Arc<Mutex<HashMap<String, Option<Arc<Clip>>>>>;
/// Names of what is heard when things break or get knocked away.
const BROKEN: [&str; 12] = ["break-pane", "break-glass", "break-pottery", "break-pot", "break-wood", "break-metal", "break-stone", "break-food", "knock-metal", "knock-plastic", "knock-cardboard", "knock-wood"];
pub struct Sound { broke: HashSet<(u64, u32)>, dir: PathBuf, info: Option<Info>, kept: Kept, waiting: Arc<AtomicUsize>, orders: Sender<Say>, live: Arc<AtomicUsize>, tick: f64, pub volume: f32, last: Vec<usize>, dice: u32, stream: Option<cpal::Stream>, mixer: Option<Mixer>, pub refused: usize, ear: Vec3, pub played: usize, paced: f32, beds: [(f32, f32, bool); 3], heard: f64, /// Whether sounds are followed with rays, the map as rays see it (or on its way), and who follows them.
    pub rays: bool, /// What the viewer has chosen; a film can have it another way while it is open.
    pub chosen: bool, space: Option<Arc<Space>>, building: Option<(String, Receiver<Space>)>, tracer: Option<Rays>, count: u64 }

const NEAR: [(&str, &str); 10] = [("metal", "solidmetal"), ("wood", "wood"), ("plastic", "plastic_box"), ("rock", "concrete"), ("brick", "concrete"), ("pottery", "tile"), ("cloth", "carpet"), ("asphalt", "concrete"), ("stucco", "plaster"), ("upholstery", "carpet")];
fn surface<'a>(g: &'a HashMap<String, Step>, kind: &str) -> Option<&'a Step> { g.get(kind).or_else(|| g.get(NEAR.iter().find(|n| kind.starts_with(n.0))?.1)).or_else(|| g.get("default")).or_else(|| g.get("concrete")) }

impl Sound {
    fn known(dir: &Path) -> Option<Info> { std::fs::read(dir.join("sounds.json")).ok().and_then(|b| serde_json::from_slice(&b).map_err(|e| eprintln!("sounds.json: {e}")).ok()) }
    /// Reads anew which sounds there are: when the program is started for the first time, or after an update of the game, they are only made while it is open.
    pub fn learn(&mut self) { self.info = Sound::known(&self.dir); }
    pub fn new(home: &Path) -> Sound {
        let ((orders, take), live) = (channel(), Arc::new(AtomicUsize::new(0)));
        let dir = home.join("cache/sounds");
        let info = Sound::known(&dir);
        let rays = std::fs::read_to_string(home.join("cache/rays.txt")).map_or(true, |t| t.trim() != "0");
        Sound { broke: HashSet::new(), dir, info, kept: Default::default(), waiting: Default::default(), orders, live: live.clone(), tick: 0.0, volume: 0.5, last: vec![], dice: 1, stream: None, played: 0, refused: 0, ear: Vec3::ZERO, paced: 1.0, beds: [(0.0, 0.0, false); 3], heard: 0.0, rays, chosen: rays, space: None, building: None, tracer: None, count: 0, mixer: Some(Mixer { orders: take, voices: vec![], rate: 48000.0, eye: Vec3::ZERO, dir: Vec3::Z, loud: 0.5, now_loud: 0.5, level: 0.0, live, beds: Default::default(), pace: 1.0, now_pace: 1.0, music: None, hall: Hall::new(), wet: vec![], sky: (1.0, Vec3::ZERO), mix: vec![] }) }
    }

    /// Opens the loudspeakers. Without any, the program goes on in silence.
    pub fn open(&mut self) -> Result<()> {
        let mut mixer = self.mixer.take().context("open already")?;
        let device = cpal::default_host().default_output_device().context(tr!("There is no device to play sound", "소리를 낼 장치가 없습니다"))?;
        let config = device.default_output_config()?;
        let channels = config.channels() as usize;
        mixer.rate = config.sample_rate() as f32;
        let mut pairs = Vec::<[f32; 2]>::new();
        let stream = device.build_output_stream(config.into(), move |out: &mut [f32], _: &cpal::OutputCallbackInfo| {
            pairs.resize(out.len() / channels, [0.0; 2]);
            mixer.render(&mut pairs);
            for (o, p) in out.chunks_mut(channels).zip(&pairs) { o.fill(0.0); if channels == 1 { o[0] = (p[0] + p[1]) * 0.5; } else { o[0] = p[0]; o[1] = p[1]; } }
        }, |e| eprintln!("sound: {e}"), None)?;
        stream.play()?;
        self.stream = Some(stream);
        Ok(())
    }
    /// For checks: the mixer itself, to be run by hand.
    pub fn by_hand(&mut self) -> Option<Mixer> { self.mixer.take() }

    pub fn set_volume(&mut self, v: f32) { self.volume = v; let _ = self.orders.send(Say::Loud(v)); }
    pub fn silence(&mut self) { let _ = self.orders.send(Say::Quiet); match &mut self.tracer { Some(Rays::Thread(t)) => { let _ = t.send(Ask::Quiet); } Some(Rays::Here(t)) => t.going.clear(), None => {} } }

    /// Turns rays on or off; what sounds already ends the way it began.
    pub fn set_rays(&mut self, on: bool, home: &Path) { self.chosen = on; self.with_rays(on); let _ = std::fs::write(home.join("cache/rays.txt"), if on { "1" } else { "0" }); }
    /// The same for now, without writing it down.
    pub fn with_rays(&mut self, on: bool) { if self.rays == on { return; } self.rays = on; if !on { self.tracer = None; self.space = None; self.building = None; } }
    /// Tells of the map that is in use. Its shape is sorted for rays aside, which takes a second; until then sounds are as they are without.
    pub fn place(&mut self, name: &str, walls: Option<&Collision>) {
        if !self.rays { return; } let Some(walls) = walls else { self.tracer = None; self.space = None; return };
        let here = self.stream.is_none();
        if self.space.as_ref().is_none_or(|s| s.name != name) && self.building.as_ref().is_none_or(|b| b.0 != name) {
            self.tracer = None; self.space = None; let work = Space::new(name, walls); let (tell, got) = channel(); if here { let _ = tell.send(work()); } else { std::thread::spawn(move || { let _ = tell.send(work()); }); } self.building = Some((name.into(), got));
        }
        if let Some(s) = self.building.as_ref().and_then(|b| b.1.try_recv().ok()) { self.building = None; self.space = Some(Arc::new(s)); }
        if let (Some(space), None) = (&self.space, &self.tracer) {
            let t = Tracer { space: space.clone(), ears: None, eye: Vec3::ZERO, going: vec![], orders: self.orders.clone() };
            self.tracer = Some(if here { Rays::Here(Box::new(t)) } else { let (tell, asks) = channel(); std::thread::spawn(move || t.run(asks)); Rays::Thread(tell) });
        }
    }

    fn load(&self, name: &str) {
        let mut k = self.kept.lock().unwrap();
        if k.contains_key(name) { return; }
        k.insert(name.into(), None);
        self.waiting.fetch_add(1, Ordering::Relaxed);
        let (file, name, kept, waiting) = (self.dir.join(name), name.to_string(), self.kept.clone(), self.waiting.clone());
        rayon::spawn(move || { match read(&file) { Ok(c) => { kept.lock().unwrap().insert(name, Some(Arc::new(c))); } Err(e) => eprintln!("{name}: {e:#}") } waiting.fetch_sub(1, Ordering::Relaxed); });
    }

    /// Reads the sounds a demo needs ahead of time, and lets go of the others.
    pub fn preload(&self, demo: &Demo) { self.want(demo, true); }
    /// The same for a demo that comes later: nothing is let go yet.
    pub fn also(&self, demo: &Demo) { self.want(demo, false); }
    fn want(&self, demo: &Demo, only: bool) {
        let Some(i) = &self.info else { return };
        let (eqs, mut names): (HashSet<String>, HashSet<&String>) = (demo.weapons.iter().map(|w| w.eq.to_string()).collect(), HashSet::new());
        for e in eqs.iter().map(String::as_str).chain(["he", "flash", "smoke", "fire", "boom", "beep", "beep-b", "beep-end", "beep-b-end", "trip", "arm", "plant", "defuse", "zap"]).chain(BROKEN) { names.extend(i.list.get(e).into_iter().flatten()); names.extend(i.guns.get(e).and_then(|g| g.far.as_ref()).into_iter().flat_map(|f| &f.f)); }
        for (k, l) in &i.hands { if eqs.contains(k.split('/').next().unwrap_or("")) || k.starts_with("knife") || k.starts_with("1405") { for e in l { names.extend(i.moves.get(&e.1).into_iter().flat_map(|m| &m.f)); } } }
        for s in i.steps.ct.values().chain(i.steps.t.values()).chain(i.steps.land.values()) { names.extend(&s.f); }
        names.extend(&i.steps.jump); names.extend(i.hits.values().flatten().flat_map(|l| &l.f)); names.extend(i.doors.values().flat_map(|l| &l.f));
        if only { self.kept.lock().unwrap().retain(|k, v| v.is_none() || names.contains(k) || k.starts_with("weather/")); }
        for n in names { self.load(n); }
    }
    pub fn ready(&self) -> bool { self.waiting.load(Ordering::Relaxed) == 0 }

    fn chance(&mut self) -> f32 { self.dice = self.dice.wrapping_mul(1664525).wrapping_add(1013904223); (self.dice >> 8) as f32 / 16777216.0 }

    fn say(&mut self, name: &str, place: Option<Vec3>, gain: f32, falls: Falls, most: usize) { self.tell(name, place, gain, falls, most, (1.0, 1.0, 0)); }
    fn tell(&mut self, name: &str, place: Option<Vec3>, gain: f32, falls: Falls, most: usize, (block, echo, who): (f32, f32, u32)) {
        if place.is_some_and(|p| p.distance(self.ear) > 12.0) && SOLO.with(|s| *s) { return; }
        // Nobody hears it: it takes no room.
        if gain * place.map_or(1.0, |p| falls.at(p.distance(self.ear))) < 0.008 { return; } if self.live.load(Ordering::Relaxed) > most { self.refused += 1; return; }
        let Some(clip) = self.kept.lock().unwrap().get(name).cloned().flatten() else { self.load(name); return };
        self.played += 1; if NAMES.with(|n| *n) { println!("sound {:.1} {name} {:.3} of {gain:.2}", self.tick, gain * place.map_or(1.0, |p| falls.at(p.distance(self.ear)))); }
        self.count += 1; let v = Box::new(Voice { clip, at: 0.0, gain, place, falls, block, echo, who, fade: 1.0, leaves: false, heard: 1.0, past: [0.0; 64], n: 0, ears: [Ear::default(); 2], back: 0.0, dull: 0.0, near: 0.0, fresh: true, id: self.count, route: None });
        // Thunder comes from the sky, not from a place.
        match &mut self.tracer { Some(r) if !name.starts_with("weather/") => match r { Rays::Thread(t) => { let _ = t.send(Ask::Voice(v)); } Rays::Here(t) => t.voice(v) }, _ => { let _ = self.orders.send(Say::Play(v)); } }
    }
    fn play(&mut self, id: &str, place: Vec3, pick: f64, gain: f32, own: bool) { self.fire(id, place, pick, gain, own, 0); }
    /// `who`: the player whose gun it is, counted from one.
    fn fire(&mut self, id: &str, place: Vec3, pick: f64, gain: f32, own: bool, who: u32) { let Some(n) = self.info.as_ref().and_then(|i| { let l = i.list.get(id)?; l.get(pick as usize % l.len().max(1)).cloned() }) else { return };
        let Some(g) = self.info.as_ref().and_then(|i| i.guns.get(id)).filter(|g| !g.curve.is_empty()).cloned() else { self.say(&n, (!own).then_some(place), gain, Falls::Soon(5.0, 1.1), ROOM); return };
        self.tell(&n, (!own).then_some(place), gain * g.v, Falls::Along(Arc::new(g.curve)), ROOM, (g.block, 1.0, who * 2));
        // Walls take little of what is heard from afar: it comes over the roofs.
        if let Some(f) = g.far.filter(|f| !own && !f.f.is_empty()) { let name = f.f[pick as usize % f.f.len()].clone(); self.tell(&name, Some(place), gain * f.v, Falls::Along(Arc::new(f.curve)), ROOM, (f.block, 0.35, if who > 0 { who * 2 + 1 } else { 0 })); }
    }

    /// Steps use the game's own volume over distance (in its units), which is what makes them tell so much.
    fn foot(&mut self, files: &[String], base: f32, slot: usize, p: Vec3, eye: Vec3, own: bool) {
        if files.is_empty() { return; }
        let units = eye.distance(p) / UNIT;
        let curve = &self.info.as_ref().unwrap().steps.curve;
        let Some(i) = curve.iter().position(|c| c[0] > units) else { return };
        let (a, b) = (curve[i.saturating_sub(1)], curve[i]);
        let gain = base * if b[0] == a[0] { a[1] } else { a[1] + (b[1] - a[1]) * (units - a[0]) / (b[0] - a[0]) };
        // Never the same recording twice in a row.
        if self.last.len() <= slot { self.last.resize(slot + 1, 0); }
        let n = files.len(); let c = self.chance();
        self.last[slot] = (self.last[slot] + 1 + (c * (n.saturating_sub(1)) as f32) as usize) % n;
        let (f, c) = (files[self.last[slot]].clone(), self.chance());
        self.say(&f, (!own).then_some(p), gain * (0.9 + c * 0.1), Falls::Not, ROOM);
    }

    /// Plays everything that happened since the last picture. Seeking and fast playback stay silent.
    /// `hide`: whose ears these are. `with`: whom the camera goes along with: their shots stay in the middle too, or they would be left behind at the place they were fired from and wander from ear to ear.
    #[allow(clippy::too_many_arguments)]
    pub fn update(&mut self, demo: &Demo, tick: f64, playing: bool, speed: f64, camera: &Camera, hide: Option<usize>, with: Option<usize>, ground: Option<&Ground>, actors: &mut Actors, things: &Things) {
        let from = std::mem::replace(&mut self.tick, tick);
        if !playing || self.volume <= 0.0 || self.info.is_none() { return; }
        let _ = self.orders.send(Say::Listen(camera.eye, camera.dir)); match &mut self.tracer { Some(Rays::Thread(t)) => { let _ = t.send(Ask::Listen(camera.eye)); } Some(Rays::Here(t)) => { t.eye = camera.eye; t.pass(((tick - from) / demo.rate).clamp(0.0, 1.0) as f32); } None => {} }
        if tick <= from || tick - from > demo.rate * 0.5 || speed > 2.0 { return; }
        let (eye, rate) = (camera.eye, demo.rate); self.ear = eye;
        let place = |p: [f32; 3], up: f32| to_world(p[0], p[1], p[2] + up);

        if let Some(ground) = ground {
            let mut steps: Vec<(usize, Step, [f32; 3])> = vec![];
            {
                let s = &self.info.as_ref().unwrap().steps;
                let of = |g: &HashMap<String, Step>, at: [f32; 3]| surface(g, ground.at(place(at, 0.0))).cloned();
                for (slot, st) in actors.state.iter().enumerate() {
                    let Some(st) = st else { continue };
                    let step = if st.landed { of(&s.land, st.at) } else if st.left { s.jump.as_ref().map(|j| Step { f: vec![j.clone()], v: 0.5 }) } else if st.step && demo.meta.game != "csgo" { of(if st.team == 2 { &s.t } else { &s.ct }, st.at) } else { None };
                    if let Some(x) = step { steps.push((slot, x, st.at)); }
                }
                // CS:GO demos record every audible step; CS2 demos only a few, so there the stride decides.
                if demo.meta.game == "csgo" { let l = demo.events("step"); for e in &l[after(l, from)..after(l, tick)] { if let Some(st) = actors.state.get(e.p.max(0) as usize).cloned().flatten() { if let Some(x) = of(if st.team == 2 { &s.t } else { &s.ct }, st.at) { steps.push((e.p as usize, x, st.at)); } } } }
            }
            for (slot, s, at) in steps { self.foot(&s.f, s.v, slot, place(at, 0.0), eye, Some(slot) == hide); }
        }

        // Drawing, reloading, pulling pins: the sounds written into the clips. Others hear only the loud ones, and only nearby.
        let mut moves = vec![];
        for slot in 0..demo.players.len() {
            let Some(o) = demo.sample(tick, slot).filter(|o| o.alive) else { continue };
            let (own, p) = (Some(slot) == hide, to_world(o.x, o.y, o.z + 50.0));
            if !own && eye.distance(p) > 28.0 { continue; }
            let key = actors.hand_key(demo, tick, slot);
            if key.is_empty() { continue; }
            let i = self.info.as_ref().unwrap();
            hand_sounds(demo, slot, from, tick, &|k| i.hands.get(&format!("{key}/{k}")), &|k| actors.view_length(&format!("{key}/{k}")), &mut |e, at| if let Some(m) = i.moves.get(&e.1).filter(|m| !m.f.is_empty() && (own || e.2 != 0)) { moves.push((m.f[at.round() as usize % m.f.len()].clone(), p, m.v.min(1.0) * if own { 0.8 } else { 0.6 }, own)); });
        }
        for (f, p, g, own) in moves { self.say(&f, (!own).then_some(p), g, Falls::Soon(2.0, 1.4), ROOM); }

        for e in &demo.fire[after(&demo.fire, from)..after(&demo.fire, tick)] { let eq = demo.eq(e.w); if crate::zeus::empty(demo, e) { continue; } if let Some(o) = demo.sample(e.k, e.p) { let (at, own) = (to_world(o.x, o.y, o.z + 55.0), Some(e.p) == hide || Some(e.p) == with);
            // From some way off it is as loud as it is there.
            let id = eq.to_string(); let gain = if own && Some(e.p) != hide { let far = eye.distance(at); self.info.as_ref().and_then(|i| i.guns.get(&id)).filter(|g| !g.curve.is_empty()).map_or(Falls::Soon(5.0, 1.1).at(far), |g| Falls::Along(Arc::new(g.curve.clone())).at(far)) } else { 1.0 };
            self.fire(&id, at, e.k, 0.8 * gain, own, e.p as u32 + 1); } }
        for k in demo.kills.iter().filter(|k| k.k > from && k.k <= tick && demo.eq(k.w) == crate::zeus::ZEUS) { if let Some(o) = demo.sample(k.k - 1.0, k.v.max(0) as usize) { self.play("zap", to_world(o.x, o.y, o.z + 60.0), k.k, 0.7, Some(k.v.max(0) as usize) == hide); } }
        self.hits(demo, from, tick, hide);
        let now = |kind: &str| { let l = demo.events(kind); &l[after(l, from)..after(l, tick)] };
        for (kind, g) in [("he", 1.0), ("flash", 1.0), ("smoke", 0.7)] { for e in now(kind) { self.play(kind, place(e.pos, 0.0), e.k, g, false); } }
        // Whatever breaks. Some of it is found out a moment late, so each is remembered.
        let mut loud = 0; for b in &things.lately { if b.k > tick || tick - b.k > 0.3 * rate || !self.broke.insert((b.k.to_bits(), b.at.x.to_bits())) || loud > 4 { continue; } loud += 1;
            let id = match (b.kind, b.whole) { ("glass", _) => if b.size > 0.55 { "break-pane" } else { "break-glass" }, ("pottery", _) => if b.size > 0.3 { "break-pot" } else { "break-pottery" }, ("wood", false) => "break-wood", ("wood", true) => "knock-wood", ("stone", _) => "break-stone", ("food", _) => "break-food", ("cardboard" | "cloth", _) => "knock-cardboard", ("plastic", _) => "knock-plastic", (_, false) => "break-metal", _ => "knock-metal" };
            self.play(id, b.at, b.k + b.at.x as f64 * 10.0, (0.35 + b.size * 0.5).min(0.9), false); }
        if self.broke.len() > 4000 { self.broke.clear(); }
        // Doors: the latch, the hinges, and how they strike the wall or the frame.
        for c in &things.creaks[things.creaks.partition_point(|c| c.k <= from)..things.creaks.partition_point(|c| c.k <= tick)] {
            let Some(l) = self.info.as_ref().and_then(|i| i.doors.get(&c.event)).filter(|l| !l.f.is_empty()).cloned() else { continue };
            self.tell(&l.f[c.k as usize % l.f.len()], Some(c.at), l.v, Falls::Along(Arc::new(l.curve)), ROOM, (l.block, 1.0, 0));
        }
        for f in &demo.blazes { if let Some((k, p)) = f.list.first().and_then(|f| Some((f.0, *f.1.first()?))).filter(|f| f.0 > from && f.0 <= tick) { self.play("fire", place(p, 0.0), k, 1.0, false); } }
        for (kind, id) in [("planted", "plant"), ("defuse_begin", "defuse")] { for e in now(kind) { if let Some(o) = demo.sample(e.k, e.p.max(0) as usize) { self.play(id, to_world(o.x, o.y, o.z), 0.0, 1.0, false); } } }
        let bombs = demo.events("bomb");
        let Some(at) = bombs[..after(bombs, tick)].last().map(|b| place(b.pos, 0.0)) else { return };
        for _ in now("exploded") { self.play("boom", at, 0.0, 1.6, false); }
        if let Some((r, p)) = demo.round_at(tick).and_then(|r| Some((r, r.planted.filter(|p| *p < from)?))) {
            // It goes on when the round is over already, unless somebody defused it.
            let l = demo.events("defused"); if l[after(l, p)..after(l, tick)].is_empty() {
                let (fuse, t, was, at) = (fuse(demo), (tick - p) / rate, (from - p) / rate, at + vec3(0.0, 0.1, 0.0)); let b = r.site == "B";
                // For the last eleven seconds there are shorter ones, which come a little late.
                let end = fuse - t <= 11.0; let late = if !end { 0.0 } else if b { 0.07 } else { 0.05 };
                if beeps(t - late, fuse) > beeps(was - late, fuse) {
                    // The nearer the end, the farther it is heard: up to five times as far.
                    let far = 1.0 / (0.2 + 0.8 * (1.0 - t / fuse).clamp(0.0, 1.0)) as f32; let id = match (b, end) { (false, false) => "beep", (true, false) => "beep-b", (false, true) => "beep-end", _ => "beep-b-end" };
                    if let Some((n, g)) = self.info.as_ref().and_then(|i| Some((i.list.get(id)?.first()?.clone(), i.guns.get(id)?.clone()))) { self.tell(&n, Some(at), 0.8 * g.v, Falls::Along(Arc::new(g.curve.iter().map(|c| [c[0] * far, c[1]]).collect())), ROOM, (g.block, 1.0, 0)); }
                }
                for (id, s) in [("trip", fuse - 1.0), ("arm", fuse)] { if was < s && t >= s { self.play(id, at, 0.0, 0.8, false); } }
            }
        }
    }
    /// Bullets in bodies, helmets and vests, as the game lets those hear them who fired, who were hit, and all others.
    fn hits(&mut self, demo: &Demo, from: f64, tick: f64, own: Option<usize>) {
        let rate = demo.rate; let mut all: Vec<(Layer, Option<Vec3>, bool)> = vec![];
        let Some(info) = &self.info else { return }; if info.hits.is_empty() { return; }
        for l in &demo.hurts {
            let now = &l[after(l, from - 0.25 * rate)..after(l, tick)];
            for (i, h) in now.iter().enumerate() {
                if !(1..400).contains(&demo.eq(h.w)) || h.v < 0 { continue; } let v = h.v as usize;
                // Pellets that hit at once are one sound, and the head counts most.
                if now.iter().enumerate().any(|(j, o)| j != i && o.a == h.a && o.k == h.k && ((o.g == 1) > (h.g == 1) || (o.g == 1) == (h.g == 1) && j < i)) { continue; }
                let Some(s) = demo.sample(h.k - 1.0, v) else { continue }; let head = h.g == 1;
                let armour = if head { s.flags & crate::demo::flag::HELMET != 0 } else { s.armor > 0 && !matches!(h.g, 6 | 7) };
                let dies = demo.kills[after(&demo.kills, h.k - 2.0)..after(&demo.kills, h.k + 2.0)].iter().any(|k| k.v == h.v);
                let who = if own == Some(v) { "Victim" } else if own.is_some_and(|o| o as i32 == h.a) { "AttackerFeedback" } else { "Onlooker" };
                let place = (who != "Victim").then(|| to_world(s.x, s.y, s.z + if head { 62.0 } else { 45.0 }));
                for x in info.hits.get(&format!("{}{}{}.{who}", if dies { "Death" } else { "Damage" }, if head { "HeadShot" } else { "Body" }, if armour { "Armor" } else { "" })).into_iter().flatten() { let k = h.k + x.delay * rate; if k > from && k <= tick && !x.f.is_empty() { all.push((x.clone(), place, who == "AttackerFeedback")); } }
            }
        }
        for (x, place, mine) in all { let n = x.f[(self.chance() * x.f.len() as f32) as usize % x.f.len()].clone(); self.tell(&n, place, 0.8 * x.v, if place.is_some() { Falls::Along(Arc::new(x.curve)) } else { Falls::Not }, ROOM, (x.block, if mine { 0.3 } else { 1.0 }, 0)); }
    }
    /// Slow motion: everything that sounds from now on, and whatever still does, gets slower with it.
    pub fn pace(&mut self, p: f32) { if (p - self.paced).abs() > 0.01 { self.paced = p; let _ = self.orders.send(Say::Pace(p.clamp(0.12, 1.5))); } }
    /// Plays a piece of music from a second on, or stops it.
    pub fn music(&mut self, m: Option<(Arc<Clip>, f64, f32)>) { let _ = self.orders.send(Say::Music(m)); }
    /// Gets the sounds of the weather ready.
    pub fn weather(&self, home: &Path) {
        let (home, dir, kept) = (home.to_path_buf(), self.dir.clone(), self.kept.clone());
        std::thread::spawn(move || {
            if let Err(e) = crate::weather::sounds(&home) { eprintln!("weather: {e:#}"); }
            for n in crate::weather::HEARD { let key = format!("weather/{}", n.0); if kept.lock().unwrap().contains_key(&key) { continue; } if let Some(c) = crate::weather::recording(&dir, n.0).and_then(|f| read(&f).ok()) { kept.lock().unwrap().insert(key, Some(Arc::new(c))); } }
        });
    }
    /// Rain, wind and thunder at a time in seconds. `open`: how much of the sky is open above whoever listens.
    pub fn air(&mut self, w: &crate::weather::Weather, open: f32, time: f64, playing: bool) {
        let (from, on) = (std::mem::replace(&mut self.heard, time), w.on && playing);
        let clip = |s: &Sound, n: &str| s.kept.lock().unwrap().get(n).cloned().flatten();
        let (out, dull) = (0.3 + 0.7 * open, 0.92 * (1.0 - open)); let loud = if on { w.sound * out } else { 0.0 };
        for (i, name, gain) in [(0, "weather/rain", (w.rain - 0.35).max(0.0) / 0.65), (1, "weather/drizzle", if w.rain > 0.0 { (w.rain * 2.4).min(1.0) * (1.0 - 0.5 * w.rain) } else { 0.0 }), (2, "weather/wind", (w.wind - 0.1).max(0.0) * 1.1 * if w.on { 0.5 + 0.5 * w.snow.max(w.sand).max(w.wind) } else { 0.0 })] {
            let g = gain * loud * 0.55; if (g - self.beds[i].0).abs() < 0.004 && (dull - self.beds[i].1).abs() < 0.02 && !(g > 0.0 && !self.beds[i].2) && (g > 0.0) == (self.beds[i].0 > 0.0) { continue; }
            let c = if g > 0.0 { clip(self, name) } else { None }; self.beds[i] = (g, dull, c.is_some()); let _ = self.orders.send(Say::Bed(i, c, g, dull));
        }
        if !on || time <= from || time - from > 0.5 { return; }
        for b in crate::weather::bolts(w, from - 10.0, time) { let at = b.at + b.far as f64 / 343.0; if at > from && at <= time { let near = b.far < 900.0; self.say(&format!("weather/{}{}", if near { "near" } else { "far" }, b.shape as usize % 4), None, w.sound * if near { 1.0 } else { 0.75 - b.far / 7000.0 } * (0.45 + 0.55 * open), Falls::Not, ROOM); } }
    }
    pub fn at(&mut self, tick: f64) { self.tick = tick; }
}
