//! Collects pictures into one file: every level from the chosen size down, smallest first.
use crate::files::{GameFiles, Texture};
use anyhow::{Context, Result};
use rayon::prelude::*;
use serde_json::{Value, json};
use std::collections::HashMap;
use std::io::Write;

struct Want { name: String, srgb: bool, max: usize }
/// Takes orders first and reads all of them at once in the end: that way every processor has something to do.
pub struct Pack<'a> { files: &'a GameFiles, index: HashMap<String, i64>, wants: Vec<Want> }

/// Slots whose pictures hold colours as a screen shows them.
fn shows_colour(slot: &str) -> bool { let Some(s) = slot.strip_prefix("g_t") else { return false }; s.starts_with("Color") || s == "Decal" || s == "TransmissiveColor" || s == "Layer2Color" || s.strip_prefix("Layer").is_some_and(|x| x.trim_start_matches(|c: char| c.is_ascii_digit()) == "Color") || s.starts_with("SelfIllum") && !s.starts_with("SelfIllumMask") }

impl<'a> Pack<'a> {
    pub fn new(files: &'a GameFiles) -> Pack<'a> { Pack { files, index: HashMap::new(), wants: vec![] } }

    fn place(&self, name: &str) -> Option<String> { let f = if name.ends_with("_c") { name.to_string() } else { format!("{name}_c") }; if f.contains('/') && self.files.has(&f) { return Some(f); } self.files.locate(f.rsplit('/').next()?.trim_end_matches(".vtex_c")).map(String::from) }

    /// Returns the picture's number in the pack, or -1 when the viewer has to do without it.
    pub fn add(&mut self, name: &str, slot: &str, srgb: Option<bool>, max: usize) -> i64 {
        if name.is_empty() { return -1; }
        let srgb = srgb.unwrap_or_else(|| shows_colour(slot));
        let key = format!("{name}{}", if srgb { "|s" } else { "" });
        if let Some(i) = self.index.get(&key) { return *i; }
        let good = self.place(name).filter(|f| self.files.read(f).is_some_and(|b| Texture::read(&b).map_err(|e| eprintln!("{name}: {e:#}")).is_ok()));
        let id = if let Some(f) = good { self.wants.push(Want { name: f, srgb, max }); self.wants.len() as i64 - 1 } else { -1 };
        self.index.insert(key, id);
        id
    }
    pub fn is_cube(&self, id: i64) -> bool { self.files.read(&self.wants[id as usize].name).and_then(|b| Texture::read(&b).ok().map(|t| t.cube)).unwrap_or(false) }

    /// Writes all of them and returns their descriptions and the size of the file.
    pub fn write(self, out: &std::path::Path) -> Result<(Vec<Value>, u64)> {
        let mut f = std::io::BufWriter::with_capacity(1 << 22, std::fs::File::create(out)?);
        let (mut pos, mut list) = (0u64, vec![]);
        for some in self.wants.chunks(32) {
            let done: Vec<Result<(Value, Vec<u8>)>> = some.par_iter().map(|w| {
                let b = self.files.read(&w.name).context("gone")?;
                let t = Texture::read(&b)?;
                let mut top = 0;
                while top + 1 < t.mips && t.width.max(t.height) >> top > w.max { top += 1; }
                let (mut bytes, mut mips) = (vec![], vec![]);
                for i in (top..t.mips).rev() { let d = t.mip(i)?; mips.push(json!({ "w": (t.width >> i).max(1), "h": (t.height >> i).max(1), "at": bytes.len(), "n": d.len() })); bytes.extend_from_slice(&d); }
                mips.reverse();
                Ok((json!({ "format": t.format, "srgb": w.srgb, "cube": t.cube, "layers": t.depth.max(1) * if t.cube { 6 } else { 1 }, "average": t.average.map(|x| (x as f64 * 1e4).round() / 1e4), "bytes": bytes.len(), "mips": mips }), bytes))
            }).collect();
            for r in done { let (mut v, b) = r?; v["offset"] = json!(pos); f.write_all(&b)?; pos += b.len() as u64; list.push(v); }
        }
        f.flush()?;
        Ok((list, pos))
    }
}
