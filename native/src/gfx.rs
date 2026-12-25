//! A thin layer over OpenGL 4.6: programs whose settings live in one block per material, textures, and targets.
use anyhow::{Context, Result, bail};
use std::collections::{BTreeMap, HashMap};
use std::ffi::CString;
use std::cell::RefCell;
use std::rc::Rc;

pub type Defines = BTreeMap<String, i32>;

/// What changes from picture to picture, the same for every program. Keep the order: it is the layout of the block.
const FRAME: &[(&str, &str, usize)] = &[
    ("mat4", "projectionMatrix", 0), ("mat4", "viewMatrix", 0), ("mat4", "uSunMatrix", 0), ("vec3", "cameraPosition", 0), ("float", "uTime", 0), ("vec3", "uSunDir", 0), ("vec3", "uSunColor", 0), ("vec3", "uSkyUp", 0),
    ("vec3", "uSkyDown", 0), ("vec3", "uSkyScale", 0), ("vec2", "uSkyTurn", 0), ("vec2", "uPlanes", 0), ("vec2", "uCubes", 0), ("vec4", "uHaze", 0), ("vec4", "uHazeRise", 0), ("vec4", "uHazeColor", 0), ("vec4", "uFog", 0),
    ("vec4", "uFogRise", 0), ("vec4", "uProbeSize", 0), ("vec4", "uWhere", 0), ("vec4", "uFires", 4), ("vec4", "uFlash", 3), ("mat4", "uViewProjection", 0),
    ("mat4", "uOpenMatrix", 0), ("vec4", "uLit", 0), ("vec4", "uDull", 0), ("vec4", "uSoak", 0), ("vec4", "uBolt", 0), ("mat4", "uMoving", 3), ("vec4", "uCorner", 0), ("vec4", "uFine", 0), ("vec4", "uLampAt", 8), ("vec4", "uLampWay", 8), ("vec4", "uLampColor", 8), ("mat4", "uLampInto", 8), ("vec4", "uBang", 2), ("vec4", "uSmokeAt", 4),
];

/// Where vertex data goes in, by the names the shaders use.
pub const ATTRIBUTES: &[&str] = &["position", "aNormal", "aTangent", "aUv", "aLight", "aColor", "aLayer", "aUv2", "aTint", "iMatrix", "", "", "", "iMark", "iRow", "aPlace"];
/// Players and weapons have no baked light, so these share the places of what only the map has.
const SHARED: &[(&str, u32)] = &[("aJoint", 4), ("aWeight", 5), ("aPart", 6), ("iPos", 1), ("iAxis", 2), ("iFrame", 3), ("iSize", 4), ("iColor", 5), ("iShape", 6), ("iTurn", 7), ("iLook", 8), ("iDamp", 7)];
fn place_of(name: &str) -> u32 { SHARED.iter().find(|s| s.0 == name).map_or_else(|| ATTRIBUTES.iter().position(|a| *a == name).unwrap_or(0) as u32, |s| s.1) }

#[derive(Clone, Copy, Debug)]
pub struct Member { offset: usize, columns: usize, rows: usize, array: usize, stride: usize, matrix: usize, whole: bool }

/// Settings of one material, written by name into the layout the shader asks for.
#[derive(Clone)]
pub struct Block { pub bytes: Vec<u8>, members: Rc<HashMap<String, Member>> }

impl Block {
    /// Numbers in the order GLSL has them; arrays one element after the other, matrices column by column.
    pub fn set(&mut self, name: &str, values: &[f32]) {
        let Some(m) = self.members.get(name).copied() else { return };
        let mut it = values.iter();
        for a in 0..m.array.max(1) {
            for c in 0..m.columns {
                for r in 0..m.rows {
                    let Some(v) = it.next() else { return };
                    let at = m.offset + a * m.stride + c * m.matrix + r * 4;
                    let raw = if m.whole { (*v as i32).to_ne_bytes() } else { v.to_ne_bytes() };
                    self.bytes[at..at + 4].copy_from_slice(&raw);
                }
            }
        }
    }
}

pub struct Program { pub id: u32, /// The map before which it was asked for last, and whether it draws maps.
    era: std::cell::Cell<u32>, map: bool, members: Rc<HashMap<String, Member>>, size: usize, frame: Rc<HashMap<String, Member>>, frame_size: usize, pub samplers: Vec<String> }

impl Drop for Program { fn drop(&mut self) { unsafe { gl::DeleteProgram(self.id); } } }
impl Program {
    pub fn block(&self) -> Block { Block { bytes: vec![0; self.size.max(16)], members: self.members.clone() } }
    pub fn frame(&self) -> Block { Block { bytes: vec![0; self.frame_size.max(16)], members: self.frame.clone() } }
    pub fn unit(&self, name: &str) -> Option<usize> { self.samplers.iter().position(|s| s == name) }
}

/// Leaves only the lines that apply, so that what a variant does not use is not declared either.
fn select(src: &str, defines: &Defines) -> String {
    let value = |s: &str| -> i32 { let s = s.trim(); if let Some(n) = s.strip_prefix("defined(") { return defines.contains_key(n.trim_end_matches(')').trim()) as i32; } s.parse().unwrap_or_else(|_| defines.get(s.trim()).copied().unwrap_or(0)) };
    let test = |all: &str| -> bool { all.split("&&").all(|e| {
        let e = e.trim(); if let Some(x) = e.strip_prefix('!') { return value(x) == 0; }
        for (op, f) in [("==", (|a, b| a == b) as fn(i32, i32) -> bool), (">=", |a, b| a >= b), ("<=", |a, b| a <= b), ("!=", |a, b| a != b), (">", |a, b| a > b), ("<", |a, b| a < b)] {
            if let Some((a, b)) = e.split_once(op) { return f(value(a), value(b)); }
        }
        value(e) != 0
    }) };
    let (mut out, mut stack) = (String::with_capacity(src.len()), Vec::<(bool, bool, bool)>::new()); // lines kept now, any branch taken, kept outside
    for line in src.lines() {
        let t = line.trim_start();
        let on = stack.last().is_none_or(|s| s.0);
        let arg = |k: &str| t[k.len()..].split("//").next().unwrap_or("").trim().to_string();
        if t.starts_with("#ifdef") { let v = on && defines.contains_key(&arg("#ifdef")); stack.push((v, v, on)); }
        else if t.starts_with("#ifndef") { let v = on && !defines.contains_key(&arg("#ifndef")); stack.push((v, v, on)); }
        else if t.starts_with("#if") { let v = on && test(&arg("#if")); stack.push((v, v, on)); }
        else if t.starts_with("#elif") { let e = arg("#elif"); if let Some(s) = stack.last_mut() { s.0 = s.2 && !s.1 && test(&e); s.1 |= s.0; } }
        else if t.starts_with("#else") { if let Some(s) = stack.last_mut() { s.0 = s.2 && !s.1; s.1 = true; } }
        else if t.starts_with("#endif") { stack.pop(); }
        else if on { out.push_str(line); }
        out.push('\n');
    }
    out
}

fn without_comments(src: &str) -> String {
    let (b, mut out, mut i) = (src.as_bytes(), Vec::with_capacity(src.len()), 0);
    while i < b.len() {
        if b[i..].starts_with(b"//") { while i < b.len() && b[i] != b'\n' { i += 1; } }
        else if b[i..].starts_with(b"/*") { while i < b.len() && !b[i..].starts_with(b"*/") { if b[i] == b'\n' { out.push(b'\n'); } i += 1; } i += 2; }
        else { out.push(b[i]); i += 1; }
    }
    String::from_utf8(out).unwrap_or_default()
}

/// Takes the loose uniforms out of a shader: (type, name, length of the array).
fn uniforms(src: &str) -> (String, Vec<(String, String, usize)>) {
    let (mut rest, mut found, mut s) = (String::with_capacity(src.len()), Vec::new(), src);
    while let Some(at) = s.find("uniform ") {
        let word = at == 0 || !s.as_bytes()[at - 1].is_ascii_alphanumeric() && s.as_bytes()[at - 1] != b'_';
        let Some(end) = s[at..].find(';').map(|e| at + e) else { break };
        if !word { rest.push_str(&s[..at + 8]); s = &s[at + 8..]; continue; }
        rest.push_str(&s[..at]);
        let mut words = s[at + 8..end].trim().splitn(2, char::is_whitespace);
        let mut kind = words.next().unwrap_or("");
        let mut names = words.next().unwrap_or("");
        if matches!(kind, "highp" | "mediump" | "lowp") { let mut w = names.trim().splitn(2, char::is_whitespace); kind = w.next().unwrap_or(""); names = w.next().unwrap_or(""); }
        for n in names.split(',') {
            let n = n.trim();
            let (name, len) = match n.split_once('[') { Some((a, b)) => (a.trim(), b.trim_end_matches(']').trim().parse().unwrap_or(1)), None => (n, 0) };
            found.push((kind.to_string(), name.to_string(), len));
        }
        s = &s[end + 1..];
    }
    rest.push_str(s);
    (rest, found)
}

unsafe fn compile(kind: u32, text: &str) -> Result<u32> { unsafe { let id = gl::CreateShader(kind); let c = CString::new(text)?; gl::ShaderSource(id, 1, &c.as_ptr(), std::ptr::null()); gl::CompileShader(id); Ok(id) } }
/// What is wrong with a shader, with the lines around it; nothing if it is fine.
unsafe fn wrong(id: u32) -> Option<String> {
    unsafe {
        let mut ok = 0; gl::GetShaderiv(id, gl::COMPILE_STATUS, &mut ok); if ok != 0 { return None; }
        let read = |f: unsafe fn(u32, i32, *mut i32, *mut i8), size: usize| { let (mut b, mut n) = (vec![0u8; size], 0); f(id, size as i32, &mut n, b.as_mut_ptr() as *mut _); String::from_utf8_lossy(&b[..n.max(0) as usize]).to_string() };
        let (log, text) = (read(gl::GetShaderInfoLog, 8192), read(gl::GetShaderSource, 1 << 18));
        let line = log.split('(').nth(1).and_then(|s| s.split(')').next()).and_then(|s| s.parse::<usize>().ok()).unwrap_or(1);
        let near: Vec<String> = text.lines().enumerate().skip(line.saturating_sub(3)).take(5).map(|(i, l)| format!("{:5} {}", i + 1, &l.chars().take(300).collect::<String>())).collect();
        Some(format!("shader: {}\n{}", log.lines().take(6).collect::<Vec<_>>().join("\n"), near.join("\n")))
    }
}

/// A program that only counts. Its settings are loose numbers, set by their place.
pub fn counting(text: &str) -> Result<u32> {
    unsafe {
        let id = gl::CreateProgram(); let s = compile(gl::COMPUTE_SHADER, &format!("#version 460 core\n{text}"))?; gl::AttachShader(id, s); gl::LinkProgram(id); gl::DeleteShader(s);
        let mut ok = 0; gl::GetProgramiv(id, gl::LINK_STATUS, &mut ok); if ok == 0 { bail!("{}", wrong(s).unwrap_or_else(|| "link".into())); } Ok(id)
    }
}

/// All shaders so far. Copies of this share them.
#[derive(Default, Clone)]
pub struct Programs(Rc<RefCell<Known>>);
#[derive(Default)]
struct Known { era: u32, known: HashMap<String, Rc<Program>>, asked: HashMap<[u64; 2], Rc<Program>>, coming: HashMap<String, (u32, Parts)> }
/// What is known of a program before it is finished: its settings and its pictures.
type Parts = (Vec<(String, usize)>, Vec<String>);

impl Programs {
    /// Has a program made in the background, by as many threads as the driver likes. `get` picks it up.
    pub fn begin(&mut self, vertex: &str, fragment: &str, defines: &Defines) -> Result<()> {
        if self.0.borrow().asked.contains_key(&crate::world::mark(&[vertex.as_bytes(), fragment.as_bytes(), format!("{defines:?}").as_bytes()])) { return Ok(()); }
        let (vs, fs, all) = Programs::texts(vertex, fragment, defines); let key = format!("{vs}\0{fs}"); { let k = self.0.borrow(); if k.known.contains_key(&key) || k.coming.contains_key(&key) { return Ok(()); } }
        let p = self.start(&vs, &fs, &all)?; self.0.borrow_mut().coming.insert(key, p); Ok(())
    }
    fn texts(vertex: &str, fragment: &str, defines: &Defines) -> (String, String, Defines) {
        // Every program knows about weather, and about things that have moved.
        let mut all = defines.clone(); all.insert("WEATHER".into(), 1); all.insert("WAYS".into(), 1); if !defines.contains_key("IN_VERTEX") { all.insert("MOVING".into(), 1); }
        (select(&without_comments(vertex), &all), select(&without_comments(fragment), &all), all)
    }
    pub fn get(&mut self, vertex: &str, fragment: &str, defines: &Defines) -> Result<Rc<Program>> {
        // The same question as before needs no reading of the sources.
        let asked = crate::world::mark(&[vertex.as_bytes(), fragment.as_bytes(), format!("{defines:?}").as_bytes()]);
        { let k = self.0.borrow(); if let Some(p) = k.asked.get(&asked) { p.era.set(k.era); return Ok(p.clone()); } }
        let (vs, fs, all) = Programs::texts(vertex, fragment, defines); let defines = &all;
        let key = format!("{vs}\0{fs}");
        let old = self.0.borrow().known.get(&key).cloned();
        if let Some(p) = old { let mut k = self.0.borrow_mut(); p.era.set(k.era); k.asked.insert(asked, p.clone()); return Ok(p); }
        let begun = self.0.borrow_mut().coming.remove(&key);
        let p = Rc::new((|| { let (id, parts) = match begun { Some(b) => b, None => self.start(&vs, &fs, defines)? }; self.finish(id, parts, vertex == crate::world::MAP_VS || vertex == crate::world::SEA_VS) })().with_context(|| format!("with {defines:?}"))?);
        let mut all = self.0.borrow_mut(); p.era.set(all.era); all.known.insert(key, p.clone()); all.asked.insert(asked, p.clone());
        Ok(p)
    }

    pub fn count(&self) -> usize { self.0.borrow().known.len() }
    /// Lets go of programs for the materials of maps from before the last `maps` ones. Each takes the driver a few megabytes; it still has them on the disk, so having one again is quick.
    pub fn next_map(&self, maps: u32) {
        let mut k = self.0.borrow_mut(); k.era += 1; let k = &mut *k; let now = k.era;
        let mut asked: HashMap<*const Program, usize> = HashMap::new(); for p in k.asked.values() { *asked.entry(Rc::as_ptr(p)).or_default() += 1; }
        let old: std::collections::HashSet<*const Program> = k.known.values().filter(|p| p.map && p.era.get() + maps < now && Rc::strong_count(p) == 1 + asked.get(&Rc::as_ptr(p)).copied().unwrap_or(0)).map(Rc::as_ptr).collect();
        k.asked.retain(|_, p| !old.contains(&Rc::as_ptr(p))); k.known.retain(|_, p| !old.contains(&Rc::as_ptr(p)));
    }

    fn start(&self, vs: &str, fs: &str, defines: &Defines) -> Result<(u32, Parts)> {
        let ((vs, a), (fs, b)) = (uniforms(vs), uniforms(fs));
        let (mut settings, mut samplers) = (BTreeMap::new(), Vec::<(String, String)>::new());
        for (kind, name, len) in a.into_iter().chain(b) {
            if kind.contains("sampler") { if !samplers.iter().any(|s| s.1 == name) { samplers.push((kind, name)); } }
            else if !FRAME.iter().any(|f| f.1 == name) { settings.insert(name, (kind, len)); }
        }
        let list = |n: &str, k: &str, len: usize| if len > 0 { format!("  {k} {n}[{len}];\n") } else { format!("  {k} {n};\n") };
        let mut head = String::from("#version 460 core\n"); if let Ok(s) = std::env::var("SALT") { head += &format!("#define SALT {s}\n"); } // for checks: something the driver has not seen before
        for (k, v) in defines { head += &format!("#define {k} {v}\n"); }
        head += "layout(std140, binding = 0) uniform Frame {\n";
        for (k, n, len) in FRAME { head += &list(n, k, *len); }
        head += "};\n";
        if !settings.is_empty() {
            head += "layout(std140, binding = 1) uniform Mat {\n";
            for (n, (k, len)) in &settings { head += &list(n, k, *len); }
            head += "};\n";
        }
        // Some pictures are the same for all: they have places of their own.
        for (n, at) in [("tMoving", crate::shade::MOVING), ("tBlocks", crate::shade::BLOCKS), ("tShade", crate::shade::CORNERS), ("tDistance", crate::shade::DISTANCE), ("tDrops", crate::weather::DROPS), ("tFlows", crate::weather::FLOWS), ("tLamps", crate::lamps::SEEN), ("tBangs", crate::bangs::SEEN), ("tSmokes", crate::smoke::SEEN)] { if let Some(i) = samplers.iter().position(|s| s.1 == n) { let (k, n) = samplers.remove(i); head += &format!("layout(binding = {at}) uniform {k} {n};\n"); } }
        for (i, (k, n)) in samplers.iter().enumerate() { head += &format!("layout(binding = {i}) uniform {k} {n};\n"); }
        let own = if vs.contains("in vec3 position") { "" } else { "in vec3 position;\n" };
        unsafe {
            let (v, f) = (compile(gl::VERTEX_SHADER, &format!("{head}{own}{vs}"))?, compile(gl::FRAGMENT_SHADER, &format!("{head}{fs}"))?);
            let id = gl::CreateProgram();
            gl::AttachShader(id, v); gl::AttachShader(id, f);
            for (i, n) in ATTRIBUTES.iter().enumerate() { if !n.is_empty() { gl::BindAttribLocation(id, i as u32, CString::new(*n)?.as_ptr()); } }
            for (n, i) in SHARED { gl::BindAttribLocation(id, *i, CString::new(*n)?.as_ptr()); }
            gl::LinkProgram(id);
            gl::DeleteShader(v); gl::DeleteShader(f); // they go with the program
            Ok((id, (settings.iter().map(|(n, (_, len))| (n.clone(), *len)).collect(), samplers.into_iter().map(|s| s.1).collect())))
        }
    }

    fn finish(&self, id: u32, (settings, samplers): Parts, map: bool) -> Result<Program> {
        unsafe {
            // The driver works on it with threads of its own (GL_COMPLETION_STATUS); asking for anything else would wait for them.
            if crate::steps::hurried() { crate::steps::until(|| { let mut done = 0; gl::GetProgramiv(id, 0x91B1, &mut done); done != 0 || gl::GetError() != 0 }); }
            let mut ok = 0;
            gl::GetProgramiv(id, gl::LINK_STATUS, &mut ok);
            if ok == 0 { let (mut l, mut n) = ([0u32; 4], 0); gl::GetAttachedShaders(id, 4, &mut n, l.as_mut_ptr()); if let Some(w) = l[..n as usize].iter().find_map(|s| wrong(*s)) { bail!("{w}"); } }
            if ok == 0 { let (mut log, mut n) = (vec![0u8; 8192], 0); gl::GetProgramInfoLog(id, 8192, &mut n, log.as_mut_ptr() as *mut _); bail!("link: {}", String::from_utf8_lossy(&log[..n as usize])); }
            let (members, size) = layout(id, "Mat", settings.iter().map(|(n, len)| (n.as_str(), *len)))?;
            let (frame, frame_size) = layout(id, "Frame", FRAME.iter().map(|f| (f.1, f.2)))?;
            Ok(Program { id, era: std::cell::Cell::new(0), map, members: Rc::new(members), size, frame: Rc::new(frame), frame_size, samplers })
        }
    }
}

unsafe fn layout<'a>(id: u32, block: &str, names: impl Iterator<Item = (&'a str, usize)>) -> Result<(HashMap<String, Member>, usize)> {
    unsafe {
        let mut out = HashMap::new();
        let b = gl::GetProgramResourceIndex(id, gl::UNIFORM_BLOCK, CString::new(block)?.as_ptr());
        if b == gl::INVALID_INDEX { return Ok((out, 0)); }
        let (mut size, mut n) = (0, 0);
        gl::GetProgramResourceiv(id, gl::UNIFORM_BLOCK, b, 1, &gl::BUFFER_DATA_SIZE, 1, &mut n, &mut size);
        for (name, len) in names {
            let full = if len > 0 { format!("{name}[0]") } else { name.to_string() };
            let i = gl::GetProgramResourceIndex(id, gl::UNIFORM, CString::new(full)?.as_ptr());
            if i == gl::INVALID_INDEX { continue; }
            let (props, mut v) = ([gl::OFFSET, gl::TYPE, gl::ARRAY_STRIDE, gl::MATRIX_STRIDE], [0i32; 4]);
            gl::GetProgramResourceiv(id, gl::UNIFORM, i, 4, props.as_ptr(), 4, &mut n, v.as_mut_ptr());
            let (columns, rows, whole) = match v[1] as u32 {
                gl::FLOAT => (1, 1, false), gl::FLOAT_VEC2 => (1, 2, false), gl::FLOAT_VEC3 => (1, 3, false), gl::FLOAT_VEC4 => (1, 4, false), gl::FLOAT_MAT3 => (3, 3, false), gl::FLOAT_MAT4 => (4, 4, false),
                gl::INT | gl::BOOL => (1, 1, true), gl::INT_VEC2 => (1, 2, true), gl::INT_VEC3 => (1, 3, true), gl::INT_VEC4 => (1, 4, true), t => bail!("{name}: type {t:#x}"),
            };
            out.insert(name.to_string(), Member { offset: v[0] as usize, columns, rows, array: len, stride: v[2].max(0) as usize, matrix: v[3].max(0) as usize, whole });
        }
        Ok((out, size as usize))
    }
}

// ---- textures ------------------------------------------------------------------------------

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Wrap { Repeat, Clamp }

/// Sets how a texture is read. `mips` says whether smaller levels exist.
pub fn reading(id: u32, linear: bool, mips: bool, wrap: Wrap, sharp: f32) {
    unsafe {
        let (min, mag) = if linear { (if mips { gl::LINEAR_MIPMAP_LINEAR } else { gl::LINEAR }, gl::LINEAR) } else { (gl::NEAREST, gl::NEAREST) };
        let w = if wrap == Wrap::Repeat { gl::REPEAT } else { gl::CLAMP_TO_EDGE } as i32;
        gl::TextureParameteri(id, gl::TEXTURE_MIN_FILTER, min as i32); gl::TextureParameteri(id, gl::TEXTURE_MAG_FILTER, mag as i32);
        for k in [gl::TEXTURE_WRAP_S, gl::TEXTURE_WRAP_T, gl::TEXTURE_WRAP_R] { gl::TextureParameteri(id, k, w); }
        if sharp > 1.0 { gl::TextureParameterf(id, 0x84FE, sharp); } // anisotropy
    }
}

pub fn create(target: u32) -> u32 { let mut id = 0; unsafe { gl::CreateTextures(target, 1, &mut id); gl::PixelStorei(gl::UNPACK_ALIGNMENT, 1); } id }

/// One colour, for places where a material has no picture.
pub fn solid(c: [u8; 4]) -> u32 {
    let id = create(gl::TEXTURE_2D);
    unsafe { gl::TextureStorage2D(id, 1, gl::RGBA8, 1, 1); gl::TextureSubImage2D(id, 0, 0, 0, 1, 1, gl::RGBA, gl::UNSIGNED_BYTE, c.as_ptr() as *const _); }
    reading(id, false, false, Wrap::Repeat, 0.0);
    id
}

/// How the game's texture formats are called here: internal format, and whether they come in blocks.
fn format(name: &str, srgb: bool) -> Option<(u32, bool)> {
    Some(match (name, srgb) {
        ("bc1", false) => (0x83F1, true), ("bc1", true) => (0x8C4D, true), ("bc3", false) => (0x83F3, true), ("bc3", true) => (0x8C4F, true), ("bc4", _) => (gl::COMPRESSED_RED_RGTC1, true), ("bc5", _) => (gl::COMPRESSED_RG_RGTC2, true),
        ("bc6h", _) => (gl::COMPRESSED_RGB_BPTC_UNSIGNED_FLOAT, true), ("bc7", false) => (gl::COMPRESSED_RGBA_BPTC_UNORM, true), ("bc7", true) => (gl::COMPRESSED_SRGB_ALPHA_BPTC_UNORM, true),
        ("rgba8" | "bgra8", false) => (gl::RGBA8, false), ("rgba8" | "bgra8", true) => (gl::SRGB8_ALPHA8, false), ("r8", _) => (gl::R8, false), ("rgba16f", _) => (gl::RGBA16F, false), _ => return None,
    })
}

pub struct Picture<'a> { pub format: &'a str, pub srgb: bool, pub cube: bool, pub mips: Vec<(i32, i32, &'a [u8])> }

/// Hands the game's own compressed blocks to the graphics card; nothing is decoded or resized on the way.
pub fn upload(p: &Picture, sharp: f32) -> Option<u32> {
    let (inner, packed) = format(p.format, p.srgb)?;
    let (&(w, h, _), alone) = (p.mips.first()?, matches!(p.format, "rgba8" | "bgra8"));
    let id = create(if p.cube { gl::TEXTURE_CUBE_MAP } else { gl::TEXTURE_2D });
    let levels = if alone { 32 - (w.max(h) as u32).leading_zeros() as i32 } else if packed { p.mips.len() as i32 } else { 1 };
    unsafe {
        gl::TextureStorage2D(id, levels, inner, w, h);
        for (i, &(w, h, data)) in p.mips.iter().enumerate().take(if packed { p.mips.len() } else { 1 }) {
            let (i, all) = (i as i32, data.as_ptr() as *const _);
            crate::steps::pause();
            if !p.cube && packed && crate::steps::hurried() && data.len() > 1 << 20 && h % 4 == 0 {
                let row = data.len() / (h as usize / 4); let some = ((1 << 20) / row).max(1);
                for (k, d) in data.chunks(row * some).enumerate() { gl::CompressedTextureSubImage2D(id, i, 0, (k * some * 4) as i32, w, (d.len() / row * 4) as i32, inner, d.len() as i32, d.as_ptr() as *const _); crate::steps::pause(); }
            }
            else if p.cube { gl::CompressedTextureSubImage3D(id, i, 0, 0, 0, w, h, 6, inner, data.len() as i32, all); }
            else if packed { gl::CompressedTextureSubImage2D(id, i, 0, 0, w, h, inner, data.len() as i32, all); }
            else { let (f, t) = match p.format { "bgra8" => (gl::BGRA, gl::UNSIGNED_BYTE), "rgba8" => (gl::RGBA, gl::UNSIGNED_BYTE), "r8" => (gl::RED, gl::UNSIGNED_BYTE), _ => (gl::RGBA, gl::HALF_FLOAT) }; gl::TextureSubImage2D(id, i, 0, 0, w, h, f, t, all); }
        }
        if alone { gl::GenerateTextureMipmap(id); }
    }
    reading(id, true, levels > 1, if p.cube { Wrap::Clamp } else { Wrap::Repeat }, sharp);
    Some(id)
}

/// Layers of blocks, all levels one after the other.
pub fn layered(inner: u32, w: i32, h: i32, depth: i32, levels: &[&[u8]]) -> u32 {
    let id = create(gl::TEXTURE_2D_ARRAY);
    unsafe {
        gl::TextureStorage3D(id, levels.len() as i32, inner, w, h, depth);
        for (i, d) in levels.iter().enumerate() {
            let layer = d.len() / depth as usize; let some = ((1 << 20) / layer.max(1)).max(1);
            for (k, d) in d.chunks(layer * some).enumerate() { gl::CompressedTextureSubImage3D(id, i as i32, 0, 0, (k * some) as i32, (w >> i).max(1), (h >> i).max(1), (d.len() / layer) as i32, inner, d.len() as i32, d.as_ptr() as *const _); crate::steps::pause(); }
        }
    }
    reading(id, true, levels.len() > 1, Wrap::Clamp, 0.0);
    id
}

pub fn volume(inner: u32, kind: u32, [w, h, d]: [i32; 3], data: &[u8], linear: bool) -> u32 {
    let id = create(gl::TEXTURE_3D);
    unsafe { gl::TextureStorage3D(id, 1, inner, w, h, d); let layer = data.len() / d as usize; let some = ((1 << 20) / layer.max(1)).max(1); for (k, x) in data.chunks(layer * some).enumerate() { gl::TextureSubImage3D(id, 0, 0, 0, (k * some) as i32, w, h, (x.len() / layer) as i32, kind, gl::UNSIGNED_BYTE, x.as_ptr() as *const _); crate::steps::pause(); } }
    reading(id, linear, false, Wrap::Clamp, 0.0);
    id
}

thread_local!(static OLD: RefCell<(Vec<u32>, Vec<u32>)> = const { RefCell::new((vec![], vec![])) });
/// Puts textures and buffers aside that nobody needs any more: a whole map at once would hold up the picture.
pub fn discard(textures: &[u32], buffers: &[u32]) { OLD.with_borrow_mut(|o| { o.0.extend(textures); o.1.extend(buffers); }); }
/// Gives back some of what was put aside.
pub fn empty(some: usize) { OLD.with_borrow_mut(|o| { let (a, b) = (o.0.len().saturating_sub(some), o.1.len().saturating_sub(some)); let (t, u) = (o.0.split_off(a), o.1.split_off(b)); drop_textures(&t); if !u.is_empty() { unsafe { gl::DeleteBuffers(u.len() as i32, u.as_ptr()); } } }); }

/// Whether nothing is waiting to be given back.
pub fn clean() -> bool { OLD.with_borrow(|o| o.0.is_empty() && o.1.is_empty()) }

pub fn drop_textures(ids: &[u32]) { if !ids.is_empty() { unsafe { gl::DeleteTextures(ids.len() as i32, ids.as_ptr()) } } }

// ---- how long things take --------------------------------------------------------------------

thread_local!(static TIMES: RefCell<Vec<(&'static str, u32)>> = const { RefCell::new(vec![]) });
fn timed() -> bool { static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new(); *ON.get_or_init(|| std::env::var_os("GPU").is_some()) }
/// With GPU in the environment: notes when the graphics card gets here. The time since the note before counts for `name`.
pub fn mark(name: &'static str) { if timed() { let mut q = 0; unsafe { gl::GenQueries(1, &mut q); gl::QueryCounter(q, gl::TIMESTAMP); } TIMES.with_borrow_mut(|t| t.push((name, q))); } }
/// Milliseconds of the graphics card for each name, the middle of all pictures so far.
pub fn times() {
    let l = TIMES.take(); let mut by: Vec<(&str, Vec<f64>)> = vec![]; let mut before = 0u64;
    for (n, q) in l { let mut t = 0u64; unsafe { gl::GetQueryObjectui64v(q, gl::QUERY_RESULT, &mut t); gl::DeleteQueries(1, &q); } if !n.is_empty() && before > 0 { let ms = (t - before) as f64 / 1e6; match by.iter_mut().find(|b| b.0 == n) { Some(b) => b.1.push(ms), None => by.push((n, vec![ms])) } } before = t; }
    let mut all = 0.0; for (n, v) in &mut by { v.sort_by(f64::total_cmp); let m = v[v.len() / 2]; all += m; println!("  {n:<12} {m:.2} ms"); } if all > 0.0 { println!("  altogether   {all:.2} ms"); }
}

// ---- buffers and targets -------------------------------------------------------------------

pub fn buffer(bytes: &[u8]) -> u32 {
    let mut id = 0;
    unsafe { gl::CreateBuffers(1, &mut id); gl::NamedBufferStorage(id, bytes.len().max(16) as isize, if bytes.is_empty() { std::ptr::null() } else { bytes.as_ptr() as *const _ }, 0); }
    id
}

/// Memory the processor writes and the graphics card reads, split into parts so that neither waits for the other.
pub struct Stream { pub id: u32, at: *mut u8, size: usize, used: usize, part: usize, fences: [gl::types::GLsync; 3] }

impl Stream {
    pub fn new(size: usize) -> Stream {
        let mut id = 0;
        unsafe {
            let flags = gl::MAP_WRITE_BIT | gl::MAP_PERSISTENT_BIT | gl::MAP_COHERENT_BIT;
            gl::CreateBuffers(1, &mut id); gl::NamedBufferStorage(id, (size * 3) as isize, std::ptr::null(), flags);
            let at = gl::MapNamedBufferRange(id, 0, (size * 3) as isize, flags) as *mut u8;
            Stream { id, at, size, used: 0, part: 0, fences: [std::ptr::null(); 3] }
        }
    }
    /// To be called once per picture shown.
    pub fn next(&mut self) {
        unsafe {
            self.fences[self.part] = gl::FenceSync(gl::SYNC_GPU_COMMANDS_COMPLETE, 0);
            self.part = (self.part + 1) % 3; self.used = 0;
            let f = std::mem::replace(&mut self.fences[self.part], std::ptr::null());
            if !f.is_null() { while gl::ClientWaitSync(f, gl::SYNC_FLUSH_COMMANDS_BIT, 1_000_000) == gl::TIMEOUT_EXPIRED {} gl::DeleteSync(f); }
        }
    }
    /// Copies bytes in and returns where they are in the buffer.
    pub fn put(&mut self, bytes: &[u8], align: usize) -> usize {
        let at = self.used.next_multiple_of(align);
        if at + bytes.len() > self.size { return self.part * self.size; } // too much for one picture: what is there stands
        unsafe { std::ptr::copy_nonoverlapping(bytes.as_ptr(), self.at.add(self.part * self.size + at), bytes.len()); }
        self.used = at + bytes.len();
        self.part * self.size + at
    }
}

pub struct Target { pub samples: i32, pub id: u32, pub w: i32, pub h: i32, pub color: u32, pub depth: u32, many: Option<(u32, u32, u32)> }

impl Target {
    pub fn new(w: i32, h: i32, inner: u32, linear: bool, mips: bool) -> Target {
        let color = create(gl::TEXTURE_2D);
        let levels = if mips { 32 - (w.max(h) as u32).leading_zeros() as i32 } else { 1 };
        let mut id = 0;
        unsafe { gl::TextureStorage2D(color, levels, inner, w, h); gl::CreateFramebuffers(1, &mut id); gl::NamedFramebufferTexture(id, gl::COLOR_ATTACHMENT0, color, 0); }
        reading(color, linear, mips, Wrap::Clamp, 0.0);
        Target { samples: 1, id, w, h, color, depth: 0, many: None }
    }
    /// With depth, and drawn with several samples per pixel; `resolve` turns them into textures.
    pub fn scene(w: i32, h: i32, samples: i32) -> Target {
        let mut t = Target::new(w, h, gl::RGBA16F, true, false); t.samples = samples;
        t.depth = create(gl::TEXTURE_2D);
        let (mut id, mut b) = (0, [0u32; 2]);
        unsafe {
            gl::TextureStorage2D(t.depth, 1, gl::DEPTH24_STENCIL8, w, h); gl::NamedFramebufferTexture(t.id, gl::DEPTH_STENCIL_ATTACHMENT, t.depth, 0);
            // Textures, so that the samples themselves can be read: distances are wanted long before the picture is finished.
            gl::CreateTextures(gl::TEXTURE_2D_MULTISAMPLE, 2, b.as_mut_ptr());
            gl::TextureStorage2DMultisample(b[0], samples, gl::RGBA16F, w, h, 1); gl::TextureStorage2DMultisample(b[1], samples, gl::DEPTH24_STENCIL8, w, h, 1);
            gl::CreateFramebuffers(1, &mut id);
            gl::NamedFramebufferTexture(id, gl::COLOR_ATTACHMENT0, b[0], 0); gl::NamedFramebufferTexture(id, gl::DEPTH_STENCIL_ATTACHMENT, b[1], 0);
        }
        reading(t.depth, false, false, Wrap::Clamp, 0.0);
        t.many = Some((id, b[0], b[1]));
        t
    }
    /// The samples of its depth.
    pub fn depths(&self) -> u32 { self.many.map_or(self.depth, |m| m.2) }
    /// The finished colours, and the depth only if somebody is going to look at it.
    pub fn finish(&self, depth: bool) { unsafe { gl::BlitNamedFramebuffer(self.drawn(), self.id, 0, 0, self.w, self.h, 0, 0, self.w, self.h, gl::COLOR_BUFFER_BIT | if depth { gl::DEPTH_BUFFER_BIT } else { 0 }, gl::NEAREST); } }
    pub fn drawn(&self) -> u32 { self.many.map_or(self.id, |m| m.0) }
    pub fn bind(&self) { unsafe { gl::BindFramebuffer(gl::FRAMEBUFFER, self.drawn()); gl::Viewport(0, 0, self.w, self.h); } }
    /// Copies the samples into another target of the same size, or into its own textures.
    pub fn resolve(&self, to: &Target) { unsafe { gl::BlitNamedFramebuffer(self.drawn(), to.id, 0, 0, self.w, self.h, 0, 0, self.w, self.h, gl::COLOR_BUFFER_BIT | if to.depth != 0 { gl::DEPTH_BUFFER_BIT } else { 0 }, gl::NEAREST); } }
}

impl Drop for Target {
    fn drop(&mut self) {
        unsafe {
            gl::DeleteFramebuffers(1, &self.id);
            if let Some((f, a, b)) = self.many { gl::DeleteFramebuffers(1, &f); gl::DeleteTextures(2, [a, b].as_ptr()); }
        }
        drop_textures(&[self.color, self.depth]);
    }
}

/// Draws one triangle that covers the whole target.
pub struct Screen { vao: u32, square: u32, points: [u32; 2] }
impl Screen {
    pub fn new() -> Screen {
        let make = |points: &[f32]| {
        let (mut vao, b) = (0, buffer(&points.iter().flat_map(|f| f.to_ne_bytes()).collect::<Vec<_>>()));
        unsafe { gl::CreateVertexArrays(1, &mut vao); gl::VertexArrayVertexBuffer(vao, 0, b, 0, 12); gl::EnableVertexArrayAttrib(vao, 0); gl::VertexArrayAttribFormat(vao, 0, 3, gl::FLOAT, gl::FALSE, 0); gl::VertexArrayAttribBinding(vao, 0, 0); }
        (vao, b) };
        let (a, b) = (make(&[-1.0, -1.0, 0.0, 3.0, -1.0, 0.0, -1.0, 3.0, 0.0]), make(&[-1.0, -1.0, 0.0, 1.0, -1.0, 0.0, -1.0, 1.0, 0.0, 1.0, 1.0, 0.0]));
        Screen { vao: a.0, square: b.0, points: [a.1, b.1] }
    }
    /// For one that was needed only once.
    pub fn done(self) { unsafe { gl::DeleteVertexArrays(2, [self.vao, self.square].as_ptr()); gl::DeleteBuffers(2, self.points.as_ptr()); } }
    /// A square from -1 to 1, for shaders that place it themselves.
    pub fn square(&self) { unsafe { gl::BindVertexArray(self.square); gl::DrawArrays(gl::TRIANGLE_STRIP, 0, 4); } }
    pub fn draw(&self) { unsafe { gl::BindVertexArray(self.vao); gl::DrawArrays(gl::TRIANGLES, 0, 3); } }
}

/// Many small squares drawn at once, each with its own numbers.
pub struct Cards { vao: u32, corners: u32, pub stride: usize, pub program: Rc<Program>, pub block: Block }

impl Cards {
    pub fn new(programs: &mut Programs, vertex: &str, fragment: &str, defines: &Defines, fields: &[(&str, i32)]) -> Result<Cards> {
        let program = programs.get(vertex, fragment, defines)?;
        let (mut vao, corners, mut at) = (0, buffer(&[-1f32, 1.0, 0.0, -1.0, -1.0, 0.0, 1.0, 1.0, 0.0, 1.0, -1.0, 0.0].iter().flat_map(|f| f.to_ne_bytes()).collect::<Vec<_>>()), 0);
        unsafe {
            gl::CreateVertexArrays(1, &mut vao);
            gl::VertexArrayVertexBuffer(vao, 0, corners, 0, 12); gl::EnableVertexArrayAttrib(vao, 0); gl::VertexArrayAttribFormat(vao, 0, 3, gl::FLOAT, gl::FALSE, 0); gl::VertexArrayAttribBinding(vao, 0, 0);
            for (n, size) in fields { let l = place_of(n); gl::EnableVertexArrayAttrib(vao, l); gl::VertexArrayAttribFormat(vao, l, *size, gl::FLOAT, gl::FALSE, at * 4); gl::VertexArrayAttribBinding(vao, l, 1); at += *size as u32; }
            gl::VertexArrayBindingDivisor(vao, 1, 1);
        }
        Ok(Cards { vao, corners, stride: at as usize, block: program.block(), program })
    }

    /// Draws one square for every `stride` numbers. Blending is up to the caller.
    pub fn draw(&self, stream: &mut Stream, numbers: &[f32], texture: &dyn Fn(&str) -> u32) {
        if numbers.is_empty() { return; }
        let bytes = |f: &[f32]| unsafe { std::slice::from_raw_parts(f.as_ptr() as *const u8, f.len() * 4) };
        let (block, at) = (stream.put(&self.block.bytes, 256), stream.put(bytes(numbers), 16));
        unsafe {
            gl::UseProgram(self.program.id); gl::BindBufferRange(gl::UNIFORM_BUFFER, 1, stream.id, block as isize, self.block.bytes.len() as isize);
            for (i, n) in self.program.samplers.iter().enumerate() { gl::BindTextureUnit(i as u32, texture(n)); }
            gl::VertexArrayVertexBuffer(self.vao, 1, stream.id, at as isize, self.stride as i32 * 4);
            gl::BindVertexArray(self.vao); gl::DrawArraysInstanced(gl::TRIANGLE_STRIP, 0, 4, (numbers.len() / self.stride) as i32);
        }
    }
}
impl Drop for Cards { fn drop(&mut self) { unsafe { gl::DeleteVertexArrays(1, &self.vao); gl::DeleteBuffers(1, &self.corners); } } }

/// Square fields of distances, sixteen bits each, one layer after the other.
pub fn fields(side: i32, layers: i32, data: &[u8]) -> u32 {
    let id = create(gl::TEXTURE_2D_ARRAY); let mips = 32 - (side as u32).leading_zeros() as i32;
    unsafe { gl::TextureStorage3D(id, mips, gl::R16, side, side, layers); gl::PixelStorei(gl::UNPACK_ALIGNMENT, 2); gl::TextureSubImage3D(id, 0, 0, 0, 0, side, side, layers, gl::RED, gl::UNSIGNED_SHORT, data.as_ptr() as *const _); gl::PixelStorei(gl::UNPACK_ALIGNMENT, 1); gl::GenerateTextureMipmap(id); }
    reading(id, true, true, Wrap::Clamp, 4.0);
    id
}

/// Numbers for shaders to look up, four in a texel.
pub fn numbers(w: i32, h: i32, data: &[f32]) -> u32 {
    let id = create(gl::TEXTURE_2D);
    unsafe { gl::TextureStorage2D(id, 1, gl::RGBA32F, w, h); gl::TextureSubImage2D(id, 0, 0, 0, w, h, gl::RGBA, gl::FLOAT, data.as_ptr() as *const _); }
    reading(id, false, false, Wrap::Clamp, 0.0);
    id
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Over { Alpha, Add, Premultiplied, Doubled }
/// Things one can see through: they are drawn over what is there and hide nothing behind them.
pub fn see_through(o: Over) {
    unsafe {
        gl::Enable(gl::DEPTH_TEST); gl::DepthFunc(gl::LEQUAL); gl::DepthMask(0); gl::Disable(gl::CULL_FACE); gl::Enable(gl::BLEND);
        match o { Over::Alpha => gl::BlendFuncSeparate(gl::SRC_ALPHA, gl::ONE_MINUS_SRC_ALPHA, gl::ONE, gl::ONE_MINUS_SRC_ALPHA), Over::Add => gl::BlendFuncSeparate(gl::SRC_ALPHA, gl::ONE, gl::ONE, gl::ONE), Over::Premultiplied => gl::BlendFunc(gl::ONE, gl::ONE_MINUS_SRC_ALPHA), Over::Doubled => gl::BlendFunc(gl::DST_COLOR, gl::SRC_COLOR) }
    }
}

/// Graphics memory that this program may still take, in bytes. Windows also reserves ordinary memory for all of it, so there is never more than the computer can spare.
pub fn free() -> Option<u64> {
    let (budget, used) = room()?;
    // NVIDIA also tells what is really left next to all other programs.
    let mut kb = 0; unsafe { gl::GetIntegerv(0x9049, &mut kb); while gl::GetError() != 0 {} }
    let left = budget.saturating_sub(used); Some(if kb > 0 { left.min((kb as u64) << 10) } else { left }.min(crate::short::left().saturating_sub(crate::short::LEAVE)))
}
/// Graphics memory that Windows lets this program use at the moment, and how much of it is in use, in bytes. What goes beyond is moved to ordinary memory, and pictures stutter.
pub fn room() -> Option<(u64, u64)> {
    use windows::Win32::Graphics::Dxgi::*; use windows::core::Interface;
    unsafe {
        let f: IDXGIFactory1 = CreateDXGIFactory1().ok()?;
        // The card with the most memory of its own is the one that draws.
        let a = (0..8).map_while(|i| f.EnumAdapters1(i).ok()).max_by_key(|a| a.GetDesc1().map_or(0, |d| d.DedicatedVideoMemory))?;
        let mut m = DXGI_QUERY_VIDEO_MEMORY_INFO::default();
        a.cast::<IDXGIAdapter3>().ok()?.QueryVideoMemoryInfo(0, DXGI_MEMORY_SEGMENT_GROUP_LOCAL, &mut m).ok()?;
        Some((m.Budget, m.CurrentUsage))
    }
}
