//! Which rank Valve's matchmaking gave everybody: what they came with, and what the match made of it. The pictures are the game's own, drawn from its outlines.
use crate::demo::Meta;
use crate::lang::Says;
use crate::ui::{HIT, TEXT, bold, line, plain};
use egui::{Align2, Color32, ColorImage, Context, Painter, Rect, Shape, Stroke, TextureFilter, TextureHandle, TextureOptions, pos2, vec2};
use serde::Deserialize;
use std::collections::HashMap;
use std::path::Path;
use std::sync::mpsc::{Receiver, TryRecvError, channel};
use std::sync::{Arc, Mutex};

#[derive(Deserialize, Clone, Copy, Default, Debug, PartialEq)]
#[serde(default)]
pub struct Rank { /// 6 and 12: competitive, 7: wingman, 11: premier.
    pub kind: i32, /// 1 to 18, or points in premier. 0: none.
    pub rank: i32, pub wins: i32, /// What it was after the match, where the demo reaches that far.
    pub after: Option<i32> }

const NAMES: [Says; 18] = [Says("Silver I", "4급 은장"), Says("Silver II", "3급 은장"), Says("Silver III", "2급 은장"), Says("Silver IV", "1급 은장"), Says("Silver Elite", "엘리트 은장"), Says("Silver Elite Master", "엘리트 마스터 은장"), Says("Gold Nova I", "3급 금장 샛별"), Says("Gold Nova II", "2급 금장 샛별"), Says("Gold Nova III", "1급 금장 샛별"), Says("Gold Nova Master", "마스터 금장 샛별"),
    Says("Master Guardian I", "2급 수호 대장"), Says("Master Guardian II", "1급 수호 대장"), Says("Master Guardian Elite", "특급 수호 대장"), Says("Distinguished Master Guardian", "공훈 수호 대장"), Says("Legendary Eagle", "전설의 독수리"), Says("Legendary Eagle Master", "마스터 전설의 독수리"), Says("Supreme Master First Class", "슈프림 마스터 퍼스트 클래스"), Says("The Global Elite", "글로벌 엘리트")];
/// The colours of the points in premier, a new one every 5000, as the game has them.
const TIERS: [Color32; 7] = [Color32::from_rgb(0xb0, 0xc3, 0xd9), Color32::from_rgb(0x8c, 0xc6, 0xff), Color32::from_rgb(0x6a, 0x7d, 0xff), Color32::from_rgb(0xc1, 0x66, 0xff), Color32::from_rgb(0xf0, 0x3c, 0xff), Color32::from_rgb(0xeb, 0x4b, 0x4b), Color32::from_rgb(0xff, 0xd7, 0x00)];

/// 15234 as "15" and ",234".
fn parts(n: i32) -> (String, String) { if n < 1000 { (String::new(), n.to_string()) } else { ((n / 1000).to_string(), format!(",{:03}", n % 1000)) } }

impl Rank {
    fn premier(&self) -> bool { self.kind == 11 }
    pub fn mode(&self) -> &'static str { match self.kind { 11 => tr!("Premier", "프리미어"), 7 => tr!("Wingman", "윙맨"), _ => tr!("Competitive", "경쟁") } }
    /// Too few wins for a rank yet. With enough of them, having none means that it has expired.
    fn early(&self) -> bool { self.wins < if self.kind == 12 { 2 } else { 10 } }
    fn call(&self, n: i32) -> String {
        if n <= 0 { return if self.early() { tr!("no rank yet", "랭크 없음") } else { tr!("rank expired", "랭크 만료") }.into(); }
        if self.premier() { let (a, b) = parts(n); return a + &b; } NAMES.get(n as usize - 1).map_or(n.to_string(), |s| s.now().into())
    }
    pub fn name(&self) -> String { self.call(self.rank) }
    pub fn later(&self) -> Option<String> { self.after.map(|n| self.call(n)) }
    /// How much it went up or down. Nothing where there was no rank before or after.
    pub fn change(&self) -> i32 { self.after.filter(|a| *a > 0 && self.rank > 0).map_or(0, |a| a - self.rank) }
    /// All there is to say about it.
    pub fn told(&self) -> String {
        let mut t = format!("{}  {}", self.mode(), self.name()); t += "\n"; t += &if self.kind == 12 { trf!("Wins on this map: {}", "이 맵에서 {}승", self.wins) } else { trf!("Wins: {}", "{}승", self.wins) };
        if let Some(n) = self.later() { let c = self.change(); t += "\n"; t += &if self.after == Some(self.rank) { tr!("Not changed by this match", "이 경기로 바뀌지 않음").into() } else if self.premier() && c != 0 { trf!("After this match: {n} ({c:+})", "경기 후 {n} ({c:+})") } else { trf!("After this match: {n}", "경기 후 {n}") }; }
        t
    }
    fn picture(&self) -> String {
        if self.premier() { return format!("icons/ui/premier_rating_bg_large{}", if self.rank > 0 { "" } else { "_none" }); }
        let kind = if self.kind == 7 { "wingman" } else { "skillgroup" }; let which = if self.rank > 0 { self.rank.to_string() } else if self.early() { "_none".into() } else { "_expired".into() }; format!("icons/skillgroups/{kind}{which}")
    }
}

/// What a demo says about ranks, by Steam numbers. Only its beginning and its end are read, so it does not matter whether it was parsed before there were ranks here.
pub fn read(home: &Path, meta: &Meta) -> HashMap<String, Rank> {
    let f = home.join("cache/ranks").join(format!("{}.json", meta.id)); if let Some(m) = std::fs::read(&f).ok().and_then(|b| serde_json::from_slice(&b).ok()) { return m; } if !meta.file.is_file() { return HashMap::new(); }
    let mut best: Option<(HashMap<String, Rank>, Vec<u8>)> = None;
    for exe in if meta.game == "csgo" { vec!["parse-csgo.exe"] } else { vec!["parse-cs2.exe", "parse-csgo.exe"] } {
        let Ok(o) = crate::movie::quiet(&home.join("bin").join(exe)).arg("--ranks").arg(&meta.file).stdin(std::process::Stdio::null()).stderr(std::process::Stdio::null()).output() else { continue };
        if let Some(m) = o.status.success().then(|| serde_json::from_slice::<HashMap<String, Rank>>(&o.stdout).ok()).flatten() { let some = !m.is_empty(); best = Some((m, o.stdout)); if some { break; } }
    }
    let Some((m, b)) = best else { return HashMap::new() };
    let part = f.with_extension(format!("{}.part", std::process::id())); if std::fs::create_dir_all(f.parent().unwrap()).is_ok() && std::fs::write(&part, b).is_ok() { let _ = std::fs::rename(part, f); }
    m
}

type Pictures = HashMap<String, Arc<ColorImage>>;
/// Draws the pictures of these names. Each is drawn once.
fn pictures(names: Vec<String>) -> Pictures {
    static DRAWN: Mutex<Option<Pictures>> = Mutex::new(None); let mut kept = DRAWN.lock().unwrap(); let kept = kept.get_or_insert_default();
    if names.iter().any(|n| !kept.contains_key(n)) && let Some(files) = crate::files::find_game().ok().and_then(|g| crate::files::GameFiles::open(&g, &[]).ok()) {
        use rayon::prelude::*; let new: Vec<_> = names.par_iter().filter(|n| !kept.contains_key(*n)).filter_map(|n| Some((n.clone(), Arc::new(draw(&files.read(&format!("panorama/images/{n}.vsvg_c"))?)?)))).collect(); kept.extend(new);
    }
    names.into_iter().filter_map(|n| { let p = kept.get(&n)?.clone(); Some((n, p)) }).collect()
}
fn draw(b: &[u8]) -> Option<ColorImage> {
    use resvg::{tiny_skia, usvg}; const HIGH: f32 = 72.0;
    let b = crate::files::block(b, b"DATA").unwrap_or(b); let from = b.windows(4).position(|w| w == b"<svg")?; let to = b.windows(6).rposition(|w| w == b"</svg>")? + 6;
    let t = usvg::Tree::from_data(b.get(from..to)?, &usvg::Options::default(), &usvg::Resolvers::default()).map_err(|e| eprintln!("rank picture: {e}")).ok()?; let k = HIGH / t.size().height(); let mut m = tiny_skia::Pixmap::new((t.size().width() * k).round() as u32, HIGH as u32)?;
    resvg::render(&t, tiny_skia::Transform::from_scale(k, k), &mut m.as_mut()); Some(ColorImage::from_rgba_premultiplied([m.width() as usize, m.height() as usize], m.data()))
}

/// The ranks in a demo as they come in.
#[derive(Default)]
pub struct Ranks { coming: Option<Receiver<(HashMap<String, Rank>, Pictures)>>, pub of: HashMap<String, Rank>, pictures: HashMap<String, TextureHandle> }
impl Ranks {
    pub fn start(home: &Path, meta: &Meta) -> Ranks {
        let (tell, coming) = channel(); let (home, meta) = (home.to_path_buf(), meta.clone());
        std::thread::spawn(move || { let of = read(&home, &meta); let mut names: Vec<String> = of.values().map(Rank::picture).collect(); names.sort(); names.dedup(); let _ = tell.send((of, pictures(names))); });
        Ranks { coming: Some(coming), ..Default::default() }
    }
    /// Takes in what has arrived.
    pub fn look(&mut self, ctx: &Context) {
        let Some(c) = &self.coming else { return };
        match c.try_recv() {
            Ok((of, p)) => { let how = TextureOptions { mipmap_mode: Some(TextureFilter::Linear), ..TextureOptions::LINEAR }; self.pictures = p.into_iter().map(|(n, i)| { let t = ctx.load_texture(&n, i, how); (n, t) }).collect(); self.of = of; self.coming = None; }
            Err(TryRecvError::Empty) => ctx.request_repaint_after(std::time::Duration::from_millis(50)), Err(_) => self.coming = None,
        }
    }
    /// Whether there is anything to show, or may be.
    pub fn any(&self) -> bool { self.coming.is_some() || !self.of.is_empty() }

    /// Draws a rank at the left of a field, and beside it whether the match changed it.
    pub fn show(&self, p: &Painter, r: Rect, x: &Rank) {
        const HIGH: f32 = 18.0; let Some(t) = self.pictures.get(&x.picture()) else { line(p, r.left_center(), r.width() - 4.0, &x.name(), plain(11.0), TEXT, Align2::LEFT_CENTER); return };
        let one = 1.0 / p.pixels_per_point(); let whole = |v: f32| (v / one).round() * one; let s = t.resolution_vec2(); let q = Rect::from_min_size(pos2(whole(r.left()), whole(r.center().y - HIGH / 2.0)), vec2(whole(HIGH * s.x / s.y), HIGH));
        let ink = TIERS[(x.rank / 5000).clamp(0, 6) as usize]; p.image(t.id(), q, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), if x.premier() { ink } else { Color32::WHITE });
        if x.premier() && x.rank > 0 {
            let (a, b) = parts(x.rank); let ink = Color32::from_rgb(ink.r() / 2 + 127, ink.g() / 2 + 127, ink.b() / 2 + 127); let (a, b) = (p.layout_no_wrap(a, bold(12.0), ink), p.layout_no_wrap(b, bold(10.0), ink)); let from = q.left() + 0.16 * q.width() + (0.8 * q.width() - a.size().x - b.size().x) / 2.0; let low = q.center().y + a.size().y / 2.0; let (wide, high) = (a.size().x, b.size().y);
            p.galley(pos2(from, low - a.size().y), a, ink); p.galley(pos2(from + wide, low - high - 0.5), b, ink);
        }
        let c = x.change(); if c != 0 { let m = pos2(q.right() + 8.0, q.center().y); let k = if c > 0 { -1.0 } else { 1.0 }; p.add(Shape::convex_polygon(vec![m + vec2(0.0, 3.5 * k), m + vec2(-4.0, -2.5 * k), m + vec2(4.0, -2.5 * k)], if c > 0 { TEXT } else { HIT }, Stroke::NONE)); }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn points() { assert_eq!(parts(15034), ("15".into(), ",034".into())); assert_eq!(parts(999), ("".into(), "999".into())); }
    #[test]
    fn changes() {
        let r = |kind, rank, wins, after| Rank { kind, rank, wins, after }; assert_eq!(r(12, 6, 37, Some(5)).change(), -1); assert_eq!(r(12, 0, 286, Some(0)).change(), 0); assert_eq!(r(11, 0, 9, Some(9000)).change(), 0); assert_eq!(r(11, 15000, 40, None).change(), 0);
        assert!(r(12, 0, 1, None).picture().ends_with("skillgroup_none")); assert!(r(12, 0, 286, None).picture().ends_with("skillgroup_expired")); assert!(r(7, 4, 12, None).picture().ends_with("wingman4")); assert!(r(11, 0, 3, None).picture().ends_with("_none"));
    }
}
