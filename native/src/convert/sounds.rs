//! Unpacks the few sounds the viewer plays from the installed game.
use crate::convert::clips;
use crate::convert::map::write_info;
use crate::convert::text;
use crate::files::{GameFiles, block, u32_at};
use crate::kv3::{self, Kv};
use anyhow::{Context, Result};
use rayon::prelude::*;
use serde_json::{Map, Value, json};
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::Path;

pub const FORMAT: u32 = 8;
/// What is heard, the folder it lies in, and the start of the file names. `#` stands for one more digit, nothing for the very name.
const LIST: &[(&str, &str, &str)] = &[
    ("1", "hkp2000", "hkp2000_0#"), ("2", "glock18", "glock_0#"), ("3", "p250", "p250_01"), ("4", "deagle", "deagle_0#"), ("5", "fiveseven", "fiveseven_01"), ("6", "elite", "elites_0#"), ("7", "tec9", "tec9_0#"), ("8", "cz75a", "cz75_0#"), ("9", "usp", "usp_0#"), ("10", "revolver", "revolver-1_01"),
    ("101", "mp7", "mp7_0#"), ("102", "mp9", "mp9_0#"), ("103", "bizon", "bizon_0#"), ("104", "mac10", "mac10_0#"), ("105", "ump45", "ump45_0#"), ("106", "p90", "p90_0#"), ("107", "mp5", "mp5_01"), ("201", "sawedoff", "sawedoff-1"), ("202", "nova", "nova-1"), ("203", "mag7", "mag7_0#"), ("204", "xm1014", "xm1014-1"), ("205", "m249", "m249-1"), ("206", "negev", "negev_0#"),
    ("301", "galilar", "galil_0#"), ("302", "famas", "famas_0#"), ("303", "ak47", "ak47_0#"), ("304", "m4a1", "m4a1_0#"), ("305", "m4a1", "m4a1_silencer_0#"), ("306", "ssg08", "ssg08_01"), ("307", "sg556", "sg556_0#"), ("308", "aug", "aug_0#"), ("309", "awp", "awp_0#"), ("310", "scar20", "scar20_0#"), ("311", "g3sg1", "g3sg1_0#"), ("401", "taser", "taser_shoot"), ("405", "knife", "knife_slash#"),
    ("he", "hegrenade", "hegrenade_detonate_0#"), ("flash", "flashbang", "flashbang_explode#"), ("smoke", "smokegrenade", "smoke_emit"), ("fire", "molotov", "molotov_detonate_#"), ("beep", "c4", "c4_beep2"), ("beep-b", "c4", "c4_beep3"), ("beep-end", "c4", "c4_beep2_10sec"), ("beep-b-end", "c4", "c4_beep3_10sec"), ("boom", "c4", "c4_explode1"), ("plant", "c4", "c4_initiate"), ("defuse", "c4", "c4_disarmstart"),
];
/// What the bomb says, by the very event: some of the recordings serve other events as well.
const BOMB: &[(&str, &str)] = &[("beep", "C4.PlantSound"), ("beep-b", "C4.PlantSoundB"), ("beep-end", "C4.PlantSound_10sec"), ("beep-b-end", "C4.PlantSoundB_10sec"), ("trip", "C4.ExplodeTriggerTrip"), ("arm", "C4.ExplodeWarning")];
/// The same for things that break or get knocked away.
const THINGS: &[(&str, &str, &str)] = &[
    ("break-pane", "glass", "glass_largesheet_break#"), ("break-glass", "glass", "glass_bottle_break#"), ("break-pottery", "glass", "glass_pottery_break#"), ("break-pot", "glass", "glass_pottery_large_break#"), ("break-wood", "wood", "wood_plank_break#"), ("break-metal", "metal", "metal_box_break#"), ("break-stone", "concrete", "concrete_break#"), ("break-food", "flesh", "flesh_squishy_impact_hard#"),
    ("knock-metal", "metal", "soda_can_impact_hard#"), ("knock-plastic", "plastic", "plastic_box_impact_hard#"), ("knock-cardboard", "cardboard", "cardboard_box_impact_hard#"), ("knock-wood", "wood", "wood_box_impact_hard#"),
];
const EVENTS: &str = "soundevents/game_sounds_footsteps.vsndevts_c"; const RULES: &str = "scripts/surfaceproperties_footsteps.txt"; const JUMP: &str = "sounds/player/footsteps/jump_launch_01.vsnd";

/// A sound as a file any player understands, and the ending its name needs.
pub fn sound(b: &[u8]) -> Option<(Vec<u8>, &'static str)> {
    let (rate, kind, channels, size);
    if let Some(c) = block(b, b"CTRL") {
        let c = kv3::parse(c).ok()?; let v = &c["m_vSound"];
        (rate, channels, size) = (v["m_nRate"].i() as u32, v["m_nChannels"].i() as u32, v["m_nStreamingSize"].i() as usize);
        kind = match v["m_nFormat"].text() { "PCM16" => 0, "PCM8" => 1, "MP3" => 2, _ => 9 };
    } else { let d = block(b, b"DATA")?; if d.len() < 32 { return None; } (rate, kind, channels, size) = (u16::from_le_bytes([d[0], d[1]]) as u32, d[2], d[3] as u32, u32_at(d, 28)); }
    let at = u32_at(b, 0); let data = b.get(at..at + size).filter(|d| !d.is_empty())?;
    if kind == 2 { return Some((data.to_vec(), "mp3")); }
    if kind > 1 { return None; }
    let wide = if kind == 0 { 2 } else { 1 }; let mut o = Vec::with_capacity(size + 44);
    o.extend(b"RIFF"); o.extend((size as u32 + 36).to_le_bytes()); o.extend(b"WAVEfmt "); o.extend(16u32.to_le_bytes()); o.extend(1u16.to_le_bytes()); o.extend((channels as u16).to_le_bytes()); o.extend(rate.to_le_bytes()); o.extend((rate * channels * wide).to_le_bytes()); o.extend(((channels * wide) as u16).to_le_bytes()); o.extend(((wide * 8) as u16).to_le_bytes()); o.extend(b"data"); o.extend((size as u32).to_le_bytes()); o.extend(data);
    Some((o, "wav"))
}

/// A setting of a sound event, or of the ones it is based on.
struct Events(HashMap<String, Kv>);
impl Events {
    fn field(&self, name: &str, want: &dyn Fn(&Kv) -> Option<Kv>) -> Option<Kv> { let mut n = name; for _ in 0..7 { let e = self.0.get(n)?; if let Some(v) = want(e) { return Some(v); } n = e["base"].text(); } None }
    /// Files and volume.
    fn files(&self, name: &str) -> (Vec<String>, f64) {
        let files = |e: &Kv| { let Kv::Map(m) = e else { return None }; let mut keys: Vec<&String> = m.keys().filter(|k| k.starts_with("vsnd_files")).collect(); keys.sort(); let mut l: Vec<String> = vec![]; for k in keys { let one = |v: &Kv| v.text().to_string(); let v = &m[k]; let more: Vec<String> = if v.list().is_empty() { vec![one(v)] } else { v.list().iter().map(one).collect() }; for f in more { if f.ends_with(".vsnd") && !l.contains(&f) { l.push(f); } } } (!l.is_empty()).then(|| Kv::List(l.into_iter().map(Kv::Text).collect())) };
        (self.field(name, &files).map(|l| l.list().iter().map(|x| x.text().to_string()).collect()).unwrap_or_default(), self.field(name, &|e| e["volume"].number().map(Kv::Float)).and_then(|v| v.number()).map_or(1.0, crate::convert::matl::tidy))
    }
}
fn events(files: &GameFiles, f: &str) -> Result<HashMap<String, Kv>> { let b = files.read(f).with_context(|| f.to_string())?; Ok(match kv3::parse(block(&b, b"DATA").context("no DATA")?)? { Kv::Map(m) => m.into_iter().collect(), _ => HashMap::new() }) }
fn stem(f: &str) -> &str { f.rsplit('/').next().unwrap_or(f).trim_end_matches("_c").trim_end_matches(".vsnd") }

/// Which sounds a step or a landing makes on each surface: files and volume by group and surface.
type Steps = BTreeMap<&'static str, Vec<(String, Vec<String>, f64)>>;
fn footsteps(e: &Events, rules: &Kv) -> Steps {
    let mut out = Steps::from([("ct", vec![]), ("t", vec![]), ("land", vec![])]);
    for (team, group) in [("ct", "ct_player"), ("t", "t_player")] {
        for s in rules[group]["SurfacePropertiesList"].list() {
            let walk = s["walkleft"].text(); if walk.is_empty() { continue; }
            let name = s["surfacePropertyName"].text().to_lowercase().replacen("soundoverride", "", 1);
            let land = walk.strip_prefix("CT_").or(walk.strip_prefix("T_")).map_or(walk.to_string(), |w| format!("Land_{w}"));
            for (g, n) in [(team, walk), ("land", land.as_str())] { let (mut f, v) = e.files(n); f.retain(|x| x.contains("/footsteps/")); let l = out.get_mut(g).unwrap(); if !f.is_empty() { match l.iter_mut().find(|x| x.0 == name) { Some(x) if g != "land" => *x = (name.clone(), f, v), Some(_) => {} None => l.push((name.clone(), f, v)) } } }
        }
    }
    out
}

pub fn convert(files: &GameFiles, version: &str, out: &Path, tell: &dyn Fn(&str)) -> Result<()> {
    tell(tr!("Extracting sounds", "소리를 꺼내는 중"));
    std::fs::create_dir_all(out.join("hands"))?;
    let _ = std::fs::remove_file(out.join("sounds.json"));
    // Shots, blows and explosions.
    let mut names: Vec<&String> = files.names().filter(|n| n.starts_with("sounds/weapons/") && n.ends_with(".vsnd_c")).collect(); names.sort(); names.dedup();
    let fits = |n: &str, p: &str| match p.strip_suffix('#') { Some(p) => n.strip_prefix(p).is_some_and(|r| r.len() == 1 && r.as_bytes()[0].is_ascii_digit()), None => n == p };
    let mut wanted: Vec<(&str, &String)> = vec![];
    for (id, dir, p) in LIST { let dir = format!("sounds/weapons/{dir}/"); wanted.extend(names.iter().filter(|n| n.starts_with(&dir) && fits(stem(n), p)).map(|n| (*id, *n))); }
    let mut more: Vec<&String> = files.names().filter(|n| n.starts_with("sounds/physics/") && n.ends_with(".vsnd_c")).collect(); more.sort(); more.dedup();
    for (id, dir, p) in THINGS { let dir = format!("sounds/physics/{dir}/"); wanted.extend(more.iter().filter(|n| n.starts_with(&dir) && fits(stem(n), p)).map(|n| (*id, *n))); }
    // The cry of whoever a Zeus kills.
    wanted.extend(files.names().filter(|n| n.starts_with("sounds/player/death_taser_m_0") && n.ends_with(".vsnd_c")).map(|n| ("zap", n)));
    // The bomb's last warnings lie elsewhere.
    for (id, f) in [("trip", "sounds/items/nvg_on.vsnd_c"), ("arm", "sounds/ui/arm_bomb.vsnd_c")] { wanted.extend(files.names().find(|n| *n == f).map(|n| (id, n))); }
    // Steps, by what lies underfoot.
    let own = Events(events(files, EVENTS)?); let steps = footsteps(&own, &text::kv3(&String::from_utf8_lossy(&files.read(RULES).context("no footstep rules")?)));
    // What the hands do in each first-person clip: when, which event, and whether others hear it.
    let clips = clips::view_list(files);
    let hands: Vec<(String, Vec<(f64, String, i32)>)> = clips.par_iter().filter_map(|(k, f)| {
        let b = files.read(&format!("{f}.vnmclip_c"))?; let d = kv3::parse(block(&b, b"DATA")?).ok()?;
        let l: Vec<_> = d["m_events"].list().iter().filter(|e| e["_class"].text() == "CNmSoundEvent" && !e["m_name"].text().is_empty()).map(|e| (crate::convert::matl::tidy(e["m_flStartTime"]["m_flValue"].number().unwrap_or(0.0)), e["m_name"].text().to_string(), e["m_relevance"].text().contains("ClientAndServer") as i32)).collect();
        (!l.is_empty()).then(|| (k.clone(), l))
    }).collect();
    let mut sheets: Vec<&String> = files.names().filter(|n| n.ends_with(".vsndevts_c") && (n.starts_with("soundevents/weapons/") || ["weapons", "player", "world", "physics"].iter().any(|g| n.strip_prefix("soundevents/game_sounds_").is_some_and(|r| r.starts_with(g))))).collect();
    sheets.sort(); sheets.dedup();
    let mut table = HashMap::new(); for f in sheets { table.extend(events(files, f)?); }
    let table = Events(table);
    let mut moves: BTreeMap<&String, (Vec<String>, f64)> = BTreeMap::new();
    for (_, l) in &hands { for (_, n, _) in l { if !moves.contains_key(n) { let e = table.files(n); if !e.0.is_empty() { moves.insert(n, e); } } } }

    // How far the loud ones carry, by the events they belong to, how much of it walls take, and what else is heard from afar.
    let tidy = crate::convert::matl::tidy; let curve = |n: &str| table.field(n, &|e| Some(e["distance_volume_mapping_curve"].clone()).filter(|c| !c.list().is_empty())).map(|c| c.list().iter().map(|p| [tidy(p[0].number().unwrap_or(0.0)), tidy(p[1].number().unwrap_or(0.0))]).collect::<Vec<_>>()); let part = |n: &str| table.field(n, &|e| e["occlusion_intensity"].number().map(Kv::Float)).and_then(|v| v.number()).map_or(1.0, tidy);
    let mut names: Vec<&String> = table.0.keys().filter(|n| n.starts_with("Weapon_") || n.contains("Grenade") || n.contains("Flashbang") || n.contains("c4") || n.contains("C4")).collect(); names.sort_by_key(|n| (n.len(), n.to_string())); let known: Vec<(&String, Vec<String>)> = names.into_iter().map(|n| (n, table.files(n).0)).collect();
    let mut guns: BTreeMap<String, Value> = BTreeMap::new(); let mut distant: Vec<(String, String)> = vec![];
    for (id, n) in &wanted { let id = id.to_string(); if guns.contains_key(&id) || !(id.parse::<i32>().is_ok() || matches!(id.as_str(), "he" | "flash" | "boom") || BOMB.iter().any(|b| b.0 == id)) { continue; } let file = n.trim_end_matches("_c");
        let with: Vec<&String> = known.iter().filter(|(_, f)| f.iter().any(|f| f == file)).map(|x| x.0).filter(|n| curve(n).is_some()).collect(); let child = |n: &str| table.field(n, &|e| Some(e["soundevent_01"].clone())).map(|c| if c.text().is_empty() { c[0].text().to_string() } else { c.text().to_string() }).filter(|c| c.ends_with("Distant") && !table.files(c).0.is_empty());
        let the = BOMB.iter().find(|b| b.0 == id).and_then(|b| with.iter().find(|n| n.as_str() == b.1)); let Some(n) = the.or(with.iter().find(|n| child(n).is_some())).or(with.first()) else { continue }; let mut g = json!({ "event": n, "v": table.files(n).1, "curve": curve(n), "block": part(n) });
        if let Some(c) = child(n) { let f = table.files(&c); if let Some(k) = curve(&c) { g["far"] = json!({ "f": f.0, "v": f.1, "curve": k, "block": part(&c) }); distant.extend(f.0.iter().map(|x| (format!("{x}_c"), format!("far/{}", stem(x))))); } } guns.insert(id, g); }

    // Bullets that hit somebody: other sounds for whoever fired, whoever was hit and whoever stands by, and for armour and none.
    let mut hits: BTreeMap<String, Vec<Value>> = BTreeMap::new(); let mut struck: Vec<(String, String)> = vec![];
    for when in ["Damage", "Death"] { for what in ["Body", "BodyArmor", "HeadShot", "HeadShotArmor"] { for who in ["AttackerFeedback", "Victim", "Onlooker"] {
        let top = format!("Player.{when}{what}.{who}"); let mut all = vec![top.clone()];
        if table.field(&top, &|e| Some(e["enable_child_events"].clone())).and_then(|v| v.number()).is_some_and(|n| n != 0.0) { if let Some(c) = table.field(&top, &|e| Some(e["soundevent_01"].clone())) { all.extend(if c.list().is_empty() { vec![c.text().to_string()] } else { c.list().iter().map(|x| x.text().to_string()).collect() }); } }
        let layers: Vec<Value> = all.iter().filter_map(|n| { let (f, v) = table.files(n); let c = curve(n)?; if f.is_empty() || v <= 0.0 { return None; } struck.extend(f.iter().map(|x| (format!("{x}_c"), format!("hits/{}", stem(x))))); Some(json!({ "f": f, "v": v, "curve": c, "block": part(n), "delay": table.field(n, &|e| e["delay"].number().map(Kv::Float)).and_then(|v| v.number()).map_or(0.0, tidy) })) }).collect();
        if !layers.is_empty() { hits.insert(format!("{when}{what}.{who}"), layers); }
    } } }

    // Doors, by the names that the maps use. How high they are played is part of the event, so each keeps a file of its own.
    std::fs::create_dir_all(out.join("doors"))?; let mut doors: BTreeMap<&String, Value> = BTreeMap::new(); let number = |n: &str, k: &str| table.field(n, &|e| e[k].number().map(Kv::Float)).and_then(|v| v.number());
    for n in table.0.keys().filter(|n| { let n = n.to_lowercase(); n.starts_with("door") || n.contains("_door") }) { let (f, v) = table.files(n); let Some(c) = curve(n) else { continue }; let high = number(n, "pitch").unwrap_or(1.0);
        let l: Vec<String> = f.iter().filter_map(|x| { let (mut b, end) = sound(&files.read(&format!("{x}_c"))?)?; if end == "wav" && (high - 1.0).abs() > 0.004 { for at in [24, 28] { let r = u32_at(&b, at) as f64 * high; b[at..at + 4].copy_from_slice(&(r.round() as u32).to_le_bytes()); } } let name = format!("doors/{}_{}.{end}", n.to_lowercase().replace('.', "_"), stem(x)); std::fs::write(out.join(&name), b).ok()?; Some(name) }).collect();
        if !l.is_empty() { doors.insert(n, json!({ "f": l, "v": v, "curve": c, "block": part(n) })); } }

    // Different weapons use the same file names for what the hands do, so those keep their folder.
    let mut jobs: BTreeSet<(String, String)> = wanted.iter().map(|(_, n)| (n.to_string(), stem(n).to_string())).collect();
    for f in steps.values().flatten().flat_map(|s| &s.1).map(String::as_str).chain([JUMP]) { jobs.insert((format!("{f}_c"), stem(f).into())); }
    let long = |f: &str| format!("hands/{}", f.trim_end_matches(".vsnd").trim_start_matches("sounds/").replace('/', "_"));
    for f in moves.values().flat_map(|m| &m.0) { jobs.insert((format!("{f}_c"), long(f))); }
    jobs.extend(distant); jobs.extend(struck); for d in ["far", "hits"] { std::fs::create_dir_all(out.join(d))?; }
    let jobs: Vec<_> = jobs.into_iter().collect();
    let done: HashMap<String, String> = jobs.par_iter().filter_map(|(f, to)| { let (b, end) = sound(&files.read(f)?)?; let name = format!("{to}.{end}"); std::fs::write(out.join(&name), b).ok()?; Some((to.clone(), name)) }).collect();

    let mut list: Map<String, Value> = Map::new();
    for (id, n) in &wanted { if let Some(f) = done.get(stem(n)) { list.entry(id.to_string()).or_insert_with(|| json!([])).as_array_mut().unwrap().push(json!(f)); } }
    for g in guns.values_mut() { if let Some(f) = g.get_mut("far") { let l: Vec<&String> = f["f"].as_array().into_iter().flatten().filter_map(|x| done.get(&format!("far/{}", stem(x.as_str()?)))).collect(); f["f"] = json!(l); } }
    for l in hits.values_mut().flatten() { let f: Vec<&String> = l["f"].as_array().into_iter().flatten().filter_map(|x| done.get(&format!("hits/{}", stem(x.as_str()?)))).collect(); l["f"] = json!(f); }
    let mut walk = Map::new();
    for (g, l) in &steps { walk.insert(g.to_string(), Value::Object(l.iter().filter_map(|(n, f, v)| { let f: Vec<&String> = f.iter().filter_map(|f| done.get(stem(f))).collect(); (!f.is_empty()).then(|| (n.clone(), json!({ "f": f, "v": v }))) }).collect())); }
    let curve = own.field("Base.Footstep", &|e| Some(e["distance_volume_mapping_curve"].clone()).filter(|c| !c.list().is_empty())).unwrap_or_default();
    walk.insert("curve".into(), curve.list().iter().map(|p| json!([crate::convert::matl::tidy(p[0].number().unwrap_or(0.0)), crate::convert::matl::tidy(p[1].number().unwrap_or(0.0))])).collect()); walk.insert("jump".into(), json!(done.get(stem(JUMP))));
    let moves: Map<String, Value> = moves.into_iter().filter_map(|(n, (f, v))| { let f: Vec<&String> = f.iter().filter_map(|f| done.get(&long(f))).collect(); (!f.is_empty()).then(|| (n.clone(), json!({ "f": f, "v": v }))) }).collect();
    let hands: Map<String, Value> = hands.into_iter().filter_map(|(k, mut l)| { l.retain(|e| moves.contains_key(&e.1)); (!l.is_empty()).then(|| (k, json!(l))) }).collect();
    tell(&trf!("{} sounds, {} animations with hand sounds, {} files", "소리 {}종, 손동작 소리 {}개 동작, 파일 {}개", list.len(), hands.len(), done.len()));
    write_info(&out.join("sounds.json"), FORMAT, "version", version, &json!({ "list": list, "steps": walk, "hands": hands, "moves": moves, "guns": guns, "hits": hits, "doors": doors }))
}
