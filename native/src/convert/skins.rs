//! Collects how every skin in the installed game is put together: colours, patterns, placement and wear.
//! The textures themselves stay in the game's packages and are read when a demo needs them.
use crate::convert::map::write_info;
use crate::convert::matl::{Material, tidy};
use crate::convert::text::{Node, keyvalues};
use crate::files::{GameFiles, block};
use crate::kv3::{self, Kv};
use anyhow::{Context, Result};
use rayon::prelude::*;
use serde_json::{Map, Value, json};
use std::collections::HashMap;
use std::path::Path;

pub const FORMAT: u32 = 6;
fn base(f: &str) -> &str { f.rsplit('/').next().unwrap_or(f).trim_end_matches(".vtex") }

/// Values of a composite definition's variable lists. Placement comes with the range the pattern seed picks from.
fn variables(list: &Kv, p: &mut Map<String, Value>, t: &mut Map<String, Value>, range: &mut Map<String, Value>) {
    for v in list.list() {
        let (n, kind) = (v["m_strName"].text().to_string(), v["m_nVariableType"].text());
        if kind.contains("TEXTURE") { let f = v["m_strTextureRuntimeResourcePath"].text(); if !f.is_empty() { t.insert(n.trim_start_matches("g_t").into(), json!(base(f))); } continue; }
        if kind.contains("COLOR") { let c = v["m_cValueColor4"].list(); if !c.is_empty() { p.insert(n, json!(c.iter().map(|x| x.number().unwrap_or(0.0) / 255.0).collect::<Vec<_>>())); } continue; }
        if kind.contains("BOOLEAN") { p.insert(n, json!((v["m_bValueBoolean"].f() != 0.0) as i32)); continue; }
        if kind.contains("INTEGER") { p.insert(n, json!(v["m_nValueIntX"].i())); continue; }
        if !kind.contains("FLOAT") { continue; }
        let axes = &["X", "Y", "Z", "W"][..kind.chars().last().and_then(|c| c.to_digit(10)).unwrap_or(1).clamp(1, 4) as usize];
        let a: Vec<f64> = axes.iter().map(|x| tidy(v[format!("m_flValueFloat{x}").as_str()].number().unwrap_or(0.0))).collect();
        let low = n.to_lowercase();
        if v["m_bHasFloatBounds"].f() != 0.0 && (low.contains("texcoordoffset") || low.contains("texcoordrotation")) { range.insert(n.clone(), json!(axes.iter().map(|x| ["Min", "Max"].map(|e| tidy(v[format!("m_flValueFloat{x}_{e}").as_str()].number().unwrap_or(0.0)))).collect::<Vec<_>>())); }
        p.insert(n, if a.len() == 1 { json!(a[0]) } else { json!(a) });
    }
}
fn pictures(m: &Material) -> Map<String, Value> { m.textures().map(|(k, f)| (k.trim_start_matches("g_t").to_string(), json!(base(f)))).collect() }

pub fn convert(files: &GameFiles, version: &str, out: &Path, tell: &dyn Fn(&str)) -> Result<()> {
    tell(tr!("Reading the skins", "스킨 정의를 읽는 중"));
    // Which inputs (masks, positions, wear) belong to which weapon material.
    let names: Vec<&String> = files.names().filter(|n| n.ends_with(".vmat_c") && (n.starts_with("weapons/models/") || n.starts_with("materials/models/weapons/v_models/"))).collect();
    let mut inputs: Vec<(String, Value)> = names.par_iter().filter_map(|n| {
        let m = Material::read(files, n.trim_end_matches("_c"))?; let i = Material::read(files, m.attribute("composite_inputs")?)?;
        Some((m.name.clone(), json!({ "p": { "uvScale": i.float("g_flUvScale1").unwrap_or(1.0), "length": i.float("g_flWeaponLength1").unwrap_or(32.0) }, "t": pictures(&i) })))
    }).collect();
    inputs.sort_by(|a, b| a.0.cmp(&b.0)); inputs.dedup_by(|a, b| a.0 == b.0);

    let read = |f: &str| files.read(f).map(|b| String::from_utf8_lossy(&b).to_string());
    let items = keyvalues(&read("scripts/items/items_game.txt").context("no item list")?);
    let items = items.get("items_game").context("no item list")?;
    let composites: HashMap<&str, &String> = files.names().filter(|n| n.ends_with(".vcompmat_c") && (n.starts_with("weapons/paints/") || n.starts_with("gloves/paints/"))).map(|n| (n.rsplit('/').next().unwrap_or("").trim_end_matches(".vcompmat_c"), n)).collect();
    // What the game calls everything, in English and in Korean.
    let mut words: HashMap<String, [String; 2]> = HashMap::new();
    for (n, file) in ["resource/csgo_english.txt", "resource/csgo_koreana.txt"].into_iter().enumerate() { for l in read(file).unwrap_or_default().lines().filter(|l| l.trim_start().starts_with('"')) { let mut q = l.split('"').skip(1).step_by(2); if let (Some(k), Some(v)) = (q.next(), q.next()) { let k = k.to_lowercase(); if k.starts_with("paintkit_") && k.ends_with("_tag") || ["sfui_wpnhud_", "csgo_wearable_", "csgo_customplayer_"].iter().any(|p| k.starts_with(p)) && !k.ends_with("_desc") { words.entry(k).or_default()[n] = v.to_string(); } } } }
    let num = |n: &Node, k: &str, d: f64| n.str(k).and_then(|v| v.parse().ok()).unwrap_or(d);
    let rarity = items.get("paint_kits_rarity");
    let kits: Map<String, Value> = items.get("paint_kits").context("no paints")?.kids.par_iter().filter_map(|(id, k)| {
        let name = k.str("name").unwrap_or("");
        let file = k.str("composite_material_path").map(|f| format!("{f}_c")).or_else(|| composites.get(name).map(|f| f.to_string()))?;
        let d = kv3::parse(block(&files.read(&file)?, b"DATA")?).ok()?;
        let (mut shader, mut p, mut t, mut range, mut own) = (String::new(), Map::new(), Map::new(), Map::new(), Value::Null);
        for c in d["m_Points"].list().iter().flat_map(|x| x["m_vecCompositeMaterialAssemblyProcedures"].list()).flat_map(|x| x["m_vecCompositeInputContainers"].list()) {
            if let Some(m) = Some(c["m_strSpecificContainerMaterial"].text()).filter(|m| !m.is_empty()).and_then(|m| Material::read(files, m)) { if shader.is_empty() { shader = m.shader.clone(); } p.extend(m.params()); t.extend(pictures(&m)); }
            variables(&c["m_vecLooseVariables"], &mut p, &mut t, &mut range);
            // The newest gloves keep everything in one material of their own.
            if let Some(m) = c["m_vecLooseVariables"].list().iter().map(|v| v["m_strResourceMaterial"].text()).find(|m| !m.is_empty()).and_then(|m| Material::read(files, m)) { shader = m.shader.clone(); own = json!({ "p": m.params(), "t": pictures(&m) }); }
        }
        let label = words.get(&k.str("description_tag").unwrap_or("").trim_start_matches('#').to_lowercase()).cloned().unwrap_or_default();
        let rare = rarity.and_then(|r| r.str(name)).map_or(0, |r| ["default", "common", "uncommon", "rare", "mythical", "legendary", "ancient", "immortal"].iter().position(|x| *x == r).unwrap_or(0));
        let mut o = json!({ "name": name, "label": label, "rare": rare, "style": num(k, "style", 0.0), "legacy": (k.str("use_legacy_model") == Some("1")) as i32, "wear": [num(k, "wear_remap_min", 0.06), num(k, "wear_remap_max", 0.8)], "shader": shader, "p": p, "t": t, "range": range });
        if !own.is_null() { o["own"] = own; }
        Some((id.clone(), o))
    }).collect::<Vec<_>>().into_iter().collect();

    // Knives, gloves and agents by item number, for CS:GO demos that do not name the model.
    let mut models = Map::new();
    for (def, i) in &items.get("items").context("no items")?.kids { let m = i.str("model_player").unwrap_or(""); let of = format!("{} {}", i.str("prefab").unwrap_or(""), i.str("name").unwrap_or("")); if m.ends_with(".vmdl") && ["knife", "hands", "customplayer"].iter().any(|w| of.contains(w)) { models.insert(def.clone(), json!(m)); } }
    // What can be put into somebody's hands: guns, knives and gloves with the paints that exist for them. The game has a picture of every such pair, and its name tells which.
    let word = |k: Option<&str>| k.and_then(|k| words.get(&k.trim_start_matches('#').to_lowercase())).cloned();
    let prefab = |i: &Node, k: &str| -> Option<String> { let mut n = i; for _ in 0..5 { if let Some(v) = n.str(k) { return Some(v.to_string()); } n = items.get("prefabs")?.get(n.str("prefab")?.split(' ').next()?)?; } None };
    let (mut types, mut agents) = (Vec::<(String, Value)>::new(), vec![]);
    for (def, i) in &items.get("items").context("no items")?.kids {
        let (Some(name), Ok(def)) = (i.str("name"), def.parse::<i32>()) else { continue }; let pre = i.str("prefab").unwrap_or("");
        let label = word(prefab(i, "item_name").as_deref()).unwrap_or_else(|| [name.to_string(), String::new()]);
        if name.starts_with("customplayer_") { if let (Some(image), Some(_), true) = (i.str("image_inventory"), i.str("model_player").filter(|m| m.ends_with(".vmdl")), pre == "customplayertradable") { agents.push(json!({ "def": def, "label": label, "image": format!("{}_png", base(image)), "team": if image.contains("_ctm_") { 3 } else { 2 } })); } continue; }
        let group = if pre == "hands_paintable" { "glove" } else if name.starts_with("weapon_knife") || name == "weapon_bayonet" { "knife" } else if name.starts_with("weapon_") { "gun" } else { continue };
        if def < 6000 && !types.iter().any(|t| t.0 == name) { types.push((name.into(), json!({ "def": def, "name": name, "label": label, "group": group, "kits": [] }))); }
    }
    let ids: HashMap<&str, i64> = kits.iter().filter_map(|(id, k)| Some((k["name"].as_str()?, id.parse().ok()?))).collect();
    for n in files.names() {
        let Some(n) = n.strip_prefix("panorama/images/econ/default_generated/").and_then(|n| n.strip_suffix("_light_png.vtex_c")) else { continue };
        // The longest name that fits: the paint of a karambit is not one of a plain knife.
        let Some((t, id)) = types.iter_mut().filter_map(|t| Some((n.strip_prefix(t.0.as_str())?.strip_prefix('_')?, t))).filter_map(|(k, t)| ids.get(k).map(|id| (t, *id))).max_by_key(|(t, _)| t.0.len()) else { continue };
        t.1["kits"].as_array_mut().unwrap().push(json!(id));
    }
    let types: Vec<Value> = types.into_iter().map(|t| t.1).filter(|t| !t["kits"].as_array().unwrap().is_empty()).collect();
    // Charms name their model directly or through the group they belong to.
    let all = items.get("keychain_definitions"); let mut charms = Map::new();
    fn charm<'a>(all: &'a Node, k: &'a Node, n: u32) -> Option<&'a str> { k.str("pedestal_display_model").or_else(|| { let b = k.str("base").filter(|_| n < 4)?; charm(all, all.kids.iter().find(|g| g.1.str("name") == Some(b)).map(|g| &g.1).or_else(|| all.get(b))?, n + 1) }) }
    if let Some(all) = all { for (id, k) in &all.kids { if let Some(m) = charm(all, k, 0) { charms.insert(id.clone(), json!(m)); } } }
    let stickers: Map<String, Value> = items.get("sticker_kits").map(|s| s.kids.iter().filter_map(|(id, s)| Some((id.clone(), json!(s.str("sticker_material").filter(|m| !m.is_empty())?)))).collect()).unwrap_or_default();
    std::fs::create_dir_all(out)?;
    let n = kits.len();
    write_info(&out.join("index.json"), FORMAT, "version", version, &json!({ "kits": kits, "inputs": inputs.into_iter().collect::<Map<_, _>>(), "models": models, "charms": charms, "stickers": stickers, "types": types, "agents": agents }))?;
    tell(&trf!("{n} skins sorted", "스킨 {n}종 정리 완료"));
    Ok(())
}
