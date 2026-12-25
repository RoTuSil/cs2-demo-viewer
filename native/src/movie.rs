//! A frag movie: scenes from many demos in a row, each with its camera, its speed and how it begins, and what holds for all of them.
use crate::lang::Says;
use crate::demo::Demo;
use crate::lens::Lens;
use crate::library::Match;
use crate::stage::{Cam, FOV, Orbit, Stage, vertical};
use crate::weather::Weather;
use crate::world::{Camera, look_dir};
use anyhow::{Context, Result};
use glam::Vec3;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Shot { #[default] Eyes, Chase, Around, Path, Rival, Head, Body }
pub const SHOTS: [(Shot, Says, Says); 7] = [(Shot::Eyes, Says("First person", "1인칭"), Says("Through the player's eyes.", "선수의 눈으로 봅니다.")), (Shot::Head, Says("Head", "머리"), Says("Fixed to the player's head. The body can be seen.", "선수의 머리에 붙어 갑니다. 몸이 그대로 보입니다.")), (Shot::Body, Says("Bodycam", "바디캠"), Says("A wide camera worn on the player's chest.", "선수가 가슴에 단 광각 카메라로 봅니다.")), (Shot::Chase, Says("Third person", "3인칭"), Says("Follows behind the player.", "선수 뒤를 따라갑니다.")), (Shot::Around, Says("Orbit", "맴돌기"), Says("Slowly circles the player.", "선수 주위를 천천히 돕니다.")), (Shot::Path, Says("Camera path", "카메라 길"), Says("Joins the places you set with a smooth path.", "직접 놓은 자리들을 부드럽게 잇습니다.")), (Shot::Rival, Says("Opponent", "상대 시점"), Says("Through the victim's eyes.", "당하는 쪽의 눈으로 봅니다."))];
/// How a scene takes over from the one before.
#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Join { #[default] Cut, Melt, Black, White }
pub const JOINS: [(Join, Says); 4] = [(Join::Cut, Says("Cut", "바로")), (Join::Melt, Says("Cross-fade", "겹쳐서")), (Join::Black, Says("Black", "검은 화면")), (Join::White, Says("White flash", "흰 섬광"))];

/// A place for the camera at a tick.
#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Debug)]
pub struct Key { pub at: f64, pub pos: [f32; 3], pub yaw: f32, pub pitch: f32, pub fov: f32 }

/// What can be set for watching as well: how hands and camera go along with the body, and what lies over the picture.
#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Debug)]
#[serde(default)]
pub struct Ways { pub arms: crate::actors::Arms, pub aims: crate::irons::Aim, pub loose: f32, pub shake: f32, pub flip: f32, pub star: f32, pub lean: bool, /// The other side in a small picture, players behind walls, and the keys that are held.
    pub rival: bool, pub xray: bool, pub press: bool }
impl Default for Ways { fn default() -> Ways { Ways { arms: Default::default(), aims: Default::default(), loose: 1.0, shake: 1.0, flip: 1.0, star: 1.0, lean: true, rival: false, xray: false, press: false } } }
impl Ways { /// As it is set for watching. What lies over the picture there helps to follow a demo; a film has none of it until somebody says so.
    pub fn of(w: &crate::app::Watch) -> Ways { Ways { arms: w.arms, aims: w.aims, loose: w.loose, shake: w.shake, flip: w.flip, star: w.star, lean: w.lean, ..Default::default() } } }

#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
#[serde(default)]
pub struct Clip {
    pub demo: String, pub map: String, pub steam: String, pub title: String, pub from: f64, pub to: f64, pub rate: f64, pub kills: Vec<f64>,
    pub shot: Shot, /// Around the player: degrees sideways, degrees down, metres away.
    pub orbit: [f32; 3], /// Degrees a second the camera goes around by itself.
    pub turn: f32, /// Angle of view across a 4:3 picture, 0: as in the game.
    pub fov: f32, /// How many times as large as in the game the recoil is in the views from the body; without a number as it is set for watching.
    pub kick: Option<f32>, /// The same for the gun and the arms.
    pub push: Option<f32>, pub keys: Vec<Key>, pub speed: f32, /// How slow it gets around a kill: 1 is not at all.
    pub slow: f32, pub join: Join, pub long: f32, pub text: String, /// 0 above, 1 in the middle, 2 below.
    pub place: u8, pub size: f32, pub weather: Option<Weather>, /// What is sharp; without one of its own as in the whole film.
    pub lens: Option<Lens>, /// The same for hands, camera and what lies over the picture.
    pub ways: Option<Ways>,
}
impl Default for Clip { fn default() -> Clip { Clip { demo: String::new(), map: String::new(), steam: String::new(), title: String::new(), from: 0.0, to: 0.0, rate: 64.0, kills: vec![], shot: Shot::Eyes, orbit: [0.0, 12.0, 3.2], turn: 25.0, fov: 0.0, kick: None, push: None, keys: vec![], speed: 1.0, slow: 1.0, join: Join::Cut, long: 0.4, text: String::new(), place: 2, size: 44.0, weather: None, lens: None, ways: None } } }

/// What is done to the finished picture.
#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Debug, Default)]
#[serde(default)]
pub struct Look { pub contrast: f32, pub colour: f32, pub warm: f32, pub corners: f32, pub grain: f32, pub bars: f32, pub focus: f32, pub blur: f32 }

#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
#[serde(default)]
pub struct Movie {
    pub name: String, pub clips: Vec<Clip>, pub look: Look, pub weather: Weather, /// What is sharp, and how much the rest is not.
    pub lens: Lens, pub feed: bool, pub cross: bool, /// What tells of a kill in the picture. Films from before there was such a thing stay as they are.
    #[serde(default = "no_marks")]
    pub marks: crate::marks::Way, /// How big that is and how far it is turned; this and what follows is as it is set for watching unless the film has its own.
    pub mark_size: Option<f32>, pub mark_open: Option<f32>, pub rays: Option<bool>, pub ways: Option<Ways>, pub music: Option<PathBuf>, pub music_gain: f32, /// Seconds into the piece where the film begins.
    pub music_from: f64, pub game_gain: f32, pub size: [u32; 2], pub fps: u32, pub quality: u8,
}
/// The shortest and the longest side a film may have.
pub const SIDES: [u32; 2] = [240, 7680];
/// The nearest size a film can really have: even numbers, because colour is kept for two dots at a time, and no more dots than 8K.
pub fn sized(size: [u32; 2]) -> [u32; 2] {
    let [w, h] = size.map(|v| v.clamp(SIDES[0], SIDES[1]) as f64); let k = (7680.0 * 4320.0 / (w * h)).sqrt().min(1.0); [w, h].map(|v| ((v * k + 1e-6) as u32).max(SIDES[0]) & !1)
}
fn no_marks() -> crate::marks::Way { crate::marks::Way::Off }
impl Default for Movie { fn default() -> Movie { Movie { name: String::new(), clips: vec![], look: Look::default(), weather: Weather::default(), lens: Lens { way: crate::lens::On::Player, ..Lens::default() }, feed: true, cross: true, marks: crate::marks::Way::Gun, mark_size: None, mark_open: None, rays: None, ways: None, music: None, music_gain: 0.7, music_from: 0.0, game_gain: 0.8, size: [1920, 1080], fps: 60, quality: 1 } } }

fn smooth(t: f32) -> f32 { let t = t.clamp(0.0, 1.0); t * t * (3.0 - 2.0 * t) }

impl Clip {
    /// How fast it goes at a tick.
    pub fn pace(&self, k: f64) -> f64 {
        let mut s = 1.0f32;
        if self.slow < 0.999 { for q in &self.kills { let u = ((k - q) / self.rate) as f32; let deep = smooth((u + 0.38) / 0.26) * (1.0 - smooth((u - 0.32) / 0.4)); s = s.min(1.0 + (self.slow - 1.0) * deep); } }
        (s * self.speed).clamp(0.02, 16.0) as f64
    }
    /// Seconds of the film that have gone by at every tick of the scene.
    pub fn table(&self) -> Vec<f64> {
        let n = (self.to - self.from).ceil().clamp(1.0, 64.0 * 600.0) as usize; let step = (self.to - self.from).max(1.0) / n as f64; let (mut t, mut out) = (0.0, Vec::with_capacity(n + 1)); out.push(0.0);
        for i in 0..n { t += step / (self.rate * self.pace(self.from + (i as f64 + 0.5) * step)); out.push(t); }
        out
    }
    /// The tick that belongs to a second of the scene.
    pub fn tick(&self, table: &[f64], t: f64) -> f64 {
        let i = table.partition_point(|x| *x <= t).clamp(1, table.len() - 1); let (a, b) = (table[i - 1], table[i]);
        self.from + ((i - 1) as f64 + ((t - a) / (b - a).max(1e-9)).clamp(0.0, 1.0)) * (self.to - self.from) / (table.len() - 1) as f64
    }
    pub fn slot(&self, d: &Demo) -> usize { d.players.iter().position(|p| p.steam == self.steam).unwrap_or(0) }
    /// Whoever is about to be killed, for the view from the other side.
    fn rival(&self, d: &Demo, k: f64) -> Option<usize> {
        let me = self.slot(d) as i32; let l: Vec<_> = d.kills.iter().filter(|x| x.a == me && x.v != me && x.k >= self.from && x.k <= self.to).collect();
        l.iter().find(|x| x.k > k - self.rate * 0.7).or(l.last()).map(|x| x.v as usize)
    }

    /// Where the camera is on its way through the places set for it.
    pub fn on_path(&self, k: f64) -> Option<Key> {
        let l = &self.keys; let (a, b) = (l.first()?, l.last()?);
        if l.len() == 1 || k <= a.at { return Some(*a); } if k >= b.at { return Some(*b); }
        let i = l.partition_point(|x| x.at <= k) - 1; let (p, q) = (&l[i], &l[i + 1]); let h = (q.at - p.at) as f32; let u = ((k - p.at) as f32 / h.max(1e-3)).clamp(0.0, 1.0);
        let flat = |x: f32, near: f32| near + ((x - near + 540.0).rem_euclid(360.0) - 180.0);
        // On a curve through all of them, at rest at both ends.
        let one = |f: &dyn Fn(&Key) -> f32, round: bool| {
            let y0 = f(p); let v = |j: usize, near: f32| if round { flat(f(&l[j]), near) } else { f(&l[j]) }; let y1 = v(i + 1, y0);
            let m0 = if i > 0 { (y1 - v(i - 1, y0)) / (q.at - l[i - 1].at) as f32 * h } else { 0.0 }; let m1 = if i + 2 < l.len() { (v(i + 2, y1) - y0) / (l[i + 2].at - p.at) as f32 * h } else { 0.0 };
            let (u2, u3) = (u * u, u * u * u); (2.0 * u3 - 3.0 * u2 + 1.0) * y0 + (u3 - 2.0 * u2 + u) * m0 + (3.0 * u2 - 2.0 * u3) * y1 + (u3 - u2) * m1
        };
        Some(Key { at: k, pos: [one(&|x| x.pos[0], false), one(&|x| x.pos[1], false), one(&|x| x.pos[2], false)], yaw: one(&|x| x.yaw, true), pitch: one(&|x| x.pitch, false), fov: one(&|x| x.fov, false) })
    }

    /// The camera at a tick: whose eyes it is about, and whether it looks out of them.
    pub fn camera(&self, d: &Demo, stage: &Stage, k: f64, t: f64, aspect: f32) -> Option<(Camera, usize, bool)> {
        let me = self.slot(d); let wide = |c: Camera| if self.fov > 0.0 { Camera { fov: vertical(self.fov), ..c } } else { c };
        match self.shot {
            Shot::Eyes | Shot::Rival => {
                let slot = if self.shot == Shot::Rival { self.rival(d, k).unwrap_or(me) } else { me };
                let (c, _, dead) = stage.look_through(d, k, slot, Cam::Eyes, Orbit { yaw: 20.0, pitch: 18.0, dist: 2.8 }, aspect)?;
                Some((if (c.fov - FOV).abs() < 0.1 { wide(c) } else { c }, slot, dead.is_none()))
            }
            Shot::Body => { let (c, _, _) = stage.look_through(d, k, me, Cam::Body, Orbit { yaw: 20.0, pitch: 18.0, dist: 2.8 }, aspect)?; Some((c, me, false)) }
            Shot::Head => { let (c, _, _) = stage.look_through(d, k, me, Cam::Head, Orbit { yaw: 20.0, pitch: 18.0, dist: 2.8 }, aspect)?; Some((wide(c), me, false)) }
            Shot::Chase | Shot::Around => { let yaw = self.orbit[0] + if self.shot == Shot::Around { self.turn * t as f32 } else { 0.0 }; let (c, _, _) = stage.look_through(d, k, me, Cam::Chase, Orbit { yaw, pitch: self.orbit[1], dist: self.orbit[2] }, aspect)?; Some((wide(c), me, false)) }
            Shot::Path => { let p = self.on_path(k)?; Some((Camera { eye: Vec3::from(p.pos), dir: look_dir(p.yaw, p.pitch), fov: vertical(p.fov), aspect, near: 0.05, far: 1200.0, hands: crate::world::HANDS, roll: 0.0 }, me, false)) }
        }
    }
}

impl Shot {
    /// Whether the ears are those of the player, and whether the camera at least goes along with them.
    pub fn hears(self) -> (bool, bool) { match self { Shot::Eyes | Shot::Rival | Shot::Head | Shot::Body => (true, true), Shot::Chase | Shot::Around => (false, true), Shot::Path => (false, false) } }
}

impl Movie {
    /// What holds for a scene: its own, or that of the film, or that for watching.
    pub fn ways(&self, i: usize, w: &crate::app::Watch) -> Ways { self.clips.get(i).and_then(|c| c.ways).or(self.ways).unwrap_or_else(|| Ways::of(w)) }
    pub fn dir(home: &Path) -> PathBuf { home.join("movies") }
    /// All movies that were begun, the latest first.
    pub fn list(home: &Path) -> Vec<(PathBuf, Movie)> {
        let mut l: Vec<_> = std::fs::read_dir(Movie::dir(home)).into_iter().flatten().flatten().filter(|e| e.path().extension().is_some_and(|x| x == "json")).filter_map(|e| Some((e.metadata().ok()?.modified().ok()?, e.path(), Movie::read(&e.path()).ok()?))).collect();
        l.sort_by_key(|x| std::cmp::Reverse(x.0)); l.into_iter().map(|x| (x.1, x.2)).collect()
    }
    /// Whether the lamps are lit in one of its scenes.
    pub fn dark(&self) -> bool { self.clips.iter().any(|c| crate::lamps::gloom(c.weather.as_ref().unwrap_or(&self.weather)) > crate::lamps::DUSK) }
    pub fn read(f: &Path) -> Result<Movie> {
        let mut m: Movie = serde_json::from_slice(&std::fs::read(f)?).with_context(|| format!("{}", f.display()))?; m.size = sized(m.size);
        // Before films had a lens there was one number for it.
        if m.look.focus > 0.0 { m.lens = Lens { on: true, way: crate::lens::On::Player, much: (m.look.focus * 0.667).clamp(0.05, 1.0), ..Lens::default() }; m.look.focus = 0.0; }
        Ok(m)
    }
    pub fn write(&self, f: &Path) -> Result<()> { if let Some(d) = f.parent() { std::fs::create_dir_all(d)?; } let part = f.with_extension("json.part"); std::fs::write(&part, serde_json::to_vec_pretty(self)?)?; std::fs::rename(part, f)?; Ok(()) }
    /// A name that no movie has yet.
    pub fn fresh(home: &Path) -> (PathBuf, Movie) { let d = Movie::dir(home); let n = (1..).find(|n| !d.join(trf!("Frag movie {n}.json", "프랙무비 {n}.json")).exists()).unwrap(); (d.join(trf!("Frag movie {n}.json", "프랙무비 {n}.json")), Movie { name: trf!("Frag movie {n}", "프랙무비 {n}"), ..Default::default() }) }

    /// Puts what a search found at the end. `whole`: a moment is one scene from its first kill to its last; otherwise only what lies around the kills is taken, and pieces that are far apart become scenes of their own.
    pub fn take(&mut self, m: &Match, only: Option<usize>, rate: f64, whole: bool) {
        for (i, x) in m.moments.iter().enumerate() {
            if only.is_some_and(|o| o != i) { continue; }
            let all = x.parts.first().zip(x.parts.last()).filter(|_| whole).map(|(a, b)| [a[0], b[1]]);
            for p in all.as_ref().map_or(&x.parts[..], std::slice::from_ref) { self.clips.push(Clip { demo: m.meta.id.clone(), map: m.meta.map.clone(), steam: x.steam.clone(), title: format!("{} · {}", x.name, x.title), from: p[0], to: p[1], rate, kills: x.kills.iter().copied().filter(|k| *k >= p[0] && *k <= p[1]).collect(), ..Default::default() }); }
        }
    }

    /// Whether the scene after one goes on with the same player in the same demo, so that both can be one.
    pub fn goes_on(&self, i: usize) -> bool { self.clips.get(i).zip(self.clips.get(i + 1)).is_some_and(|(a, b)| a.demo == b.demo && a.steam == b.steam && b.to > a.from && b.from >= a.from) }
    /// Makes one scene of two, with everything that lies between them. It keeps the settings of the first.
    pub fn bridge(&mut self, i: usize) { if !self.goes_on(i) { return; } let b = self.clips.remove(i + 1); let a = &mut self.clips[i]; a.to = a.to.max(b.to); a.kills.extend(b.kills); a.kills.sort_by(f64::total_cmp); a.kills.dedup(); }

    pub fn tables(&self) -> Vec<Vec<f64>> { self.clips.iter().map(Clip::table).collect() }
    /// Seconds of the whole film.
    pub fn length(tables: &[Vec<f64>]) -> f64 { tables.iter().filter_map(|t| t.last()).sum() }
    pub fn begins(tables: &[Vec<f64>], i: usize) -> f64 { tables.iter().take(i).filter_map(|t| t.last()).sum() }
    /// The scene at a second of the film, and how far into it.
    pub fn at(tables: &[Vec<f64>], t: f64) -> Option<(usize, f64)> { let mut left = t.max(0.0); for (i, x) in tables.iter().enumerate() { let n = *x.last()?; if left < n || i + 1 == tables.len() { return Some((i, left.min(n))); } left -= n; } None }
    /// How much of the picture is covered by the way a scene begins or the next one does: black, white, and the picture before.
    pub fn cover(&self, i: usize, t: f64) -> [f32; 3] {
        let c = &self.clips[i]; let long = c.long.max(0.05) as f64; let mut out = [0.0f32; 3]; let u = (1.0 - t / long).clamp(0.0, 1.0) as f32;
        match c.join { Join::Cut => {} Join::Melt => out[2] = if i > 0 { smooth(u) } else { 0.0 }, Join::Black => out[0] = smooth(u), Join::White => out[1] = u * u }
        out
    }
    /// Shifts the beginnings of the scenes a little, so that the first kill of each falls on a beat.
    pub fn on_beat(&mut self, beats: &[f64]) {
        let mut start = 0.0;
        for c in &mut self.clips {
            if let Some(k) = c.kills.first().copied().filter(|k| *k > c.from) {
                let t = c.table(); let i = ((k - c.from) / (c.to - c.from) * (t.len() - 1) as f64) as usize; let hit = start + t[i.min(t.len() - 1)];
                if let Some(b) = beats.iter().copied().min_by(|a, b| (a - hit).abs().total_cmp(&(b - hit).abs())).filter(|b| (b - hit).abs() < 0.6) { c.from = (c.from - (b - hit) * c.rate * c.pace(c.from)).min(k - 8.0).max(0.0); }
            }
            start += c.table().last().copied().unwrap_or(0.0);
        }
    }
}

/// A piece of music, ready to be played: its samples, how loud it is every fiftieth of a second, and where its beats are.
pub struct Tune { pub clip: std::sync::Arc<crate::sound::Clip>, pub loud: Vec<f32>, pub beats: Vec<f64>, pub seconds: f64 }

/// The program that reads and writes music and film.
pub fn ffmpeg() -> Option<PathBuf> {
    let mut l: Vec<PathBuf> = std::env::var_os("PATH").map(|p| std::env::split_paths(&p).collect()).unwrap_or_default(); l.extend(["C:/ffmpeg", "C:/ffmpeg/bin", "C:/Program Files/ffmpeg/bin"].map(PathBuf::from));
    l.into_iter().map(|d| d.join("ffmpeg.exe")).find(|f| f.is_file())
}
/// A program without a window of its own.
pub fn quiet(exe: &Path) -> std::process::Command { use std::os::windows::process::CommandExt; let mut c = std::process::Command::new(exe); c.creation_flags(0x0800_0000); c }

impl Tune {
    pub fn load(file: &Path) -> Result<Tune> {
        let f = ffmpeg().context(tr!("FFmpeg is needed to read music. Put ffmpeg.exe into a folder on the PATH or into C:\\ffmpeg.", "음악을 읽으려면 ffmpeg가 필요합니다. ffmpeg.exe를 PATH에 있는 폴더나 C:\\ffmpeg에 넣어 주세요."))?;
        let out = quiet(&f).args(["-v", "error", "-i"]).arg(file).args(["-vn", "-f", "s16le", "-ac", "2", "-ar", "48000", "-"]).stdin(std::process::Stdio::null()).output()?;
        anyhow::ensure!(out.stdout.len() > 48000, trf!("The music could not be read: {}", "음악을 읽지 못했습니다: {}", String::from_utf8_lossy(&out.stderr).lines().last().unwrap_or("")));
        let data: Vec<i16> = out.stdout.chunks_exact(2).map(|b| i16::from_le_bytes([b[0], b[1]])).collect();
        let loud: Vec<f32> = data.chunks(960 * 2).map(|c| c.iter().map(|s| (*s as f32 / 32768.0).abs()).fold(0.0, f32::max)).collect();
        // Beats are where the low notes suddenly get louder.
        let (mut low, mut energy, mut sum, hop) = (0.0f32, Vec::<f32>::new(), 0.0, 480);
        for (i, s) in data.chunks_exact(2).enumerate() { let x = (s[0] as f32 + s[1] as f32) / 65536.0; low += (x - low) * 0.02; sum += low * low; if i % hop == hop - 1 { energy.push((sum / hop as f32).sqrt()); sum = 0.0; } }
        let rise: Vec<f32> = (0..energy.len()).map(|i| if i < 3 { 0.0 } else { (energy[i] - energy[i - 3]).max(0.0) }).collect();
        let mut beats = vec![];
        for i in 20..rise.len().saturating_sub(20) { let near = &rise[i.saturating_sub(75)..(i + 75).min(rise.len())]; let mean = near.iter().sum::<f32>() / near.len() as f32; if rise[i] > mean * 2.6 + 0.004 && rise[i - 12..i + 13].iter().all(|x| *x <= rise[i]) { beats.push(i as f64 * hop as f64 / 48000.0); } }
        Ok(Tune { seconds: data.len() as f64 / 96000.0, clip: std::sync::Arc::new(crate::sound::Clip { data, channels: 2, rate: 48000.0 }), loud, beats })
    }
}
