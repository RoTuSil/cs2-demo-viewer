//! Puts together what every demo needs: movements, the usual agents, all weapons, and how bodies fall.
use crate::convert::clips::{self, WEAPONS};
use crate::convert::looks::{Bin, attachments, bind, meshes, plain, skeleton, weapon_root};
use crate::convert::map::write_info;
use crate::convert::model::Model;
use crate::convert::pack::Pack;
use crate::files::{GameFiles, block};
use crate::kv3::{self, Kv};
use anyhow::{Context, Result};
use serde_json::{Map, Value, json};
use std::path::Path;

pub const FORMAT: u32 = 11;
const AGENTS: [(&str, &str); 2] = [("ct", "agents/models/ctm_sas/ctm_sas.vmdl"), ("t", "agents/models/tm_phoenix/tm_phoenix.vmdl")];

/// The parts a body falls with: shapes, masses and joint limits, from the physics of an agent's model.
fn ragdoll(files: &GameFiles, model: &str) -> Result<Value> {
    let b = files.read(&format!("{model}_c")).context("no agent")?; let d = kv3::parse(block(&b, b"PHYS").context("no PHYS")?)?;
    fn flat(k: &Kv, out: &mut Vec<f32>) { if let Kv::List(l) = k { for x in l { flat(x, out); } } else { out.push(k.f()); } }
    let numbers = |k: &Kv| { let mut v = vec![]; flat(k, &mut v); v };
    let frame = |k: &Kv| { let v = numbers(k); json!([v[0], v[1], v[2], v[4], v[5], v[6], v[7]]) };
    let parts: Vec<Value> = d["m_parts"].list().iter().enumerate().map(|(i, p)| {
        let s = &p["m_rnShape"]; let mut balls: Vec<[f32; 4]> = vec![];
        for x in s["m_spheres"].list() { let x = &x["m_Sphere"]; let c = numbers(&x["m_vCenter"]); balls.push([c[0], c[1], c[2], x["m_flRadius"].f()]); }
        for x in s["m_capsules"].list() { let x = &x["m_Capsule"]; let (c, r) = (numbers(&x["m_vCenter"]), x["m_flRadius"].f()); for k in [0.0, 0.5, 1.0] { balls.push([0, 1, 2, 3].map(|i| if i == 3 { r } else { c[i] + (c[i + 3] - c[i]) * k })); } }
        json!({ "bone": d["m_boneNames"][i].text(), "mass": p["m_flMass"].f(), "inertia": p["m_flInertiaScale"].f(), "damp": p["m_flAngularDamping"].f(), "balls": balls })
    }).collect();
    let joints: Vec<Value> = d["m_joints"].list().iter().map(|j| {
        let on = |k: &str| j[k].f() != 0.0; let t = &j["m_TwistLimit"];
        json!({ "a": j["m_nBody1"].i(), "b": j["m_nBody2"].i(), "fa": frame(&j["m_Frame1"]), "fb": frame(&j["m_Frame2"]), "hinge": j["m_nType"].i() == 3, "swing": if on("m_bEnableSwingLimit") { j["m_SwingLimit"]["m_flMax"].f() } else { 0.0 }, "twist": if on("m_bEnableTwistLimit") { [t["m_flMin"].f(), t["m_flMax"].f()] } else { [-3.2, 3.2] }, "friction": j["m_flFriction"].f() })
    }).collect();
    Ok(json!({ "parts": parts, "joints": joints }))
}

pub fn convert(files: &GameFiles, version: &str, out: &Path, tell: &dyn Fn(&str)) -> Result<()> {
    std::fs::create_dir_all(out)?;
    let _ = std::fs::remove_file(out.join("models.json"));
    tell(tr!("Reading animations", "동작을 읽는 중"));
    let mut bin = Bin::default();
    let world = clips::read(files, &clips::world_list(files), &mut bin)?;
    let view = clips::read(files, &clips::view_list(files), &mut bin)?;
    tell(&trf!("{} animations, {} of them first person. Reading agents and weapons", "동작 {}개, 1인칭 {}개. 에이전트와 무기를 읽는 중", world["animations"].as_object().map_or(0, Map::len), view["animations"].as_object().map_or(0, Map::len)));
    let mut pack = Pack::new(files);
    let mut put = |f: &str, slot: &'static str| Some(pack.add(f, slot, None, 1024)).filter(|i| *i >= 0).map(|i| json!(i));
    let mut agents = Map::new();
    for (team, name) in AGENTS {
        let m = Model::read(files, name, true)?; let mut bones = skeleton(&m); bind(&m, &mut bones);
        let first = |n: &str| n.to_lowercase().contains("firstperson");
        let body = meshes(files, &m, &bones, &|n, _| !first(n) && !n.contains("physics") && !n.contains("defusekit"), false, &mut put, &mut bin)?;
        let hands = meshes(files, &m, &bones, &|n, _| first(n), false, &mut put, &mut bin)?;
        agents.insert(team.into(), json!({ "bones": plain(&bones, true), "meshes": body, "view": hands }));
    }
    let mut weapons = Map::new();
    for (eq, name, hold, folder) in WEAPONS {
        let m = match Model::read(files, &format!("weapons/models/{name}.vmdl"), true) { Ok(m) => m, Err(e) => { tell(&trf!("Model missing: {name}: {e:#}", "모델 없음: {name}: {e:#}")); continue; } };
        let bones = skeleton(&m);
        // Many weapons come with two bodies: the current one, and the CS:GO one that older skins are painted for.
        let l = meshes(files, &m, &bones, &|n, mat| !n.contains("physics") && !n.contains("sticker") && !mat.contains("sticker"), true, &mut put, &mut bin)?;
        weapons.insert(eq.to_string(), json!({ "hold": hold, "clips": folder, "root": weapon_root(&bones), "bones": plain(&bones, false), "attach": attachments(&m, &bones), "meshes": l }));
    }
    std::fs::write(out.join("models.bin"), &bin.data)?;
    let (textures, bytes) = pack.write(&out.join("textures.bin"))?;
    let (n, size) = (weapons.len(), bin.data.len());
    let mut info = world;
    info["stride"] = json!(36); info["view"] = view; info["ragdoll"] = ragdoll(files, AGENTS[1].1)?; info["agents"] = Value::Object(agents); info["weapons"] = Value::Object(weapons); info["textures"] = json!(textures); info["missing"] = json!([]);
    write_info(&out.join("models.json"), FORMAT, "version", version, &info)?;
    tell(&trf!("{n} weapons, {:.0} MB, {:.0} MB of textures", "무기 {n}종, {:.0}MB, 텍스처 {:.0}MB", size as f64 / 1e6, bytes as f64 / 1e6));
    Ok(())
}
