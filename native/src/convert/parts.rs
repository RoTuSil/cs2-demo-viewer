//! What belongs to a map besides its picture: solid shapes, floors, the light for things that move, and the look its author gave it.
use crate::convert::ents::Entity;
use crate::convert::map::{Report, packages, world, write_info};
use crate::convert::matl::{Material, tidy};
use crate::files::{GameFiles, Texture, block};
use crate::kv3::{self, Kv};
use crate::world::UNIT;
use anyhow::{Context, Result, ensure};
use glam::{Vec3, vec3};
use serde_json::{Value, json};
use std::collections::HashMap;
use std::path::Path;

fn bytes<T: Copy>(v: &[T]) -> &[u8] { unsafe { std::slice::from_raw_parts(v.as_ptr() as *const u8, std::mem::size_of_val(v)) } }
fn swap(v: Vec3) -> Vec3 { vec3(v.y, v.z, v.x) * UNIT }

/// The number the game gives a word.
pub fn token(s: &str) -> u32 {
    const M: u32 = 0x5bd1e995;
    let s = s.to_lowercase(); let mut b = s.as_bytes(); let mut h = 0x31415926 ^ b.len() as u32;
    while b.len() >= 4 { let k = u32::from_le_bytes(b[..4].try_into().unwrap()).wrapping_mul(M); h = h.wrapping_mul(M) ^ (k ^ k >> 24).wrapping_mul(M); b = &b[4..]; }
    if !b.is_empty() { for (i, c) in b.iter().enumerate() { h ^= (*c as u32) << (8 * i); } h = h.wrapping_mul(M); }
    h = (h ^ h >> 13).wrapping_mul(M); h ^ h >> 15
}

/// Names of all physical surfaces by their number.
fn surfaces(files: &GameFiles) -> HashMap<u32, String> {
    let mut out = HashMap::new();
    for f in files.names().filter(|n| n.starts_with("surfaceproperties/") && n.ends_with(".vsurf_c")) {
        let Some(d) = files.read(f).and_then(|b| kv3::parse(block(&b, b"DATA")?).ok()) else { continue };
        for s in d["SurfacePropertiesList"].list() { let n = s["surfacePropertyName"].text().to_lowercase(); out.insert(token(&n), n); }
    }
    out
}

/// Corners of the triangles of a hull: every side is a ring of edges.
fn hull(h: &Kv) -> Vec<[Vec3; 3]> {
    let v = points(&h["m_VertexPositions"]); let v = if v.is_empty() { points(&h["m_Vertices"]) } else { v };
    let (edges, faces) = (raw(&h["m_Edges"]), raw(&h["m_Faces"])); let mut out = vec![];
    for f in faces {
        let first = f as usize; let (mut ring, mut e) = (vec![], first);
        loop { let Some(x) = edges.get(e * 4..e * 4 + 4) else { break }; ring.push(x[2] as usize); e = x[0] as usize; if e == first || ring.len() > 255 { break; } }
        for i in 2..ring.len() { if let (Some(a), Some(b), Some(c)) = (v.get(ring[0]), v.get(ring[i - 1]), v.get(ring[i])) { out.push([*a, *b, *c]); } }
    }
    out
}
fn raw(k: &Kv) -> Vec<u8> { match k { Kv::Blob(b) => b.clone(), Kv::List(l) => l.iter().map(|x| x.i() as u8).collect(), _ => vec![] } }
fn points(k: &Kv) -> Vec<Vec3> { match k { Kv::Blob(b) => b.chunks_exact(12).map(|c| Vec3::from_array([0, 4, 8].map(|i| f32::from_le_bytes(c[i..i + 4].try_into().unwrap())))).collect(), Kv::List(l) => l.iter().map(|p| { let f = p.floats(); if f.len() > 2 { vec3(f[0], f[1], f[2]) } else { Vec3::ZERO } }).collect(), _ => vec![] } }

pub const COLLIDE: u32 = 4;
/// Takes out the solid shape of a map: what bodies and dropped things come to rest on, and what bullets hit.
pub fn collision(files: &GameFiles, stamp: &str, name: &str, out: &Path) -> Result<usize> {
    let b = files.read(&format!("maps/{name}/world_physics.vmdl_c")).context("no physics")?;
    let p = kv3::parse(block(&b, b"PHYS").context("no PHYS")?)?;
    let known = surfaces(files);
    let table: Vec<String> = p["m_surfacePropertyHashes"].list().iter().map(|h| known.get(&(h.i() as u32)).cloned().unwrap_or_else(|| "default".into())).collect();
    let (mut names, mut tri, mut kinds) = (Vec::<String>::new(), Vec::<f32>::new(), Vec::<u8>::new());
    // Walls that only stop players or grenades are invisible and do not hold anything else.
    let groups: Vec<Option<String>> = p["m_collisionAttributes"].list().iter().map(|a| { let l: Vec<String> = a["m_InteractAsStrings"].list().iter().map(|s| s.text().to_lowercase()).collect(); (!l.iter().any(|s| ["clip", "sky", "trigger", "ladder"].iter().any(|w| s.contains(w)))).then(|| l.join("_")) }).collect();
    let mut add = |t: [Vec3; 3], group: &str, surface: usize| {
        let t = t.map(swap);
        // Bumps smaller than a hand make no difference to a falling body, but some maps have millions of them.
        if (t[1] - t[0]).cross(t[2] - t[0]).length() < 0.004 { return; }
        let s = table.get(surface).map_or("default", |s| s);
        if group.is_empty() && ["clip", "sky", "trigger", "ladder"].iter().any(|w| s.contains(w)) { return; }
        let n = if group.is_empty() { s.to_string() } else { format!("{group}_{s}") };
        let id = names.iter().position(|x| *x == n).unwrap_or_else(|| { names.push(n); names.len() - 1 });
        for v in t { tri.extend(v.to_array()); } kinds.push(id as u8);
    };
    for part in p["m_parts"].list() {
        let s = &part["m_rnShape"];
        for h in s["m_hulls"].list() { let Some(g) = groups.get(h["m_nCollisionAttributeIndex"].i() as usize).cloned().flatten() else { continue }; for t in hull(&h["m_Hull"]) { add(t, &g, h["m_nSurfacePropertyIndex"].i() as usize); } }
        for m in s["m_meshes"].list() {
            let Some(g) = groups.get(m["m_nCollisionAttributeIndex"].i() as usize).cloned().flatten() else { continue };
            let (d, usual) = (&m["m_Mesh"], m["m_nSurfacePropertyIndex"].i() as usize); let (v, of) = (points(&d["m_Vertices"]), raw(&d["m_Materials"]));
            let index: Vec<usize> = match &d["m_Triangles"] { Kv::Blob(b) => b.chunks_exact(4).map(|c| u32::from_le_bytes(c.try_into().unwrap()) as usize).collect(), Kv::List(l) => l.iter().flat_map(|t| { let x = &t["m_nIndex"]; if x.some() { x.list().iter().map(|i| i.i() as usize).collect::<Vec<_>>() } else { t.list().iter().map(|i| i.i() as usize).collect() } }).collect(), _ => vec![] };
            // Every triangle has a surface of its own.
            for (k, t) in index.chunks_exact(3).enumerate() { if t.iter().all(|i| *i < v.len()) { add([v[t[0]], v[t[1]], v[t[2]]], &g, of.get(k).map_or(usual, |s| *s as usize)); } }
        }
    }
    ensure!(!kinds.is_empty(), "nothing solid");
    let (lo, hi) = tri.chunks_exact(3).fold((Vec3::MAX, Vec3::MIN), |(a, b), v| { let v = Vec3::from_slice(v); (a.min(v), b.max(v)) });
    std::fs::write(out.join("collide.bin"), [bytes(&tri), &kinds[..]].concat())?;
    write_info(&out.join("collide.json"), COLLIDE, "map", stamp, &json!({ "triangles": kinds.len(), "names": names, "lo": lo.to_array(), "hi": hi.to_array() }))?;
    Ok(kinds.len())
}

/// What only stops those who play: ladders, and walls that nobody sees. And where the game lets them begin.
pub const MOVES: u32 = 1;
pub fn moves(files: &GameFiles, ents: &[Entity], stamp: &str, out: &Path) -> Result<(usize, usize)> {
    let name = out.file_name().and_then(|n| n.to_str()).context("no name")?.to_string();
    let b = files.read(&format!("maps/{name}/world_physics.vmdl_c")).context("no physics")?; let p = kv3::parse(block(&b, b"PHYS").context("no PHYS")?)?; let known = surfaces(files);
    let table: Vec<String> = p["m_surfacePropertyHashes"].list().iter().map(|h| known.get(&(h.i() as u32)).cloned().unwrap_or_default()).collect();
    let words = |a: &Kv, k: &str| -> Vec<String> { a[k].list().iter().map(|s| s.text().to_lowercase()).collect() };
    let groups: Vec<(Vec<String>, Vec<String>)> = p["m_collisionAttributes"].list().iter().map(|a| { let l = words(a, "m_InteractAsStrings"); (l, words(a, "m_InteractExcludeStrings")) }).collect();
    if std::env::var_os("GROUPS").is_some() { for (i, g) in groups.iter().enumerate() { println!("{i}: {:?} but not {:?}", g.0, g.1); } println!("{table:?}"); }
    // One kind for each triangle: 0 a ladder, 1 stops players, 2 stops grenades, 3 stops both, 4 stops grenades but no bullets, 5 is there for all but players.
    let of = |g: i64, s: i64| -> Option<u8> {
        let (l, not) = groups.get(g as usize)?; let has = |w: &str| l.iter().any(|x| x == w); let s = table.get(s as usize).map_or("", |s| s); if l.iter().any(|x| x.contains("ladder")) { return Some(0); }
        match (has("playerclip"), has("csgo_grenadeclip")) { (true, true) => return Some(3), (true, false) => return Some(1), (false, true) => return Some(2), _ => {} }
        if l.iter().any(|x| x.contains("sky") || x.contains("trigger")) || s.contains("water") { None } else if has("passbullets") { (!not.iter().any(|x| x == "csgo_thrown_grenade")).then_some(4) } else if not.iter().any(|x| x == "player") { Some(5) } else { None }
    };
    let (mut tri, mut kinds) = (Vec::<f32>::new(), Vec::<u8>::new()); let mut add = |t: [Vec3; 3], k: u8| { for v in t.map(swap) { tri.extend(v.to_array()); } kinds.push(k); };
    for part in p["m_parts"].list() { let s = &part["m_rnShape"];
        for h in s["m_hulls"].list() { if let Some(k) = of(h["m_nCollisionAttributeIndex"].i(), h["m_nSurfacePropertyIndex"].i()) { for t in hull(&h["m_Hull"]) { add(t, k); } } }
        for m in s["m_meshes"].list() { let Some(k) = of(m["m_nCollisionAttributeIndex"].i(), m["m_nSurfacePropertyIndex"].i()) else { continue }; let d = &m["m_Mesh"]; let v = points(&d["m_Vertices"]);
            let index: Vec<usize> = match &d["m_Triangles"] { Kv::Blob(b) => b.chunks_exact(4).map(|c| u32::from_le_bytes(c.try_into().unwrap()) as usize).collect(), Kv::List(l) => l.iter().flat_map(|t| { let x = &t["m_nIndex"]; if x.some() { x.list().iter().map(|i| i.i() as usize).collect::<Vec<_>>() } else { t.list().iter().map(|i| i.i() as usize).collect() } }).collect(), _ => vec![] };
            for t in index.chunks_exact(3) { if t.iter().all(|i| *i < v.len()) { add([v[t[0]], v[t[1]], v[t[2]]], k); } } } }
    let mut starts: Vec<Value> = vec![]; for e in ents { let team = match e.class() { "info_player_terrorist" => 2, "info_player_counterterrorist" => 3, _ => continue }; if e.text("enabled") == "false" { continue; } let (o, a) = (e.vec("origin").unwrap_or_default(), e.vec("angles").unwrap_or_default()); if o.len() == 3 { starts.push(json!({ "team": team, "at": o, "yaw": a.get(1).copied().unwrap_or(0.0), "last": e.num("priority").unwrap_or(0.0) })); } }
    let n = kinds.len(); let ladders = kinds.iter().filter(|k| **k == 0).count(); std::fs::write(out.join("moves.bin"), [bytes(&tri), &kinds[..]].concat())?;
    write_info(&out.join("moves.json"), MOVES, "map", stamp, &json!({ "triangles": n, "ladders": ladders, "starts": starts }))?; Ok((n, ladders))
}
/// Makes that for a map which was converted before there was any.
pub fn moves_of(name: &str, out: &Path) -> Result<(usize, usize)> {
    let game = crate::files::find_game()?; let files = GameFiles::open(&game, &crate::convert::map::packages(&game, name))?; let version = crate::files::game_version(&game);
    let (_, _, ents) = world(&files, name)?; std::fs::create_dir_all(out)?; moves(&files, &ents, &format!("{}.{version}", crate::convert::map::FORMAT), out)
}

pub const GROUND: u32 = 1;
/// Works out what players walk on: a grid over the map with the height and the kind of every floor.
pub fn ground(r: &Report, stamp: &str, out: &Path) -> Result<usize> {
    const CELL: f64 = 0.4; // metres
    let (info, mut names) = (&r.info, vec!["default".to_string()]);
    // Decals lie on a floor and do not change how it sounds.
    let kind: Vec<Option<u8>> = info["materials"].as_array().context("materials")?.iter().zip(&r.surfaces).map(|(m, s)| { if m.get("overlay").is_some() || !matches!(m["blend"].as_str(), Some("opaque" | "mask")) { return None; } let s = s.clone().unwrap_or_else(|| "default".into()); Some(names.iter().position(|n| *n == s).unwrap_or_else(|| { names.push(s); names.len() - 1 }) as u8) }).collect();
    let b: Vec<f64> = info["bounds"].as_array().into_iter().flatten().map(|x| x.as_f64().unwrap_or(0.0)).collect();
    let (x0, z0) = (b[0], b[2]); let (w, h) = (((b[3] - x0) / CELL).ceil() as usize, ((b[5] - z0) / CELL).ceil() as usize);
    let file = std::fs::read(out.join("geometry.bin"))?;
    let n = |v: &Value| v.as_u64().unwrap_or(0) as usize;
    let mut ranges: Vec<[usize; 3]> = info["ranges"].as_array().into_iter().flatten().map(|r| [n(&r[0]), n(&r[1]), n(&r[2])]).collect(); ranges.sort_by_key(|r| r[1]);
    let parts: Vec<([usize; 3], [usize; 3], usize)> = { let mut at = 0; info["parts"].as_array().into_iter().flatten().map(|p| { let g = |k: &str| [0, 1, 2].map(|i| n(&p[k][i])); let r = (g("v"), g("i"), at); at += r.1[2]; r }).collect() };
    use rayon::prelude::*;
    // Floors of every part on their own, then joined.
    let found: Vec<HashMap<u32, Vec<(f32, u8)>>> = parts.par_iter().map(|(v, i, base)| -> Result<_> {
        let vs = meshopt::decode_vertex_buffer::<[u32; 12]>(&file[v[0]..v[0] + v[1]], v[2])?; let ix = meshopt::decode_index_buffer::<u32>(&file[i[0]..i[0] + i[1]], i[2])?;
        let at = |k: u32| { let v = &vs[k as usize]; [0, 1, 2].map(|c| f32::from_bits(v[c]) as f64) };
        let mut cells = HashMap::<u32, Vec<(f32, u8)>>::new();
        for r in ranges.iter().filter(|r| r[1] >= *base && r[1] < base + i[2]) {
            let Some(k) = kind[r[0]] else { continue };
            for t in ix[r[1] - base..r[1] - base + r[2]].chunks_exact(3) {
                let ([ax, ay, az], [bx, by, bz], [cx, cy, cz]) = (at(t[0]), at(t[1]), at(t[2]));
                let (nx, ny, nz) = ((by - ay) * (cz - az) - (bz - az) * (cy - ay), (bz - az) * (cx - ax) - (bx - ax) * (cz - az), (bx - ax) * (cy - ay) - (by - ay) * (cx - ax));
                if ny < 0.6 * (nx * nx + ny * ny + nz * nz).sqrt() || ny < 1e-6 { continue; } // too steep to stand on, or facing down
                let span = |a: f64, b: f64, c: f64, o: f64, n: usize| (((a.min(b).min(c) - o) / CELL - 0.5).ceil().max(0.0) as usize, (((a.max(b).max(c) - o) / CELL - 0.5).floor()).min(n as f64 - 1.0));
                let ((i0, i1), (j0, j1), d) = (span(ax, bx, cx, x0, w), span(az, bz, cz, z0, h), (bz - cz) * (ax - cx) + (cx - bx) * (az - cz));
                if i1 < 0.0 || j1 < 0.0 { continue; }
                for j in j0..=j1 as usize { for i in i0..=i1 as usize {
                    let (x, z) = (x0 + (i as f64 + 0.5) * CELL, z0 + (j as f64 + 0.5) * CELL);
                    let (u, q) = (((bz - cz) * (x - cx) + (cx - bx) * (z - cz)) / d, ((cz - az) * (x - cx) + (ax - cx) * (z - cz)) / d);
                    if u < 0.0 || q < 0.0 || u + q > 1.0 { continue; }
                    join(cells.entry((j * w + i) as u32).or_default(), (u * ay + q * by + (1.0 - u - q) * cy) as f32, k);
                } }
            }
        }
        Ok(cells)
    }).collect::<Result<_>>()?;
    let mut cells = HashMap::<u32, Vec<(f32, u8)>>::new();
    for f in found { for (c, l) in f { let to = cells.entry(c).or_default(); for (y, k) in l { join(to, y, k); } } }
    let (mut first, mut height, mut sort) = (vec![0u32; w * h + 1], Vec::<i16>::new(), Vec::<u8>::new());
    for c in 0..w * h { first[c] = sort.len() as u32; if let Some(l) = cells.get_mut(&(c as u32)) { l.sort_by(|a, b| a.0.total_cmp(&b.0)); for (y, k) in l { height.push((*y * 100.0).round() as i16); sort.push(*k); } } }
    first[w * h] = sort.len() as u32;
    if height.len() & 1 != 0 { height.push(0); }
    std::fs::write(out.join("ground.bin"), [bytes(&first), bytes(&height), &sort[..]].concat())?;
    write_info(&out.join("ground.json"), GROUND, "map", stamp, &json!({ "cell": CELL, "x": x0, "z": z0, "w": w, "h": h, "floors": sort.len(), "surfaces": names }))?;
    Ok(names.len())
}
/// Floors closer than a hand are one; the upper one counts.
fn join(l: &mut Vec<(f32, u8)>, y: f32, k: u8) { match l.iter_mut().find(|e| (e.0 - y).abs() < 0.12) { Some(e) => if y > e.0 { *e = (y, k); }, None => l.push((y, k)) } }

pub const PROBES: u32 = 3;
/// Takes out the light the game baked for things that move: a grid over the map with a colour for each of six directions,
/// and what every part of the map looks like in a reflection.
pub fn probes(files: &GameFiles, ents: &[Entity], stamp: &str, name: &str, out: &Path) -> Result<usize> {
    let v = |e: &Entity, k: &str| e.v3(k, Vec3::ZERO).to_array().map(|x| tidy(x as f64));
    let three = |e: &Entity, k: &str| ["x", "y", "z"].map(|a| e.num(&format!("{k}_{a}")).unwrap_or(0.0));
    let volumes: Vec<Value> = ents.iter().filter(|e| matches!(e.class(), "env_combined_light_probe_volume" | "env_light_probe_volume")).map(|e| json!({ "origin": v(e, "origin"), "angles": v(e, "angles"), "mins": v(e, "box_mins"), "maxs": v(e, "box_maxs"), "size": three(e, "light_probe_size"), "at": three(e, "light_probe_atlas"), "level": e.num("indoor_outdoor_level").unwrap_or(0.0), "cube": e.num("array_index").unwrap_or(0.0) })).collect();
    // Every volume has its own block of the atlas; blocks that overlap mean the numbers were misread.
    let n = |v: &Value, i: usize| v[i].as_f64().unwrap_or(0.0);
    let clash = volumes.iter().enumerate().any(|(i, a)| volumes[i + 1..].iter().any(|b| (0..3).all(|k| n(&a["at"], k) < n(&b["at"], k) + n(&b["size"], k) && n(&b["at"], k) < n(&a["at"], k) + n(&a["size"], k))));
    ensure!(!clash, tr!("The zones of light for characters overlap", "캐릭터 조명 구역이 서로 겹칩니다"));
    let file = files.read(&format!("maps/{name}/lightmaps/env_light_probe_volume_atlas.vtex_c"));
    let t = file.as_ref().and_then(|b| Texture::read(b).ok()).filter(|t| t.format == "bc6h" && !volumes.is_empty());
    let meta = out.join("probes.json");
    let Some(t) = t else { write_info(&meta, PROBES, "map", stamp, &json!({ "volumes": [] }))?; return Ok(0) };
    std::fs::write(out.join("probes.bin"), t.mip(0)?)?;
    let seen = files.read(&format!("maps/{name}/cubemaps/env_cubemap_array.vtex_c"));
    let mut cubes = Value::Null;
    if let Some(c) = seen.as_ref().and_then(|b| Texture::read(b).ok()).filter(|c| c.format == "bc6h" && c.cube) {
        let mips = (0..c.mips).map(|i| c.mip(i)).collect::<Result<Vec<_>>>()?;
        std::fs::write(out.join("cubes.bin"), mips.concat())?;
        cubes = json!({ "size": c.width, "count": c.depth.max(1), "mips": mips.iter().map(|m| m.len()).collect::<Vec<_>>() });
    }
    write_info(&meta, PROBES, "map", stamp, &json!({ "width": t.width, "height": t.height, "depth": t.depth.max(1) * if t.cube { 6 } else { 1 }, "cubes": cubes, "volumes": volumes }))?;
    Ok(volumes.len())
}

pub const MOOD: u32 = 4;
/// The look a map's author gave it: tone curve, colour table, bloom, exposure limits and fog.
pub fn mood(files: &GameFiles, ents: &[Entity], stamp: &str, out: &Path) -> Result<String> {
    let all = |c: &str| ents.iter().filter(|e| e.class() == c && !e.yes("StartDisabled")).collect::<Vec<_>>();
    let volumes = all("post_processing_volume"); let v = volumes.iter().find(|p| p.yes("master")).or(volumes.first()).copied();
    let (tone, cube, grad) = (all("env_tonemap_controller").first().copied(), all("env_cubemap_fog").first().copied(), all("env_gradient_fog").first().copied());
    let num = |e: Option<&Entity>, k: &str, d: f64| e.and_then(|e| e.num(k)).map_or(d, tidy);
    // A map without a sky of its own shows the one of its surroundings.
    let mut far = vec![];
    if all("env_sky").is_empty() { for r in ents.iter().filter(|e| e.class() == "skybox_reference") {
        let inner = r.text("targetMapName"); let inner = inner.trim_start_matches("maps/").trim_end_matches(".vmap"); let list = packages(&files.game, inner);
        if let Some(l) = (!list.is_empty()).then(|| GameFiles::open(&files.game, &list).and_then(|f| Ok(world(&f, inner)?.2)).ok()).flatten() { far = l; break; }
    } }
    let skies = |l: &'_ [Entity]| -> Option<usize> { l.iter().position(|e| e.class() == "env_sky" && !e.yes("StartDisabled")).or(l.iter().position(|e| e.class() == "env_sky")) };
    let sky = all("env_sky").first().copied().or_else(|| skies(&far).map(|i| &far[i])).or_else(|| skies(ents).map(|i| &ents[i]));
    let some = |a: f64, b: f64| if a != 0.0 { a } else if b != 0.0 { b } else { 1.0 };
    let colour = |e: &Entity, k: &str| e.vec(k).filter(|c| c.len() > 2).map_or(json!([255, 255, 255]), |c| json!([c[0], c[1], c[2]]));
    let mut o = json!({ "volumes": volumes.len(), "exposure": [some(num(tone, "minexposure", 0.0), num(v, "minexposure", 1.0)), some(num(tone, "maxexposure", 0.0), num(v, "maxexposure", 1.0)), num(v, "exposurespeedup", 1.0), num(v, "exposurespeeddown", 1.0)],
        "sky": { "turn": sky.map_or(0.0, |s| tidy(s.v3("angles", Vec3::ZERO).y as f64)), "scale": num(sky, "brightnessscale", 1.0), "tint": sky.map_or(json!([255, 255, 255]), |s| colour(s, "tint_color")) } });
    if let Some(m) = sky.and_then(|s| Material::read(files, s.text("skyname").trim_end_matches("_c"))) { o["sky"]["bias"] = json!(m.float("g_flBrightnessExposureBias").unwrap_or(0.0) + m.float("g_flRenderOnlyExposureBias").unwrap_or(0.0)); }
    if let Some(c) = cube { let n = |k: &str, d: f64| num(Some(c), k, d); o["cube"] = json!({ "from": n("cubemapfogstartdistance", 0.0), "to": n("cubemapfogenddistance", 1.0), "falloff": n("cubemapfogfalloffexponent", 1.0), "low": n("cubemapfogheightstart", 0.0), "high": n("cubemapfogheightend", 0.0), "rise": if c.yes("cubemapheightfog") { n("cubemapfogheightexponent", 1.0) } else { 0.0 }, "lod": n("cubemapfoglodbiase", n("cubemapfoglodbias", 1.0)), "most": n("cubemapfogmaxopacity", 1.0) }); }
    if let Some(g) = grad { let n = |k: &str, d: f64| num(Some(g), k, d); o["gradient"] = json!({ "from": n("fogstart", 0.0), "to": n("fogend", 1.0), "falloff": n("fogfalloffexponent", 1.0), "low": n("fogstartheight", 0.0), "high": n("fogendheight", 0.0), "rise": if g.yes("heightfog") { n("fogverticalexponent", 1.0) } else { 0.0 }, "strength": n("fogstrength", 1.0), "most": n("fogmaxopacity", 1.0), "color": colour(g, "fogcolor") }); }
    let post = v.map_or(String::new(), |v| v.text("postprocessing"));
    if let Some(d) = files.read(&format!("{post}_c")).and_then(|b| kv3::parse(block(&b, b"DATA")?).ok()) {
        let f = |k: &Kv| k.number().map(tidy); let l = |k: &Kv| k.list().iter().map(|x| if x.list().is_empty() { json!(f(x)) } else { json!(x.list().iter().map(f).collect::<Vec<_>>()) }).collect::<Vec<_>>();
        let (t, b) = (&d["m_toneMapParams"], &d["m_bloomParams"]);
        if d["m_bHasTonemapParams"].f() != 0.0 { o["tone"] = json!({ "bias": f(&t["m_flExposureBias"]), "a": f(&t["m_flShoulderStrength"]), "b": f(&t["m_flLinearStrength"]), "c": f(&t["m_flLinearAngle"]), "d": f(&t["m_flToeStrength"]), "e": f(&t["m_flToeNum"]), "f": f(&t["m_flToeDenom"]), "white": f(&t["m_flWhitePoint"]) }); }
        if d["m_bHasBloomParams"].f() != 0.0 { o["bloom"] = json!({ "add": f(&b["m_flBloomStrength"]), "screen": f(&b["m_flScreenBloomStrength"]), "blur": f(&b["m_flBlurBloomStrength"]), "from": f(&b["m_flBloomThreshold"]), "width": f(&b["m_flBloomThresholdWidth"]), "weights": l(&b["m_flBlurWeight"]), "tints": l(&b["m_vBlurTint"]) }); }
        let (n, table) = (d["m_nColorCorrectionVolumeDim"].i() as usize, d["m_colorCorrectionVolumeData"].blob());
        if n > 0 && table.len() == n * n * n * 4 { std::fs::write(out.join("mood.bin"), table)?; o["table"] = json!(n); }
        o["post"] = json!(post);
    }
    write_info(&out.join("mood.json"), MOOD, "map", stamp, &o)?;
    Ok(post)
}
