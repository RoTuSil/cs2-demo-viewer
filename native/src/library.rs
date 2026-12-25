//! The demos on this computer, and the best moments of every one of them.
use crate::lang::Says;
use crate::demo::{Meta, STREAM_VERSION};
use crate::files::find_game;
use crate::folders::Folders;
use anyhow::{Result, bail};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::UNIX_EPOCH;

const HIDDEN: u32 = 0x0800_0000; const IDLE: u32 = 0x40; const BELOW: u32 = 0x4000; // how programs are started: without a window, and with less priority

/// Game and map of a demo file, from its first bytes.
fn peek(file: &Path) -> Option<(&'static str, String)> {
    let mut b = vec![0u8; 4096];
    let n = std::io::Read::read(&mut std::fs::File::open(file).ok()?, &mut b).ok()?;
    b.truncate(n);
    if b.starts_with(b"HL2DEMO") { let m = b.get(536..796)?; return Some(("csgo", String::from_utf8_lossy(&m[..m.iter().position(|c| *c == 0).unwrap_or(260)]).into())); }
    if !b.starts_with(b"PBDEMS2") { return None; }
    // The map is field 5 of the header message.
    let mut p = 16;
    let varint = |p: &mut usize| { let (mut r, mut s) = (0u64, 0); while let Some(c) = b.get(*p) { *p += 1; r |= ((c & 127) as u64) << s.min(63); s += 7; if c & 128 == 0 { break; } } r as usize };
    varint(&mut p); varint(&mut p);
    let end = varint(&mut p) + p;
    while p < end.min(b.len()) {
        let tag = varint(&mut p);
        match tag & 7 { 2 => { let n = varint(&mut p); if tag >> 3 == 5 { return Some(("cs2", String::from_utf8_lossy(b.get(p..p + n)?).into())); } p += n; } 0 => { varint(&mut p); } 5 => p += 4, 1 => p += 8, _ => break }
    }
    Some(("cs2", String::new()))
}

/// What is known of a demo file. Its number comes from name and size alone, so that it stays the same demo wherever the file is moved.
/// `known` holds game and map by number: files on a slow disk need not all be opened again.
fn describe(file: &Path, known: &mut HashMap<String, (String, String)>) -> Option<Meta> {
    use sha1::Digest;
    let st = file.metadata().ok()?;
    let ms = st.modified().ok()?.duration_since(UNIX_EPOCH).ok()?.as_millis() as i64;
    let (path, name) = (file.to_string_lossy().replace('/', "\\"), file.file_name()?.to_string_lossy().to_string());
    let id: String = sha1::Sha1::digest(format!("{name}|{}", st.len())).iter().take(8).map(|b| format!("{b:02x}")).collect();
    let (game, map) = match known.get(&id) { Some(k) => k.clone(), None => { let (g, m) = peek(file)?; known.insert(id.clone(), (g.into(), m.clone())); (g.into(), m) } };
    Some(Meta { id, name, file: PathBuf::from(path), game, map, date: ms, size: st.len() })
}

/// The folders of the game that may hold demos.
pub fn game_dirs() -> Vec<PathBuf> { find_game().map(|g| [g.join("csgo/replays"), g.join("csgo"), g.parent().unwrap_or(&g).join("csgo/replays")].map(|p| PathBuf::from(p.to_string_lossy().replace('/', "\\"))).to_vec()).unwrap_or_default() }

/// All demos of the game's folders, of those that were chosen, and those that were opened here, newest first.
pub fn scan(home: &Path) -> Vec<Meta> {
    let mut files = vec![];
    for d in game_dirs().iter().chain([&home.join("cache/uploads")]) { crate::folders::demos_in(d, 0, &mut files); }
    for d in std::env::var("DEMO_DIRS").unwrap_or_default().split(';').filter(|d| !d.is_empty()) { crate::folders::demos_in(Path::new(d), 0, &mut files); }
    for d in Folders::read(home).demos { crate::folders::demos_in(&d, 2, &mut files); }
    files.extend(std::fs::read_to_string(home.join("cache/opened.txt")).unwrap_or_default().lines().map(PathBuf::from));
    let place = home.join("cache/known.json");
    let mut known: HashMap<String, (String, String)> = std::fs::read(&place).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default(); let before = known.len();
    let mut list: Vec<Meta> = files.iter().filter_map(|p| describe(p, &mut known)).collect();
    if known.len() != before { let part = home.join(format!("cache/known.{}.part", std::process::id())); if serde_json::to_vec(&known).is_ok_and(|b| std::fs::write(&part, b).is_ok()) { let _ = std::fs::rename(part, place); } }
    list.extend(takes(home)); let mut seen = HashSet::new();
    list.retain(|d| seen.insert(d.id.clone()));
    list.sort_by_key(|d| -d.date);
    list
}

/// A file someone opened from anywhere. Packed ones are unpacked next to the others; the rest is played where it lies.
pub fn open(home: &Path, file: &Path) -> Result<Meta> {
    let name = file.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
    let lower = name.to_lowercase();
    let place = if lower.ends_with(".dem.gz") || lower.ends_with(".dem.zst") {
        let to = home.join("cache/uploads").join(&name[..name.len() - if lower.ends_with(".gz") { 3 } else { 4 }]);
        std::fs::create_dir_all(to.parent().unwrap())?;
        let (part, from) = (to.with_extension("part"), std::fs::File::open(file)?);
        let mut out = std::fs::File::create(&part)?;
        if lower.ends_with(".gz") { std::io::copy(&mut flate2::read::MultiGzDecoder::new(from), &mut out)?; } else { std::io::copy(&mut zstd::stream::read::Decoder::new(from)?, &mut out)?; }
        drop(out);
        std::fs::rename(&part, &to)?;
        to
    } else if lower.ends_with(".bz2") { bail!(tr!("Please unpack the .bz2 file first.", ".bz2 파일은 먼저 압축을 풀어 주세요.")) } else if lower.ends_with(".dem") { file.to_path_buf() } else { bail!(tr!("Only .dem files (or .dem.gz, .dem.zst) can be opened.", ".dem 파일(또는 .dem.gz, .dem.zst)만 열 수 있습니다.")) };
    let Some(d) = describe(&place, &mut HashMap::new()) else { bail!(tr!("This is not a demo of CS2 or CS:GO.", "CS2나 CS:GO 데모 파일이 아닙니다.")) };
    let (list, line) = (home.join("cache/opened.txt"), d.file.to_string_lossy().to_string());
    let known = std::fs::read_to_string(&list).unwrap_or_default();
    if !known.lines().any(|l| l == line) { std::fs::write(list, format!("{known}{line}\n"))?; }
    Ok(d)
}

/// Removes what was left unfinished when a program was closed while it was reading a demo. What somebody still writes to stays, and so does what is only a minute old.
pub fn sweep(home: &Path) -> (usize, u64) {
    use std::os::windows::fs::OpenOptionsExt;
    let (mut n, mut bytes) = (0, 0);
    for dir in Folders::read(home).places(home).into_iter().chain([home.join("cache/uploads"), home.join("cache/index")]) {
        for f in std::fs::read_dir(&dir).into_iter().flatten().flatten().map(|f| f.path()) {
            // Finished files end in .bin, .dem and .json; an unfinished index ends in the number of its program.
            let ext = f.extension().map(|e| e.to_string_lossy().to_string()).unwrap_or_default();
            if !(ext == "part" || ext == "early" || dir.ends_with("index") && !ext.is_empty() && ext.bytes().all(|c| c.is_ascii_digit())) { continue; }
            let Ok(about) = f.metadata() else { continue };
            if !about.is_file() || about.modified().ok().and_then(|t| t.elapsed().ok()).is_none_or(|t| t.as_secs() < 60) { continue; }
            // Opens only when nobody else has it open.
            if std::fs::OpenOptions::new().read(true).share_mode(0).open(&f).is_err() { continue; }
            if std::fs::remove_file(&f).is_ok() { n += 1; bytes += about.len(); }
        }
    }
    (n, bytes)
}
/// Where a demo that has been parsed is, if it has.
pub fn parsed(home: &Path, id: &str) -> Option<PathBuf> { let own = take_file(home, id); if own.is_file() { return Some(own); } Folders::read(home).find(home, id) }
/// Scenes that were played by hand: where they lie, what is known of them, and all of them.
pub fn take_file(home: &Path, id: &str) -> PathBuf { home.join("takes").join(format!("{id}.v{STREAM_VERSION}.bin")) }
/// A map without a demo, to be played on by one of a team. `is_bare`: whether something is such a one.
pub fn bare(map: &str, team: u8) -> Meta { Meta { id: format!("map-{team}-{map}"), name: map.into(), game: "cs2".into(), map: map.into(), ..Default::default() } }
pub fn is_bare(m: &Meta) -> bool { m.id.starts_with("map-") }
/// All maps of the game one can play on, and whether each is there already in the form that is shown.
pub fn all_maps(home: &Path) -> Vec<(String, bool)> {
    let Ok(game) = crate::files::find_game() else { return vec![] }; let version = crate::files::game_version(&game);
    let mut l: Vec<(String, bool)> = std::fs::read_dir(game.join("csgo/maps")).into_iter().flatten().flatten().filter_map(|e| { let n = e.file_name().to_string_lossy().strip_suffix(".vpk")?.to_string(); (["de_", "cs_", "ar_"].iter().any(|p| n.starts_with(p)) && !n.ends_with("_vanity")).then(|| { let r = map_ready(home, &n, &version); (n, r) }) }).collect();
    l.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0))); l
}
pub fn is_take(m: &Meta) -> bool { m.file.parent().is_some_and(|p| p.ends_with("takes")) }
pub fn takes(home: &Path) -> Vec<Meta> {
    std::fs::read_dir(home.join("takes")).into_iter().flatten().flatten().filter(|e| e.path().extension().is_some_and(|x| x == "json")).filter_map(|e| { let v: serde_json::Value = serde_json::from_slice(&std::fs::read(e.path()).ok()?).ok()?; let t = |k: &str| v[k].as_str().unwrap_or("").to_string(); let id = t("id"); let file = take_file(home, &id); let size = file.metadata().ok()?.len(); Some(Meta { id, name: t("name"), game: t("game"), map: t("map"), date: v["date"].as_i64().unwrap_or(0), size, file }) }).collect()
}
/// Where a scene begins and whom it is about.
pub fn take_start(home: &Path, id: &str) -> Option<(f64, usize)> { let v: serde_json::Value = serde_json::from_slice(&std::fs::read(home.join("takes").join(format!("{id}.json"))).ok()?).ok()?; Some((v["from"].as_f64()?, v["slot"].as_u64().unwrap_or(0) as usize)) }
/// Removes a scene and what was kept of it.
pub fn drop_take(home: &Path, id: &str) { let t = home.join("takes"); for f in [take_file(home, id), t.join(format!("{id}.json")), home.join("cache/own").join(format!("{id}.json")), home.join("cache/things").join(format!("{id}.json"))] { let _ = std::fs::remove_file(f); } }
pub fn keep_take(home: &Path, m: &Meta, from: f64, to: f64, slot: usize) -> Result<()> { let f = home.join("takes").join(format!("{}.json", m.id)); std::fs::write(f, serde_json::to_vec_pretty(&serde_json::json!({ "id": m.id, "name": m.name, "game": m.game, "map": m.map, "date": m.date, "from": from, "to": to, "slot": slot }))?)?; Ok(()) }
/// Where it goes once it has.
pub fn to_parse(home: &Path, id: &str) -> PathBuf { Folders::read(home).place(home).join(format!("{id}.v{STREAM_VERSION}.bin")) }

/// What somebody keeps about their demos: a star, and a few words.
#[derive(Serialize, Deserialize, Default, Clone)]
#[serde(default)]
pub struct Note { pub star: bool, pub text: String }
#[derive(Default)]
pub struct Notes { of: std::collections::BTreeMap<String, Note>, file: PathBuf }
impl Notes {
    pub fn read(home: &Path) -> Notes { let file = home.join("notes.json"); Notes { of: std::fs::read(&file).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default(), file } }
    pub fn star(&self, id: &str) -> bool { self.of.get(id).is_some_and(|n| n.star) }
    pub fn text(&self, id: &str) -> &str { self.of.get(id).map_or("", |n| n.text.as_str()) }
    pub fn stars(&self) -> usize { self.of.values().filter(|n| n.star).count() }
    pub fn set(&mut self, id: &str, n: Note) { if !n.star && n.text.trim().is_empty() { self.of.remove(id); } else { self.of.insert(id.into(), n); } if let Ok(b) = serde_json::to_vec_pretty(&self.of) { let part = self.file.with_extension("part"); if std::fs::write(&part, b).is_ok() { let _ = std::fs::rename(part, &self.file); } } }
    pub fn turn(&mut self, id: &str) { let n = Note { star: !self.star(id), text: self.text(id).into() }; self.set(id, n); }
}

/// Somebody over all demos that were looked through.
#[derive(Default, Clone)]
pub struct Career { pub kills: usize, pub deaths: usize, pub heads: usize, /// Maps with matches, kills and deaths; weapons with kills and headshots; kinds of moments; and the matches, newest first.
    pub maps: Vec<(String, usize, usize, usize)>, pub guns: Vec<(i32, usize, usize)>, pub feats: Vec<(&'static str, usize)>, pub last: Vec<(Meta, i32, i32)> }

// ---- the best moments ----------------------------------------------------------------------

#[derive(Serialize, Deserialize, Default, Clone)]
#[serde(default)]
struct ScanKill { k: f64, a: String, v: String, w: i32, r: i32, d: i32, t: Vec<String>, #[serde(skip_serializing_if = "String::is_empty")] z: String, #[serde(skip_serializing_if = "String::is_empty")] y: String, p: [i32; 3], o: [i32; 3], /// How it came about, as the scanner tells it. Not kept.
    #[serde(skip_serializing)] c: Option<crate::sight::Approach>, /// For a prefire or a quick peek: thousandths of a second from the victim's coming into view to the kill, and to the first shot.
    #[serde(skip_serializing_if = "Option::is_none")] q: Option<[i32; 2]> }
#[derive(Serialize, Deserialize, Default, Clone)]
#[serde(default)]
struct Feat { t: String, p: String, k: f64, e: f64, n: i32, s: i32, r: i32, i: Vec<usize>, z: Vec<String>, at: Vec<[i32; 3]> }
#[derive(Serialize, Deserialize, Default, Clone)]
#[serde(default)]
struct Who { id: String, name: String, kills: i32, died: i32 }
#[derive(Serialize, Deserialize, Default)]
#[serde(default)]
struct Found { /// Whether it is known who saw whom when. That takes the walls of the map.
    sight: bool, map: String, last: f64, rate: f64, score: Vec<i32>, error: String, #[serde(deserialize_with = "none")] kills: Vec<ScanKill>, #[serde(deserialize_with = "none")] feats: Vec<Feat>, #[serde(deserialize_with = "none")] players: Vec<Who> }
pub fn none<'de, D: serde::Deserializer<'de>, T: Deserialize<'de>>(d: D) -> Result<Vec<T>, D::Error> { Ok(Option::<Vec<T>>::deserialize(d)?.unwrap_or_default()) }

/// Kinds of moments: how the scanner calls them, their names, and what they are worth when moments are ranked.
pub const KINDS: [(&str, Says, f32); 23] = [
    ("ace", Says("Ace", "에이스"), 100.0), ("multi", Says("3 kills or more", "3킬 이상"), 22.0), ("streak", Says("Kill streak", "연속킬"), 16.0), ("prefire", Says("Prefire", "프리파이어"), 30.0), ("peek", Says("Peek kill", "피킹 킬"), 10.0), ("clutch", Says("Clutch", "클러치"), 40.0), ("onetap", Says("One-tap", "원탭"), 14.0), ("noscope", Says("No-scope", "노스코프"), 34.0), ("wall", Says("Wallbang", "월샷"), 18.0), ("jump", Says("Jump shot", "점프샷"), 40.0), ("bhop", Says("Bunny hops", "연속 버니합"), 12.0), ("flick", Says("Flick", "플릭"), 26.0), ("quick", Says("Quickscope", "퀵스코프"), 10.0),
    ("collateral", Says("Two with one shot", "한 발에 둘"), 45.0), ("smoke", Says("Through smoke", "연막 너머"), 12.0), ("blind", Says("Kill while blind", "섬광 맞고 킬"), 24.0), ("airshot", Says("Airborne target", "공중 표적"), 14.0), ("far", Says("Long range", "장거리"), 8.0), ("knife", Says("Knife", "칼"), 34.0), ("zeus", Says("Zeus", "제우스"), 26.0), ("he", Says("Grenade kill", "수류탄 킬"), 8.0), ("ninja", Says("Ninja defuse", "몰래 해체"), 50.0), ("hs", Says("Headshot", "헤드샷"), 1.0),
];
fn some(z: &str) -> Vec<String> { if z.is_empty() { vec![] } else { vec![z.into()] } }
/// Kills of one player go on from one another when no more than this lies between two of them, in seconds. Short enough that the scene never skips.
const QUICK: f64 = 5.0;
/// Two kills and more that quickly followed each other, from the kills of a demo. The scanner does not know these.
fn streaks(j: &Found) -> Vec<Feat> {
    let mut by = std::collections::BTreeMap::<(&str, i32), Vec<usize>>::new(); let rate = if j.rate > 0.0 { j.rate } else { 64.0 };
    for (i, k) in j.kills.iter().enumerate() { if !k.a.is_empty() && k.a != k.v { by.entry((&k.a, k.r)).or_default().push(i); } }
    let mut out = vec![];
    for ((p, r), mut l) in by {
        l.sort_by(|a, b| j.kills[*a].k.total_cmp(&j.kills[*b].k));
        for run in l.chunk_by(|a, b| j.kills[*b].k - j.kills[*a].k <= QUICK * rate).filter(|c| c.len() > 1) { out.push(Feat { t: "streak".into(), p: p.into(), k: j.kills[run[0]].k, e: j.kills[run[run.len() - 1]].k, n: run.len() as i32, r, i: run.to_vec(), ..Default::default() }); }
    }
    out
}
fn worth(k: &str) -> f32 { KINDS.iter().find(|x| x.0 == k).map_or(0.0, |x| x.2) }
fn word(k: &str) -> &str { KINDS.iter().find(|x| x.0 == k).map_or(k, |x| x.1.now()) }
pub fn gun(eq: i32) -> &'static str {
    match eq { 1 => "P2000", 2 => "Glock-18", 3 => "P250", 4 => "Desert Eagle", 5 => "Five-SeveN", 6 => "Dual Berettas", 7 => "Tec-9", 8 => "CZ75", 9 => "USP-S", 10 => "R8 Revolver", 101 => "MP7", 102 => "MP9", 103 => "PP-Bizon", 104 => "MAC-10", 105 => "UMP-45", 106 => "P90", 107 => "MP5-SD", 201 => "Sawed-Off", 202 => "Nova", 203 => "MAG-7", 204 => "XM1014", 205 => "M249", 206 => "Negev",
        301 => "Galil AR", 302 => "FAMAS", 303 => "AK-47", 304 => "M4A4", 305 => "M4A1-S", 306 => "SSG 08", 307 => "SG 553", 308 => "AUG", 309 => "AWP", 310 => "SCAR-20", 311 => "G3SG1", 401 => "Zeus x27", 404 => "C4", 405 => tr!("Knife", "칼"), 501 => tr!("Decoy", "유인탄"), 502 => tr!("Molotov", "화염병"), 503 => tr!("Incendiary", "소이탄"), 504 => tr!("Flashbang", "섬광탄"), 505 => tr!("Smoke", "연막탄"), 506 => tr!("HE grenade", "수류탄"), _ => "" }
}

/// The weapons to choose from in a search, in the order of the game's shop, under the names of their groups.
pub const GUNS: [(Says, &[i32]); 6] = [(Says("Pistols", "권총"), &[2, 9, 1, 6, 3, 7, 5, 8, 4, 10]), (Says("SMGs", "기관단총"), &[104, 102, 101, 107, 105, 106, 103]), (Says("Rifles", "소총"), &[301, 302, 303, 304, 305, 307, 308]), (Says("Sniper rifles", "저격소총"), &[306, 309, 310, 311]), (Says("Shotguns, machine guns", "산탄총, 기관총"), &[202, 204, 201, 203, 205, 206]), (Says("Knives, grenades", "칼, 투척 무기"), &[405, 401, 506, 502, 503, 504, 505, 501])];

/// One moment worth seeing: who did it, when, and which stretches of the demo show it.
#[derive(Clone, Debug, Default)]
pub struct Moment { pub steam: String, pub name: String, pub title: String, pub detail: String, pub r: i32, pub k: f64, pub parts: Vec<[f64; 2]>, pub score: f32,
    /// Where it happened: names of parts of the map, and points, for the player and for whoever they hit.
    pub at: Vec<String>, pub theirs: Vec<String>, pub spots: Vec<[i32; 3]>, pub hits: Vec<[i32; 3]>, /// When the kills in it happened.
    pub kills: Vec<f64> }
/// The moments of one demo that fit a search.
#[derive(Clone, Debug)]
pub struct Match { pub meta: Meta, pub score: [i32; 2], pub best: f32, pub rate: f64, pub moments: Arc<Vec<Moment>> }
#[derive(Clone, Debug)]
pub struct Person { pub id: String, pub name: String, pub also: String, pub demos: usize, pub kills: i32 }
#[derive(Clone, Default, PartialEq)]
pub struct Query { /// Steam numbers of the players whose moments are wanted; none means anybody.
    pub players: Vec<String>, pub kinds: Vec<&'static str>, pub map: String, /// What the kills were made with; none means anything.
    pub guns: Vec<i32>, /// Drawn on the picture of the map; none means everywhere.
    pub areas: Vec<Area>, /// Whether the areas are about where the victims were, rather than the player.
    pub theirs: bool }

/// A circle (its middle, and a point on its rim) or a box (two corners) on the map, in the game's units, on one floor of it.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Area { pub round: bool, pub a: [f32; 2], pub b: [f32; 2], pub z: [f32; 2] }
impl Area {
    pub fn radius(&self) -> f32 { (self.b[0] - self.a[0]).hypot(self.b[1] - self.a[1]) }
    pub fn holds(&self, p: &[i32; 3]) -> bool {
        let (x, y, z) = (p[0] as f32, p[1] as f32, p[2] as f32);
        z >= self.z[0] && z < self.z[1] && if self.round { (x - self.a[0]).hypot(y - self.a[1]) <= self.radius() } else { x >= self.a[0].min(self.b[0]) && x <= self.a[0].max(self.b[0]) && y >= self.a[1].min(self.b[1]) && y <= self.a[1].max(self.b[1]) }
    }
}

/// The game's picture of a map from above, floor by floor, and how its pixels lie in the world.
pub struct Plan { pub upper: Vec<u8>, pub lower: Option<Vec<u8>>, pub size: usize, pub x: f32, pub y: f32, pub scale: f32, pub split: Option<f32>, /// The part of the picture that shows something: a corner and the length of a side, in pixels.
    pub crop: [f32; 3] }
pub fn plan(map: &str) -> Option<Plan> {
    use crate::files::{GameFiles, Texture};
    let game = crate::files::find_game().ok()?; let files = GameFiles::open(&game, &crate::convert::map::packages(&game, map)).ok()?;
    let text = String::from_utf8_lossy(&files.read(&format!("resource/overviews/{map}.txt"))?).to_string();
    let num = |k: &str, from: &str| -> Option<f32> { let i = from.find(&format!("\"{k}\""))?; from[i + k.len() + 2..].split('"').nth(1)?.trim().parse().ok() };
    let load = |n: &str| -> Option<(Vec<u8>, usize)> {
        let b = files.read(&format!("panorama/images/overheadmaps/{map}{n}_radar_psd.vtex_c"))?; let t = Texture::read(&b).ok()?;
        let mut d = t.mip(0).ok()?.into_owned(); if t.format == "bgra8" { for p in d.chunks_exact_mut(4) { p.swap(0, 2); } } else if t.format != "rgba8" { return None; }
        Some((d, t.width))
    };
    let (upper, size) = load("")?; let lower = load("_lower").map(|l| l.0);
    // Some maps fill only a third of their picture.
    let (mut lo, mut hi) = ([size; 2], [0; 2]);
    for (i, p) in upper.chunks_exact(4).enumerate() { if p[3] > 40 { let q = [i % size, i / size]; for k in 0..2 { lo[k] = lo[k].min(q[k]); hi[k] = hi[k].max(q[k]); } } }
    let crop = if hi[0] <= lo[0] { [0.0, 0.0, size as f32] } else { let n = ((hi[0] - lo[0]).max(hi[1] - lo[1]) as f32 * 1.05).min(size as f32); let at = |k: usize| ((lo[k] + hi[k]) as f32 / 2.0 - n / 2.0).clamp(0.0, size as f32 - n); [at(0), at(1), n] };
    Some(Plan { upper, lower, crop, size, x: num("pos_x", &text)?, y: num("pos_y", &text)?, scale: num("scale", &text)? * 1024.0 / size as f32, split: text.find("\"lower\"").and_then(|i| num("AltitudeMax", &text[i..])) })
}

/// What the parts of the maps are called in Korean, from the texts of the game, by their names in demos.
pub fn place_names() -> HashMap<String, String> {
    let Ok(files) = crate::files::find_game().and_then(|g| crate::files::GameFiles::open(&g, &[])) else { return HashMap::new() };
    let Some(b) = files.read("resource/csgo_koreana.txt") else { return HashMap::new() };
    String::from_utf8_lossy(&b).lines().filter_map(|l| { let mut q = l.trim_start().strip_prefix('"')?.split('"'); let (k, v) = (q.next()?, q.nth(1)?); (!k.contains('_') && v.chars().count() < 24 && v.chars().any(|c| ('가'..='힣').contains(&c))).then(|| (k.to_lowercase(), v.to_string())) }).collect()
}
/// LongDoors as Long Doors.
pub fn spaced(n: &str) -> String { let n = &n.replace("Topof", "TopOf"); let mut o = String::new(); let c: Vec<char> = n.chars().collect(); for (i, x) in c.iter().enumerate() { let up = |k: usize| c.get(k).is_some_and(|x| x.is_uppercase()); if i > 0 && (x.is_uppercase() && (!up(i - 1) || c.get(i + 1).is_some_and(|n| n.is_lowercase())) || x.is_ascii_digit() && !c[i - 1].is_ascii_digit()) { o.push(' '); } o.push(*x); } o.replace(" Of ", " of ") }

/// The walls of the map last looked at, for one thread.
type Walls = Option<(String, crate::collide::Collision)>;
/// Notes which kills were prefires and which quick peeks. Where the walls are not here yet, or are not those the demo was played with, it leaves all as it is.
fn sights(home: &Path, j: &mut Found, demo: Option<&crate::demo::Demo>, walls: &mut Walls) {
    if walls.as_ref().is_none_or(|w| w.0 != j.map) { *walls = crate::collide::Collision::load(&home.join("cache/maps").join(&j.map)).ok().map(|w| (j.map.clone(), w)); }
    let rate = if j.rate > 0.0 { j.rate } else { 64.0 }; let slot = |id: &str| demo.and_then(|d| d.players.iter().position(|p| p.steam == id)); let (mut never, mut all, mut l) = (0, 0, vec![]);
    for (i, k) in j.kills.iter_mut().enumerate() {
        let c = k.c.take(); let Some((_, walls)) = walls.as_ref().filter(|_| (1..400).contains(&k.w) && !k.t.iter().any(|t| t == "wall" || t == "smoke")) else { continue };
        let Some(w) = c.or_else(|| Some(crate::sight::Approach::of(demo?, slot(&k.a)?, slot(&k.v)?, k.k))) else { continue };
        all += 1; match crate::sight::look(walls, &w, k.k, rate) { Ok(s) => l.push((i, s)), Err(crate::sight::Why::Never) => never += 1, _ => {} }
    }
    j.sight = walls.is_some(); if never * 4 > all { return; }
    for (i, s) in l { let k = &mut j.kills[i]; for (on, t) in [(s.prefire(), "prefire"), (s.peek(), "peek")] { if on { k.t.push(t.into()); k.q = Some([(s.seen * 1000.0) as i32, (s.shot * 1000.0) as i32]); } } }
}
/// Changes when the scanner finds other things.
const INDEX: u32 = 4;
/// Finds the moments of all demos on spare processor time and remembers them.
pub struct Highlights { dir: PathBuf, bin: PathBuf, found: Arc<Mutex<HashMap<String, Arc<Found>>>>, pub done: Arc<AtomicUsize>, pub failed: Arc<AtomicUsize>, stop: Arc<AtomicBool>, pub watching: Arc<AtomicBool> }

impl Drop for Highlights { fn drop(&mut self) { self.stop.store(true, Ordering::Relaxed); } }

impl Highlights {
    pub fn start(home: &Path, demos: &[Meta]) -> Highlights {
        let h = Highlights { dir: home.join("cache/index"), bin: home.join("bin"), found: Default::default(), done: Default::default(), failed: Default::default(), stop: Default::default(), watching: Default::default() };
        let _ = std::fs::create_dir_all(&h.dir);
        let (todo, dir, found, done) = (demos.to_vec(), h.dir.clone(), h.found.clone(), h.done.clone());
        let (bin, failed, stop, watching) = (h.bin.clone(), h.failed.clone(), h.stop.clone(), h.watching.clone());
        let home = home.to_path_buf(); std::thread::spawn(move || {
            // First what is known already, then the rest, newest first.
            use rayon::prelude::*;
            let left: Vec<Meta> = todo.par_iter().filter(|d| {
                let get = |v: u32| std::fs::read(dir.join(format!("{}.v{v}.json", d.id))).ok().and_then(|b| serde_json::from_slice::<Found>(&b).ok());
                let walls = dir.with_file_name("maps").join(&d.map).join("collide.bin").is_file();
                if let Some(j) = get(INDEX).filter(|j| j.sight || !walls) { found.lock().unwrap().insert(d.id.clone(), Arc::new(j)); done.fetch_add(1, Ordering::Relaxed); return false; }
                // What an earlier version found serves until the demo has been looked through again.
                if let Some(j) = get(INDEX).or_else(|| get(3)).or_else(|| get(2)).or_else(|| get(1)) { found.lock().unwrap().insert(d.id.clone(), Arc::new(j)); }
                true
            }).cloned().collect();
            let lanes = (std::thread::available_parallelism().map_or(4, |n| n.get()) / 3).clamp(1, 5);
            let next = Arc::new(AtomicUsize::new(0));
            let left = Arc::new(left);
            for lane in 0..lanes {
                let (left, next, dir, bin, found, done, failed, stop, watching) = (left.clone(), next.clone(), dir.clone(), bin.clone(), found.clone(), done.clone(), failed.clone(), stop.clone(), watching.clone());
                let home = home.clone(); std::thread::spawn(move || { let mut walls: Walls = None; loop {
                    // While somebody is watching, fewer at a time.
                    while watching.load(Ordering::Relaxed) && lane >= lanes.saturating_sub(3).max(1) { if stop.load(Ordering::Relaxed) { return; } std::thread::sleep(std::time::Duration::from_millis(500)); }
                    let i = next.fetch_add(1, Ordering::Relaxed);
                    let Some(d) = left.get(i).filter(|_| !stop.load(Ordering::Relaxed)) else { return };
                    // Another window may have looked through it in the meantime.
                    if let Some(j) = std::fs::read(dir.join(format!("{}.v{INDEX}.json", d.id))).ok().and_then(|b| serde_json::from_slice::<Found>(&b).ok()).filter(|j| j.sight) { found.lock().unwrap().insert(d.id.clone(), Arc::new(j)); done.fetch_add(1, Ordering::Relaxed); continue; }
                    let keep = |j: Found| {
                        let f = dir.join(format!("{}.v{INDEX}.json", d.id)); let part = f.with_extension(format!("{}", std::process::id()));
                        if serde_json::to_vec(&j).ok().and_then(|b| std::fs::write(&part, b).ok()).is_some() { let _ = std::fs::rename(&part, &f); }
                        found.lock().unwrap().insert(d.id.clone(), Arc::new(j)); done.fetch_add(1, Ordering::Relaxed);
                    };
                    // What only lacks who saw whom gets that from the parsed demo, which is far quicker than going through the recording again.
                    if let Some(mut j) = std::fs::read(dir.join(format!("{}.v3.json", d.id))).ok().and_then(|b| serde_json::from_slice::<Found>(&b).ok()).filter(|j| !j.kills.is_empty()) { if let Some(demo) = crate::demo::Demo::plain(&home, d.clone()) { sights(&home, &mut j, Some(&demo), &mut walls); keep(j); continue; } }
                    let exe = if d.game == "csgo" { "parse-csgo.exe" } else { "parse-cs2.exe" };
                    let out = Command::new(bin.join(exe)).args(["--scan", "--sight"]).arg(&d.file).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null()).creation_flags(HIDDEN | IDLE).spawn().and_then(|mut c| {
                        // Reading in this thread and watching the clock and the program's end in another.
                        let mut pipe = c.stdout.take().unwrap();
                        let (tell, took) = std::sync::mpsc::channel();
                        std::thread::spawn(move || { let mut b = vec![]; let _ = std::io::Read::read_to_end(&mut pipe, &mut b); let _ = tell.send(b); });
                        for _ in 0..1200 { match took.recv_timeout(std::time::Duration::from_millis(200)) { Ok(b) => { let _ = c.wait(); return Ok(b); } Err(_) if stop.load(Ordering::Relaxed) => break, Err(_) => {} } }
                        let _ = c.kill(); let _ = c.wait();
                        Err(std::io::Error::other("stopped"))
                    });
                    if stop.load(Ordering::Relaxed) { return; }
                    match out.ok().and_then(|b| serde_json::from_slice::<Found>(&b).ok()).filter(|j| !j.kills.is_empty() || j.error.is_empty()) {
                        Some(mut j) => { sights(&home, &mut j, None, &mut walls); keep(j); }
                        None => { failed.fetch_add(1, Ordering::Relaxed); }
                    }
                } });
            }
        });
        h
    }

    /// Everybody who played, most seen first. A Steam number or a part of any name they used finds them.
    pub fn people(&self, q: &str) -> Vec<Person> {
        let (text, found, mut by) = (q.trim().to_lowercase(), self.found.lock().unwrap(), HashMap::<&str, (Vec<&str>, usize, i32)>::new());
        for p in found.values().flat_map(|j| &j.players).filter(|p| p.id.len() >= 17) { let x = by.entry(&p.id).or_default(); if !x.0.contains(&p.name.as_str()) { x.0.push(&p.name); } x.1 += 1; x.2 += p.kills; }
        let mut l: Vec<_> = by.into_iter().filter(|(id, x)| text.is_empty() || *id == text || x.0.iter().any(|n| n.to_lowercase().contains(&text))).collect();
        l.sort_by(|a, b| (b.1.1, b.1.2).cmp(&(a.1.1, a.1.2)));
        l.into_iter().take(12).map(|(id, (names, demos, kills))| Person { id: id.into(), name: names[0].into(), also: names[1..].iter().take(4).copied().collect::<Vec<_>>().join(", "), demos, kills }).collect()
    }

    /// Everything that is known of somebody.
    pub fn career(&self, demos: &[Meta], id: &str) -> Career {
        let found = self.found.lock().unwrap(); let mut c = Career::default(); let (mut maps, mut guns, mut feats) = (HashMap::<String, (usize, usize, usize)>::new(), HashMap::<i32, (usize, usize)>::new(), HashMap::<&'static str, usize>::new());
        for d in demos { let Some(j) = found.get(&d.id) else { continue }; let Some(w) = j.players.iter().find(|p| p.id == id) else { continue }; c.last.push((d.clone(), w.kills, w.died)); let m = maps.entry(j.map.clone()).or_default(); m.0 += 1;
            for k in &j.kills { if k.v == id { c.deaths += 1; m.2 += 1; } if k.a != id || k.v == id { continue; } c.kills += 1; m.1 += 1; let hs = k.t.iter().any(|t| t == "hs"); c.heads += hs as usize; let g = guns.entry(k.w).or_default(); g.0 += 1; g.1 += hs as usize;
                for t in &k.t { if let Some(x) = KINDS.iter().find(|x| x.0 == t && t != "hs" && t != "far") { *feats.entry(x.1.now()).or_default() += 1; } } }
            for f in j.feats.iter().filter(|f| f.p == id) { if let Some(x) = KINDS.iter().find(|x| x.0 == f.t) { *feats.entry(x.1.now()).or_default() += 1; } } }
        c.last.sort_by(|a, b| b.0.date.cmp(&a.0.date)); c.maps = maps.into_iter().map(|(m, x)| (m, x.0, x.1, x.2)).collect(); c.maps.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0))); c.guns = guns.into_iter().map(|(g, x)| (g, x.0, x.1)).collect(); c.guns.sort_by(|a, b| b.1.cmp(&a.1)); c.feats = KINDS.iter().filter_map(|k| feats.get(k.1.now()).map(|n| (k.1.now(), *n))).collect(); c
    }

    /// `each`: every kill by itself, whatever it was part of; for searches in an area of the map.
    /// With weapons chosen, an ace and the like has to have at least half of its kills made with them, and without a kind every other kill made with them counts too.
    fn moments(j: &Found, q: &Query, each: bool) -> Vec<Moment> {
        let (s, name) = (|x: f64| (x * j.rate).round(), |id: &str| j.players.iter().find(|p| p.id == id).map_or(String::new(), |p| p.name.clone()));
        let part = |ks: Vec<f64>| { let mut l = Vec::<[f64; 2]>::new(); for k in ks { let (a, b) = (k - s(3.2), k + s(1.6)); match l.last_mut() { Some(x) if a <= x[1] + s(1.5) => x[1] = b, _ => l.push([a, b]) } } l };
        let guns = |l: &[&ScanKill]| { let mut g: Vec<&str> = vec![]; for k in l { let n = gun(k.w); if !n.is_empty() && !g.contains(&n) { g.push(n); } } g.join(", ") };
        let came = |k: &ScanKill| k.q.map(|[seen, shot]| if k.t.iter().any(|t| t == "prefire") { if shot <= -30 { trf!(", shot {:.2} s before they came into view", ", 보이기 {:.2}초 전부터 사격", -shot as f64 / 1000.0) } else { tr!(", shot the moment they came into view", ", 보이는 순간 사격").into() } } else { trf!(", {:.2} s after they came into view", ", 보이고 {:.2}초 만에", seen as f64 / 1000.0) }).unwrap_or_default();
        let one = |k: &ScanKill| { let v = name(&k.v); let g = guns(&[k]) + &came(k); if v.is_empty() { g } else { format!("{v}, {g}{}", if k.d >= 20 { format!(", {}m", k.d) } else { String::new() }) } };
        let (mut out, mut used) = (Vec::<(Moment, String)>::new(), HashSet::<usize>::new());
        // Only for whoever asks for them: nearly every ace and many a clutch has some inside.
        let quick = if q.kinds.contains(&"streak") { streaks(j) } else { vec![] };
        // Kills that belong to an ace, a clutch and so on, for whoever asks for those.
        let part_of: HashSet<usize> = if each { j.feats.iter().chain(&quick).filter(|f| q.kinds.contains(&f.t.as_str())).flat_map(|f| f.i.iter().copied()).collect() } else { HashSet::new() };
        for f in j.feats.iter().chain(&quick) {
            if each && (!f.i.is_empty() || q.kinds.is_empty()) { continue; }
            if !q.players.is_empty() && !q.players.contains(&f.p) || !q.kinds.is_empty() && !q.kinds.contains(&f.t.as_str()) { continue; }
            let kills: Vec<&ScanKill> = f.i.iter().filter_map(|i| j.kills.get(*i)).collect();
            if !q.guns.is_empty() && (kills.is_empty() || kills.iter().filter(|k| q.guns.contains(&k.w)).count() * 2 < kills.len()) { continue; }
            let parts = match f.t.as_str() { "bhop" => vec![[f.k - s(1.6), f.e + s(1.6)]], "ninja" => vec![[f.k - s(2.0), f.e + s(1.5)]], _ if !kills.is_empty() => part(kills.iter().map(|k| k.k).collect()), _ => vec![[f.k - s(1.0), f.e + s(1.0)]] };
            if f.t != "bhop" { used.extend(&f.i); }
            let title = match f.t.as_str() { "multi" => trf!("{} kills", "{}킬", f.n), "streak" => trf!("{}-kill streak", "{}연속킬", f.n), "clutch" => trf!("1v{} clutch", "1대{} 클러치", f.n), "bhop" => trf!("{} bunny hops in a row", "버니합 {}연속", f.n), t => word(t).into() };
            let detail = match f.t.as_str() { "bhop" => trf!("Top speed {}", "최고 속도 {}", f.s), "ninja" => trf!("Terrorists alive: {}", "테러리스트 {}명 생존", f.n), "streak" => { let (g, t) = (guns(&kills), (f.e - f.k) / if j.rate > 0.0 { j.rate } else { 64.0 }); let t = if t < 0.05 { tr!("at once", "동시에").into() } else { trf!("in {t:.1} s", "{t:.1}초 동안") }; if g.is_empty() { t } else { format!("{t}, {g}") } } _ => guns(&kills) };
            let times = match f.t.as_str() { "multi" => f.n - 2, "clutch" | "bhop" | "streak" => f.n - 1, _ => 1 } as f32;
            let score = worth(&f.t).max(5.0) * times + kills.iter().flat_map(|k| &k.t).map(|t| worth(t) * 0.5).sum::<f32>();
            let list = |g: &dyn Fn(&ScanKill) -> String| { let mut l: Vec<String> = vec![]; for z in kills.iter().map(|k| g(k)) { if !z.is_empty() && !l.contains(&z) { l.push(z); } } l };
            let (at, theirs) = if kills.is_empty() { (f.z.clone(), vec![]) } else { (list(&|k| k.z.clone()), list(&|k| k.y.clone())) };
            let (spots, hits) = if kills.is_empty() { (f.at.clone(), vec![]) } else { (kills.iter().map(|k| k.p).collect(), kills.iter().map(|k| k.o).collect()) };
            out.push((Moment { steam: f.p.clone(), name: name(&f.p), title, detail, r: f.r, k: f.k, parts, score, at, theirs, spots, hits, kills: kills.iter().map(|k| k.k).collect() }, f.t.clone()));
        }
        for (i, k) in j.kills.iter().enumerate() {
            if !q.players.is_empty() && !q.players.contains(&k.a) || !q.guns.is_empty() && !q.guns.contains(&k.w) { continue; }
            let fits = if each { q.kinds.is_empty() || part_of.contains(&i) || k.t.iter().any(|t| q.kinds.contains(&t.as_str())) } else if q.kinds.is_empty() { (!q.guns.is_empty() || k.t.iter().any(|t| !matches!(t.as_str(), "hs" | "far" | "he" | "peek"))) && !used.contains(&i) } else { k.t.iter().any(|t| q.kinds.contains(&t.as_str())) };
            if !fits { continue; }
            let kinds: Vec<&str> = k.t.iter().map(String::as_str).filter(|t| *t != "hs" || q.kinds.contains(&"hs")).collect();
            let title = if kinds.is_empty() { if k.t.iter().any(|t| t == "hs") { tr!("Headshot", "헤드샷").into() } else { tr!("Kill", "킬").into() } } else { kinds.iter().map(|k| word(k)).collect::<Vec<_>>().join(" · ") };
            out.push((Moment { steam: k.a.clone(), name: name(&k.a), title, detail: one(k), r: k.r, k: k.k, parts: part(vec![k.k]), score: k.t.iter().map(|t| worth(t)).sum(), at: some(&k.z), theirs: some(&k.y), spots: vec![k.p], hits: vec![k.o], kills: vec![k.k] }, kinds.first().unwrap_or(&"").to_string()));
        }
        out.sort_by(|a, b| a.0.k.total_cmp(&b.0.k));
        if each {
            // Two killed at once are one clip, which knows where both of them were.
            let mut one = Vec::<(Moment, String)>::new();
            for x in out {
                match one.iter_mut().rev().take_while(|o| o.0.k == x.0.k).find(|o| o.0.steam == x.0.steam) {
                    Some(o) => { let (mut a, b) = if x.0.score > o.0.score { (x, std::mem::replace(o, (Moment::default(), String::new()))) } else { (std::mem::replace(o, (Moment::default(), String::new())), x) }; a.0.spots.extend(b.0.spots); a.0.hits.extend(b.0.hits); *o = a; }
                    None => one.push(x),
                }
            }
            return one.into_iter().map(|m| m.0).collect();
        }
        // Two shots to one kill would play the same seconds twice.
        let mut last = HashSet::new();
        out.retain(|(m, k)| last.insert((m.steam.clone(), m.k as i64, k.clone())));
        out.into_iter().map(|m| m.0).collect()
    }

    /// Demos with moments that fit, in the order of `demos`, and where on the chosen map such moments happened, inside the areas and elsewhere.
    pub fn search(&self, demos: &[Meta], q: &Query) -> (Vec<Match>, Vec<[i32; 3]>) {
        use rayon::prelude::*;
        let found = self.found.lock().unwrap().clone();
        let all = Mutex::new(Vec::<[i32; 3]>::new());
        let list = demos.par_iter().filter(|d| q.map.is_empty() || d.map == q.map).filter_map(|d| {
            let j = found.get(&d.id)?;
            if !q.players.is_empty() && !j.players.iter().any(|p| q.players.contains(&p.id)) { return None; }
            let mut m = Highlights::moments(j, q, !q.areas.is_empty());
            if !q.map.is_empty() {
                // An index from before places were noted has none; zeros stand for nothing.
                let of = |m: &Moment| -> Vec<[i32; 3]> { if q.theirs { &m.hits } else { &m.spots }.iter().filter(|p| **p != [0; 3]).copied().collect() };
                // The dots show what an area drawn there would find.
                if q.areas.is_empty() { all.lock().unwrap().extend(Highlights::moments(j, q, true).iter().flat_map(of)); } else { all.lock().unwrap().extend(m.iter().flat_map(of)); }
                if !q.areas.is_empty() { m.retain(|m| of(m).iter().any(|p| q.areas.iter().any(|a| a.holds(p)))); }
            }
            (!m.is_empty()).then(|| Match { meta: d.clone(), score: [j.score.first().copied().unwrap_or(0), j.score.get(1).copied().unwrap_or(0)], best: m.iter().map(|x| x.score).fold(0.0, f32::max), rate: if j.rate > 0.0 { j.rate } else { 64.0 }, moments: Arc::new(m) })
        }).collect();
        (list, all.into_inner().unwrap())
    }
}

// ---- preparing assets ----------------------------------------------------------------------

/// A conversion of the game's files that runs beside the program, and the last thing it said.
#[derive(Clone, Default)]
pub struct Work { pub text: Arc<Mutex<String>>, state: Arc<Mutex<Option<Result<(), String>>>> }
impl Work {
    pub fn ready() -> Work { let w = Work::default(); *w.state.lock().unwrap() = Some(Ok(())); w }
    pub fn result(&self) -> Option<Result<(), String>> { self.state.lock().unwrap().clone() }
    /// Runs one of this program's own converters: `--convert <map>` or `--models`.
    pub fn convert(home: &Path, args: &[&str]) -> Work {
        let w = Work::default();
        let (home, args, me) = (home.to_path_buf(), args.iter().map(|a| a.to_string()).collect::<Vec<_>>(), w.clone());
        std::thread::spawn(move || {
            let run = || -> Result<(), String> {
                // In a process of its own: whatever it needs is given back in the end, and watching goes on undisturbed.
                let mut c = Command::new(std::env::current_exe().map_err(|e| e.to_string())?); c.args(&args).current_dir(&home);
                let mut c = c.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped()).creation_flags(HIDDEN | BELOW).spawn().map_err(|e| trf!("The converter could not be started: {e}", "변환기를 실행하지 못했습니다: {e}"))?;
                let mut err = c.stderr.take().unwrap();
                let errors = std::thread::spawn(move || { let mut s = String::new(); let _ = std::io::Read::read_to_string(&mut err, &mut s); s });
                for l in std::io::BufRead::lines(std::io::BufReader::new(c.stdout.take().unwrap())).map_while(Result::ok) { *me.text.lock().unwrap() = l; }
                let (ok, e) = (c.wait().is_ok_and(|s| s.success()), errors.join().unwrap_or_default());
                if ok { Ok(()) } else { Err(e.lines().find_map(|l| l.split_once("Error: ").map(|x| x.1)).unwrap_or(tr!("The conversion failed.", "변환에 실패했습니다.")).to_string()) }
            };
            let r = run();
            *me.state.lock().unwrap() = Some(r);
        });
        w
    }
}

/// Whether a converted file is there, of this kind and from this version of the game.
pub fn fresh(file: &Path, format: u32, version: &str) -> bool {
    let mut b = vec![0u8; 80];
    let Ok(n) = std::fs::File::open(file).and_then(|mut f| std::io::Read::read(&mut f, &mut b)) else { return false };
    let t = String::from_utf8_lossy(&b[..n]).to_string();
    t.starts_with(&format!("{{\"format\":{format},")) && (t.contains(&format!("\"version\":\"{version}\"")) || t.contains(&format!("\"map\":\"{}.{version}\"", crate::convert::map::FORMAT)))
}
pub fn map_ready(home: &Path, map: &str, version: &str) -> bool { let d = home.join("cache/maps").join(map); [("map", crate::convert::map::FORMAT), ("ground", 1), ("probes", 3), ("collide", 4), ("mood", 4)].iter().all(|(n, f)| fresh(&d.join(format!("{n}.json")), *f, version)) }
/// Where the props of a map lie: beside its other files, or for checks in the folder that DEMOVIEW_DRESS names.
pub fn dress_folder(maps: &Path, name: &str) -> PathBuf { std::env::var_os("DEMOVIEW_DRESS").map_or_else(|| maps.join(name).join("dress"), |d| PathBuf::from(d).join(name)) }
pub fn models_ready(home: &Path, version: &str) -> bool { let c = home.join("cache"); fresh(&c.join("models/models.json"), crate::convert::models::FORMAT, version) && fresh(&c.join("sounds/sounds.json"), crate::convert::sounds::FORMAT, version) && fresh(&c.join("skins/index.json"), crate::convert::skins::FORMAT, version) && fresh(&c.join("fx/fx.json"), crate::convert::fx::FORMAT, version) }

/// Reads demos that will be played soon, one by one and with less priority than anything else.
pub fn read_early(home: &Path, list: Vec<Meta>) {
    static BUSY: Mutex<()> = Mutex::new(());
    let home = home.to_path_buf();
    std::thread::spawn(move || {
        let Ok(_one) = BUSY.try_lock() else { return };
        for d in list {
            if parsed(&home, &d.id).is_some() { continue; }
            let done = to_parse(&home, &d.id);
            let part = done.with_extension(format!("{}.early", std::process::id())); let _ = std::fs::create_dir_all(part.parent().unwrap());
            for exe in if d.game == "csgo" { vec!["parse-csgo.exe"] } else { vec!["parse-cs2.exe", "parse-csgo.exe"] } {
                let Ok(f) = std::fs::File::create(&part) else { return };
                let ok = Command::new(home.join("bin").join(exe)).arg(&d.file).stdout(f).stderr(Stdio::null()).creation_flags(HIDDEN | BELOW).status();
                if ok.as_ref().is_ok_and(|s| s.success()) { let _ = std::fs::rename(&part, &done); break; }
                if ok.map_or(true, |s| s.code() != Some(4)) { break; }
            }
            let _ = std::fs::remove_file(&part);
        }
    });
}
