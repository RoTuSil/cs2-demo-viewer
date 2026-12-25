//! Frame tables of the game's animated effect pictures, and which marks bullets leave. The pictures themselves are read when they are first needed.
use crate::convert::map::write_info;
use crate::convert::matl::Material;
use crate::files::{GameFiles, block, u32_at};
use crate::kv3::{self, Kv};
use anyhow::{Context, Result};
use serde_json::{Map, Value, json};
use rayon::prelude::*;
use std::path::Path;

pub const FORMAT: u32 = 6;
const SHEETS: &[(&str, &str)] = &[
    ("flame", "materials/particle/fire_small_sim/fire_small_sim_b"), ("flame_a", "materials/particle/fire_small_sim/fire_small_sim_a"), ("flame_v", "materials/particle/fire_small_sim/fire_small_sim_a_v02"), ("gas", "materials/particle/fire_gas/fire_gas_batch_a_v2"), ("ground", "materials/particle/fire_onsurface/fire_onsurface"), ("sparks", "materials/particle/sparks/sparks_burst"),
    ("body", "materials/particle/fire_burning_character/fire_burning_character"), ("smoke", "materials/particle/vistasmokev1/vistasmokev1_emods"), ("flash", "materials/effects/muzzleflashx"), ("flare", "materials/particle/particle_flares/particle_flare_001"), ("blue", "materials/particle/particle_flares/aircraft_blue"), ("spark", "materials/effects/spark"), ("beam", "materials/particle/beam_hotwhite"), ("crackle", "materials/particle/ground/crack_growth_01"), ("glow", "materials/particle/particle_glow_05"),
    ("puff", "materials/particle/smoke/smokeburst/smokeloop_i_0_sc"), ("steam", "materials/particle/simulated/steam/wispy_steam_set"), ("burst", "materials/particle/particle_debris_burst/particle_debris_burst_002"), ("mist", "materials/particle/simulated/steam/wispy_steam_burst_b"), ("spray", "materials/particle/fluids/blood/blood_spray_top"),
];
fn base(f: &str) -> &str { f.rsplit('/').next().unwrap_or(f).trim_end_matches(".vtex") }

/// Every frame has two rectangles: where the picture would lie untrimmed, and the part of it that was kept.
fn frames(b: &[u8]) -> Option<Vec<Vec<Vec<f64>>>> {
    let d = block(b, b"DATA")?; let u = |p: usize| (p + 4 <= d.len()).then(|| u32_at(d, p)); let list = 32 + u(32)?;
    let at = (0..u(36)?).map(|i| list + 12 * i).find(|p| u(*p) == Some(2)).map(|p| Some(p + 4 + u(p + 4)?))??;
    // One after the other: sequences of 32 bytes, frames of 12, pictures of 32. Places count from where they are written.
    (0..u(at + 4)?).map(|s| { let p = at + 8 + 32 * s + 8; let (frames, n) = (p + u(p)?, u(p + 4)?); (0..n).map(|f| { let q = frames + 12 * f + 4; let img = q + u(q)?; [4, 5, 6, 7, 0, 1, 2, 3].into_iter().map(|k| Some((f32::from_bits(u(img + 4 * k)? as u32) as f64 * 1e6).round() / 1e6)).collect::<Option<Vec<f64>>>() }).collect() }).collect()
}

/// Bullet holes, blood and scorch marks: which pictures each kind of surface has, and how large they are in inches.
fn marks(files: &GameFiles) -> Result<Map<String, Value>> {
    let b = files.read("scripts/decalgroups.vdata_c").context("no decal groups")?; let Kv::Map(all) = kv3::parse(block(&b, b"DATA").context("no DATA")?)? else { return Ok(Map::new()) };
    let mut out = Map::new(); let mut names: Vec<&String> = all.keys().collect(); names.sort();
    for name in names {
        let hit = name.strip_prefix("Impact.").is_some_and(|r| !r.contains("Grazing") && !r.starts_with("RtWound") && !r.starts_with("Paintball"));
        if !hit && name != "Blood" && name != "Scorch" { continue; }
        let mut l: Vec<Value> = all[name]["m_vecOptions"].list().iter().filter_map(|o| {
            let m = Material::read(files, o["m_hMaterial"].text())?; let normal = m.texture("g_tNormal").map(base);
            let size = m.number("DecalWorldWidth").filter(|x| *x != 0.0).unwrap_or(if name == "Scorch" { 128.0 } else { 6.0 });
            Some(json!({ "color": base(m.texture("g_tColor")?), "normal": normal, "size": size, "vary": m.number("DecalSizeVariance").unwrap_or(0.0) }))
        }).collect();
        if name == "Blood" { l.truncate(16); }
        if !l.is_empty() { out.insert(name.clone(), json!(l)); }
    }
    Ok(out)
}

/// The game's quick packing: sixteen flags, then as many bytes, or steps back with a length.
fn loosen(s: &[u8]) -> Option<Vec<u8>> {
    let n = u32_at(s, 0); let (mut o, mut i) = (Vec::with_capacity(n), 4); let two = |i: usize| Some(u16::from_le_bytes([*s.get(i)?, *s.get(i + 1)?]) as usize);
    while o.len() < n { let m = two(i)?; i += 2; for k in 0..16 { if o.len() >= n { break; } if m >> k & 1 != 0 { let w = two(i)?; i += 2; let from = o.len().checked_sub((w >> 4) + 1)?; for j in 0..(w & 15) + 3 { o.push(o[from + j]); } } else { o.push(*s.get(i)?); i += 1; } } }
    o.truncate(n); Some(o)
}
/// The arcs that run over whoever a Zeus kills: twelve points each on a body at rest, in metres and the viewer's axes, with bone and half width, and how long each arc lasts.
fn zap(files: &GameFiles) -> Option<Value> {
    let b = files.read("particles/characters/models/shared/character_fx/character_taser_bodyfx.vsnap_c")?; let d = kv3::parse(block(&b, b"DATA")?).ok()?; let raw = loosen(block(&b, b"SNAP")?)?;
    let n = d["num_particles"].i() as usize; let at = |name: &str| d["attributes"].list().iter().find(|a| a["name"].text() == name).map(|a| a["data_offset"].i() as usize);
    let (place, wide, life, skin) = (at("position")?, at("radius")?, at("lifespan")?, at("skinning")?); let f = |p: usize| raw.get(p..p + 4).map(|b| f32::from_le_bytes(b.try_into().unwrap())); let short = |x: f32| (x * 1e4).round() / 1e4;
    let points: Vec<Value> = (0..n).map(|i| { let p = [f(place + i * 12)?, f(place + i * 12 + 4)?, f(place + i * 12 + 8)?].map(|x| x * 0.0254); let bone = u16::from_le_bytes(raw.get(skin + i * 24..skin + i * 24 + 2)?.try_into().ok()?); Some(json!([bone, [short(p[1]), short(p[2]), short(p[0])], short(f(wide + i * 4)?)])) }).collect::<Option<_>>()?;
    Some(json!({ "bones": d["string_list"].list().iter().map(|s| s.text().to_lowercase()).collect::<Vec<_>>(), "points": points, "life": (0..n / 12).map(|i| f(life + i * 48).map(short)).collect::<Option<Vec<f32>>>()? }))
}

pub fn convert(files: &GameFiles, version: &str, out: &Path, tell: &dyn Fn(&str)) -> Result<()> {
    std::fs::create_dir_all(out)?;
    let sheets: Map<String, Value> = SHEETS.iter().map(|(k, f)| { let s = files.read(&format!("{f}.vtex_c")).and_then(|b| frames(&b)).filter(|s| !s.is_empty()).unwrap_or_else(|| vec![vec![vec![0.0, 0.0, 1.0, 1.0, 0.0, 0.0, 1.0, 1.0]]]); (k.to_string(), json!({ "texture": base(f), "sequences": s })) }).collect();
    let decals = marks(files)?;
    tell(&trf!("{} effect pictures, {} kinds of bullet holes", "효과 그림 {}종, 탄흔 {}종류", sheets.len(), decals.len()));
    // What every gun can do.
    let all = kv3::parse(block(&files.read("scripts/weapons.vdata_c").context("no weapons")?, b"DATA").context("no DATA")?)?; let mut guns: crate::play::Guns = Default::default();
    for (eq, name) in crate::play::CLASSES {
        let w = &all[format!("weapon_{name}").as_str()]; let one = |k: &str| w[k].number().or(w[k][0].number()).unwrap_or(0.0) as f32; let two = |k: &str| { let v = &w[k]; let a = v[0].number().or(v.number()).unwrap_or(0.0) as f32; [a, v[1].number().map_or(a, |x| x as f32)] }; let yes = |k: &str| matches!(w[k], Kv::Bool(true));
        if one("m_nDamage") <= 0.0 && eq != 405 { tell(&trf!("{name}: no numbers", "{name}: 수치가 없습니다")); continue; }
        guns.insert(eq, crate::play::Gun { damage: one("m_nDamage"), armor: one("m_flArmorRatio"), head: one("m_flHeadshotMultiplier"), range: one("m_flRange"), fades: one("m_flRangeModifier"), cycle: one("m_flCycleTime"), auto: yes("m_bIsFullAuto"), clip: one("m_iMaxClip1") as i32, reserve: one("m_nPrimaryReserveAmmoMax") as i32, bullets: one("m_nNumBullets") as i32, draw: one("m_flDeployDuration"), reload: one("m_flDisallowAttackAfterReloadStartDuration"), speed: two("m_flMaxSpeed"), spread: two("m_flSpread"), stand: two("m_flInaccuracyStand"), crouch: two("m_flInaccuracyCrouch"), moving: two("m_flInaccuracyMove"), fire: two("m_flInaccuracyFire"), jump: two("m_flInaccuracyJump"), calm: [one("m_flRecoveryTimeStand"), one("m_flRecoveryTimeCrouch")], kick: two("m_flRecoilMagnitude"), kick_var: two("m_flRecoilMagnitudeVariance"), angle: two("m_flRecoilAngle"), angle_var: two("m_flRecoilAngleVariance"), seed: one("m_nRecoilSeed") as i32, zooms: one("m_nZoomLevels") as i32, unzooms: yes("m_bUnzoomsAfterShot") });
    }
    std::fs::write(out.join("guns.json"), serde_json::to_vec(&guns)?)?;
    // The outlines of the kill marks, one field after the other.
    let marks: Vec<Vec<u16>> = crate::marks::ICONS.par_iter().map(|n| -> Result<Vec<u16>> { let b = files.read(&format!("panorama/images/hud/{n}.vsvg_c")).with_context(|| format!("no {n}"))?; super::svg::field(block(&b, b"DATA").unwrap_or(&b), crate::marks::SIDE) }).collect::<Result<_>>()?;
    std::fs::write(out.join("marks.bin"), marks.into_iter().flatten().flat_map(u16::to_le_bytes).collect::<Vec<u8>>())?;
    write_info(&out.join("fx.json"), FORMAT, "version", version, &json!({ "sheets": sheets, "decals": decals, "zap": zap(files) }))
}
