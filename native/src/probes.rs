//! The light around a moving object, from the grid the game baked for it, and the baked reflections of every part of a map.
use crate::gfx::{self, Wrap};
use crate::steps;
use crate::world::{UNIT, list};
use anyhow::{Context, Result, ensure};
use glam::{Mat4, Vec3, Vec4, vec3};
use serde_json::Value;
use std::path::Path;

const WIDTH: usize = 6; // texels per volume in the table: three rows of the matrix, size, place in the atlas, middle and number of its reflection

pub struct Probes { volumes: Vec<Mat4>, pub light: u32, pub table: u32, pub place: u32, pub cubes: u32, pub size: [f32; 4], pub cube_size: [f32; 2], pub origin: [f32; 4] }

fn table(data: &[f32], rows: i32) -> u32 {
    let id = gfx::create(gl::TEXTURE_2D);
    unsafe { gl::TextureStorage2D(id, 1, gl::RGBA32F, WIDTH as i32, rows); gl::TextureSubImage2D(id, 0, 0, 0, WIDTH as i32, rows, gl::RGBA, gl::FLOAT, data.as_ptr() as *const _); }
    gfx::reading(id, false, false, Wrap::Clamp, 0.0);
    id
}

impl Probes {
    pub fn none() -> Probes {
        let one = || gfx::layered(gl::COMPRESSED_RGB_BPTC_UNSIGNED_FLOAT, 4, 4, 1, &[&[0; 16]]);
        Probes { volumes: vec![], light: one(), table: table(&[0.0; WIDTH * 4], 1), place: gfx::volume(gl::R8, gl::RED, [1; 3], &[255], false), cubes: one(), size: [1.0, 1.0, 1.0, 0.0], cube_size: [0.0; 2], origin: [0.0, 0.0, 0.0, 1.0] }
    }

    pub fn load(dir: &Path) -> Result<Probes> {
        let from = dir.to_path_buf();
        let (info, light, cubes) = steps::away(move || -> Result<_> { Ok((serde_json::from_slice::<Value>(&std::fs::read(from.join("probes.json"))?)?, std::fs::read(from.join("probes.bin"))?, std::fs::read(from.join("cubes.bin")).ok())) })?;
        let n = |v: &Value| v.as_i64().unwrap_or(0) as i32;
        let (w, h, depth) = (n(&info["width"]), n(&info["height"]), n(&info["depth"]));
        let mut all: Vec<&Value> = info["volumes"].as_array().into_iter().flatten().collect();
        ensure!(!all.is_empty(), "this map has none");
        let light = gfx::layered(gl::COMPRESSED_RGB_BPTC_UNSIGNED_FLOAT, w, h, depth, &[&light]);
        let v3 = |v: &Value| { let l = list(Some(v)); vec3(l[0], l[1], l[2]) };
        // Rooms inside larger volumes come first: the more specific light wins.
        let room = |v: &Value| { let d = v3(&v["maxs"]) - v3(&v["mins"]); d.x * d.y * d.z };
        all.sort_by(|a, b| b["level"].as_f64().unwrap_or(0.0).total_cmp(&a["level"].as_f64().unwrap_or(0.0)).then(room(a).total_cmp(&room(b))));
        // World metres (Y up) to the volume's own 0..1 box.
        let swap = Mat4::from_cols(Vec4::new(0.0, 1.0, 0.0, 0.0) / UNIT, Vec4::new(0.0, 0.0, 1.0, 0.0) / UNIT, Vec4::new(1.0, 0.0, 0.0, 0.0) / UNIT, Vec4::W);
        let (mut volumes, mut data) = (vec![], vec![0f32; WIDTH * 4 * all.len()]);
        for (i, v) in all.iter().enumerate() {
            let (a, o, lo, hi) = (v3(&v["angles"]), v3(&v["origin"]), v3(&v["mins"]), v3(&v["maxs"]));
            let turn = Mat4::from_rotation_z(a.y.to_radians()) * Mat4::from_rotation_y(a.x.to_radians()) * Mat4::from_rotation_x(a.z.to_radians());
            let m = Mat4::from_scale(1.0 / (hi - lo)) * Mat4::from_translation(-lo) * (Mat4::from_translation(o) * turn).inverse() * swap;
            let row = &mut data[i * WIDTH * 4..];
            for r in 0..3 { row[r * 4..r * 4 + 4].copy_from_slice(&m.row(r).to_array()); }
            let (s, at) = (v3(&v["size"]), v3(&v["at"]));
            row[12..24].copy_from_slice(&[s.x, s.y, s.z, 0.0, at.x, at.y, at.z, 0.0, o.y * UNIT, o.z * UNIT, o.x * UNIT, v["cube"].as_f64().unwrap_or(0.0) as f32]);
            volumes.push(m);
        }
        let mut p = Probes { light, table: table(&data, all.len() as i32), size: [w as f32, h as f32, depth as f32 / 6.0, 1.0], volumes, ..Probes::none() };
        p.find_places();
        let c = &info["cubes"];
        if c.is_object() {
            let (size, count, bytes) = (n(&c["size"]), n(&c["count"]), cubes.context("cubes.bin")?);
            let mut at = 0;
            let levels: Vec<&[u8]> = c["mips"].as_array().into_iter().flatten().map(|b| { let k = b.as_u64().unwrap_or(0) as usize; at += k; &bytes[at - k..at] }).collect();
            p.cubes = gfx::layered(gl::COMPRESSED_RGB_BPTC_UNSIGNED_FLOAT, size, size, count * 6, &levels);
            p.cube_size = [size as f32, levels.len() as f32];
        }
        Ok(p)
    }

    /// A coarse picture of the map in space that says which volume every spot belongs to, for things that do not move.
    fn find_places(&mut self) {
        let volumes = self.volumes.clone();
        let (n, out, origin) = steps::away(move || Probes::places(&volumes));
        gfx::drop_textures(&[self.place]);
        self.place = gfx::volume(gl::R8, gl::RED, n, &out, false);
        self.origin = origin;
    }
    fn places(volumes: &[Mat4]) -> ([i32; 3], Vec<u8>, [f32; 4]) {
        let boxes: Vec<(Vec3, Vec3)> = volumes.iter().map(|m| {
            let back = m.inverse();
            (0..8).map(|i| back.transform_point3(vec3((i & 1) as f32, (i >> 1 & 1) as f32, (i >> 2) as f32))).fold((Vec3::MAX, Vec3::MIN), |(a, b), p| (a.min(p), b.max(p)))
        }).collect();
        let (lo, hi) = boxes.iter().fold((Vec3::MAX, Vec3::MIN), |(a, b), x| (a.min(x.0), b.max(x.1)));
        let s = hi - lo;
        let cell = (24.0 * UNIT).max((s.x * s.y * s.z / 9e6).cbrt());
        let n = (s / cell).ceil().max(Vec3::ONE).as_ivec3();
        let (w, h, d) = (n.x as usize, n.y as usize, n.z as usize);
        let mut out = vec![255u8; w * h * d];
        for (i, (m, b)) in volumes.iter().zip(&boxes).enumerate().rev() { // the most specific one last
            let from = ((b.0 - lo) / cell).round().max(Vec3::ZERO).as_ivec3();
            let to = ((b.1 - lo) / cell).round().as_ivec3().min(n);
            let straight = (0..3).all(|r| (0..3).filter(|&c| m.col(c)[r].abs() > 1e-6).count() == 1);
            for z in from.z..to.z { for y in from.y..to.y {
                let row = (z as usize * h + y as usize) * w;
                if from.x >= to.x { continue; }
                if straight { out[row + from.x as usize..row + to.x as usize].fill(i as u8); continue; }
                for x in from.x..to.x { let p = m.transform_point3(lo + (vec3(x as f32, y as f32, z as f32) + 0.5) * cell); if p.min_element() >= 0.0 && p.max_element() <= 1.0 { out[row + x as usize] = i as u8; } }
            } }
        }
        ([n.x, n.y, n.z], out, [lo.x, lo.y, lo.z, 1.0 / cell])
    }

    /// Number of the volume a world position lies in, or -1.
    pub fn at(&self, p: Vec3) -> i32 { self.volumes.iter().position(|m| { let q = m.transform_point3(p); q.min_element() >= 0.0 && q.max_element() <= 1.0 }).map_or(-1, |i| i as i32) }
}

impl Drop for Probes { fn drop(&mut self) { gfx::drop_textures(&[self.light, self.table, self.place, self.cubes]); } }
