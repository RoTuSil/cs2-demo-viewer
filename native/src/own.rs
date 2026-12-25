//! How each player has set up what is in front of their eyes: where the hands are, on which side, and the crosshair.
//! Newer demos hold it; a small program reads it from the first minutes of a demo, and the answer is kept.
use crate::demo::Meta;
use egui::{Color32, Painter, Pos2, Rect, Shape, Stroke, StrokeKind, pos2, vec2};
use serde::Deserialize;
use std::collections::HashMap;
use std::path::Path;

#[derive(Deserialize, Clone, Default, Debug)]
#[serde(default)]
pub struct Own { /// Angle of view of the hands, and how far they are to the right, ahead and up.
    pub view: Option<[f32; 4]>, pub cross: String, pub left: bool }

/// What is known about the players of a demo, by their Steam numbers. Reads the demo if nobody has yet.
pub fn read(home: &Path, meta: &Meta) -> HashMap<String, Own> {
    let f = home.join("cache/own").join(format!("{}.json", meta.id));
    if let Some(m) = std::fs::read(&f).ok().and_then(|b| serde_json::from_slice(&b).ok()) { return m; }
    let exe = home.join("bin/parse-own.exe"); if meta.game == "csgo" || !meta.file.is_file() || !exe.exists() { return HashMap::new(); }
    let Ok(o) = crate::movie::quiet(&exe).arg(&meta.file).stdin(std::process::Stdio::null()).stderr(std::process::Stdio::null()).output() else { return HashMap::new() };
    let Ok(m) = serde_json::from_slice::<HashMap<String, Own>>(&o.stdout) else { return HashMap::new() };
    let part = f.with_extension(format!("{}.part", std::process::id())); if std::fs::create_dir_all(f.parent().unwrap()).is_ok() && std::fs::write(&part, &o.stdout).is_ok() { let _ = std::fs::rename(part, f); }
    m
}

/// A crosshair, with sizes in pixels of a screen that is `high` pixels high.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Cross { pub style: u8, pub dot: bool, pub tee: bool, pub recoil: bool, pub color: [u8; 4], pub edge: [u8; 4], pub outline: u8, pub thick: f32, pub gap: f32, pub long: f32, pub limit: f32, pub split: f32, pub inner: f32, pub outer: f32, pub ratio: f32, pub high: f32 }
impl Default for Cross { fn default() -> Cross { Cross { style: 4, dot: false, tee: false, recoil: false, color: [50, 250, 50, 255], edge: [0, 0, 0, 255], outline: 1, thick: 2.0, gap: 4.0, long: 6.0, limit: 255.0, split: 7.0, inner: 1.0, outer: 1.0, ratio: 0.3, high: 1440.0 } } }

impl Cross {
    /// Reads the codes that the game shares crosshairs with: those of today ("CS" and 44 characters) and the three kinds before.
    pub fn parse(code: &str) -> Option<Cross> {
        const LETTERS: &[u8] = b"ABCDEFGHJKLMNOPQRSTUVWXYZabcdefhijkmnopqrstuvwxyz23456789";
        let old = code.starts_with("CSGO-"); let text: String = code[if old { 4 } else { 2.min(code.len()) }..].chars().filter(|c| *c != '-').collect(); let size = if old { 18 } else { 32 };
        if text.len() != if old { 25 } else { 44 } { return None; }
        let mut b = vec![0u8; size]; for c in text.bytes().rev() { let mut carry = LETTERS.iter().position(|l| *l == c)? as u32; for x in b.iter_mut().rev() { let v = *x as u32 * 57 + carry; *x = v as u8; carry = v >> 8; } }
        if b[1..].iter().fold(0u8, |s, x| s.wrapping_add(*x)) != b[0] { return None; }
        let four = |i: usize| [b[i], b[i + 1], b[i + 2], b[i + 3]]; let word = |i: usize| u16::from_le_bytes([b[i], b[i + 1]]) as f32; let long = |i: usize| u32::from_le_bytes(four(i)); let d = Cross::default();
        Some(match (old, b[1]) {
            (false, 1) => { let s = long(18); Cross { style: (b[4] & 31).min(9), recoil: b[4] & 32 != 0, dot: b[4] & 64 != 0, tee: b[4] & 128 != 0, color: four(5), edge: four(9), outline: (b[13] >> 6).min(2), thick: (b[13] & 63).min(32) as f32, gap: i16::from_le_bytes([b[14], b[15]]) as f32, long: b[16] as f32, limit: b[17] as f32, split: (s & 127) as f32, inner: ((s >> 7) & 127).min(100) as f32 / 100.0, outer: (((s >> 14) & 127).min(70) + 30) as f32 / 100.0, ratio: ((s >> 21) & 127).min(100) as f32 / 100.0, high: word(2).max(240.0) } }
            (true, 3 | 4) => { let s = long(10); Cross { style: (b[2] & 15).min(8), recoil: b[2] & 16 != 0, dot: b[2] & 64 != 0, tee: b[2] & 128 != 0, color: four(3), edge: d.edge, outline: if b[1] == 3 { b[2] >> 5 & 1 } else { ((s >> 28) & 3).min(2) as u8 }, thick: ((s >> 23) & 31) as f32, gap: b[7] as f32, long: b[8] as f32, limit: b[9] as f32, split: (s & 127) as f32, inner: ((s >> 7) & 31) as f32 / 20.0, outer: (((s >> 12) & 15) + 6) as f32 / 20.0, ratio: ((s >> 16) & 127) as f32 / 100.0, high: word(14).max(240.0) } }
            // The oldest ones count in units of a screen with 480 lines, and their gap begins four pixels from the middle.
            (true, 1) => { let set = [[255u8, 0, 0], [0, 255, 0], [255, 255, 0], [0, 0, 255], [0, 255, 255]]; let k = (b[10] & 7) as usize; let c = set.get(k).copied().unwrap_or([b[4], b[5], b[6]]); Cross { style: ((b[13] & 15) >> 1).min(5), dot: b[13] & 16 != 0, tee: b[13] & 128 != 0, recoil: b[8] & 128 != 0, color: [c[0], c[1], c[2], if b[13] & 64 != 0 { b[7] } else { 200 }], edge: d.edge, outline: (b[10] >> 3) & 1, thick: (b[12] as f32 / 5.0).max(1.0), gap: (4.0 + b[2] as i8 as f32 / 10.0).max(0.0), long: b[14] as f32 / 5.0, limit: 255.0, split: (b[8] & 7) as f32, inner: (b[10] >> 4) as f32 / 10.0, outer: (b[11] & 15) as f32 / 10.0, ratio: (b[11] >> 4) as f32 / 10.0, high: 960.0 } }
            _ => return None,
        })
    }

    /// Draws it in the middle of a picture. `spread` is how far shots may stray right now, in the crosshair's own pixels; only some styles show it.
    pub fn draw(&self, p: &Painter, r: Rect, spread: f32) {
        let k = r.height() / self.high; let one = 1.0 / p.pixels_per_point(); let whole = |v: f32| (v / one).round() * one; // whole pixels, or it would look blurred
        let c = Color32::from_rgba_unmultiplied(self.color[0], self.color[1], self.color[2], self.color[3]); let e = Color32::from_rgba_unmultiplied(self.edge[0], self.edge[1], self.edge[2], self.edge[3]);
        let mid = pos2(whole(r.center().x), whole(r.center().y)); let t = whole(self.thick * k).max(one); let half = (t / one / 2.0).floor() * one; let long = whole(self.long * k); let line = if self.outline > 0 { whole((self.high / 1080.0).max(1.0) * k).max(one) } else { 0.0 };
        let moves = matches!(self.style, 0 | 1 | 2 | 5 | 7); let gap = whole((self.gap + if moves { spread.min(self.limit) } else { 0.0 }) * k);
        let bar = |x: f32, y: f32, w: f32, h: f32, c: Color32| { if w <= 0.0 || h <= 0.0 || c.a() == 0 { return; } let b = Rect::from_min_size(mid + vec2(x, y), vec2(w, h)); if line > 0.0 { let o = if self.outline == 2 { Rect::from_min_max(b.min, b.max + vec2(line, line)) } else { b.expand(line) }; p.rect_filled(o, 0, e.gamma_multiply(c.a() as f32 / 255.0)); } p.rect_filled(b, 0, c); };
        let four = |from: f32, long: f32, c: Color32| { bar(from + t - half, -half, long, t, c); bar(-half - from - long, -half, long, t, c); bar(-half, from + t - half, t, long, c); if !self.tee { bar(-half, -half - from - long, t, long, c); } };
        match self.style {
            6 => {}
            1 | 3 => { let q = gap.max(t); if line > 0.0 { p.circle_stroke(mid, q, Stroke::new(t + 2.0 * line, e)); } p.circle_stroke(mid, q, Stroke::new(t, c)); }
            8 => { let q = Rect::from_center_size(mid, vec2(2.0, 2.0) * gap.max(t)); if line > 0.0 { p.rect_stroke(q, 0, Stroke::new(t + 2.0 * line, e), StrokeKind::Middle); } p.rect_stroke(q, 0, Stroke::new(t, c), StrokeKind::Middle); }
            // Four corners of a square.
            7 | 9 => for (x, y) in [(-1.0f32, -1.0f32), (1.0, -1.0), (-1.0, 1.0), (1.0, 1.0)] {
                let (q, l) = (gap + t, (gap * self.ratio.clamp(0.15, 1.0)).max(t)); let at: [Pos2; 3] = [mid + vec2(x * q, y * (q - l)), mid + vec2(x * q, y * q), mid + vec2(x * (q - l), y * q)];
                if line > 0.0 { p.add(Shape::line(at.to_vec(), Stroke::new(t + 2.0 * line, e))); } p.add(Shape::line(at.to_vec(), Stroke::new(t, c)));
            },
            // Once shots stray far enough, the bars of the oldest style come apart: their inner part stays.
            2 if spread > self.split && self.split > 0.0 => { let inner = whole(long * (1.0 - self.ratio)); four(whole(self.gap * k), inner, c.gamma_multiply(self.inner)); four(gap + inner, long - inner, c.gamma_multiply(self.outer)); }
            _ => four(gap, long, c),
        }
        if self.dot || self.style == 6 { bar(-half, -half, t, t, c); }
    }
}
