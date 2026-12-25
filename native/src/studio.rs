//! The page where a frag movie is put together: the picture, a line with all scenes, and what can be set for each.
use crate::lang::Says;
use crate::app::{Act, Watch};
use crate::film::Film;
use crate::lens::Lens;
use crate::movie::{Clip, JOINS, Join, Key, Movie, SHOTS, SIDES, Shot, Tune, Ways, sized};
use crate::ui::{self, CT, DIM, HIT, INK, PLATE, RULE, T, TEXT, bold, chip, line, plain, pull, width};
use crate::weather::Weather;
use anyhow::Result;
use egui::{Align2, Color32, CursorIcon, Painter, Rect, Sense, Shape, Stroke, StrokeKind, Ui, pos2, vec2};
use std::path::PathBuf;
use std::sync::mpsc::{Receiver, channel};
use std::time::Instant;

/// Sizes to choose from.
const SIZES: [([u32; 2], Says); 4] = [([1920, 1080], Says("1080p", "1080p")), ([2560, 1440], Says("1440p", "1440p")), ([3840, 2160], Says("4K", "4K")), ([1080, 1920], Says("Vertical 9:16", "세로 9:16"))];

pub enum Do { New, Open(PathBuf), Close, Remove(PathBuf), Take(crate::library::Match, Option<usize>), TakeAll(Vec<crate::library::Match>), Here, PickMusic, NoMusic, Export, Stop, Show(PathBuf) }

#[derive(Clone, Copy, PartialEq)]
enum Drag { Head, Move(usize), From(usize), To(usize) }

pub struct Studio {
    pub file: PathBuf, pub movie: Movie, pub tables: Vec<Vec<f64>>, pub on: bool, pub pick: usize, pub at: f64, pub playing: bool, /// The camera is moved by hand, to find a place for it.
    pub fly: bool, pub note: String, pub tune: Option<Tune>, of: Option<PathBuf>, coming: Option<Receiver<Result<Tune>>>, changed: Option<Instant>, whole: bool, zoom: f32, left: f32, drag: Option<Drag>, sky: bool, /// The size of the film is typed in.
    own: bool, pub film: Option<Film>, pub done: Option<PathBuf>,
    /// The scene that was shown last, and whether its last picture is there to melt into the next one.
    pub was: usize, pub held: Option<usize>, /// Where the focus of the lens stands.
    pub sharp: Option<f32>,
}

/// Where the picture is while the page is open.
pub fn screen(full: Rect, movie: &Movie) -> Rect {
    let room = Rect::from_min_max(full.min + vec2(12.0, 12.0), pos2(full.right() - 344.0, full.bottom() - 232.0)); let a = movie.size[0] as f32 / movie.size[1].max(1) as f32;
    let (w, h) = if room.width() / room.height().max(1.0) > a { (room.height() * a, room.height()) } else { (room.width(), room.width() / a) }; Rect::from_center_size(room.center(), vec2(w.max(64.0), h.max(36.0)))
}

/// Where the small picture of the other side lies in that of the film.
pub fn corner(r: Rect, m: &Movie) -> Rect { let k = r.height() / 900.0; let w = (r.width() * 0.25).max(r.height() * 0.2); Rect::from_min_size(pos2(r.right() - 14.0 * k - w, r.top() + 14.0 * k + r.height() * 0.125 * m.look.bars), vec2(w, w * 9.0 / 16.0)) }

impl Studio {
    pub fn new(file: PathBuf, movie: Movie) -> Studio { let tables = movie.tables(); let mut s = Studio { file, movie, tables, on: false, pick: 0, at: 0.0, playing: false, fly: false, note: String::new(), tune: None, of: None, coming: None, changed: None, whole: false, zoom: 40.0, left: 0.0, drag: None, sky: false, own: false, film: None, done: None, was: usize::MAX, held: None, sharp: None }; s.listen(); s }
    /// To be called after anything in the movie was changed.
    pub fn touch(&mut self) { self.tables = self.movie.tables(); self.changed = Some(Instant::now()); self.pick = self.pick.min(self.movie.clips.len().saturating_sub(1)); self.at = self.at.min(self.length()); self.listen(); }
    pub fn length(&self) -> f64 { Movie::length(&self.tables) }
    /// Writes changes down once they have been left alone for a moment, or at once.
    pub fn save(&mut self, now: bool) { if self.changed.is_some_and(|t| now || t.elapsed().as_millis() > 800) { self.changed = None; if let Err(e) = self.movie.write(&self.file) { self.note = trf!("Could not be saved: {e:#}", "저장하지 못했습니다: {e:#}"); } } }
    fn listen(&mut self) {
        if self.of == self.movie.music { return; } self.of = self.movie.music.clone(); self.tune = None; self.coming = None;
        if let Some(f) = self.of.clone() { let (tell, got) = channel(); std::thread::spawn(move || { let _ = tell.send(Tune::load(&f)); }); self.coming = Some(got); }
    }
    pub fn news(&mut self) { if let Some(r) = self.coming.as_ref().and_then(|c| c.try_recv().ok()) { self.coming = None; match r { Ok(t) => self.tune = Some(t), Err(e) => self.note = format!("{e:#}") } } }
    pub fn go(&mut self, at: f64) { self.at = at.clamp(0.0, self.length()); self.was = usize::MAX; self.held = None; if let Some((i, _)) = Movie::at(&self.tables, self.at) { if i != self.pick { self.pick = i; self.fly = false; } } }
    /// Seconds in the film of the beats of its music.
    pub fn beats(&self) -> Vec<f64> { self.tune.as_ref().map_or(vec![], |t| t.beats.iter().map(|b| b - self.movie.music_from).filter(|b| *b >= 0.0).collect()) }
    /// Puts the camera's present place on the way of the chosen scene.
    pub fn set_key(&mut self, w: &Watch) {
        let Some((i, t)) = Movie::at(&self.tables, self.at) else { return }; let tick = self.movie.clips[i].tick(&self.tables[i], t); let c = &mut self.movie.clips[i];
        let k = Key { at: tick, pos: w.free.pos.to_array(), yaw: w.free.yaw, pitch: w.free.pitch, fov: if c.fov > 0.0 { c.fov } else { 90.0 } };
        c.shot = Shot::Path; c.keys.retain(|x| (x.at - tick).abs() > 3.0); c.keys.push(k); c.keys.sort_by(|a, b| a.at.total_cmp(&b.at)); self.touch();
    }
}

/// What lies over the picture of the film itself, in the window and in the file alike: kills, crosshair, words, bars, and the way scenes change.
pub fn overlay(p: &Painter, r: Rect, m: &Movie, i: usize, t: f64, table: &[f64], w: &Watch, (eyes, rival): (bool, Option<usize>), clear: bool) {
    let long = *table.last().unwrap_or(&0.0); let c = &m.clips[i]; let d = &w.demo; let k = r.height() / 900.0; let now = ui::players(d, w.tick);
    if !clear {
        if m.cross && eyes { if let Some(o) = now.iter().find(|p| p.0 == w.focus).map(|p| p.1).filter(|o| o.alive) { ui::crosshair(p, r, d, w.focus, w.tick, &o); } }
        let small = rival.map(|s| (corner(r, m), s)); if let Some((q, s)) = small { ui::frame_of(p, q, d, w.tick, s, k); }
        let free = r.shrink2(vec2(0.0, r.height() * 0.125 * m.look.bars)); if m.feed { ui::feed(p, free, d, w.focus, w.tick, &now, small.map(|s| s.0.bottom()), k); }
        if m.ways(i, w).press { if let Some(o) = now.iter().find(|p| p.0 == w.focus).map(|p| p.1).filter(|o| o.alive) { ui::pressed(p, free, d, w.focus, w.tick, &o, 100.0 * k, k); } }
    }
    if !c.text.is_empty() {
        let show = ((t / 0.35).min((long - t) / 0.35).clamp(0.0, 1.0)) as f32; let f = bold(c.size * k); let y = r.top() + r.height() * match c.place { 0 => 0.16, 1 => 0.5, _ => 0.82 };
        for (n, text) in c.text.lines().enumerate() { let at = pos2(r.center().x, y + n as f32 * c.size * k * 1.25 - (1.0 - show) * 14.0 * k); p.text(at + vec2(2.0, 2.0) * k, Align2::CENTER_CENTER, text, f.clone(), Color32::from_black_alpha((show * 190.0) as u8)); p.text(at, Align2::CENTER_CENTER, text, f.clone(), Color32::from_white_alpha((show * 255.0) as u8)); }
    }
    let [black, white, _] = m.cover(i, t);
    if black > 0.0 { p.rect_filled(r, 0, Color32::from_black_alpha((black * 255.0) as u8)); } if white > 0.0 { p.rect_filled(r, 0, Color32::from_white_alpha((white * 235.0) as u8)); }
    // The film ends in black.
    if i + 1 == m.clips.len() && c.join != Join::Cut { let u = ((t - long + 0.5) / 0.5).clamp(0.0, 1.0); if u > 0.0 { p.rect_filled(r, 0, Color32::from_black_alpha((u * 255.0) as u8)); } }
    if m.look.bars > 0.0 { let h = r.height() * 0.125 * m.look.bars; for b in [Rect::from_min_size(r.min, vec2(r.width(), h)), Rect::from_min_size(pos2(r.left(), r.bottom() - h), vec2(r.width(), h))] { p.rect_filled(b, 0, Color32::BLACK); } }
}

fn seconds(t: f64) -> String { format!("{}:{:05.2}", (t / 60.0) as i64, t % 60.0) }
fn head(ui: &mut Ui, text: &str) { ui.add_space(8.0); ui.label(egui::RichText::new(text).font(bold(14.0)).color(TEXT)); }

pub fn page(ui: &mut Ui, s: &mut Studio, w: &mut Watch, acts: &mut Vec<Act>) {
    let (full, p) = (ui.max_rect(), ui.painter().clone()); let view = screen(full, &s.movie); s.news();
    // Everything around the picture.
    for r in [Rect::from_min_max(full.min, pos2(full.right(), view.top())), Rect::from_min_max(pos2(full.left(), view.bottom()), full.max), Rect::from_min_max(pos2(full.left(), view.top()), pos2(view.left(), view.bottom())), Rect::from_min_max(pos2(view.right(), view.top()), pos2(full.right(), view.bottom()))] { p.rect_filled(r, 0, INK); }
    if let Some(f) = &s.film {
        p.rect_filled(full, 0, Color32::from_rgba_unmultiplied(0x11, 0x16, 0x14, 0xd4)); let c = full.center(); let (done, text) = f.progress();
        p.text(c - vec2(0.0, 44.0), Align2::CENTER_CENTER, tr!("Making the video", "영상을 만드는 중"), bold(22.0), TEXT); p.text(c + vec2(0.0, 22.0), Align2::CENTER_CENTER, text, plain(14.0), DIM);
        let b = Rect::from_center_size(c - vec2(0.0, 8.0), vec2(420.0, 4.0)); p.rect_filled(b, 2, PLATE); p.rect_filled(Rect::from_min_size(b.min, vec2(b.width() * done, 4.0)), 2, TEXT);
        if ui::button(ui, Rect::from_center_size(c + vec2(0.0, 62.0), vec2(96.0, 32.0)), "stop film", tr!("Cancel", "그만두기"), false).clicked() { acts.push(Act::Studio(Do::Stop)); }
        return;
    }
    let mut changed = false;
    // The picture can be dragged while a place for the camera is looked for.
    let x = ui.interact(view, ui.scope_id().with("film view"), Sense::click_and_drag());
    if s.movie.clips.is_empty() { p.text(view.center(), Align2::CENTER_CENTER, tr!("There are no scenes. Add some from Find highlights, or press \"Add this moment\" below.", "장면이 없습니다. 하이라이트 찾기에서 장면을 담거나, 아래의 \"지금 장면 추가\"를 누르세요."), plain(15.0), TEXT); }
    if s.fly && x.dragged() { let m = x.drag_delta(); w.free.yaw -= m.x * 0.15; w.free.pitch = (w.free.pitch + m.y * 0.15).clamp(-88.0, 88.0); w.dirty = true; }
    if !s.fly && x.clicked() { s.playing = !s.playing; }

    // ---- what can be set
    let side = Rect::from_min_max(pos2(full.right() - 332.0, full.top() + 12.0), pos2(full.right() - 12.0, full.bottom() - 232.0));
    let mut inner = ui.new_child(egui::UiBuilder::new().max_rect(side).id_salt("film side"));
    inner.horizontal(|ui| { for (v, t) in [(false, tr!("Scene", "장면")), (true, tr!("Whole movie", "영화 전체"))] { if ui.selectable_label(s.whole == v, t).clicked() { s.whole = v; } } ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| if ui.button(tr!("Close", "닫기")).clicked() { acts.push(Act::Studio(Do::Close)); }); });
    egui::ScrollArea::vertical().id_salt("film settings").auto_shrink(false).show(&mut inner, |ui| {
        let wide = ui.available_width() - 14.0; ui.set_max_width(wide);
        if s.whole { changed |= whole(ui, s, w, wide, acts); } else if s.pick < s.movie.clips.len() { changed |= scene(ui, s, w, wide); }
    });

    // ---- the line with all scenes
    let area = Rect::from_min_max(pos2(full.left(), full.bottom() - 220.0), full.max); let y = area.top() + 4.0; let mut at = area.left() + 12.0;
    let mut place = |w: f32, gap: f32| { let q = Rect::from_min_size(pos2(at, y), vec2(w, 30.0)); at += w + gap; q };
    if ui::button(ui, place(84.0, 8.0), "film play", if s.playing { tr!("Pause", "일시정지") } else { tr!("Play", "재생") }, false).on_hover_text(tr!("Play/pause (Space)", "재생/일시정지 (Space)")).clicked() { s.playing = !s.playing; s.fly = false; }
    if ui::button(ui, place(ui::room(ui, tr!("Start", "처음"), 56.0), 8.0), "film begin", tr!("Start", "처음"), false).clicked() { s.go(0.0); }
    let q = place(150.0, 8.0); p.text(q.left_center(), Align2::LEFT_CENTER, format!("{} / {}", seconds(s.at), seconds(s.length())), plain(14.0), TEXT);
    if ui::button(ui, place(ui::room(ui, tr!("Add this moment", "지금 장면 추가"), 112.0), 8.0), "film here", tr!("Add this moment", "지금 장면 추가"), false).on_hover_text(tr!("Adds 6 seconds from the current place in the demo as a new scene.", "보고 있는 데모의 지금 자리에서 6초를 새 장면으로 넣습니다.")).clicked() { acts.push(Act::Studio(Do::Here)); }
    if crate::play::shown() && ui::button(ui, place(ui::room(ui, tr!("Record a scene", "직접 찍기"), 84.0), 8.0), "film shoot", tr!("Record a scene", "직접 찍기"), false).on_hover_text(tr!("From the moment you see now you become this player, move and shoot. The result goes in after this scene.", "지금 보이는 순간부터 이 선수가 되어 직접 움직이고 쏩니다. 끝나면 이 장면 다음에 넣습니다.")).clicked() { acts.push(Act::Shot(crate::play::Cut::Start)); }
    let some = !s.movie.clips.is_empty();
    if some && ui::button(ui, place(ui::room(ui, tr!("Copy", "복제"), 56.0), 8.0), "film copy", tr!("Copy", "복제"), false).clicked() { let c = s.movie.clips[s.pick].clone(); s.movie.clips.insert(s.pick + 1, c); s.pick += 1; changed = true; }
    if some && ui::button(ui, place(ui::room(ui, tr!("Split", "나누기"), 56.0), 8.0), "film split", tr!("Split", "나누기"), false).on_hover_text(tr!("Splits the scene in two at the playhead.", "재생 위치에서 장면을 둘로 나눕니다.")).clicked() { if let Some((i, t)) = Movie::at(&s.tables, s.at) { let k = s.movie.clips[i].tick(&s.tables[i], t); let c = &mut s.movie.clips[i]; if k - c.from > 8.0 && c.to - k > 8.0 { let mut b = c.clone(); c.to = k; c.kills.retain(|x| *x < k); b.from = k; b.join = Join::Cut; b.text.clear(); b.kills.retain(|x| *x >= k); s.movie.clips.insert(i + 1, b); changed = true; } } }
    if some && s.movie.goes_on(s.pick) && ui::button(ui, place(ui::room(ui, tr!("Join", "잇기"), 56.0), 8.0), "film join", tr!("Join", "잇기"), false).on_hover_text(tr!("Fills what was skipped and joins this scene with the next. Scenes split from one highlight are all joined at once.", "건너뛴 사이까지 채워 다음 장면과 하나로 합칩니다. 한 하이라이트에서 나뉜 장면은 한 번에 모두 합칩니다.")).clicked() { let i = s.pick; let t = s.movie.clips[i + 1].title.clone(); s.movie.bridge(i); while s.movie.goes_on(i) && s.movie.clips[i + 1].title == t { s.movie.bridge(i); } changed = true; }
    if some && ui::button(ui, place(ui::room(ui, tr!("Remove", "빼기"), 56.0), 8.0), "film drop", tr!("Remove", "빼기"), false).on_hover_text(tr!("Takes the chosen scene out of the movie. (Delete)", "고른 장면을 영화에서 뺍니다. (Delete)")).clicked() { s.movie.clips.remove(s.pick); changed = true; }
    if some && !s.beats().is_empty() && ui::button(ui, place(ui::room(ui, tr!("Kills on the beat", "킬을 박자에 맞추기"), 130.0), 8.0), "film beat", tr!("Kills on the beat", "킬을 박자에 맞추기"), false).on_hover_text(tr!("Shifts the start of the scenes a little so that the first kill falls on the nearest beat.", "장면의 시작을 조금씩 옮겨 첫 킬이 가까운 박자에 떨어지게 합니다.")).clicked() { let b = s.beats(); s.movie.on_beat(&b); changed = true; }
    // What follows draws every scene by its table, so there has to be one for each that was just added.
    if changed { s.touch(); s.save(true); w.dirty = true; changed = false; }
    line(&p, pos2(area.right() - 14.0, y + 15.0), area.right() - 30.0 - at, &s.note, plain(13.0), HIT, Align2::RIGHT_CENTER);

    let line_ = Rect::from_min_max(pos2(area.left() + 12.0, y + 42.0), pos2(area.right() - 12.0, area.bottom() - 10.0)); let q = p.with_clip_rect(line_); p.rect_filled(line_, 4, Color32::from_rgb(0x18, 0x20, 0x1d));
    let fit = (line_.width() - 24.0) / s.length().max(1.0) as f32;
    let over = ui.input(|i| i.pointer.hover_pos()).filter(|m| line_.contains(*m));
    if let Some(m) = over { let (dy, dx) = ui.input(|i| i.events.iter().fold((0.0, 0.0), |a, e| if let egui::Event::MouseWheel { delta, .. } = e { (a.0 + delta.y, a.1 + delta.x) } else { a })); if dy != 0.0 && !ui.input(|i| i.modifiers.shift) { let t = (m.x - line_.left() + s.left) / s.zoom; s.zoom = (s.zoom * if dy > 0.0 { 1.2 } else { 1.0 / 1.2 }).clamp(fit.min(8.0).max(0.5), 600.0); s.left = t * s.zoom - (m.x - line_.left()); } else { s.left -= (dy + dx) * 60.0; } }
    s.left = s.left.clamp(-12.0, (s.length() as f32 * s.zoom - line_.width() + 60.0).max(-12.0)); let (zoom, left) = (s.zoom, s.left); let px = |t: f64| line_.left() + t as f32 * zoom - left; let sec = |x: f32| ((x - line_.left() + left) / zoom) as f64;
    // Seconds, music and its beats.
    let mark = [0.1, 0.25, 0.5, 1.0, 2.0, 5.0, 10.0, 30.0, 60.0].into_iter().find(|m| *m as f32 * zoom > 64.0).unwrap_or(120.0); let mut t = (sec(line_.left()) / mark).floor().max(0.0) * mark;
    while px(t) < line_.right() { q.line_segment([pos2(px(t), line_.top()), pos2(px(t), line_.top() + 6.0)], Stroke::new(1.0, DIM)); q.text(pos2(px(t) + 4.0, line_.top() + 2.0), Align2::LEFT_TOP, if mark < 1.0 { format!("{t:.2}") } else { format!("{}:{:02}", t as i64 / 60, t as i64 % 60) }, plain(10.0), DIM); t += mark; }
    let row = Rect::from_min_max(pos2(line_.left(), line_.top() + 20.0), pos2(line_.right(), line_.top() + 96.0)); let waves = Rect::from_min_max(pos2(line_.left(), row.bottom() + 6.0), line_.max);
    if let Some(m) = &s.tune {
        let mid = waves.center().y; let mut x = waves.left(); while x < waves.right() { let t = sec(x) + s.movie.music_from; if t >= 0.0 { let (a, b) = ((t * 50.0) as usize, ((t + 1.0 / zoom as f64) * 50.0).ceil() as usize); let v = m.loud.get(a..b.max(a + 1).min(m.loud.len())).map_or(0.0, |l| l.iter().copied().fold(0.0, f32::max)); q.line_segment([pos2(x, mid - v * waves.height() * 0.45), pos2(x, mid + v * waves.height() * 0.45)], Stroke::new(1.0, Color32::from_rgb(0x4d, 0x6b, 0x5c))); } x += 1.0; }
        for b in s.beats() { let x = px(b); if x > waves.left() && x < waves.right() { q.line_segment([pos2(x, waves.top()), pos2(x, waves.top() + 8.0)], Stroke::new(1.0, T)); } }
    } else { q.text(waves.center(), Align2::CENTER_CENTER, if s.coming.is_some() { tr!("Reading the music", "음악을 읽는 중") } else { tr!("Choose music under \"Whole movie\" to see its waveform and beats here.", "\"영화 전체\"에서 음악을 고르면 여기에 파형과 박자가 나옵니다.") }, plain(12.0), DIM); }
    // The scenes.
    let mut start = 0.0; let mut order = None; let bar = ui.interact(line_, ui.scope_id().with("film line"), Sense::click_and_drag()); let press = ui.input(|i| i.pointer.press_origin()); let mouse = ui.input(|i| i.pointer.interact_pos()).unwrap_or_default();
    for (i, c) in s.movie.clips.iter().enumerate() {
        let long = *s.tables[i].last().unwrap_or(&0.0); let r = Rect::from_min_max(pos2(px(start), row.top()), pos2(px(start + long) - 2.0, row.bottom())); let chosen = i == s.pick;
        if r.right() > line_.left() && r.left() < line_.right() {
            q.rect_filled(r, 4, if chosen { Color32::from_rgb(0x3b, 0x4f, 0x45) } else { PLATE }); q.rect_stroke(r, 4, Stroke::new(if chosen { 2.0 } else { 1.0 }, if chosen { T } else { RULE }), StrokeKind::Inside);
            let text = q.with_clip_rect(r.shrink2(vec2(6.0, 0.0)).intersect(line_)); text.text(r.min + vec2(8.0, 5.0), Align2::LEFT_TOP, &c.title, bold(12.0), TEXT); text.text(r.min + vec2(8.0, 22.0), Align2::LEFT_TOP, trf!("{}  {:.1} s  {}", "{}  {:.1}초  {}", c.map, long, SHOTS.iter().find(|x| x.0 == c.shot).map_or("", |x| x.1.now())), plain(11.0), DIM);
            // How fast it goes along the scene: full height is the usual speed.
            let n = (r.width() / 3.0).clamp(2.0, 400.0) as usize; let l: Vec<_> = (0..=n).map(|j| { let u = j as f64 / n as f64; let k = c.tick(&s.tables[i], u * long); pos2(r.left() + u as f32 * r.width(), r.bottom() - 4.0 - (c.pace(k) as f32).min(2.0) * 13.0) }).collect(); q.add(Shape::line(l, Stroke::new(1.0, Color32::from_rgba_unmultiplied(0x6a, 0xa6, 0xdc, 0x90))));
            let place = |k: f64| { let u = ((k - c.from) / (c.to - c.from)).clamp(0.0, 1.0) * (s.tables[i].len() - 1) as f64; r.left() + (s.tables[i][u as usize] / long.max(1e-6)) as f32 * r.width() };
            for k in &c.kills { let x = place(*k); q.line_segment([pos2(x, r.bottom() - 32.0), pos2(x, r.bottom() - 3.0)], Stroke::new(2.0, HIT)); }
            if c.shot == Shot::Path { for k in &c.keys { let x = place(k.at); q.add(Shape::convex_polygon(vec![pos2(x, r.top() + 38.0), pos2(x + 5.0, r.top() + 43.0), pos2(x, r.top() + 48.0), pos2(x - 5.0, r.top() + 43.0)], CT, Stroke::NONE)); } }
            if c.join != Join::Cut { let w = (c.long * zoom).min(r.width()); q.add(Shape::convex_polygon(vec![r.left_top(), pos2(r.left() + w, r.top()), r.left_bottom()], Color32::from_white_alpha(28), Stroke::NONE)); }
            if let Some(m) = over.filter(|m| r.contains(*m) && s.drag.is_none()) { if (m.x - r.left()).abs() < 7.0 || (m.x - r.right()).abs() < 7.0 { ui.ctx().set_cursor_icon(CursorIcon::ResizeHorizontal); } }
            if let Some(o) = press.filter(|o| r.contains(*o) && bar.drag_started()) { s.drag = Some(if (o.x - r.left()).abs() < 7.0 { Drag::From(i) } else if (o.x - r.right()).abs() < 7.0 { Drag::To(i) } else { Drag::Move(i) }); order = Some(i); }
            if bar.clicked() && r.contains(mouse) { order = Some(i); }
        }
        start += long;
    }
    if bar.drag_started() && s.drag.is_none() { s.drag = Some(Drag::Head); }
    if bar.clicked() && mouse.y <= row.bottom() + 60.0 { let t = sec(mouse.x); s.go(t); if s.playing { acts.push(Act::Toggle); acts.push(Act::Toggle); } }
    if let Some(i) = order { if s.pick != i { s.pick = i; s.fly = false; } }
    if bar.dragged() { match s.drag {
        Some(Drag::Head) => { let t = sec(mouse.x); s.playing = false; s.go(t); }
        Some(Drag::From(i) | Drag::To(i)) => { let by = bar.drag_delta().x as f64 / zoom as f64; let first = matches!(s.drag, Some(Drag::From(_))); let c = &mut s.movie.clips[i]; let k = by * c.rate * c.pace(if first { c.from } else { c.to }); if first { c.from = (c.from + k).clamp(0.0, c.to - 8.0); } else { c.to = (c.to + k).max(c.from + 8.0); } changed |= by != 0.0; }
        Some(Drag::Move(i)) => { let to = Movie::at(&s.tables, sec(mouse.x)).map_or(i, |x| x.0); let r = px(Movie::begins(&s.tables, to)); q.line_segment([pos2(r, row.top() - 4.0), pos2(r, row.bottom() + 4.0)], Stroke::new(3.0, T)); if to != i { let (a, b) = (Movie::begins(&s.tables, i), *s.tables[to].last().unwrap_or(&0.0)); let middle = px(Movie::begins(&s.tables, to)) + b as f32 * zoom / 2.0; let _ = a; if (to > i) == (mouse.x > middle) { let c = s.movie.clips.remove(i); s.movie.clips.insert(to, c); s.drag = Some(Drag::Move(to)); s.pick = to; changed = true; } } }
        _ => {}
    } }
    if bar.drag_stopped() { s.drag = None; }
    let x = px(s.at); q.line_segment([pos2(x, line_.top()), pos2(x, line_.bottom())], Stroke::new(2.0, TEXT)); q.add(Shape::convex_polygon(vec![pos2(x - 6.0, line_.top()), pos2(x + 6.0, line_.top()), pos2(x, line_.top() + 8.0)], TEXT, Stroke::NONE));
    if s.playing { if x > line_.right() - 40.0 { s.left += line_.width() * 0.6; } else if x < line_.left() { s.left = s.at as f32 * zoom - 40.0; } }
    // The way of the camera, drawn into the picture while a place for it is looked for.
    if s.fly && s.pick < s.movie.clips.len() { way(&p.with_clip_rect(view), view, &s.movie.clips[s.pick], w); p.text(view.left_bottom() + vec2(14.0, -14.0), Align2::LEFT_BOTTOM, tr!("Move with WASD, up and down with E and Q. Drag the picture to look around. K puts a point here.", "WASD로 움직이고 E, Q로 올리고 내립니다. 화면을 끌면 둘러봅니다. K를 누르면 이 자리를 놓습니다."), plain(13.0), TEXT); }
    if changed { s.touch(); w.dirty = true; }
}

/// The places of the camera and the line through them.
fn way(p: &Painter, r: Rect, c: &Clip, w: &Watch) {
    if c.keys.is_empty() { return; }
    let cam = crate::world::Camera { eye: w.free.pos, dir: crate::world::look_dir(w.free.yaw, w.free.pitch), fov: crate::stage::FOV, aspect: r.width() / r.height(), near: 0.05, far: 1200.0, hands: crate::world::HANDS, roll: 0.0 }; let m = cam.projection() * cam.view();
    let at = |q: [f32; 3]| { let v = m * glam::Vec3::from(q).extend(1.0); (v.w > 0.05).then(|| pos2(r.center().x + v.x / v.w * r.width() / 2.0, r.center().y - v.y / v.w * r.height() / 2.0)) };
    let (a, b) = (c.keys[0].at, c.keys[c.keys.len() - 1].at); let l: Vec<_> = (0..=80).filter_map(|i| at(c.on_path(a + (b - a) * i as f64 / 80.0)?.pos)).collect();
    for s in l.windows(2) { p.line_segment([s[0], s[1]], Stroke::new(2.0, CT)); }
    for (i, k) in c.keys.iter().enumerate() { if let Some(q) = at(k.pos) { p.circle_filled(q, 6.0, T); p.text(q + vec2(9.0, 0.0), Align2::LEFT_CENTER, format!("{}", i + 1), bold(13.0), TEXT); } }
}

/// How hands and camera go along with the body; `shot`: only what matters for that camera.
fn body(ui: &mut Ui, v: &mut Ways, shot: Option<Shot>, wide: f32) {
    if matches!(shot, None | Some(Shot::Head | Shot::Body)) { ui.label(egui::RichText::new(tr!("Muzzle rise", "총구 들림")).font(bold(15.0))).on_hover_text(tr!("How far the front of the gun lifts when shooting in the head view and the bodycam", "머리 시점과 바디캠에서 쏠 때 총 앞부분이 위로 들리는 정도")); ui::flips(ui, &mut v.flip, wide); ui.add_space(6.0); ui::stars(ui, &mut v.star, wide); ui.add_space(6.0); ui::hands(ui, &mut v.arms, &mut v.loose, wide); ui.add_space(6.0); }
    if matches!(shot, None | Some(Shot::Body)) { ui::aims(ui, &mut v.aims, &mut v.shake, wide); ui.add_space(6.0); }
    if matches!(shot, None | Some(Shot::Eyes | Shot::Rival | Shot::Head | Shot::Body)) { ui.horizontal(|ui| { ui.label(egui::RichText::new(tr!("Lean", "기울기")).font(bold(15.0))); if chip(ui, tr!("On", "켜기"), v.lean) { v.lean = true; } if chip(ui, tr!("Off", "끄기"), !v.lean) { v.lean = false; } }).response.on_hover_text(tr!("The picture leans with the speed to the side", "옆으로 움직이는 속도에 따라 화면이 기울어집니다")); }
}
/// What lies over the picture.
fn over(ui: &mut Ui, v: &mut Ways) {
    ui.checkbox(&mut v.rival, tr!("Small view of the opponent", "상대 시점 작게 보기")).on_hover_text(tr!("Shows the opponent's view small in the upper right corner", "맞붙는 상대의 화면을 오른쪽 위에 작게 넣습니다")); ui.checkbox(&mut v.xray, tr!("X-ray", "투시")).on_hover_text(tr!("Shows players behind walls", "벽 너머 선수가 보입니다")); ui.checkbox(&mut v.press, tr!("Keys and speed", "누른 키와 속도")).on_hover_text(tr!("Demos do not record keys; they are worked out from the movement", "데모에는 키가 적혀 있지 않아 움직임에서 알아낸 것입니다"));
}

fn scene(ui: &mut Ui, s: &mut Studio, w: &mut Watch, wide: f32) -> bool {
    let i = s.pick; let mut changed = false; let same = s.movie.clips[i].demo == w.demo.meta.id; let names: Vec<(String, String)> = if same { w.demo.players.iter().filter(|p| p.steam.len() > 1).map(|p| (p.steam.clone(), p.name.clone())).collect() } else { vec![] };
    let (length, at) = (*s.tables[i].last().unwrap_or(&0.0), Movie::at(&s.tables, s.at).filter(|x| x.0 == i).map(|x| s.movie.clips[i].tick(&s.tables[i], x.1)));
    let film = s.movie.lens; let all = s.movie.ways.unwrap_or_else(|| Ways::of(w)); let c = &mut s.movie.clips[i]; let was = c.clone();
    ui.add(egui::TextEdit::singleline(&mut c.title).desired_width(wide - 8.0).hint_text(tr!("Name of the scene", "장면 이름")));
    if !names.is_empty() { ui.horizontal(|ui| { ui.colored_label(DIM, tr!("Player", "선수")); let now = names.iter().find(|n| n.0 == c.steam).map_or("", |n| n.1.as_str()).to_string(); egui::ComboBox::from_id_salt("film who").width(wide - 60.0).height(320.0).selected_text(now).show_ui(ui, |ui| for (id, n) in &names { ui.selectable_value(&mut c.steam, id.clone(), n); }); });
        ui.horizontal(|ui| { ui.colored_label(DIM, tr!("Skins", "스킨")); if ui.add(egui::Button::new(tr!("Change guns, knife, gloves, agent", "총, 칼, 장갑, 에이전트 바꾸기")).selected(w.closet.is_some())).on_hover_text(tr!("Changes the skins of the players in this scene. (K)\nOther scenes from the same demo, and the demo itself, change too.", "이 장면에 나오는 선수들의 스킨을 바꿉니다. (K)\n같은 데모를 쓰는 다른 장면과 데모 감상에도 똑같이 바뀝니다.")).clicked() { w.closet = if w.closet.is_some() { None } else { Some(Default::default()) }; } }); }
    head(ui, tr!("Camera", "카메라"));
    ui.horizontal_wrapped(|ui| { ui.set_width(wide); ui.spacing_mut().item_spacing = vec2(6.0, 6.0); for (v, t, _) in SHOTS { if chip(ui, t.now(), c.shot == v) { c.shot = v; } } });
    ui.label(egui::RichText::new(SHOTS.iter().find(|x| x.0 == c.shot).map_or("", |x| x.2.now())).size(12.0).color(DIM));
    let mut fly = s.fly;
    match c.shot {
        Shot::Chase | Shot::Around => {
            let t = format!("{:.0}°", c.orbit[0]); pull(ui, tr!("Sideways", "좌우"), &mut c.orbit[0], (-180.0, 180.0), &t, wide); let t = format!("{:.0}°", c.orbit[1]); pull(ui, tr!("Up/down", "위아래"), &mut c.orbit[1], (-30.0, 80.0), &t, wide); let t = format!("{:.1}m", c.orbit[2]); pull(ui, tr!("Distance", "거리"), &mut c.orbit[2], (0.8, 12.0), &t, wide);
            if c.shot == Shot::Around { let t = trf!("{:.0}°/s", "{:.0}°/초", c.turn); pull(ui, tr!("Turning speed", "도는 속도"), &mut c.turn, (-180.0, 180.0), &t, wide); }
        }
        Shot::Path => {
            ui.horizontal(|ui| { if ui.button(if fly { tr!("Done placing", "자리 찾기 끝") } else { tr!("Place points", "자리 찾기") }).on_hover_text(tr!("Move the camera yourself. K puts a point at the current time where you want one.", "카메라를 직접 움직입니다. 원하는 자리에서 K를 누르면 지금 시각에 그 자리가 놓입니다.")).clicked() { fly = !fly; } ui.colored_label(DIM, trf!("Points: {}", "자리 {}개", c.keys.len())); if !c.keys.is_empty() && ui.button(tr!("Remove all", "모두 지우기")).clicked() { c.keys.clear(); } });
            let mut drop = None; for (n, k) in c.keys.iter_mut().enumerate() { ui.horizontal(|ui| { ui.colored_label(DIM, trf!("{}. {:.2} s", "{}. {:.2}초", n + 1, (k.at - was.from) / was.rate)); let mut f = k.fov; if ui.add(egui::DragValue::new(&mut f).range(10.0..=120.0).speed(0.5).suffix("°")).changed() { k.fov = f; } if ui.button(tr!("Remove", "빼기")).clicked() { drop = Some(n); } }); } if let Some(n) = drop { c.keys.remove(n); }
            if at.is_none() && fly { ui.colored_label(DIM, tr!("Move the playhead into this scene.", "재생 위치를 이 장면 안으로 옮기세요.")); }
        }
        _ => {}
    }
    if c.shot != Shot::Path { let mut f = if c.fov > 0.0 { c.fov } else { 90.0 }; let t = if c.fov > 0.0 { format!("{:.0}°", c.fov) } else { tr!("Game", "게임").into() }; if pull(ui, tr!("Field of view", "시야각"), &mut f, (20.0, 120.0), &t, wide) { c.fov = if (f - 90.0).abs() < 1.5 { 0.0 } else { f }; } }
    if matches!(c.shot, Shot::Head | Shot::Body) { let mut k = c.kick.unwrap_or(crate::recoil::MORE); let t = c.kick.map_or(tr!("as set", "설정대로").into(), |k| format!("{:.0}%", k * 100.0)); if pull(ui, tr!("View recoil", "화면 반동"), &mut k, crate::recoil::RANGE, &t, wide) { c.kick = Some(ui::notched(k)); } let mut p = c.push.unwrap_or(1.0); let t = c.push.map_or(tr!("as set", "설정대로").into(), |k| format!("{:.0}%", k * 100.0)); if pull(ui, tr!("Gun recoil", "총과 팔 반동"), &mut p, crate::recoil::RANGE, &t, wide) { c.push = Some(ui::notched(p)); } if (c.kick.is_some() || c.push.is_some()) && ui.button(tr!("Recoil as set", "반동을 설정대로")).clicked() { c.kick = None; c.push = None; } }
    if matches!(c.shot, Shot::Chase | Shot::Around) { let mut p = c.push.unwrap_or(w.third); let t = c.push.map_or(tr!("as set", "설정대로").into(), |k| format!("{:.0}%", k * 100.0)); if pull(ui, tr!("Gun recoil", "총 반동"), &mut p, crate::recoil::RANGE, &t, wide) { c.push = Some(ui::notched(p)); } if c.push.is_some() && ui.button(tr!("Recoil as set", "반동을 설정대로")).clicked() { c.push = None; } }
    head(ui, tr!("Depth of field", "심도"));
    ui.horizontal(|ui| { if chip(ui, tr!("Same as movie", "영화와 같게"), c.lens.is_none()) { c.lens = None; } if chip(ui, tr!("Only this scene", "이 장면만 따로"), c.lens.is_some()) && c.lens.is_none() { c.lens = Some(Lens { on: true, ..film }); } });
    match &mut c.lens { Some(l) => ui::focus(ui, l, s.sharp, wide), None => { ui.label(egui::RichText::new(if film.on { tr!("Uses the depth of field of the whole movie. Change it under \"Whole movie\".", "영화 전체의 심도를 씁니다. \"영화 전체\"에서 바꿀 수 있습니다.") } else { tr!("Everything is sharp now.", "지금은 전부 또렷하게 나옵니다.") }).size(12.0).color(DIM)); } }
    head(ui, tr!("Hands and display", "손과 화면 표시"));
    ui.horizontal(|ui| { if chip(ui, tr!("Same as movie", "영화와 같게"), c.ways.is_none()) { c.ways = None; } if chip(ui, tr!("Only this scene", "이 장면만 따로"), c.ways.is_some()) && c.ways.is_none() { c.ways = Some(all); } });
    match &mut c.ways { Some(v) => { ui.add_space(4.0); body(ui, v, Some(c.shot), wide); over(ui, v); } None => { ui.label(egui::RichText::new(tr!("Muzzle rise, light flares, bodycam hands and aiming, lean, opponent's view, X-ray and keys are the same as in \"Whole movie\".", "총구 들림, 조명 빛 번짐, 바디캠의 손과 조준, 기울기, 상대 시점, 투시, 누른 키를 \"영화 전체\"와 같게 씁니다.")).size(12.0).color(DIM)); } }
    head(ui, tr!("Speed", "속도"));
    let t = trf!("{:.2}×", "{:.2}배", c.speed); let mut v = c.speed.log2(); if pull(ui, tr!("Speed", "빠르기"), &mut v, (-3.4, 2.0), &t, wide) { c.speed = if v.abs() < 0.08 { 1.0 } else { 2f32.powf(v) }; }
    let t = if c.slow > 0.995 { tr!("None", "없음").into() } else { format!("{:.0}%", c.slow * 100.0) }; let mut v = 1.0 - c.slow; if pull(ui, tr!("Kill slow-mo", "킬 슬로모션"), &mut v, (0.0, 0.92), &t, wide) { c.slow = 1.0 - v; }
    ui.horizontal(|ui| { ui.colored_label(DIM, trf!("{length:.2} s", "{length:.2}초")); for (t, a, b) in [(tr!("Start −", "앞 −"), 16.0, 0.0), (tr!("Start +", "앞 +"), -16.0, 0.0), (tr!("End −", "뒤 −"), 0.0, -16.0), (tr!("End +", "뒤 +"), 0.0, 16.0)] { if ui.small_button(t).clicked() { c.from = (c.from + a).clamp(0.0, c.to - 8.0); c.to = (c.to + b).max(c.from + 8.0); } } });
    head(ui, tr!("Transition", "장면이 바뀔 때"));
    ui.horizontal_wrapped(|ui| { ui.set_width(wide); ui.spacing_mut().item_spacing = vec2(6.0, 6.0); for (v, t) in JOINS { if chip(ui, t.now(), c.join == v) { c.join = v; } } });
    if c.join != Join::Cut { let t = trf!("{:.2} s", "{:.2}초", c.long); pull(ui, tr!("Length", "길이"), &mut c.long, (0.05, 2.0), &t, wide); }
    head(ui, tr!("Text", "글자"));
    ui.add(egui::TextEdit::multiline(&mut c.text).desired_rows(2).desired_width(wide - 8.0).hint_text(tr!("Text to show in the picture", "화면에 넣을 글")));
    if !c.text.is_empty() { ui.horizontal(|ui| for (v, t) in [(0u8, tr!("Top", "위")), (1, tr!("Middle", "가운데")), (2, tr!("Bottom", "아래"))] { if chip(ui, t, c.place == v) { c.place = v; } }); let t = format!("{:.0}", c.size); pull(ui, tr!("Size", "크기"), &mut c.size, (16.0, 160.0), &t, wide); }
    head(ui, tr!("Weather in this scene", "이 장면의 날씨"));
    ui.horizontal(|ui| { if chip(ui, tr!("Same as movie", "영화와 같게"), c.weather.is_none()) { c.weather = None; } if chip(ui, tr!("Its own", "따로 정하기"), c.weather.is_some()) && c.weather.is_none() { c.weather = Some(Weather { on: true, ..Default::default() }); } });
    if let Some(v) = &mut c.weather { changed |= ui::sky(ui, v, wide); }
    ui.add_space(20.0);
    if fly != s.fly { s.fly = fly; if fly { s.playing = false; } }
    changed || s.movie.clips[i] != was
}

fn whole(ui: &mut Ui, s: &mut Studio, w: &Watch, wide: f32, acts: &mut Vec<Act>) -> bool {
    let was = s.movie.clone(); let m = &mut s.movie; let part = |v: f32| format!("{:.0}%", v * 100.0);
    ui.add(egui::TextEdit::singleline(&mut m.name).desired_width(wide - 8.0).hint_text(tr!("Name of the movie", "영화 이름")));
    head(ui, tr!("Music", "음악"));
    ui.horizontal(|ui| { if ui.button(if m.music.is_some() { tr!("Other music", "다른 음악") } else { tr!("Choose music", "음악 고르기") }).clicked() { acts.push(Act::Studio(Do::PickMusic)); } if m.music.is_some() && ui.button(tr!("Remove", "빼기")).clicked() { acts.push(Act::Studio(Do::NoMusic)); } });
    if let Some(f) = &m.music { ui.colored_label(DIM, f.file_name().map_or(String::new(), |n| n.to_string_lossy().to_string())); let t = part(m.music_gain); pull(ui, tr!("Music volume", "음악 크기"), &mut m.music_gain, (0.0, 1.5), &t, wide); let t = trf!("{:.1} s", "{:.1}초", m.music_from); let mut v = m.music_from as f32; if pull(ui, tr!("Music start", "음악 시작점"), &mut v, (0.0, s.tune.as_ref().map_or(240.0, |t| t.seconds as f32)), &t, wide) { m.music_from = v as f64; } }
    let t = part(m.game_gain); pull(ui, tr!("Game sound", "게임 소리"), &mut m.game_gain, (0.0, 1.0), &t, wide);
    { let now = m.rays.unwrap_or(w.rays); let mut on = now; ui.horizontal(|ui| { ui.colored_label(DIM, tr!("Ray-traced sound", "레이 사운드")); if chip(ui, tr!("On", "켜기"), on) { on = true; } if chip(ui, tr!("Off", "끄기"), !on) { on = false; } }).response.on_hover_text(tr!("Works out sound by ray tracing. Walls block it, it comes around corners, and every place echoes differently.", "소리를 레이트레이싱으로 계산합니다. 벽에 막히고, 모퉁이를 돌아 들리고, 장소마다 다르게 울립니다.")); if on != now { m.rays = Some(on); } }
    head(ui, tr!("Look", "화면 느낌")); let l = &mut m.look;
    for (n, v, r) in [(tr!("Contrast", "대비"), &mut l.contrast, (-0.6, 1.0)), (tr!("Saturation", "채도"), &mut l.colour, (-1.0, 0.8)), (tr!("Warmth", "색온도"), &mut l.warm, (-1.0, 1.0)), (tr!("Dark corners", "가장자리"), &mut l.corners, (0.0, 1.0)), (tr!("Film grain", "필름 입자"), &mut l.grain, (0.0, 1.0)), (tr!("Black bars", "위아래 띠"), &mut l.bars, (0.0, 1.0)), (tr!("Motion blur", "모션 블러"), &mut l.blur, (0.0, 1.0))] { let t = part(*v); if pull(ui, n, v, r, &t, wide) && v.abs() < 0.03 { *v = 0.0; } }
    ui.colored_label(DIM, tr!("Motion blur is only in the exported video.", "모션 블러는 내보낸 영상에만 들어갑니다."));
    ui.add_space(8.0); ui::focus(ui, &mut m.lens, s.sharp, wide); ui.colored_label(DIM, tr!("To set it for one scene, change it under \"Scene\".", "장면마다 따로 정하려면 \"장면\"에서 바꾸세요."));
    let now = m.ways.unwrap_or_else(|| Ways::of(w)); let mut v = now; let sizes = (m.mark_size.unwrap_or(w.mark_size), m.mark_open.unwrap_or(w.mark_open)); let mut to = sizes;
    ui.add_space(10.0); body(ui, &mut v, None, wide);
    head(ui, tr!("What is shown", "화면에 보이는 것")); ui.horizontal(|ui| { ui.checkbox(&mut m.feed, tr!("Kill feed", "킬로그")); ui.checkbox(&mut m.cross, tr!("Crosshair", "크로스헤어")); }); over(ui, &mut v); ui.add_space(6.0);
    ui::marks(ui, &mut m.marks, wide); ui::mark_ways(ui, m.marks, &mut to.0, &mut to.1, wide); if to.0 != sizes.0 { m.mark_size = Some(to.0); } if to.1 != sizes.1 { m.mark_open = Some(to.1); }
    if v != now { m.ways = Some(v); } if (m.ways.is_some() || m.mark_size.is_some() || m.mark_open.is_some() || m.rays.is_some()) && ui.button(tr!("As in the replay", "리플레이 설정대로")).on_hover_text(tr!("Puts hands, camera, kill marks and ray-traced sound back to what is set for watching demos, and turns off the opponent's view, X-ray and keys.", "손과 카메라, 킬 표시의 크기와 회전, 레이 사운드를 데모를 볼 때의 설정으로 되돌리고, 상대 시점과 투시와 누른 키는 끕니다.")).clicked() { m.ways = None; m.mark_size = None; m.mark_open = None; m.rays = None; }
    head(ui, tr!("Weather", "날씨")); ui.horizontal(|ui| if ui.button(if s.sky { tr!("Hide weather", "날씨 접기") } else { tr!("Set weather", "날씨 정하기") }).clicked() { s.sky = !s.sky; }); if s.sky { ui::sky(ui, &mut m.weather, wide); }
    head(ui, tr!("Quality", "화질")); ui.horizontal_wrapped(|ui| { ui.set_width(wide); ui.spacing_mut().item_spacing = vec2(6.0, 6.0); for (v, t, h) in crate::stage::QUALITIES { if ui::told_chip(ui, t.now(), w.quality == v, h.now()) && w.quality != v { acts.push(Act::Quality(v)); } } }); ui.label(egui::RichText::new(tr!("This is also the quality for watching demos, and it is used for the exported video.", "데모를 볼 때의 화질과 함께 바뀌고, 내보낸 영상에도 쓰입니다.")).size(12.0).color(DIM));
    head(ui, tr!("Export", "내보내기"));
    ui.horizontal_wrapped(|ui| { ui.set_width(wide); ui.spacing_mut().item_spacing = vec2(6.0, 6.0); let own = s.own || !SIZES.iter().any(|x| x.0 == m.size); for (z, t) in SIZES { if chip(ui, t.now(), !own && m.size == z) { m.size = z; s.own = false; } } if ui::told_chip(ui, tr!("Custom", "직접 지정"), own, tr!("Type the width and height in pixels.", "가로와 세로를 픽셀 수로 적습니다.")) { s.own = true; } });
    if s.own || !SIZES.iter().any(|x| x.0 == m.size) {
        ui.allocate_ui_with_layout(vec2(wide, 30.0), egui::Layout::left_to_right(egui::Align::Center), |ui| {
            let mut to = m.size; for (i, about) in [tr!("Width. Click to type, or drag sideways.", "가로. 눌러서 적거나 좌우로 끕니다."), tr!("Height. Click to type, or drag sideways.", "세로. 눌러서 적거나 좌우로 끕니다.")].into_iter().enumerate() { if i == 1 { ui.colored_label(DIM, "×"); } ui.add_sized([68.0, 28.0], egui::DragValue::new(&mut to[i]).range(SIDES[0]..=SIDES[1]).speed(2.0).update_while_editing(false)).on_hover_text(about); }
            if ui.button(tr!("Swap sides", "가로세로 바꾸기")).clicked() { to.swap(0, 1); } if to != m.size { m.size = sized(to); }
        });
        let [w, h] = m.size.map(|v| v as f32); let dots = w * h / (3840.0 * 2160.0); ui.label(egui::RichText::new(trf!("Aspect ratio {:.2}:1, {:.0}% of the drawing work of 4K.{}", "화면 비율 {:.2}:1, 그릴 양은 4K의 {:.0}%입니다.{}", w / h, dots * 100.0, if dots > 1.05 { tr!(" More than 4K needs a lot of graphics memory and can take much longer.", " 4K보다 크면 그래픽 메모리를 많이 써서 훨씬 오래 걸릴 수 있습니다.") } else { "" })).size(12.0).color(DIM));
    }
    ui.horizontal(|ui| for f in [30, 60, 120] { if chip(ui, &trf!("{f} fps", "{f}프레임"), m.fps == f) { m.fps = f; } });
    ui.horizontal(|ui| for (q, t) in [(0u8, tr!("Small file", "작은 파일")), (1, tr!("Good quality", "좋은 화질")), (2, tr!("Best quality", "최고 화질"))] { if chip(ui, t, m.quality == q) { m.quality = q; } });
    ui.add_space(6.0); if ui.add_enabled(!m.clips.is_empty(), egui::Button::new(egui::RichText::new(tr!("Export video", "영상으로 내보내기")).font(bold(14.0)).color(INK)).fill(T)).clicked() { acts.push(Act::Studio(Do::Export)); }
    if let Some(f) = s.done.clone() { ui.horizontal(|ui| { ui.colored_label(TEXT, tr!("The video is done.", "영상을 만들었습니다.")); if ui.button(tr!("Open folder", "폴더 열기")).clicked() { acts.push(Act::Studio(Do::Show(f))); } }); }
    ui.add_space(20.0);
    s.movie != was
}

/// All movies that were begun, on the first page.
pub fn shelf(ui: &mut Ui, l: &[(PathBuf, Movie)], sure: &mut Option<PathBuf>, acts: &mut Vec<Act>) {
    ui.horizontal(|ui| { ui.colored_label(DIM, tr!("Collect scenes, set camera, speed, music and weather, and make a video file.", "장면을 모아 카메라, 속도, 음악, 날씨를 정하고 영상 파일로 만듭니다.")); ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| if ui.add(egui::Button::new(egui::RichText::new(tr!("New frag movie", "새 프랙무비")).font(bold(14.0)).color(INK)).fill(T)).clicked() { acts.push(Act::Studio(Do::New)); }); });
    ui.add_space(10.0);
    if l.is_empty() { ui.add_space(20.0); ui.colored_label(DIM, tr!("There are none yet. You can also add scenes from \"Find highlights\".", "아직 만든 것이 없습니다. \"하이라이트 찾기\"에서 장면을 담아도 됩니다.")); return; }
    egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| for (f, m) in l {
        let (r, x) = ui.allocate_exact_size(vec2(ui.available_width(), 44.0), Sense::click()); let x = x.on_hover_cursor(CursorIcon::PointingHand); let p = ui.painter().clone();
        if x.hovered() { p.rect_filled(r, 4, Color32::from_rgb(0x18, 0x20, 0x1d)); }
        let drop = sure.as_ref() == Some(f); let text = if drop { tr!("Really delete", "정말 지우기") } else { tr!("Delete", "지우기") }; let bw = width(ui, text, plain(14.0)) + 24.0; let b = Rect::from_min_size(pos2(r.right() - bw - 6.0, r.top() + 7.0), vec2(bw, 30.0));
        p.text(r.left_center() + vec2(8.0, 0.0), Align2::LEFT_CENTER, &m.name, bold(15.0), TEXT); let t = m.tables(); p.text(pos2(r.left() + 330.0, r.center().y), Align2::LEFT_CENTER, trf!("Scenes: {}  ·  {}", "장면 {}개  ·  {}", m.clips.len(), seconds(Movie::length(&t))), plain(14.0), DIM);
        if ui::button(ui, b, &f.to_string_lossy(), text, drop).clicked() { if drop { acts.push(Act::Studio(Do::Remove(f.clone()))); *sure = None; } else { *sure = Some(f.clone()); } } else if x.clicked() { acts.push(Act::Studio(Do::Open(f.clone()))); }
        p.line_segment([r.left_bottom(), r.right_bottom()], Stroke::new(1.0, Color32::from_rgb(0x1f, 0x28, 0x24)));
    });
}
