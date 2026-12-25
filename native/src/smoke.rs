//! Smoke as a volume: rays are followed through the grid of every cloud, in front of whatever the scene shows.
//! The grid has 32 x 32 x 32 cells of 20 units around the grenade and is filled the way the game fills it.
use crate::collide::Collision;
use crate::demo::{Demo, Event, after};
use crate::gfx::{self, Block, Defines, Program, Programs, Screen, Stream, Target, Wrap};
use crate::world::{Camera, UNIT, World, look_dir, to_world};
use anyhow::Result;
use glam::{Vec3, vec3};
use std::cell::Cell;
use std::collections::HashMap;
use std::rc::Rc;

const N: usize = 32; const CELL: f32 = 20.0; const ALL: usize = N * N * N; // cells per side, game units per cell
const HOLES: usize = 12; const BLASTS: usize = 3; // bullet paths and explosions followed at once

const fn cell(x: usize, y: usize, z: usize) -> usize { x + y * N + z * N * N }
fn edge(i: usize) -> bool { let (x, y, z) = (i % N, i / N % N, i / N / N); [x, y, z].iter().any(|v| *v == 0 || *v == N - 1) }
fn low(v: usize, o: usize) -> usize { v >> o & 1 | (v >> (o + 3) & 1) << 1 | (v >> (o + 6) & 1) << 2 } // every third bit

fn base64(s: &str) -> Vec<u8> {
    let (mut out, mut bits, mut n) = (Vec::with_capacity(s.len() * 3 / 4), 0u32, 0);
    for c in s.bytes() {
        let v = match c { b'A'..=b'Z' => c - b'A', b'a'..=b'z' => c - b'a' + 26, b'0'..=b'9' => c - b'0' + 52, b'+' => 62, b'/' => 63, _ => continue };
        bits = bits << 6 | v as u32; n += 6;
        if n >= 8 { n -= 8; out.push((bits >> n) as u8); }
    }
    out
}

struct Grid { solid: Vec<bool>, points: Vec<[usize; 3]> }

/// Reads what the server sends about a smoke: starting points, and which cells are solid, in blocks of 4 x 4 x 4.
fn read_cloud(b: &[u8]) -> Option<Grid> {
    let (mut g, mut o, two) = (Grid { solid: vec![false; ALL], points: vec![] }, 0, |p: usize| Some(*b.get(p)? as usize | (*b.get(p + 1)? as usize) << 8));
    while o + 6 <= b.len() {
        let (end, flags, mut p) = (o + 4 + two(o + 2)?, b[o + 5], o + 6);
        if flags & 1 != 0 { let n = *b.get(p)?; p += 1; for _ in 0..n { g.points.push([*b.get(p)? as usize, *b.get(p + 1)? as usize, *b.get(p + 2)? as usize]); p += 8; } }
        if flags & 2 != 0 {
            let n = two(p)?; p += 2;
            for _ in 0..n { let at = two(p)?; let (x, y, z) = (low(at, 0) * 4, low(at, 1) * 4, low(at, 2) * 4); for k in 0..64 { if *b.get(p + 2 + (k >> 3))? >> (k & 7) & 1 != 0 { let c = cell(x + low(k, 0), y + low(k, 1), z + low(k, 2)); if c < ALL { g.solid[c] = true; } } } p += 10; }
        }
        o = end;
    }
    g.points.retain(|p| p.iter().all(|v| *v < N));
    Some(g)
}

/// The same from the map's collision mesh, for demos that do not carry the grid. `at` is the grenade in game units.
fn voxelize(hit: &Collision, at: [f32; 3]) -> Grid {
    let (mut solid, half, mid, mut near) = (vec![false; ALL], (N / 2) as f32 * CELL * UNIT, to_world(at[0], at[1], at[2]), vec![]);
    hit.near(mid - half, mid + half, &mut near);
    for t in near {
        let v = hit.tri[t as usize]; let (u, w) = (v[1] - v[0], v[2] - v[0]);
        let (n, m) = ((u.length() / 0.22).ceil().max(1.0), (w.length() / 0.22).ceil().max(1.0));
        for i in 0..=n as usize { for j in 0..=m as usize {
            let (mut s, mut t) = (i as f32 / n, j as f32 / m);
            if s + t > 1.0 { if s + t > 1.0 + 1.0 / n.max(m) { continue; } let k = 1.0 / (s + t); s *= k; t *= k; }
            let p = v[0] + u * s + w * t;
            // A hair to the inside, so that a floor right on the border between two cells fills the lower one.
            let c = [(p.z / UNIT - at[0]) / CELL, (p.x / UNIT - at[1]) / CELL, (p.y / UNIT - at[2] - 1.0) / CELL].map(|x| (x + (N / 2) as f32).floor());
            if c.iter().all(|x| *x >= 0.0 && *x < N as f32) { solid[cell(c[0] as usize, c[1] as usize, c[2] as usize)] = true; }
        } }
    }
    Grid { solid, points: vec![] }
}

fn steps() -> Vec<(isize, f32)> { let mut l = vec![]; for z in -1i32..=1 { for y in -1i32..=1 { for x in -1i32..=1 { if (x, y, z) != (0, 0, 0) { l.push(((x + y * N as i32 + z * (N * N) as i32) as isize, ((x * x + y * y + z * z) as f32).sqrt())); } } } } l }

/// Shortest way through free cells from any of `from`, in cells. The outermost layer of the grid is never entered.
fn walk(solid: &[bool], from: &[usize], far: f32, steps: &[(isize, f32)]) -> Vec<f32> {
    let (mut d, mut rows) = (vec![1e9f32; ALL], vec![Vec::<usize>::new(); far as usize * 10]);
    for s in from { d[*s] = 0.0; rows[0].push(*s); }
    for r in 0..rows.len() {
        let mut k = 0;
        while k < rows[r].len() {
            let i = rows[r][k]; let at = d[i]; k += 1;
            if ((at * 10.0) as usize) < r || edge(i) { continue; }
            for (s, l) in steps { let (j, w) = ((i as isize + s) as usize, at + l); if w >= d[j] - 1e-4 || solid[j] || edge(j) || w >= far - 0.1 { continue; } d[j] = w; rows[(w * 10.0) as usize].push(j); }
        }
    }
    d
}

/// How a smoke lives, seen in a film of the game from many sides (December 2026): it fills all free cells near its starting points within a second. After that it goes on spreading, ever slower, and sinks.
const STEP: f32 = 7.0 / 64.0; /// Steps of that length after the smoke has opened, for which its shape is kept. What lies between is mixed. All of them are even.
const KEYS: [u32; 8] = [0, 10, 22, 38, 60, 92, 130, 176];
const OPEN: f32 = 0.9;
/// What a cell gives to its neighbours in the first step, after how many seconds that has fallen to a third, what it always gives, and what sinks to the cell below. Up and down only the last share of it goes.
const FLOW: [f32; 5] = [0.1347, 1.322, 0.0164, 0.0022, 0.128];
/// How thick smoke has to be to be seen. That is more at first, so that it still grows for two or three seconds after it has opened.
fn skin(age: f32) -> f32 { 0.322 + 0.193 * (-(age - OPEN).max(0.0) / 0.78).exp() }

/// The ways through the free cells by asking all of them at once, again and again, then how the smoke flows, and for every shape that is kept how thick it is and how much light gets through.
const FILL: &str = r"
layout(local_size_x = 4, local_size_y = 4, local_size_z = 4) in;
layout(std430, binding = 0) readonly buffer Cells { uint solid[1024]; uint count; uint core; uint seeds[]; };
layout(std430, binding = 1) buffer Ways { vec2 way[]; }; layout(std430, binding = 2) buffer Next { vec2 next[]; }; layout(std430, binding = 3) buffer Thick { float thick[]; }; layout(std430, binding = 4) buffer Far { uint far; };
layout(rgba8, binding = 0) writeonly uniform image3D uOut; layout(location = 0) uniform int uStep; layout(location = 1) uniform vec3 uSun; layout(location = 2) uniform vec3 uFlow; layout(location = 5) uniform float uMean; layout(location = 3) uniform int uKey; layout(location = 4) uniform float uSkin;
const int N = 32; int at(ivec3 p) { return p.x + p.y * N + p.z * N * N; } bool shut(int i) { return (solid[i >> 5] >> (i & 31) & 1u) != 0u; } bool edge(ivec3 p) { return any(equal(p, ivec3(0))) || any(equal(p, ivec3(N - 1))); }
float had(int i) { return uStep == 4 ? thick[i] : next[i].x; } bool open(ivec3 p) { return !edge(p) && !shut(at(p)); } float dark(float t) { return smoothstep(uSkin - 0.05, uSkin + 0.17, t); }
void main() {
  ivec3 p = ivec3(gl_GlobalInvocationID); int i = at(p);
  if (uStep == 0) { vec2 w = vec2(1e9); for (uint k = 0u; k < count; k++) if (seeds[k] == uint(i)) w.x = 0.0; if (core == uint(i)) w.y = 0.0; way[i] = w; return; }
  if (uStep == 1 || uStep == 2) { // every free cell: is there a shorter way by way of a neighbour?
    vec2 w = uStep == 1 ? way[i] : next[i];
    if (!edge(p) && !shut(i)) for (int z = -1; z <= 1; z++) for (int y = -1; y <= 1; y++) for (int x = -1; x <= 1; x++) { ivec3 o = ivec3(x, y, z), q = p + o; if (o == ivec3(0) || edge(q)) continue; vec2 v = (uStep == 1 ? way[at(q)] : next[at(q)]) + length(vec3(o)); if (v.x < 7.9) w.x = min(w.x, v.x); if (v.y < 35.9) w.y = min(w.y, v.y); }
    if (uStep == 1) next[i] = w; else way[i] = w; return;
  }
  if (uStep == 3) { thick[i] = open(p) ? clamp((5.13 - way[i].x) / 3.73, 0.0, 1.0) : 0.0; return; }
  if (uStep == 4 || uStep == 5) { // it flows to every free neighbour that has less, and down
    float h = 0.0; if (open(p)) {
      h = had(i); float sum = 0.0; const ivec3 WAYS[6] = ivec3[6](ivec3(1, 0, 0), ivec3(-1, 0, 0), ivec3(0, 1, 0), ivec3(0, -1, 0), ivec3(0, 0, 1), ivec3(0, 0, -1));
      for (int k = 0; k < 6; k++) if (open(p + WAYS[k])) { float g = had(at(p + WAYS[k])); sum += (k < 4 ? uFlow.x : uFlow.z) * (g - h); if (k == 4) sum += uFlow.y * g; if (k == 5) sum -= uFlow.y * h; }
      h += sum;
    }
    if (uStep == 4) next[i].x = h; else thick[i] = h; return;
  }
  if (uStep == 6) { // solid cells take the value of their neighbours, so that smoke touches the walls without a gap
    float t = thick[i], w = way[i].y; if (!edge(p) && shut(i)) { float n = 0.0; t = 0.0; for (int z = -1; z <= 1; z++) for (int y = -1; y <= 1; y++) for (int x = -1; x <= 1; x++) { ivec3 q = p + ivec3(x, y, z); if (!open(q)) continue; t += thick[at(q)]; n += 1.0; if (way[at(q)].y < w) w = way[at(q)].y; } t /= max(n, 1.0); }
    t = clamp(t - 0.0131 * (float(p.z) - uMean), 0.0, 1.0) * min(t * 20.0, 1.0); // high up it is thinner
    if (uKey == 0 && t > 0.33 && w < 1e8) atomicMax(far, uint(w * 1000.0)); next[i].y = t; if (uKey == 0) way[i].y = min(w, 36.0); return;
  }
  // How much sun and sky get here through the smoke. The first cell of all keeps how far the smoke reaches when it opens.
  float t = next[i].y, a = 0.0, b = 0.0;
  if (t >= 0.02) for (int k = 1; k <= 12; k++) { ivec3 q = ivec3(round(vec3(p) + uSun * float(k))); if (all(greaterThanEqual(q, ivec3(0))) && all(lessThan(q, ivec3(N)))) a += dark(next[at(q)].y); if (p.z + k < N) b += dark(next[at(p + ivec3(0, 0, k))].y); }
  float w = i == 0 ? float(max(far, 1000u)) / 1000.0 : way[i].y; imageStore(uOut, p + ivec3(0, 0, N * uKey), vec4(t, min(w * 7.0, 255.0) / 255.0, exp(-a * 0.12), exp(-b * 0.12)));
}";
/// The shape of one moment out of the two around it.
const MIX: &str = r"
layout(local_size_x = 8, local_size_y = 8, local_size_z = 8) in; layout(rgba8, binding = 0) writeonly uniform image3D uOut; layout(binding = 0) uniform sampler3D tKeys; layout(location = 0) uniform vec2 uWhen;
void main() { ivec3 p = ivec3(gl_GlobalInvocationID); int k = int(uWhen.x); imageStore(uOut, p, mix(texelFetch(tKeys, p + ivec3(0, 0, 32 * k), 0), texelFetch(tKeys, p + ivec3(0, 0, 32 * min(k + 1, 7)), 0), uWhen.y)); }";
/// What gets through a cloud on the way from the sun, and how deep behind the plane through its middle the shadow begins, in metres.
const SHADE: &str = r"
layout(local_size_x = 8, local_size_y = 8) in; layout(rg16f, binding = 0) writeonly uniform image2DArray uOut; layout(binding = 0) uniform sampler3D tCloud; layout(binding = 1) uniform sampler3D tNoise;
layout(location = 0) uniform vec3 uSun; layout(location = 1) uniform vec4 uHow; layout(location = 2) uniform vec3 uMiddle; layout(location = 3) uniform float uTime;
void main() {
  vec3 u = normalize(cross(vec3(0.0, 1.0, 0.0), uSun)), v = cross(uSun, u); vec2 c = (vec2(gl_GlobalInvocationID.xy) + 0.5) / 128.0 - 0.5; float t = 0.0, begins = 8.0, front = (texelFetch(tCloud, ivec3(0), 0).g * 36.4286 + 2.5) * uHow.x;
  for (int i = 0; i < 64; i++) {
    float deep = (float(i) + 0.5) / 4.0 - 8.0; vec3 d = (u * c.x + v * c.y) * 16.0 - uSun * deep, q = (d.zxy / 0.508 + 16.0) / 32.0; if (any(lessThan(q, vec3(0.03))) || any(greaterThan(q, vec3(0.97)))) continue;
    vec4 s = texture(tCloud, q); if (s.r < 0.15) continue; float n = texture(tNoise, vec3(d + uMiddle - vec3(0.0, uTime * 0.03, 0.0)) * 0.18).r;
    float a = smoothstep(0.0, 0.1, s.r * clamp((front - s.g * 36.4286) * 0.6, 0.0, 1.0) - uHow.w + (n - 0.63) * 0.4 - uHow.y * 0.1); if (a > 0.05 && begins > 7.9) begins = deep; t += a * 0.25;
  }
  imageStore(uOut, ivec3(gl_GlobalInvocationID.xy, int(uHow.z)), vec4(exp(-t * 2.2 * (1.0 - uHow.y) * (1.0 - uHow.y)), begins, 0.0, 0.0));
}";
/// Where all shaders find those shadows.
pub const SEEN: u32 = 24;
struct Filler { program: u32, mix: u32, shade: u32, shadows: u32, buffers: [u32; 5] }
impl Filler {
    fn new() -> Result<Filler> { let (program, mix, shade) = (gfx::counting(FILL)?, gfx::counting(MIX)?, gfx::counting(SHADE)?); let shadows = gfx::create(gl::TEXTURE_2D_ARRAY); unsafe { gl::TextureStorage3D(shadows, 1, gl::RG16F, 128, 128, 4); } gfx::reading(shadows, true, false, Wrap::Clamp, 0.0); let mut buffers = [0; 5]; unsafe { gl::CreateBuffers(5, buffers.as_mut_ptr()); for (b, n) in buffers.iter().zip([4096 + 8 + 256 * 4, ALL * 8, ALL * 8, ALL * 4, 4]) { gl::NamedBufferStorage(*b, n as isize, std::ptr::null(), gl::DYNAMIC_STORAGE_BIT); } } Ok(Filler { program, mix, shade, shadows, buffers }) }
    fn volume(deep: i32) -> u32 { let t = gfx::create(gl::TEXTURE_3D); unsafe { gl::TextureStorage3D(t, 1, gl::RGBA8, N as i32, N as i32, deep); } gfx::reading(t, true, false, Wrap::Clamp, 0.0); t }
    /// All shapes of a smoke, one above the other.
    fn fill(&self, g: &mut Grid, sun: Vec3) -> u32 {
        start(g); let off = |p: &[usize; 3]| p.iter().map(|v| (*v as f32 - 16.0).powi(2)).sum::<f32>(); let mut l = vec![0u32; 1026 + 256];
        for (i, s) in g.solid.iter().enumerate() { if *s { l[i >> 5] |= 1 << (i & 31); } }
        let n = g.points.len().min(256); l[1024] = n as u32; l[1025] = g.points.iter().min_by(|a, b| off(a).total_cmp(&off(b))).map_or(u32::MAX, |p| cell(p[0], p[1], p[2]) as u32); for (k, p) in g.points.iter().take(n).enumerate() { l[1026 + k] = cell(p[0], p[1], p[2]) as u32; }
        let out = Filler::volume((N * KEYS.len()) as i32); let s = sun.normalize_or_zero();
        unsafe {
            gl::NamedBufferSubData(self.buffers[0], 0, (l.len() * 4) as isize, l.as_ptr() as *const _); gl::NamedBufferSubData(self.buffers[4], 0, 4, [0u32].as_ptr() as *const _);
            gl::UseProgram(self.program); gl::Uniform3f(1, s.x, s.y, s.z); gl::Uniform1f(5, g.points.iter().map(|p| p[2] as f32).sum::<f32>() / g.points.len().max(1) as f32 + 0.5); gl::BindImageTexture(0, out, 0, gl::TRUE, 0, gl::WRITE_ONLY, gl::RGBA8); for (i, b) in self.buffers.iter().enumerate() { gl::BindBufferBase(gl::SHADER_STORAGE_BUFFER, i as u32, *b); }
            let step = |k: i32| { gl::Uniform1i(0, k); gl::DispatchCompute(8, 8, 8); gl::MemoryBarrier(gl::SHADER_STORAGE_BARRIER_BIT); };
            step(0); for _ in 0..18 { step(1); step(2); } step(3); let mut done = 0;
            for (k, at) in KEYS.iter().enumerate() {
                while done < *at { let much = FLOW[0] * (-(done as f32) * STEP / FLOW[1]).exp() + FLOW[2]; gl::Uniform3f(2, much, FLOW[3], much * FLOW[4]); step(4 + (done % 2) as i32); done += 1; }
                gl::Uniform1i(3, k as i32); gl::Uniform1f(4, skin(OPEN + *at as f32 * STEP)); step(6); step(7);
            }
            gl::MemoryBarrier(gl::TEXTURE_FETCH_BARRIER_BIT);
        }
        out
    }
    fn shadow(&self, cloud: u32, noise: u32, sun: Vec3, middle: Vec3, time: f32, (front, gone, thick): (f32, f32, f32), at: usize) {
        unsafe { gl::UseProgram(self.shade); gl::Uniform3f(0, sun.x, sun.y, sun.z); gl::Uniform4f(1, front, gone, at as f32, 0.06 + thick); gl::Uniform3f(2, middle.x, middle.y, middle.z); gl::Uniform1f(3, time); gl::BindTextureUnit(0, cloud); gl::BindTextureUnit(1, noise); gl::BindImageTexture(0, self.shadows, 0, gl::TRUE, 0, gl::WRITE_ONLY, gl::RG16F); gl::DispatchCompute(16, 16, 1); }
    }
    fn mix(&self, keys: u32, to: u32, age: f32) {
        let at = ((age - OPEN).max(0.0) / STEP).min(KEYS[KEYS.len() - 1] as f32); let k = KEYS.iter().rposition(|k| *k as f32 <= at).unwrap_or(0); let u = KEYS.get(k + 1).map_or(0.0, |n| (at - KEYS[k] as f32) / (n - KEYS[k]) as f32);
        unsafe { gl::UseProgram(self.mix); gl::Uniform2f(0, k as f32, u); gl::BindTextureUnit(0, keys); gl::BindImageTexture(0, to, 0, gl::TRUE, 0, gl::WRITE_ONLY, gl::RGBA8); gl::DispatchCompute(4, 4, 4); gl::MemoryBarrier(gl::TEXTURE_FETCH_BARRIER_BIT); }
    }
}
impl Drop for Filler { fn drop(&mut self) { unsafe { gl::DeleteProgram(self.program); gl::DeleteProgram(self.mix); gl::DeleteProgram(self.shade); gl::DeleteTextures(1, &self.shadows); gl::DeleteBuffers(5, self.buffers.as_ptr()); } } }

/// Where smoke would start from in a free room, if the demo does not say: the pattern the game spreads around the grenade.
fn start(g: &mut Grid) {
    if !g.points.is_empty() { return; } let (steps, solid) = (steps(), &g.solid);
    if let Some(c) = [cell(16, 16, 16), cell(16, 16, 17), cell(16, 16, 18)].into_iter().find(|c| !solid[*c]) {
        let (d, mut l) = (walk(solid, &[c], 9.0, &steps), vec![]);
        for z in (14..=20).step_by(2) { for y in (10..=22).step_by(2) { for x in (10..=22).step_by(2) { let v = d[cell(x, y, z)]; if v < 7.0 { l.push((v, [x, y, z])); } } } }
        l.sort_by(|a, b| a.0.total_cmp(&b.0)); l.truncate(44); g.points = l.into_iter().map(|p| p.1).collect();
    }
}

/// How far smoke has spread some seconds after it opened, of all the way it goes at first: nothing is to be seen for almost half a second, and as much later it is all there.
pub fn spreads(age: f32) -> f32 { ((age - 0.47) / 0.47).clamp(0.0, 1.0) }
/// How far it is gone, `left` seconds before the demo says that it ends. That is some time after nothing is to be seen any more.
fn fades(left: f32, old: bool) -> f32 { let (from, to) = if old { (2.1, 0.0) } else { (3.4, 1.35) }; ((from - left) / (from - to)).clamp(0.0, 1.0) }

/// Distance to the nearest of scattered points, repeating in all directions.
/// The billows of smoke in a cube of some 220 units that repeats: rounded lumps of three sizes that push each other aside. The second number says how much a spot is lit from above among the lumps around it.
fn billows() -> u32 {
    const S: usize = 128;
    use rayon::prelude::*;
    let points = |k: usize, mut seed: u64| -> Vec<Vec3> { (0..k * k * k).map(|_| Vec3::from(std::array::from_fn(|_| { seed = seed * 16807 % 2147483647; (seed as f64 / 2147483647.0) as f32 }))).collect() };
    let layers = [(4usize, 7u64), (9, 11), (19, 13)].map(|(k, seed)| (k, points(k, seed)));
    // How near the next lump is, from 0 to 1. `q` counts cubes.
    let lump = |(k, l): &(usize, Vec<Vec3>), q: Vec3| -> f32 {
        let q = q * *k as f32; let b = q.floor(); let mut best = 1f32;
        for c in -1..=1 { for d in -1..=1 { for a in -1..=1 { let g = b + vec3(a as f32, d as f32, c as f32); let w = |v: f32| (v as i32).rem_euclid(*k as i32) as usize; best = best.min((g + l[w(g.x) + w(g.y) * k + w(g.z) * k * k] - q).length_squared()); } } }
        1.0 - best
    };
    let mut raw = vec![0f32; S * S * S];
    raw.par_chunks_mut(S * S).enumerate().for_each(|(z, page)| for y in 0..S { for x in 0..S {
        let p = (vec3(x as f32, y as f32, z as f32) + 0.5) / S as f32; let a = lump(&layers[0], p); let p = p + vec3(0.05, 0.035, -0.045) * (a - 0.6); let b = lump(&layers[1], p); let p = p + vec3(-0.018, 0.016, 0.02) * (b - 0.6);
        page[y * S + x] = a * 0.40 + b * 0.38 + lump(&layers[2], p) * 0.22;
    } });
    let mut out = vec![0u8; S * S * S * 2];
    out.par_chunks_mut(S * S * 2).enumerate().for_each(|(z, page)| for y in 0..S { for x in 0..S {
        let at = |u: usize| raw[z * S * S + (y + u) % S * S + x]; let v = at(0); let high = (at(2) * 0.4 + at(5) * 0.35 + at(9) * 0.25) - v;
        page[(y * S + x) * 2] = (v * 255.0).round() as u8; page[(y * S + x) * 2 + 1] = ((0.5 - high * 1.6).clamp(0.0, 1.0) * 255.0).round() as u8;
    } });
    let t = gfx::volume(gl::RG8, gl::RG, [S as i32; 3], &out, true);
    gfx::reading(t, true, false, Wrap::Repeat, 0.0);
    t
}

struct Cloud { /// The game shows nothing of a smoke that has no room to start from.
    none: bool, /// The shape of the moment, and those that were kept.
    tex: u32, keys: u32, when: Cell<f32>, at: [f32; 3], tint: Vec3 }
impl Drop for Cloud { fn drop(&mut self) { gfx::drop_textures(&[self.tex, self.keys]); } }
struct Shown { cloud: Rc<Cloud>, block: Block, middle: Vec3, front: f32, gone: f32, thick: f32 }

pub struct Smokes { /// Whether the camera looks out of a body, whose gun and hands then lie in the smoke, too.
    pub own: bool, filler: Filler, program: Rc<Program>, join: (Rc<Program>, Block), noise: u32, made: HashMap<(String, i64), Rc<Cloud>>, show: Vec<Shown>, halves: Vec<(Target, u32)>, /// How far away the smoke of the last picture is, and how much it hides.
    pub far: u32, cube: u32, screen: Screen }

/// A cube from -0.5 to 0.5 whose sides face outwards.
fn cube() -> u32 {
    let mut v = Vec::<f32>::new();
    for axis in 0..3 { for side in [-1.0f32, 1.0] { for (a, b) in [(-1.0f32, -1.0f32), (1.0, -1.0), (1.0, 1.0), (-1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)] { let mut p = [0.0; 3]; p[axis] = side * 0.5; p[(axis + 1) % 3] = a * side * 0.5; p[(axis + 2) % 3] = b * 0.5; v.extend(p); } } }
    let (mut vao, b) = (0, gfx::buffer(&v.iter().flat_map(|f| f.to_ne_bytes()).collect::<Vec<_>>()));
    unsafe { gl::CreateVertexArrays(1, &mut vao); gl::VertexArrayVertexBuffer(vao, 0, b, 0, 12); gl::EnableVertexArrayAttrib(vao, 0); gl::VertexArrayAttribFormat(vao, 0, 3, gl::FLOAT, gl::FALSE, 0); gl::VertexArrayAttribBinding(vao, 0, 0); }
    vao
}

impl Smokes {
    pub fn new(programs: &mut Programs) -> Result<Smokes> {
        let join = programs.get(include_str!("../shaders/post.vert"), include_str!("../shaders/smokejoin.frag"), &Defines::new())?;
        Ok(Smokes { own: false, filler: Filler::new()?, program: programs.get(include_str!("../shaders/smoke.vert"), include_str!("../shaders/smoke.frag"), &Defines::new())?, join: (join.clone(), join.block()), noise: billows(), made: HashMap::new(), far: 0, show: vec![], halves: vec![], cube: cube(), screen: Screen::new() })
    }
    pub fn clear(&mut self) { self.made.clear(); self.show.clear(); }

    /// The filled grid of one smoke, made when it is first needed.
    fn cloud(&mut self, demo: &Demo, e: &Event, world: &World, hit: Option<&Collision>) -> Rc<Cloud> {
        let key = (e.key(), e.k as i64);
        if let Some(c) = self.made.get(&key) { return c.clone(); }
        let best = demo.events("cloud").iter().rfind(|c| (c.k - e.k).abs() < demo.rate * 12.0 && Vec3::from(c.at).distance(Vec3::from(e.pos)) < 40.0);
        let (at, s) = (best.map_or(e.pos, |b| b.at), world.light.as_ref().map_or(Vec3::Y, |l| l.sun));
        let told = best.and_then(|b| read_cloud(&base64(b.g.as_str().unwrap_or("")))); let none = told.as_ref().is_some_and(|g| g.points.is_empty()); let mut grid = told.unwrap_or_else(|| hit.map_or_else(|| Grid { solid: vec![false; ALL], points: vec![] }, |h| voxelize(h, at)));
        let (keys, tex) = (self.filler.fill(&mut grid, vec3(s.z, s.x, s.y)), Filler::volume(N as i32));
        // Terrorists' smokes are warm, the others' blue: half a tint, with the brightness kept.
        let team = demo.sample(e.k, e.p.max(0) as usize).map_or(3, |o| o.team);
        let c = best.map_or(if team == 2 { [180.0, 129.0, 50.0] } else { [75.0, 127.0, 155.0] }, |b| b.c).map(|x| (x / 255.0).powf(2.2));
        let l = c[0] * 0.2126 + c[1] * 0.7152 + c[2] * 0.0722;
        let made = Rc::new(Cloud { none, tex, keys, when: Cell::new(-1.0), at, tint: Vec3::from(c.map(|x| 0.74 + 0.26 * (x / l).min(3.0))) });
        if self.made.len() > 24 { self.made.clear(); }
        self.made.insert(key, made.clone());
        made
    }

    /// Sets up what is to be seen at a tick. Returns whether there is any smoke.
    pub fn update(&mut self, demo: &Demo, tick: f64, camera: &Camera, world: &World, hit: Option<&Collision>) -> bool {
        let (rate, l, ends, mut list) = (demo.rate, demo.events("smoke"), demo.events("smoke_end"), vec![]);
        for e in l[..after(l, tick)].iter().rev().take_while(|e| tick - e.k < 24.0 * rate) {
            let end = ends.iter().find(|x| x.id == e.id && x.k > e.k).map_or(e.k + if demo.meta.game == "csgo" { 19.0 } else { 22.1 } * rate, |x| x.k);
            if tick >= end { continue; }
            let c = self.cloud(demo, e, world, hit); if c.none { continue; } let m = to_world(c.at[0], c.at[1], c.at[2]);
            let (age, gone) = (((tick - e.k) / rate) as f32, fades(((end - tick) / rate) as f32, demo.meta.game == "csgo")); if spreads(age) <= 0.0 || gone >= 1.0 { continue; } if c.when.replace(age) != age { self.filler.mix(c.keys, c.tex, age); }
            list.push((m.distance(camera.eye), c, m, age, gone));
        }
        list.sort_by(|a, b| b.0.total_cmp(&a.0));
        self.show.clear();
        if list.is_empty() { return false; }
        let (shots, he, mut blasts) = (Smokes::shots(demo, tick), demo.events("he"), vec![]);
        for e in he[..after(he, tick)].iter().rev().take_while(|e| tick - e.k < 5.0 * rate).take(8) { let t = ((tick - e.k) / rate) as f32; let back = ((t - 0.5) / 4.5).clamp(0.0, 1.0); blasts.push((to_world(e.pos[0], e.pos[1], e.pos[2]), (t * 14.0).min(1.0) * (1.0 - (back * back * (3.0 - 2.0 * back)).powf(1.8)))); }
        for (_, c, m, age, gone) in list {
            let (mut b, half) = (self.program.block(), Vec3::splat((N / 2 - 1) as f32 * CELL * UNIT));
            b.set("uMiddle", &m.to_array()); b.set("uLow", &(m - half).to_array()); b.set("uHigh", &(m + half).to_array()); let u = ((age - 1.5) / 8.5).clamp(0.0, 1.0); b.set("uTint", &(c.tint.lerp(Vec3::ONE, u * u * (3.0 - 2.0 * u)) * vec3(0.95, 0.9, 0.81)).to_array()); // the colour of the team fades; smoke itself is a little warm
            b.set("uForward", &camera.dir.to_array()); b.set("uScale", &[if world.fine { 1.0 } else { 2.0 }]);
            b.set("uFront", &[spreads(age)]); b.set("uGone", &[gone]); let old = ((age - 2.0) / 7.0).clamp(0.0, 1.0); let u = ((age - 3.0) / 5.0).clamp(0.0, 1.0); let late = u * u * (3.0 - 2.0 * u); b.set("uAged", &[1.2 - 0.2 * old, 1.0 - 0.14 * late, 0.16 * ((age - 1.2) / 3.0).clamp(0.0, 1.0)]); b.set("uSkin", &[0.06 + skin(age), 0.08 + 0.08 * old, 16.0 * (1.0 - 0.35 * old)]); b.set("uOwn", &[self.own as i32 as f32]); b.set("uVolume", &[world.probes.at(m + vec3(0.0, 0.8, 0.0)) as f32]);
            let (mut a, mut z) = (vec![], vec![]);
            for (p, q, open) in &shots {
                if a.len() >= HOLES * 4 { break; }
                let d = *q - *p; let u = ((m - *p).dot(d) / d.length_squared()).clamp(0.0, 1.0);
                if (*p + d * u).distance(m) > 5.0 { continue; }
                a.extend([p.x, p.y, p.z, 0.16 + 0.34 * open]); z.extend([q.x, q.y, q.z, *open]);
            }
            a.resize(HOLES * 4, 0.0); z.resize(HOLES * 4, 0.0);
            let mut x: Vec<f32> = blasts.iter().filter(|b| b.0.distance(m) <= 9.0).take(BLASTS).flat_map(|b| [b.0.x, b.0.y, b.0.z, b.1]).collect(); x.resize(BLASTS * 4, 0.0);
            b.set("uHoleA", &a); b.set("uHoleB", &z); b.set("uBlast", &x);
            self.show.push(Shown { cloud: c, block: b, middle: m, front: spreads(age), gone, thick: skin(age) });
        }
        true
    }

    /// Draws what the sun sees of the nearest clouds and says where they are, for everything that lies in their shadow.
    pub fn shadows(&self, sun: Vec3, time: f32) -> [f32; 16] {
        let mut out = [0.0; 16]; if self.show.is_empty() || sun.length_squared() < 0.5 { return out; }
        for (i, s) in self.show.iter().rev().take(4).enumerate() { self.filler.shadow(s.cloud.tex, self.noise, sun, s.middle, time, (s.front, s.gone, s.thick), i); out[i * 4..i * 4 + 4].copy_from_slice(&[s.middle.x, s.middle.y, s.middle.z, 1.0]); }
        unsafe { gl::MemoryBarrier(gl::TEXTURE_FETCH_BARRIER_BIT); gl::BindTextureUnit(SEEN, self.filler.shadows); } out
    }

    /// Paths of recent bullets, and how open the tunnels they tore still are.
    fn shots(demo: &Demo, tick: f64) -> Vec<(Vec3, Vec3, f32)> {
        let (l, life) = (&demo.fire, 1.1 * demo.rate);
        l[..after(l, tick)].iter().rev().take_while(|e| tick - e.k < life).filter_map(|e| {
            if demo.eq(e.w) >= 400 { return None; }
            let (s, t) = (demo.sample(e.k, e.p)?, ((tick - e.k) / life) as f32);
            let p = to_world(s.x, s.y, s.z + 64.0 - 18.0 * s.duck);
            Some((p, p + look_dir(s.yaw, s.pitch) * 60.0, (t * 20.0).min(1.0) * (1.0 - t * t * (3.0 - 2.0 * t))))
        }).take(60).collect()
    }

    /// Lays the smoke over a drawn scene and writes both to another picture.
    pub fn draw(&mut self, stream: &mut Stream, scene: &Target, mixed: &Target, world: &World) {
        let (w, h) = if world.fine { (scene.w, scene.h) } else { ((scene.w + 1) / 2, (scene.h + 1) / 2) }; let light = world.light.as_ref().unwrap();
        if !self.halves.iter().any(|t| t.0.w == w && t.0.h == h) { if self.halves.len() > 3 { for h in self.halves.drain(..) { crate::gfx::discard(&[h.1], &[]); } }
            let (t, far) = (Target::new(w, h, gl::RGBA16F, true, false), crate::gfx::create(gl::TEXTURE_2D)); unsafe { gl::TextureStorage2D(far, 1, gl::RG16F, w, h); gl::NamedFramebufferTexture(t.id, gl::COLOR_ATTACHMENT1, far, 0); gl::NamedFramebufferDrawBuffers(t.id, 2, [gl::COLOR_ATTACHMENT0, gl::COLOR_ATTACHMENT1].as_ptr()); } crate::gfx::reading(far, true, false, crate::gfx::Wrap::Clamp, 0.0); self.halves.push((t, far)); }
        let (half, far) = self.halves.iter().find(|t| t.0.w == w && t.0.h == h).map(|t| (&t.0, t.1)).unwrap(); self.far = far;
        half.bind();
        let p = &self.program;
        unsafe {
            gl::ClearColor(0.0, 0.0, 0.0, 0.0); gl::Clear(gl::COLOR_BUFFER_BIT);
            gl::Disable(gl::DEPTH_TEST); gl::DepthMask(0); gl::Enable(gl::CULL_FACE); gl::CullFace(gl::FRONT); gl::Enable(gl::BLEND); gl::BlendFunc(gl::ONE, gl::ONE_MINUS_SRC_ALPHA);
            gl::UseProgram(p.id); gl::BindVertexArray(self.cube);
            for s in &self.show {
                for (i, n) in p.samplers.iter().enumerate() { gl::BindTextureUnit(i as u32, match n.as_str() { "tDepth" => scene.depth, "tCloud" => s.cloud.tex, "tNoise" => self.noise, n => light.texture(n) }); }
                let at = stream.put(&s.block.bytes, 256);
                gl::BindBufferRange(gl::UNIFORM_BUFFER, 1, stream.id, at as isize, s.block.bytes.len() as isize);
                gl::DrawArrays(gl::TRIANGLES, 0, 36);
            }
            gl::CullFace(gl::BACK); gl::Disable(gl::CULL_FACE); gl::Disable(gl::BLEND);
            mixed.bind();
            let (j, b) = &self.join;
            gl::UseProgram(j.id);
            let at = stream.put(&b.bytes, 256); gl::BindBufferRange(gl::UNIFORM_BUFFER, 1, stream.id, at as isize, b.bytes.len() as isize);
            for (n, t) in [("tScene", scene.color), ("tSmoke", half.color), ("tDepth", scene.depth)] { if let Some(u) = j.unit(n) { gl::BindTextureUnit(u as u32, t); } }
        }
        self.screen.draw();
        unsafe { gl::DepthMask(1); }
    }
}
