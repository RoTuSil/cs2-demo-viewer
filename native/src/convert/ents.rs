//! Entities of a map: everything its author placed besides the walls.
use crate::files::{GameFiles, block};
use crate::kv3::{self, Kv};
use anyhow::{Context, Result};
use glam::{Mat4, Vec3, vec3};
use std::collections::HashMap;

pub struct Entity(HashMap<String, Kv>);
impl Entity {
    /// Everything it says, for checks.
    pub fn all(&self) -> Vec<String> { let mut l: Vec<String> = self.0.iter().map(|(k, v)| format!("{k}={}", match v { Kv::Text(t) => t.clone(), Kv::List(l) => l.iter().map(|x| x.number().map_or(x.text().to_string(), |n| format!("{n:.0}"))).collect::<Vec<_>>().join(" "), Kv::Bool(b) => b.to_string(), v => v.number().map_or("?".into(), |n| n.to_string()) })).collect(); l.sort(); l }
    /// A value by name, whatever the case of its letters.
    pub fn get(&self, k: &str) -> &Kv { static NONE: Kv = Kv::Null; self.0.get(&k.to_lowercase()).unwrap_or(&NONE) }
    pub fn text(&self, k: &str) -> String { match self.get(k) { Kv::Text(t) => t.clone(), Kv::Bool(b) => b.to_string(), v => v.number().map_or(String::new(), |n| n.to_string()) } }
    pub fn class(&self) -> &str { self.get("classname").text() }
    /// Numbers come as such, or written out.
    pub fn num(&self, k: &str) -> Option<f64> { match self.get(k) { Kv::Text(t) => t.trim().parse().ok(), v => v.number() } }
    pub fn vec(&self, k: &str) -> Option<Vec<f32>> { match self.get(k) { Kv::Text(t) => { let l: Vec<f32> = t.split_whitespace().filter_map(|x| x.parse().ok()).collect(); (!l.is_empty()).then_some(l) } Kv::List(l) => Some(l.iter().map(Kv::f).collect()), _ => None } }
    pub fn yes(&self, k: &str) -> bool { match self.get(k) { Kv::Text(t) => t == "true" || t == "1", v => v.f() != 0.0 } }
    pub fn v3(&self, k: &str, d: Vec3) -> Vec3 { self.vec(k).filter(|v| v.len() > 2).map_or(d, |v| vec3(v[0], v[1], v[2])) }
    /// Where it stands, in the game's axes.
    pub fn place(&self) -> Mat4 { let a = self.v3("angles", Vec3::ZERO); Mat4::from_translation(self.v3("origin", Vec3::ZERO)) * Mat4::from_rotation_z(a.y.to_radians()) * Mat4::from_rotation_y(a.x.to_radians()) * Mat4::from_rotation_x(a.z.to_radians()) * Mat4::from_scale(self.v3("scales", Vec3::ONE)) }
}

pub fn entities(files: &GameFiles, lump: &str) -> Result<Vec<Entity>> {
    let b = files.read(&format!("{lump}_c")).with_context(|| format!("no entities: {lump}"))?;
    let d = kv3::parse(block(&b, b"DATA").context("no DATA")?)?;
    let mut out = vec![];
    for e in d["m_entityKeyValues"].list() {
        if let Kv::Map(m) = &e["keyValues3Data"]["values"] { out.push(Entity(m.iter().map(|(k, v)| (k.to_lowercase(), v.clone())).collect())); }
    }
    for c in d["m_childLumps"].list() { if let Ok(l) = entities(files, c.text()) { out.extend(l); } }
    Ok(out)
}
