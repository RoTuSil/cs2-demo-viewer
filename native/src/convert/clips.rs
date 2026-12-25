//! Movements of players, hands and weapons: reads the game's packed clips and lays them out thirty pictures a second.
use crate::anim::Bone;
use crate::convert::looks::{Bin, TURN, plain, sorted};
use crate::files::{GameFiles, block};
use crate::kv3::{self, Kv};
use crate::world::UNIT;
use anyhow::{Context, Result};
use glam::{Quat, Vec3};
use serde_json::{Map, Value, json};
use std::collections::{HashMap, HashSet};
use std::sync::Mutex;

pub const WEAPONS: &[(i32, &str, &str, Option<&str>)] = &[
    (1, "hkp2000/weapon_pist_hkp2000", "pistol", Some("pistol_hkp2000")), (2, "glock18/weapon_pist_glock18", "pistol", Some("pistol_glock")), (3, "p250/weapon_pist_p250", "pistol", Some("pistol_p250")), (4, "deagle/weapon_pist_deagle", "pistol", Some("pistol_deagle")), (5, "fiveseven/weapon_pist_fiveseven", "pistol", Some("pistol_fiveseven")),
    (6, "elite/weapon_pist_elite", "pistol", Some("pistol_elite")), (7, "tec9/weapon_pist_tec9", "pistol", Some("pistol_tec9")), (8, "cz75a/weapon_pist_cz75a", "pistol", Some("pistol_cz75a")), (9, "usp_silencer/weapon_pist_usp_silencer", "pistol", Some("pistol_usp")), (10, "revolver/weapon_pist_revolver", "pistol", Some("pistol_revolver")),
    (101, "mp7/weapon_smg_mp7", "rifle", Some("rifle_mp7")), (102, "mp9/weapon_smg_mp9", "rifle", Some("rifle_mp9")), (103, "bizon/weapon_smg_bizon", "rifle", Some("rifle_bizon")), (104, "mac10/weapon_smg_mac10", "rifle", Some("rifle_mac10")), (105, "ump45/weapon_smg_ump45", "rifle", Some("rifle_ump45")), (106, "p90/weapon_smg_p90", "rifle", Some("rifle_p90")), (107, "mp5sd/weapon_smg_mp5sd", "rifle", Some("rifle_mp5sd")),
    (201, "sawedoff/weapon_shot_sawedoff", "rifle", Some("rifle_sawedoff")), (202, "nova/weapon_shot_nova", "rifle", Some("rifle_nova")), (203, "mag7/weapon_shot_mag7", "rifle", Some("rifle_mag7")), (204, "xm1014/weapon_shot_xm1014", "rifle", Some("rifle_xm1014")), (205, "m249/weapon_mach_m249", "rifle", Some("rifle_m249")), (206, "negev/weapon_mach_negev", "rifle", Some("rifle_negev")),
    (301, "galilar/weapon_rif_galilar", "rifle", Some("rifle_galilar")), (302, "famas/weapon_rif_famas", "rifle", Some("rifle_famas")), (303, "ak47/weapon_rif_ak47", "rifle", Some("rifle_ak")), (304, "m4a4/weapon_rif_m4a4", "rifle", Some("rifle_m4a4")), (305, "m4a1_silencer/weapon_rif_m4a1_silencer", "rifle", Some("rifle_m4a1_silencer")), (306, "ssg08/weapon_snip_ssg08", "rifle", Some("rifle_ssg08")),
    (307, "sg556/weapon_rif_sg556", "rifle", Some("rifle_sg556")), (308, "aug/weapon_rif_aug", "rifle", Some("rifle_aug")), (309, "awp/weapon_snip_awp", "rifle", Some("rifle_awp")), (310, "scar20/weapon_snip_scar20", "rifle", Some("rifle_scar")), (311, "g3sg1/weapon_snip_g3sg1", "rifle", Some("rifle_g3sg1")), (401, "taser/weapon_pist_taser", "pistol", Some("pistol_taser")), (404, "c4/weapon_c4", "c4", None),
    (405, "knife/knife_default_ct/weapon_knife_default_ct", "knife", Some("default_ct")), (1405, "knife/knife_default_t/weapon_knife_default_t", "knife", Some("default_t")), (501, "grenade/decoy/weapon_decoy", "grenade", None), (502, "grenade/molotov/weapon_molotov", "grenade", None), (503, "grenade/incendiary/weapon_incendiarygrenade", "grenade", None),
    (504, "grenade/flashbang/weapon_flashbang", "grenade", None), (505, "grenade/smokegrenade/weapon_smokegrenade", "grenade", None), (506, "grenade/hegrenade/weapon_hegrenade", "grenade", None),
];
const WORLD: &str = "animation/anims/world/"; const VIEW: &str = "animation/anims/viewmodel/";

/// Folder names of the knives that have their own way of being held.
fn knives(names: &[&String], dir: &str) -> Vec<String> { let mut l: Vec<String> = names.iter().filter_map(|n| n.strip_prefix(dir)?.split('/').next().map(String::from)).filter(|n| n.starts_with("knife_") && !n.starts_with("knife_default")).collect::<HashSet<_>>().into_iter().collect(); l.sort(); l }

/// Clip names of a folder. Clips stored as differences also exist in full; the full ones are used.
fn folder(names: &[&String], dir: &str) -> (Vec<String>, HashSet<String>) {
    let all: Vec<&str> = names.iter().filter_map(|n| n.strip_prefix(dir)).filter(|n| !n.contains('/')).filter_map(|n| n.strip_suffix(".vnmclip_c")).filter(|n| !n.contains("lgcy") && !n.contains("ui_keychain")).collect();
    let mut plain: Vec<String> = all.iter().filter(|n| !n.contains('+')).map(|n| n.to_string()).collect(); plain.sort();
    (plain, all.iter().filter(|n| n.contains('+')).filter_map(|n| n.split('.').next()).map(String::from).collect())
}

/// First-person clips by what they show. The first file whose name fits is used.
const KINDS: &[(&str, &[&str], &[&str])] = &[
    ("idle", &["idle"], &["empty", "slide_back", "from_activity"]), ("idle_empty", &["idle_slide_back", "idle_leftrightempty"], &[]), ("draw", &["draw_"], &["^draw_silenced", "^draw_2"]), ("draw_silenced", &["draw_silenced"], &[]), ("shoot", &["shoot1_", "shoot_right1_"], &[]), ("shoot2", &["shoot_left1", "shoot_alt1"], &[]), ("shoot_empty", &["shoot_empty", "shoot_rightlast"], &[]), ("shoot2_empty", &["shoot_leftlast"], &[]), ("prepare", &["prepare_shoot"], &[]), ("dryfire", &["dryfire"], &[]),
    ("reload", &["reload_"], &["^reload_silent", "^reload_empty"]), ("reload_empty", &["reload_empty", "empty_reload"], &[]), ("reload_silent", &["reload_silent"], &[]), ("look", &["lookat01_"], &["^lookat01_draw", "^lookat01_transfix"]), ("silencer_on", &["silencer_attach"], &[]), ("silencer_off", &["silencer_detach"], &[]), ("pin", &["pullpin"], &[]), ("charge", &["throwcharge_high"], &[]), ("charge_mid", &["throwcharge_mid"], &[]), ("charge_low", &["throwcharge_low"], &[]),
    ("throw", &["throw_overhand"], &[]), ("throw_low", &["throw_underhand"], &[]), ("plant", &["plant_"], &[]), ("miss", &["light_miss1"], &[]), ("miss2", &["light_miss2"], &[]), ("hit", &["light_hit1"], &[]), ("hit2", &["light_hit2"], &[]), ("stab_miss", &["heavy_miss1"], &[]), ("stab_hit", &["heavy_hit1"], &[]), ("back", &["light_backstab_"], &[]), ("stab_back", &["heavy_backstab"], &[]),
];

/// First-person clips: "<equipment>/<kind>" and the file.
pub fn view_list(files: &GameFiles) -> Vec<(String, String)> {
    let names: Vec<&String> = files.names().filter(|n| n.starts_with(VIEW)).collect();
    let mut all: Vec<(String, String)> = WEAPONS.iter().map(|(eq, _, hold, f)| (eq.to_string(), match (eq, *f) { (404, _) => "equipment/c4".into(), (501, _) => "grenade/_default_grenade".into(), (502, _) => "grenade/grenade_molotov".into(), (503, _) => "grenade/grenade_incendiary".into(), (504, _) => "grenade/grenade_flashbang".into(), (505, _) => "grenade/grenade_smokegrenade".into(), (506, _) => "grenade/grenade_hegrenade".into(),
        // Weapons whose first-person clips live in a folder of another name.
        (_, Some("pistol_glock")) => "pistol/pistol_glock18".into(), (_, Some("pistol_usp")) => "pistol/_default_pistol".into(), (_, Some("rifle_m4a1_silencer")) => "rifle/_default_rifle".into(), (_, Some("rifle_scar")) => "rifle/rifle_scar20".into(), (_, Some("default_ct")) => "knife/_default_knife".into(), (_, Some("default_t")) => "knife/knife_default_t".into(), (_, f) => format!("{hold}/{}", f.unwrap_or("")) })).collect();
    all.extend(knives(&names, &format!("{VIEW}knife/")).into_iter().map(|k| (k.clone(), format!("knife/{k}"))));
    let mut out = vec![];
    for (eq, f) in all {
        let dir = format!("{VIEW}{f}/"); let (plain, full) = folder(&names, &dir);
        for (kind, starts, not) in KINDS {
            let fits = |n: &&String| starts.iter().any(|s| n.starts_with(s)) && !not.iter().any(|x| match x.strip_prefix('^') { Some(s) => n.starts_with(s), None => n.contains(x) });
            if let Some(n) = plain.iter().find(fits) { out.push((format!("{eq}/{kind}"), format!("{dir}{n}{}", if full.contains(n) { ".vnmclip+non_additive" } else { "" }))); }
        }
    }
    out
}

/// Third-person clips: a short name and the file.
pub fn world_list(files: &GameFiles) -> Vec<(String, String)> {
    let names: Vec<&String> = files.names().filter(|n| n.starts_with(WORLD)).collect();
    let mut out: Vec<(String, String)> = vec![]; let mut seen = HashSet::new();
    let mut want = |k: String, f: String| if seen.insert(k.clone()) { out.push((k, f)); };
    for (hold, dir) in [("rifle", "rifle/_default_rifle"), ("pistol", "pistol/_default_pistol"), ("knife", "knife/_default_knife")] {
        let mut l: Vec<String> = ["idle", "idle_crouch"].map(String::from).into();
        for g in ["inair", "inair_crouch", "jump", "jump_crouch"] { l.extend(["stand", "n", "e", "s", "w"].map(|d| format!("{g}_{d}"))); }
        for g in ["run", "walk", "crouch"] { l.extend(["n", "ne", "e", "se", "s", "sw", "w", "nw"].map(|d| format!("{g}_{d}"))); }
        l.extend(["ladder_facing_slow", "ladder_facing_fast", "ladder_facing_crouch", "ladder_back_slow", "ladder_back_fast", "ladder_back_crouch", "turn_left_loop_90", "turn_right_loop_90", "turn_left_loop_90_crouch", "turn_right_loop_90_crouch"].map(String::from));
        for n in l { want(format!("{n}_{hold}"), format!("{WORLD}{dir}/{n}_{hold}")); }
    }
    for (n, f) in [("swing", "frontswing"), ("swing2", "frontswing_b"), ("stab", "frontstab"), ("back", "backstab"), ("stab_back", "backstab_overhead")] { for (a, b) in [("", ""), ("_crouch", "_crouching")] { want(format!("{n}{a}_knife"), format!("{WORLD}knife/_default_knife/{f}{b}_knife")); } }
    for n in ["idle_grenade", "idle_crouch_grenade", "draw_grenade", "draw_crouch_grenade", "throw_overhand_grenade", "throw_underhand_grenade", "crouch_throw_far_grenade", "crouch_throw_near_grenade", "pullpin_grenade", "pullpin_crouch_grenade"] { want(n.into(), format!("{WORLD}grenade/_default_grenade/{n}")); }
    for n in ["idle_c4", "idle_crouch_c4", "draw_c4", "draw_crouch_c4", "planting", "planting_crouch"] { want(n.into(), format!("{WORLD}equipment/c4/{n}")); }
    let mut shared: Vec<&&String> = names.iter().filter(|n| n.starts_with(&format!("{WORLD}shared/")) && !n.contains('+')).collect(); shared.sort();
    for f in shared { let f = f.trim_end_matches(".vnmclip_c"); let n = f.rsplit('/').next().unwrap_or(""); if ["defuse_", "death_chest", "death_gut", "death_rknee", "death_rshoulder", "flinch", "flashed", "jump_additive"].iter().any(|s| n.starts_with(s)) { want(n.into(), f.into()); } }
    let own: Vec<(String, String)> = WEAPONS.iter().filter_map(|w| Some((w.2.to_string(), w.3?.to_string()))).chain(knives(&names, &format!("{WORLD}knife/")).into_iter().map(|k| ("knife".into(), k))).collect();
    for (hold, f) in own {
        let dir = format!("{WORLD}{hold}/{f}/");
        for n in folder(&names, &dir).0 {
            // Two guns: what each hand does has names of its own.
            if let Some((k, _)) = [("shoot", "shoot_right1_"), ("shoot2", "shoot_left1_"), ("shoot_empty", "shoot_rightlast_"), ("shoot2_empty", "shoot_leftlast_")].iter().find(|x| n.starts_with(x.1)) { want(format!("{f}/{k}"), format!("{dir}{n}")); continue; }
            let silent = n.ends_with("_silent");
            let Some((k, rest)) = ["idle", "draw", "reload_empty", "reload", "shoot_alt", "shoot_left", "shoot", "silencer_attach", "silencer_detach"].iter().find_map(|k| { let r = n.strip_prefix(k)?; if r.starts_with("_crouch_") { Some((*k, "_crouch")) } else if r.starts_with('_') { Some((*k, "")) } else { None } }) else { continue };
            if silent && k != "reload" { continue; }
            let kind = match k { "shoot_alt" | "shoot_left" => "shoot2", "silencer_attach" => "silencer_on", "silencer_detach" => "silencer_off", "reload" if silent => "reload_silent", k => k };
            want(format!("{f}/{kind}{rest}"), format!("{dir}{n}"));
        }
    }
    out.retain(|(_, f)| files.has(&format!("{f}.vnmclip_c")));
    out
}

// ---- reading -------------------------------------------------------------------------------

/// Bones, and which of the game's bones each of them is, counted from one.
type Bones = (Vec<Bone>, Vec<usize>);
/// Bones of a skeleton file under one with its name, turned into the viewer's axes.
fn skeleton(files: &GameFiles, name: &str) -> Result<Bones> {
    let b = files.read(&format!("{name}_c")).with_context(|| format!("no skeleton {name}"))?; let d = kv3::parse(block(&b, b"DATA").context("no DATA")?)?;
    let mut out = vec![Bone { name: name.rsplit('/').next().unwrap_or("").trim_end_matches(".vnmskel").into(), parent: -1, r: [0.0, 0.0, 0.0, 1.0], t: [0.0; 3], inv: None }];
    for (i, n) in d["m_boneIDs"].list().iter().enumerate() {
        let (p, v) = (d["m_parentIndices"][i].i(), d["m_parentSpaceReferencePose"][i].floats());
        let (q, t) = turned(p < 0, Quat::from_slice(&v[4..8]), Vec3::from_slice(&v[..3]));
        out.push(Bone { name: n.text().into(), parent: p as i32 + 1, r: q.to_array(), t: t.to_array(), inv: None });
    }
    Ok(sorted(out))
}
fn turned(top: bool, q: Quat, t: Vec3) -> (Quat, Vec3) { if top { (TURN * q, TURN * (t * UNIT)) } else { (q, t * UNIT) } }

/// Fifteen bits for each of the three smaller parts of a turn, and two that say which one is left out.
fn unpack(d: &[u16]) -> Quat {
    const LOW: f32 = -std::f32::consts::FRAC_1_SQRT_2; const LONG: f32 = std::f32::consts::SQRT_2 / 32767.0;
    let v = [0, 1, 2].map(|i| (d[i] & 0x7fff) as f32 * LONG + LOW); let big = (1.0 - v.iter().map(|x| x * x).sum::<f32>()).max(0.0).sqrt();
    match (d[0] >> 14 & 2) | d[1] >> 15 { 0 => Quat::from_xyzw(big, v[0], v[1], v[2]), 1 => Quat::from_xyzw(v[0], big, v[1], v[2]), 2 => Quat::from_xyzw(v[0], v[1], big, v[2]), _ => Quat::from_xyzw(v[0], v[1], v[2], big) }
}

/// A clip thirty times a second: turns of all bones, places of those that move, and which bones are not there when.
struct Clip { frames: usize, moving: Vec<usize>, rot: Vec<[i16; 4]>, still: Vec<[f32; 3]>, moves: Vec<[f32; 3]>, hidden: Vec<(usize, Vec<usize>)>, add: bool }

fn sample(d: &Kv, (bones, from): &Bones) -> Result<Clip> {
    let (tracks, count, long) = (d["m_trackCompressionSettings"].list(), d["m_nNumFrames"].i().max(1) as usize, d["m_flDuration"].f().max(0.0));
    let data: Vec<u16> = match &d["m_compressedPoseData"] { Kv::Blob(b) => b.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect(), k => k.list().iter().map(|x| x.i() as u16).collect() };
    let add = d["m_bIsAdditive"].f() != 0.0;
    let starts: Vec<usize> = d["m_compressedPoseOffsets"].list().iter().map(|x| x.i() as usize).collect();
    let range = |k: &Kv| (k["m_flRangeStart"].f(), k["m_flRangeLength"].f());
    struct Track { turns: bool, moves: bool, sizes: bool, q: Quat, r: [(f32, f32); 3], s: (f32, f32), at: usize }
    let tracks: Vec<Track> = tracks.iter().map(|t| Track { turns: t["m_bIsRotationStatic"].f() == 0.0, moves: t["m_bIsTranslationStatic"].f() == 0.0, sizes: t["m_bIsScaleStatic"].f() == 0.0, q: Quat::from_slice(&t["m_constantRotation"].floats()), r: [range(&t["m_translationRangeX"]), range(&t["m_translationRangeY"]), range(&t["m_translationRangeZ"])], s: range(&t["m_scaleRange"]), at: t["m_nTrackReadOffset"].i() as usize }).collect();
    let pose = |f: usize, k: usize| -> Option<(Quat, Vec3, f32)> {
        let t = &tracks[k]; let mut p = starts.get(f).copied().unwrap_or(0) + t.at;
        let mut take = |n: usize| { let s = data.get(p..p + n); p += n; s };
        let q = if t.turns { unpack(take(3)?) } else { t.q };
        let v = if t.moves { let s = take(3)?; Vec3::from_array([0, 1, 2].map(|i| s[i] as f32 / 65535.0 * t.r[i].1 + t.r[i].0)) } else { Vec3::from_array([0, 1, 2].map(|i| t.r[i].0)) };
        let s = if t.sizes { take(1)?[0] as f32 / 65535.0 * t.s.1 + t.s.0 } else { t.s.0 };
        Some((q, v, s))
    };
    let (n, frames) = (bones.len(), ((long * 30.0).round() as usize + 1).max(1));
    let (mut rot, mut pos, mut hidden) = (vec![[0i16; 4]; n * frames], vec![Vec3::ZERO; n * frames], vec![]);
    for (b, bone) in bones.iter().enumerate() {
        let top = b > 0 && bone.parent == 0; let mut off = vec![];
        for f in 0..frames {
            let (mut q, mut t) = if add { (Quat::IDENTITY, Vec3::ZERO) } else { (Quat::from_array(bone.r), Vec3::from_array(bone.t)) };
            let k = from[b];
            if k > 0 && k <= tracks.len() {
                // Clips made at another speed fall between two of their own pictures.
                let at = if count > 1 && long > 0.0 { (f as f32 / 30.0 / long * (count - 1) as f32).min((count - 1) as f32) } else { 0.0 };
                let at = if (at - at.round()).abs() < 2e-3 { at.round() } else { at };
                let (i, u) = (at as usize, at.fract()); let a = pose(i, k - 1).context("clip cut short")?;
                let (mut x, mut v, s) = a;
                if u > 0.0 { let e = pose(i + 1, k - 1).context("clip cut short")?; x = x.slerp(e.0, u); v = v.lerp(e.1, u); }
                if s < 0.5 && !add { off.push(f); }
                // A difference is no place: only its axes are turned.
                (q, t) = if add { if top { (TURN * x * TURN.inverse(), TURN * (v * UNIT)) } else { (x, v * UNIT) } } else { turned(top, x, v) };
            }
            rot[f * n + b] = q.to_array().map(|x| (x * 32767.0).round() as i16); pos[f * n + b] = t;
        }
        if !off.is_empty() { hidden.push((b, off)); }
    }
    // Bones that never move keep one position; the few that do get one per picture.
    let moving: Vec<usize> = (0..n).filter(|b| (0..frames).any(|f| pos[f * n + b].distance(pos[*b]) > 1e-4)).collect();
    let moves = (0..frames).flat_map(|f| moving.iter().map(move |b| (f, *b))).map(|(f, b)| pos[f * n + b].to_array()).collect();
    Ok(Clip { frames, still: pos[..n].iter().map(|p| p.to_array()).collect(), moves, moving, rot, hidden, add })
}

fn raw<T>(v: &[T]) -> &[u8] { unsafe { std::slice::from_raw_parts(v.as_ptr() as *const u8, std::mem::size_of_val(v)) } }
fn store(c: &Clip, bin: &mut Bin) -> Value {
    let mut o = json!({ "frames": c.frames, "moving": c.moving, "rot": bin.add(raw(&c.rot))[0], "still": bin.add(raw(&c.still))[0] });
    o["move"] = if c.moving.is_empty() { json!(-1) } else { json!(bin.add(raw(&c.moves))[0]) };
    if c.add { o["add"] = json!(1); } if !c.hidden.is_empty() { o["hidden"] = json!(c.hidden); }
    o
}

/// Reads clips into one skeleton per body and one per weapon.
pub fn read(files: &GameFiles, list: &[(String, String)], bin: &mut Bin) -> Result<Value> {
    use rayon::prelude::*;
    let skeletons = Mutex::new(HashMap::<String, Bones>::new());
    let get = |n: &str| -> Result<Bones> { if let Some(s) = skeletons.lock().unwrap().get(n) { return Ok(s.clone()); } let s = skeleton(files, n)?; skeletons.lock().unwrap().insert(n.into(), s.clone()); Ok(s) };
    type One = (String, Clip, Option<(String, Clip)>);
    let read = |f: &str| -> Result<One> {
        let b = files.read(&format!("{f}.vnmclip_c")).with_context(|| f.to_string())?; let d = kv3::parse(block(&b, b"DATA").context("no DATA")?)?;
        let own = d["m_skeleton"].text().to_string(); let body = sample(&d, &get(&own)?)?;
        // Next to the body moves the weapon that is being handled.
        let part = d["m_secondaryAnimations"].list().iter().find(|s| s["m_skeleton"].text().contains("/weapons/")).map(|s| -> Result<_> { let n = s["m_skeleton"].text(); Ok((n.to_string(), sample(s, &get(n)?)?)) }).transpose()?;
        Ok((own, body, part))
    };
    let mut files_: Vec<&String> = list.iter().map(|l| &l.1).collect(); files_.sort(); files_.dedup();
    let mut made: HashMap<&String, (String, Value, Option<(String, Value)>)> = HashMap::new();
    for some in files_.chunks(64) {
        let l: Vec<_> = some.par_iter().map(|f| (*f, read(f))).collect();
        for (f, r) in l { match r { Ok((s, c, p)) => { let a = store(&c, bin); let p = p.map(|(n, c)| (n, store(&c, bin))); made.insert(f, (s, a, p)); } Err(e) => eprintln!("{f}: {e:#}") } }
    }
    let (mut animations, mut parts) = (Map::new(), Map::new()); let mut body: Option<String> = None;
    for (name, f) in list {
        let Some((s, clip, part)) = made.get(f) else { continue };
        if body.get_or_insert_with(|| s.clone()) != s { continue; }
        animations.insert(name.clone(), clip.clone());
        let (Some((owner, kind)), Some((sk, p))) = (name.split_once('/'), part) else { continue };
        let bones = get(sk)?.0;
        if bones.len() < 3 { continue; }
        let e = parts.entry(owner.to_string()).or_insert_with(|| json!({ "skeleton": plain(&bones, false), "animations": {} }));
        if e["skeleton"].as_array().is_some_and(|l| l.len() == bones.len()) { e["animations"][kind] = p.clone(); }
    }
    Ok(json!({ "skeleton": plain(&get(&body.context("no clips")?)?.0, false), "animations": animations, "parts": parts }))
}

/// For checks: compares with the clips that are there.
pub fn check(files: &GameFiles, home: &std::path::Path) -> Result<()> {
    let t = std::time::Instant::now();
    let old: Value = serde_json::from_slice(&std::fs::read(home.join("cache/models/models.json"))?)?; let was = std::fs::read(home.join("cache/models/models.bin"))?;
    for (what, list) in [("world", world_list(files)), ("view", view_list(files))] {
        let o = if what == "world" { &old } else { &old["view"] };
        let mut bin = Bin::default(); let new = read(files, &list, &mut bin)?;
        let (a, b) = (o["animations"].as_object().unwrap(), new["animations"].as_object().unwrap());
        println!("{what}: {} clips before, {} now, {:.1}s, {} and {} weapons, {} bones", a.len(), b.len(), t.elapsed().as_secs_f32(), o["parts"].as_object().unwrap().len(), new["parts"].as_object().unwrap().len(), new["skeleton"].as_array().unwrap().len());
        println!("  only before {:?}, only now {:?}", a.keys().filter(|k| !b.contains_key(*k)).take(6).collect::<Vec<_>>(), b.keys().filter(|k| !a.contains_key(*k)).take(6).collect::<Vec<_>>());
        let mut pairs: Vec<(String, &Value, &Value, usize)> = a.iter().filter_map(|(k, x)| Some((k.clone(), x, b.get(k)?, new["skeleton"].as_array()?.len()))).collect();
        for (w, x) in o["parts"].as_object().unwrap() { for (k, c) in x["animations"].as_object().unwrap() { let y = &new["parts"][w]; if y["animations"][k].is_object() { pairs.push((format!("part {w}/{k}"), c, &y["animations"][k], y["skeleton"].as_array().unwrap().len())); } else { println!("  part {w}/{k} is missing"); } } }
        let (mut bad, mut worst) = (0, (0f32, 0f32));
        for (k, x, y, n) in &pairs {
            let g = |v: &Value, f: &str| v[f].as_u64().unwrap_or(0) as usize; let mut say = vec![];
            if g(x, "frames") != g(y, "frames") { say.push(format!("frames {} {}", g(x, "frames"), g(y, "frames"))); }
            if x.get("add").is_some() != y.get("add").is_some() { say.push(format!("add {} {}", x.get("add").is_some(), y.get("add").is_some())); }
            if x["hidden"] != y["hidden"] { say.push("hidden".into()); }
            if say.is_empty() {
                let (r, s) = (|b: &[u8], at: usize| i16::from_le_bytes([b[at], b[at + 1]]) as f32 / 32767.0, |b: &[u8], at: usize| f32::from_le_bytes(b[at..at + 4].try_into().unwrap()));
                let mut m = (0f32, 0, 0f32, 0);
                for f in 0..g(x, "frames") { for b in 0..*n { let q = |d: &[u8], v: &Value| Quat::from_array([0, 1, 2, 3].map(|c| r(d, g(v, "rot") + ((f * n + b) * 4 + c) * 2))); let d = 1.0 - q(&was, x).dot(q(&bin.data, y)).abs(); if d > m.0 { m.0 = d; m.1 = b; } } }
                for b in 0..*n { let p = |d: &[u8], v: &Value| Vec3::from_array([0, 1, 2].map(|c| s(d, g(v, "still") + (b * 3 + c) * 4))); let d = p(&was, x).distance(p(&bin.data, y)); if d > m.2 { m.2 = d; m.3 = b; } }
                worst.0 = worst.0.max(m.0); worst.1 = worst.1.max(m.2);
                if m.0 > 2e-4 || m.2 > 1e-3 { say.push(format!("turn {:.5} at bone {}, place {:.4} at bone {}", m.0, m.1, m.2, m.3)); }
            }
            if !say.is_empty() { bad += 1; if bad < 14 { println!("  {k}: {}", say.join(", ")); } }
        }
        println!("  {} compared, {bad} differ, worst {worst:?}", pairs.len());
    }
    Ok(())
}
