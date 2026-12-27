//! The other pages of a demo beside its scoreboard: the match from above, where things happened, grenades, duels, weapons, money and chat, and all of it as files.
use crate::lang::Says;
use crate::app::{Act, Radar, clock};
use crate::board::{Sum, hue};
use crate::demo::{Demo, State, after, extra};
use crate::library::gun;
use crate::ui::{CT, DIM, HIT, INK, OVER, PLATE, RULE, T, TEXT, bold, button, chip, line, plain, side, why, width};
use egui::{Align2, Color32, CursorIcon, Key, Painter, Pos2, Rect, Sense, Shape, Stroke, Ui, pos2, vec2};
use std::collections::{BTreeMap, HashMap};
use std::path::Path;
use std::time::Instant;

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Tab { #[default] Score, Above, Heat, Nades, Duels, Guns, Money, Chat }
pub const TABS: [(Tab, Says); 8] = [(Tab::Score, Says("Scoreboard", "점수판")), (Tab::Above, Says("2D view", "2D 보기")), (Tab::Heat, Says("Heatmap", "히트맵")), (Tab::Nades, Says("Grenades", "수류탄")), (Tab::Duels, Says("Duels", "맞대결")), (Tab::Guns, Says("Weapons", "무기")), (Tab::Money, Says("Economy", "경제")), (Tab::Chat, Says("Chat", "채팅"))];

/// What is chosen on these pages.
pub struct More { pub tab: Tab, map: Option<Option<Radar>>, tick: f64, pub playing: bool, speed: f64, last: Instant, names: bool, low: bool, heat: Heat, kind: usize, team: u8, who: Option<usize>, pointed: Option<usize>, told: Option<(String, Instant)> }
struct Heat { of: usize, team: u8, who: Option<usize>, key: Option<(usize, u8, Option<usize>, bool)>, picture: Option<egui::TextureHandle>, n: usize }
impl Default for More { fn default() -> More { More { tab: Tab::Score, map: None, tick: -1.0, playing: false, speed: 1.0, last: Instant::now(), names: true, low: false, heat: Heat { of: 0, team: 0, who: None, key: None, picture: None, n: 0 }, kind: 0, team: 0, who: None, pointed: None, told: None } } }

/// The game's map picture, without the map itself being there.
fn radar(ctx: &egui::Context, map: &str) -> Option<Radar> {
    let dir = crate::home().join("cache/maps").join(map); let info: serde_json::Value = serde_json::from_slice(&std::fs::read(dir.join("map.json")).ok()?).ok()?; crate::app::radar_of(ctx, &dir, &info)
}

type Play<'a> = &'a dyn Fn(Option<f64>, Option<usize>) -> Act;

/// The row of names under the title. Returns how far down it reaches.
pub fn names(ui: &mut Ui, m: &mut More, s: &Sum, at: Pos2, right: f32) -> f32 {
    let p = ui.painter().clone(); let mut x = at.x; let chat = !s.demo.events("chat").is_empty();
    for (t, name) in TABS { if t == Tab::Chat && !chat { continue; } let on = m.tab == t; let f = if on { bold(15.0) } else { plain(15.0) }; let r = Rect::from_min_size(pos2(x, at.y), vec2(width(ui, name.now(), f.clone()), 32.0)); let q = ui.interact(r, ui.scope_id().with(("page", name)), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
        p.text(r.left_center(), Align2::LEFT_CENTER, name.now(), f, if on || q.hovered() { TEXT } else { DIM }); if on { p.line_segment([r.left_bottom(), r.right_bottom()], Stroke::new(2.0, TEXT)); } if q.clicked() { m.tab = t; m.playing = false; } x = r.right() + 20.0; }
    p.line_segment([pos2(at.x, at.y + 32.0), pos2(right, at.y + 32.0)], Stroke::new(1.0, RULE)); at.y + 32.0
}

/// Writes everything down as tables for a spreadsheet and as one file for programs, and opens the folder.
pub fn export(m: &mut More, s: &Sum, name: &str) {
    let clean: String = name.trim_end_matches(".dem").chars().map(|c| if c.is_alphanumeric() || "-_ .·".contains(c) { c } else { '_' }).collect(); let dir = crate::home().join("exports").join(clean.trim());
    let done = write(s, &dir); m.told = Some((match &done { Ok(n) => trf!("Files saved: {n}, in exports/{}", "파일 {n}개를 저장했습니다: exports/{}", clean.trim()), Err(e) => trf!("Could not be saved: {e}", "저장하지 못했습니다: {e}") }, Instant::now())); if done.is_ok() { let _ = std::process::Command::new("explorer").arg(&dir).spawn(); }
}
pub fn note(m: &More) -> Option<&str> { m.told.as_ref().filter(|t| t.1.elapsed().as_secs() < 8).map(|t| t.0.as_str()) }

/// The page that is chosen, for all but the first.
pub fn page(ui: &mut Ui, m: &mut More, s: &Sum, play: Play, acts: &mut Vec<Act>) {
    if m.map.is_none() && matches!(m.tab, Tab::Above | Tab::Heat | Tab::Nades) { m.map = Some(radar(ui.ctx(), &s.demo.map)); }
    let kept = m.map.take(); let map = kept.as_ref().and_then(|x| x.as_ref());
    match m.tab { Tab::Above => above(ui, m, map, s, play, acts), Tab::Heat => heat(ui, m, map, s), Tab::Nades => nades(ui, m, map, s, play, acts), Tab::Duels => duels(ui, s), Tab::Guns => guns(ui, m, s), Tab::Money => money(ui, s, play, acts), Tab::Chat => chat(ui, s, play, acts), Tab::Score => {} }
    m.map = kept;
}

// ---- the map as a page ---------------------------------------------------------------------

/// The picture of the map in a square, and where places of the game lie on it.
struct Sheet { r: Rect, x: f32, y: f32, k: f32 }
impl Sheet {
    fn at(&self, x: f32, y: f32) -> Pos2 { self.r.min + vec2((x - self.x) * self.k, (self.y - y) * self.k) }
    fn far(&self, d: f32) -> f32 { d * self.k }
}
fn sheet(p: &Painter, r: Rect, m: &Radar, low: bool, light: u8) -> Sheet {
    p.rect_filled(r, 6, Color32::from_rgb(0x0d, 0x11, 0x10)); let picture = m.lower.as_ref().filter(|_| low).unwrap_or(&m.upper);
    p.image(picture.id(), r, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::from_gray(light)); Sheet { r, x: m.x, y: m.y, k: r.width() / (1024.0 * m.scale) }
}
fn no_map(ui: &mut Ui) { ui.add_space(30.0); ui.colored_label(DIM, tr!("This map has not been converted yet, so there is no picture of it. Play the demo once to get it.", "이 맵은 아직 변환하지 않아 지도 그림이 없습니다. 데모를 한 번 재생하면 생깁니다.")); }
fn shape(kind: &str) -> (Color32, &'static str) { match kind { "Smoke Grenade" => (Color32::from_rgb(0xc9, 0xd1, 0xd3), tr!("Smoke", "연막탄")), "Flashbang" => (Color32::from_rgb(0xf4, 0xf0, 0xc0), tr!("Flashbang", "섬광탄")), "HE Grenade" => (Color32::from_rgb(0xd9, 0x58, 0x3f), tr!("HE grenade", "고폭탄")), "Decoy Grenade" => (Color32::from_rgb(0x8f, 0x9a, 0x95), tr!("Decoy", "유인탄")), _ => (Color32::from_rgb(0xe8, 0x92, 0x3a), tr!("Molotov", "화염병")) } }
/// Up to where a grenade was on its way: what lies about afterwards is no part of it.
fn flown(e: &crate::demo::Event) -> usize { let p = &e.path; if p.len() > 2 && p[p.len() - 1][0] - p[p.len() - 2][0] > 8.0 { p.len() - 1 } else { p.len() } }

/// The match from above.
fn above(ui: &mut Ui, m: &mut More, map: Option<&Radar>, s: &Sum, play: Play, acts: &mut Vec<Act>) {
    let Some(map) = map else { no_map(ui); return }; let d = &s.demo; let rate = d.rate;
    if s.turns.is_empty() { return; } if m.tick < 0.0 { m.tick = s.turns[0].live; }
    let i = s.turns.iter().rposition(|t| t.from <= m.tick).unwrap_or(0); let t = &s.turns[i]; let until = s.turns.get(i + 1).map_or(d.last, |n| n.from - 1.0); let dt = m.last.elapsed().as_secs_f64().min(0.1); m.last = Instant::now();
    if m.playing { m.tick += dt * rate * m.speed; if m.tick >= d.last { m.tick = d.last; m.playing = false; } }
    ui.input(|i_| { if i_.key_pressed(Key::Space) { m.playing = !m.playing; } let long = if i_.modifiers.shift { 1.0 } else { 5.0 }; if i_.key_pressed(Key::ArrowLeft) { m.tick = (m.tick - long * rate).max(d.first); } if i_.key_pressed(Key::ArrowRight) { m.tick = (m.tick + long * rate).min(d.last); } if i_.key_pressed(Key::N) { if let Some(n) = s.turns.get(i + 1) { m.tick = n.live; } } if i_.key_pressed(Key::P) { m.tick = s.turns[if m.tick - t.live < 3.0 * rate { i.saturating_sub(1) } else { i }].live; } });
    let tick = m.tick; let all = ui.available_rect_before_wrap(); let big = (all.height() - 78.0).min(all.width() - 400.0).max(260.0); let p = ui.painter().clone(); let r = Rect::from_min_size(all.min, vec2(big, big)); let q = sheet(&p, r, map, m.low, 200); let c = p.with_clip_rect(r); let split = map.split;
    let here = |z: f32| split.is_none_or(|x| (z < x) == m.low); let since = |k: f64| ((tick - k) / rate) as f32;
    // What lies on the ground and in the air.
    let l = d.events("smoke"); let ends = d.events("smoke_end"); for e in l[..after(l, tick)].iter().rev().take_while(|e| tick - e.k < 23.0 * rate) { let end = ends.iter().find(|x| x.id == e.id && x.k > e.k).map_or(e.k + 22.0 * rate, |x| x.k); if tick < end { c.circle(q.at(e.pos[0], e.pos[1]), q.far(144.0) * crate::smoke::spreads(since(e.k)), Color32::from_rgba_unmultiplied(0xc9, 0xd1, 0xd3, if here(e.pos[2]) { 120 } else { 40 }), Stroke::new(1.0, Color32::from_white_alpha(70))); c.text(q.at(e.pos[0], e.pos[1]), Align2::CENTER_CENTER, format!("{:.0}", (end - tick) / rate), bold(12.0), INK); } }
    for f in &d.blazes { let Some(b) = f.list.iter().rev().find(|x| x.0 <= tick) else { continue }; if tick - f.list.last().map_or(0.0, |x| x.0) > rate * 1.0 { continue; } for g in &b.1 { c.circle_filled(q.at(g[0], g[1]), q.far(42.0).max(2.0), Color32::from_rgba_unmultiplied(0xe8, 0x79, 0x2f, 90)); } }
    let l = d.events("nade"); for e in l[..after(l, tick)].iter().rev().take_while(|e| tick - e.k < 16.0 * rate) { let n = flown(e); let w: Vec<Pos2> = e.path[..n].iter().take_while(|x| x[0] as f64 <= tick).map(|x| q.at(x[1], x[2])).collect(); if w.is_empty() || tick - e.path[n - 1][0] as f64 > rate * 0.3 { continue; } let (ink, _) = shape(&e.kind); let head = w[w.len() - 1]; c.add(Shape::line(w, Stroke::new(1.5, ink.gamma_multiply(0.6)))); c.circle_filled(head, 4.0, ink); }
    for (k, ink, wide) in [("he", HIT, 350.0), ("flash", Color32::WHITE, 200.0)] { let l = d.events(k); for e in l[..after(l, tick)].iter().rev().take_while(|e| since(e.k) < 0.5) { let u = since(e.k) / 0.5; c.circle_stroke(q.at(e.pos[0], e.pos[1]), q.far(wide) * u.sqrt(), Stroke::new(3.0 * (1.0 - u), ink)); } }
    for k in d.kills.iter().filter(|k| k.k >= t.from && k.k <= tick) { if let Some(o) = d.sample(k.k - 1.0, k.v.max(0) as usize) { let a = q.at(o.x, o.y); let ink = side(o.team).gamma_multiply(if here(o.z) { 0.8 } else { 0.3 }); for v in [vec2(5.0, 5.0), vec2(5.0, -5.0)] { c.line_segment([a - v, a + v], Stroke::new(2.0, ink)); } } }
    let b = d.events("bomb"); if let Some(b) = b[..after(b, tick)].last().filter(|b| b.pos[0] != 0.0 && b.k >= t.from) { let a = q.at(b.pos[0], b.pos[1]); let on = d.round_at(tick).and_then(|r| r.planted).is_some_and(|x| x <= tick); if on { c.circle_stroke(a, 9.0 + 3.0 * ((tick / rate * 5.0).sin() as f32), Stroke::new(2.0, HIT)); } c.rect_filled(Rect::from_center_size(a, vec2(9.0, 6.0)), 1, HIT); }
    // Shots, then whoever is alive.
    for e in d.fire[..after(&d.fire, tick)].iter().rev().take_while(|e| since(e.k) < 0.12) { if d.eq(e.w) >= 400 { continue; } if let Some(o) = d.sample(e.k, e.p) { let y = o.yaw.to_radians(); c.line_segment([q.at(o.x, o.y), q.at(o.x + y.cos() * 1400.0, o.y + y.sin() * 1400.0)], Stroke::new(1.2, Color32::from_rgba_unmultiplied(0xff, 0xe9, 0xb0, (200.0 * (1.0 - since(e.k) / 0.12)) as u8))); } }
    let now: Vec<(usize, State)> = crate::ui::players(d, tick);
    for (n, (slot, o)) in now.iter().enumerate().filter(|x| x.1.1.alive) { let a = q.at(o.x, o.y); let turn = -o.yaw.to_radians(); let ink = side(o.team).gamma_multiply(if here(o.z) { 1.0 } else { 0.35 }); let big = 8.0; let mut l = vec![a + vec2(turn.cos(), turn.sin()) * big * 1.8]; for j in 0..=14 { let x = turn + 0.6 + j as f32 / 14.0 * (std::f32::consts::TAU - 1.2); l.push(a + vec2(x.cos(), x.sin()) * big); }
        let blind = o.flash > 0.4; c.add(Shape::convex_polygon(l, if blind { Color32::WHITE } else { ink }, Stroke::new(1.0, Color32::from_black_alpha(160)))); c.text(a, Align2::CENTER_CENTER, (n + 1) % 10, bold(10.0), INK); if o.also(extra::BOMB) { c.rect_filled(Rect::from_center_size(a + vec2(0.0, -12.0), vec2(7.0, 4.0)), 0, HIT); }
        if m.names { c.text(a + vec2(1.0, 13.0), Align2::CENTER_TOP, &d.players[*slot].name, plain(11.0), Color32::from_black_alpha(200)); c.text(a + vec2(0.0, 12.0), Align2::CENTER_TOP, &d.players[*slot].name, plain(11.0), TEXT); } }
    // The round as a line, with all that happened in it.
    let g = Rect::from_min_size(pos2(r.left(), r.bottom() + 12.0), vec2(big, 18.0)); p.rect_filled(Rect::from_center_size(g.center(), vec2(g.width(), 6.0)), 3, PLATE); let x_of = |k: f64| g.left() + ((k - t.from) / (until - t.from).max(1.0)).clamp(0.0, 1.0) as f32 * g.width();
    p.rect_filled(Rect::from_min_max(pos2(x_of(t.from), g.center().y - 3.0), pos2(x_of(t.live), g.center().y + 3.0)), 3, RULE);
    for k in d.kills.iter().filter(|k| k.k >= t.from && k.k <= until) { let ink = now_side(d, k.k, k.a); p.rect_filled(Rect::from_center_size(pos2(x_of(k.k), g.center().y), vec2(3.0, 14.0)), 1, ink); } if let Some(k) = d.round_at(t.live + 1.0).and_then(|r| r.planted) { p.circle_filled(pos2(x_of(k), g.center().y), 4.0, HIT); }
    p.rect_filled(Rect::from_center_size(pos2(x_of(tick), g.center().y), vec2(2.0, 20.0)), 0, TEXT); let x = ui.interact(g, ui.scope_id().with("above line"), Sense::click_and_drag()).on_hover_cursor(CursorIcon::PointingHand); if let Some(a) = x.interact_pointer_pos().filter(|_| x.is_pointer_button_down_on() || x.dragged()) { m.tick = t.from + ((a.x - g.left()) / g.width()).clamp(0.0, 1.0) as f64 * (until - t.from); }
    let y = g.bottom() + 8.0; let mut at = r.left(); let mut place = |w: f32| { let q = Rect::from_min_size(pos2(at, y), vec2(w, 30.0)); at += w + 6.0; q };
    if button(ui, place(76.0), "above play", if m.playing { tr!("Pause", "일시정지") } else { tr!("Play", "재생") }, m.playing).on_hover_text(tr!("Space. ← → move 5 seconds, P and N one round", "Space. ← →로 5초씩, P와 N으로 라운드를 옮깁니다")).clicked() { m.playing = !m.playing; } for v in [0.5, 1.0, 2.0, 4.0, 8.0] { if button(ui, place(38.0), &format!("above {v}"), &format!("{v}"), m.speed == v).clicked() { m.speed = v; } }
    if button(ui, place(52.0), "above names", tr!("Names", "이름"), m.names).clicked() { m.names = !m.names; } if map.lower.is_some() && button(ui, place(64.0), "above low", tr!("Lower level", "아래층"), m.low).clicked() { m.low = !m.low; }
    if button(ui, place(116.0), "above 3d", tr!("3D from here", "여기부터 3D로"), false).on_hover_text(tr!("Watch in 3D from this moment", "이 순간부터 원래 화면으로 봅니다")).clicked() { acts.push(play(Some(tick), None)); }
    // Beside the map: the rounds, everybody, and the kills.
    let mut u = ui.new_child(egui::UiBuilder::new().max_rect(Rect::from_min_max(pos2(r.right() + 24.0, all.top()), all.max)).id_salt("above side")); let u = &mut u; let wide = all.right() - r.right() - 24.0;
    u.horizontal(|u| { u.label(egui::RichText::new(trf!("Round {}", "{}라운드", t.n)).font(bold(18.0))); u.label(egui::RichText::new(if tick < t.live { trf!("Freeze {}", "준비 {}", clock((t.live - tick) / rate)) } else { clock((tick - t.live) / rate) }).font(plain(15.0)).color(DIM)); if tick >= t.end { u.label(egui::RichText::new(why(t.why)).color(DIM)); } });
    u.horizontal_wrapped(|u| { u.set_width(wide); u.spacing_mut().item_spacing = vec2(3.0, 3.0); for (j, x) in s.turns.iter().enumerate() { let (z, y) = u.allocate_exact_size(vec2(26.0, 22.0), Sense::click()); let p = u.painter(); p.rect_filled(z, 3, x.won.map_or(PLATE, |w| hue(x.sides[w])).gamma_multiply(if j == i { 1.0 } else if y.hovered() { 0.6 } else { 0.32 })); p.text(z.center(), Align2::CENTER_CENTER, x.n, bold(11.0), if j == i { INK } else { TEXT }); if y.on_hover_cursor(CursorIcon::PointingHand).clicked() { m.tick = x.live; } } }); u.add_space(6.0);
    for team in 0..2 { let sd = t.sides[team]; for row in s.teams[team].iter() { let Some((n, (_, o))) = now.iter().enumerate().find(|x| x.1.0 == row.slot) else { continue }; let (z, _) = u.allocate_exact_size(vec2(wide, 21.0), Sense::hover()); let p = u.painter().clone(); let on = if o.alive { 1.0 } else { 0.35 }; p.rect_filled(Rect::from_min_size(z.min, vec2(3.0, 19.0)), 1, hue(sd).gamma_multiply(on)); p.text(z.left_center() + vec2(10.0, 0.0), Align2::LEFT_CENTER, (n + 1) % 10, bold(11.0), DIM); line(&p, z.left_center() + vec2(24.0, 0.0), 130.0, &row.name, plain(13.0), if o.alive { TEXT } else { DIM }, Align2::LEFT_CENTER);
            let bar = Rect::from_min_size(pos2(z.left() + 162.0, z.center().y - 4.0), vec2(60.0, 8.0)); p.rect_filled(bar, 2, PLATE); if o.alive { p.rect_filled(Rect::from_min_size(bar.min, vec2(bar.width() * o.hp as f32 / 100.0, 8.0)), 2, hue(sd)); p.text(pos2(bar.right() + 26.0, z.center().y), Align2::RIGHT_CENTER, o.hp, plain(11.0), DIM); line(&p, pos2(bar.right() + 34.0, z.center().y), wide - 162.0 - 60.0 - 34.0 - 52.0, d.weapons.get(o.weapon).map_or("", |w| w.name.as_str()), plain(12.0), TEXT, Align2::LEFT_CENTER); } p.text(z.right_center(), Align2::RIGHT_CENTER, format!("${}", o.money), plain(12.0), DIM); } u.add_space(5.0); }
    u.add_space(4.0); egui::ScrollArea::vertical().auto_shrink(false).id_salt("above kills").show(u, |u| for k in d.kills.iter().filter(|k| k.k >= t.from && k.k <= until) { let (z, y) = u.allocate_exact_size(vec2(wide, 20.0), Sense::click()); let p = u.painter().clone(); let on = if k.k <= tick { 1.0 } else { 0.4 }; if y.hovered() { p.rect_filled(z, 2, OVER); } let who = |s: i32| d.players.get(s.max(0) as usize).filter(|_| s >= 0).map_or("", |p| p.name.as_str());
        p.text(z.left_center() + vec2(2.0, 0.0), Align2::LEFT_CENTER, clock((k.k - t.live).max(0.0) / rate), plain(11.0), DIM); let a = line(&p, z.left_center() + vec2(40.0, 0.0), 120.0, who(k.a), plain(12.0), now_side(d, k.k, k.a).gamma_multiply(on), Align2::LEFT_CENTER); let g = line(&p, pos2(a.right() + 8.0, z.center().y), 110.0, &format!("{}{}", gun(d.eq(k.w)), if k.hs { " HS" } else { "" }), plain(11.0), DIM, Align2::LEFT_CENTER); line(&p, pos2(g.right() + 8.0, z.center().y), 120.0, who(k.v), plain(12.0), now_side(d, k.k, k.v).gamma_multiply(on), Align2::LEFT_CENTER); if y.on_hover_cursor(CursorIcon::PointingHand).clicked() { m.tick = (k.k - 3.0 * rate).max(t.from); } });
}
fn now_side(d: &Demo, k: f64, s: i32) -> Color32 { usize::try_from(s).ok().and_then(|s| d.sample(k - 1.0, s)).map_or(DIM, |o| side(o.team)) }

/// Chips for a side and a list of players, as every page below begins.
fn choose(ui: &mut Ui, s: &Sum, team: &mut u8, who: &mut Option<usize>) {
    for (v, t) in [(0, tr!("Both", "양쪽")), (2, tr!("Terrorists", "테러리스트")), (3, tr!("Counter-Terrorists", "대테러리스트"))] { if chip(ui, t, *team == v) { *team = v; } } ui.add_space(8.0);
    egui::ComboBox::from_id_salt("who").width(160.0).selected_text(who.map_or(tr!("All players", "모든 선수").to_string(), |w| s.demo.players[w].name.clone())).height(360.0).show_ui(ui, |ui| { ui.selectable_value(who, None, tr!("All players", "모든 선수")); for r in s.teams.iter().flatten() { ui.selectable_value(who, Some(r.slot), &r.name); } });
}

const HEATS: [Says; 8] = [Says("Kills from", "킬한 자리"), Says("Deaths", "죽은 자리"), Says("Shots from", "쏜 자리"), Says("Time spent", "머문 자리"), Says("Smoke", "연막탄"), Says("Flashbang", "섬광탄"), Says("HE grenade", "고폭탄"), Says("Molotov", "화염병")];
/// Every place that counts for a kind.
fn places(s: &Sum, of: usize, team: u8, who: Option<usize>) -> Vec<[f32; 3]> {
    let d = &s.demo; let mut l = vec![]; let first = s.turns.first().map_or(d.first, |t| t.from); let ok = |k: f64, p: i32| -> Option<State> { let p = usize::try_from(p).ok()?; if k < first || who.is_some_and(|w| w != p) { return None; } d.sample(k, p).filter(|o| o.team > 1 && (team == 0 || o.team == team)) };
    match of {
        0 | 1 => for k in &d.kills { if let Some(o) = ok(k.k - 1.0, if of == 0 { k.a } else { k.v }) { l.push([o.x, o.y, o.z]); } },
        2 => for e in &d.fire { if d.eq(e.w) < 400 { if let Some(o) = ok(e.k, e.p as i32) { l.push([o.x, o.y, o.z]); } } },
        3 => for t in &s.turns { let mut k = t.live; while k < t.end.min(d.last) { for p in 0..d.players.len() { if let Some(o) = ok(k, p as i32).filter(|o| o.alive) { l.push([o.x, o.y, o.z]); } } k += d.rate * 0.5; } },
        _ => for e in d.events("nade") { let hit = match of { 4 => e.kind == "Smoke Grenade", 5 => e.kind == "Flashbang", 6 => e.kind == "HE Grenade", _ => e.kind == "Molotov" || e.kind == "Incendiary Grenade" }; if hit && ok(e.k, e.p).is_some() { let n = flown(e); if n > 0 { let x = e.path[n - 1]; l.push([x[1], x[2], x[3]]); } } },
    }
    l
}
fn heat(ui: &mut Ui, m: &mut More, map: Option<&Radar>, s: &Sum) {
    ui.horizontal_wrapped(|ui| { ui.spacing_mut().item_spacing = vec2(5.0, 6.0); for (i, t) in HEATS.iter().enumerate() { if chip(ui, t, m.heat.of == i) { m.heat.of = i; } } });
    ui.horizontal(|ui| { let (mut a, mut b) = (m.heat.team, m.heat.who); choose(ui, s, &mut a, &mut b); (m.heat.team, m.heat.who) = (a, b); if map.is_some_and(|x| x.lower.is_some()) && chip(ui, tr!("Lower level", "아래층"), m.low) { m.low = !m.low; } }); ui.add_space(6.0);
    let Some(map) = map else { no_map(ui); return }; let key = (m.heat.of, m.heat.team, m.heat.who, m.low);
    if m.heat.key != Some(key) {
        // A grid over the picture, softened, and coloured in one tint from faint to strong.
        const N: usize = 256; let mut g = vec![0f32; N * N]; let l: Vec<_> = places(s, key.0, key.1, key.2).into_iter().filter(|p| map.split.is_none_or(|x| (p[2] < x) == key.3)).collect(); m.heat.n = l.len(); let k = N as f32 / (1024.0 * map.scale); let wide = if l.len() < 60 { 5.0f32 } else if l.len() < 1500 { 3.6 } else { 2.6 };
        for p in &l { let (x, y) = ((p[0] - map.x) * k, (map.y - p[1]) * k); let reach = (wide * 3.0) as i32; for dy in -reach..=reach { for dx in -reach..=reach { let (i, j) = (x as i32 + dx, y as i32 + dy); if i >= 0 && j >= 0 && (i as usize) < N && (j as usize) < N { let (u, v) = (i as f32 + 0.5 - x, j as f32 + 0.5 - y); g[j as usize * N + i as usize] += (-(u * u + v * v) / (2.0 * wide * wide)).exp(); } } } }
        let mut sorted: Vec<f32> = g.iter().copied().filter(|v| *v > 0.02).collect(); sorted.sort_by(f32::total_cmp); let top = sorted.get((sorted.len() as f32 * 0.985) as usize).copied().unwrap_or(1.0).max(0.6);
        let ramp = [(0.0, [0x5a, 0x33, 0x12]), (0.35, [0xb0, 0x5c, 0x18]), (0.7, [0xee, 0xa1, 0x35]), (1.0, [0xff, 0xf3, 0xcf])]; let ink = |v: f32| { let v = (v / top).clamp(0.0, 1.0).powf(0.7); let i = ramp.iter().rposition(|r| r.0 <= v).unwrap_or(0).min(2); let u = (v - ramp[i].0) / (ramp[i + 1].0 - ramp[i].0); let c: [u8; 3] = std::array::from_fn(|k| (ramp[i].1[k] as f32 + (ramp[i + 1].1[k] as f32 - ramp[i].1[k] as f32) * u) as u8); Color32::from_rgba_unmultiplied(c[0], c[1], c[2], ((v * 2.6).min(0.9) * 255.0) as u8) };
        m.heat.picture = Some(ui.ctx().load_texture("heat", egui::ColorImage::new([N, N], g.iter().map(|v| ink(*v)).collect()), egui::TextureOptions::LINEAR)); m.heat.key = Some(key);
    }
    let all = ui.available_rect_before_wrap(); let big = (all.height() - 16.0).min(all.width()).max(200.0); let r = Rect::from_min_size(all.min, vec2(big, big)); let p = ui.painter().clone(); sheet(&p, r, map, m.low, 120); if let Some(t) = &m.heat.picture { p.image(t.id(), r, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE); }
    let x = r.right() + 24.0; p.text(pos2(x, r.top() + 4.0), Align2::LEFT_TOP, HEATS[key.0].now(), bold(18.0), TEXT); p.text(pos2(x, r.top() + 32.0), Align2::LEFT_TOP, if m.heat.n == 0 { tr!("There is nothing to show.", "해당하는 기록이 없습니다.").into() } else { trf!("Places collected: {}.", "{}곳을 모았습니다.", m.heat.n) }, plain(13.0), DIM);
    let bar = Rect::from_min_size(pos2(x, r.top() + 64.0), vec2(180.0, 12.0)); for i in 0..60 { let v = i as f32 / 59.0; let c = if v < 0.35 { lerp([0x5a, 0x33, 0x12], [0xb0, 0x5c, 0x18], v / 0.35) } else if v < 0.7 { lerp([0xb0, 0x5c, 0x18], [0xee, 0xa1, 0x35], (v - 0.35) / 0.35) } else { lerp([0xee, 0xa1, 0x35], [0xff, 0xf3, 0xcf], (v - 0.7) / 0.3) }; p.rect_filled(Rect::from_min_size(pos2(bar.left() + i as f32 * 3.0, bar.top()), vec2(3.2, 12.0)), 0, c); } p.text(bar.left_bottom() + vec2(0.0, 5.0), Align2::LEFT_TOP, tr!("few", "적음"), plain(12.0), DIM); p.text(bar.right_bottom() + vec2(0.0, 5.0), Align2::RIGHT_TOP, tr!("many", "많음"), plain(12.0), DIM);
}
fn lerp(a: [u8; 3], b: [u8; 3], u: f32) -> Color32 { let c: [u8; 3] = std::array::from_fn(|k| (a[k] as f32 + (b[k] as f32 - a[k] as f32) * u) as u8); Color32::from_rgb(c[0], c[1], c[2]) }

/// Every grenade: from where to where. One that is chosen plays.
fn nades(ui: &mut Ui, m: &mut More, map: Option<&Radar>, s: &Sum, play: Play, acts: &mut Vec<Act>) {
    const KINDS: [(Says, &[&str]); 5] = [(Says("Smoke", "연막탄"), &["Smoke Grenade"]), (Says("Flashbang", "섬광탄"), &["Flashbang"]), (Says("HE grenade", "고폭탄"), &["HE Grenade"]), (Says("Molotov", "화염병"), &["Molotov", "Incendiary Grenade"]), (Says("All", "전부"), &[])];
    ui.horizontal(|ui| { for (i, k) in KINDS.iter().enumerate() { if chip(ui, k.0.now(), m.kind == i) { m.kind = i; } } ui.add_space(14.0); let (mut a, mut b) = (m.team, m.who); choose(ui, s, &mut a, &mut b); (m.team, m.who) = (a, b); if map.is_some_and(|x| x.lower.is_some()) && chip(ui, tr!("Lower level", "아래층"), m.low) { m.low = !m.low; } }); ui.add_space(6.0);
    let d = &s.demo; let first = s.turns.first().map_or(d.first, |t| t.from); let l: Vec<(usize, &crate::demo::Event, State)> = d.events("nade").iter().enumerate().filter(|(_, e)| e.k >= first && e.path.len() > 2 && (KINDS[m.kind].1.is_empty() || KINDS[m.kind].1.contains(&e.kind.as_str())) && m.who.is_none_or(|w| w as i32 == e.p)).filter_map(|(i, e)| Some((i, e, d.sample(e.k, usize::try_from(e.p).ok()?).filter(|o| m.team == 0 || o.team == m.team)?))).collect();
    let Some(map) = map else { no_map(ui); return }; let all = ui.available_rect_before_wrap(); let big = (all.height() - 16.0).min(all.width() - 400.0).max(240.0); let r = Rect::from_min_size(all.min, vec2(big, big)); let p = ui.painter().clone(); let q = sheet(&p, r, map, m.low, 150); let c = p.with_clip_rect(r); let here = |z: f32| map.split.is_none_or(|x| (z < x) == m.low);
    // The one under the mouse, on the map or in the list.
    let mouse = ui.input(|i| i.pointer.hover_pos()).filter(|p| r.contains(*p)); let ends = |e: &crate::demo::Event| { let x = e.path[flown(e) - 1]; (q.at(x[1], x[2]), x[3]) }; let near = mouse.and_then(|a| l.iter().map(|x| (x.0, ends(x.1).0.distance(a))).filter(|x| x.1 < 12.0).min_by(|a, b| a.1.total_cmp(&b.1)).map(|x| x.0)); let pointed = near.or(m.pointed);
    for (i, e, _) in &l { let (a, z) = ends(e); if !here(z) { continue; } let (ink, _) = shape(&e.kind); let on = pointed == Some(*i); if pointed.is_none() || on { let w: Vec<Pos2> = e.path[..flown(e)].iter().step_by(if on { 1 } else { 4 }).map(|x| q.at(x[1], x[2])).chain([a]).collect(); c.add(Shape::line(w, Stroke::new(if on { 2.5 } else { 1.0 }, ink.gamma_multiply(if on { 1.0 } else { 0.22 })))); } c.circle(a, if on { 7.0 } else { 4.0 }, ink.gamma_multiply(if on || pointed.is_none() { 0.95 } else { 0.35 }), Stroke::new(1.0, Color32::from_black_alpha(140))); if on { let x = e.path[0]; c.circle_stroke(q.at(x[1], x[2]), 5.0, Stroke::new(2.0, TEXT)); } }
    let start = |e: &crate::demo::Event| play(Some((e.k - 3.5 * d.rate).max(d.first)), usize::try_from(e.p).ok()); if let Some(i) = near { let x = ui.interact(r, ui.scope_id().with("nade map"), Sense::click()).on_hover_cursor(CursorIcon::PointingHand); if x.clicked() { if let Some(x) = l.iter().find(|x| x.0 == i) { acts.push(start(x.1)); } } }
    let mut u = ui.new_child(egui::UiBuilder::new().max_rect(Rect::from_min_max(pos2(r.right() + 24.0, all.top()), all.max)).id_salt("nade side")); let u = &mut u; let wide = all.right() - r.right() - 24.0; u.label(egui::RichText::new(trf!("{}  ·  Click to watch the player from 3 seconds before the throw", "{}개  ·  누르면 던지기 3초 전부터 그 선수의 시점으로 봅니다", l.len())).color(DIM)); u.add_space(4.0); let mut over = None;
    egui::ScrollArea::vertical().auto_shrink(false).id_salt("nades").show_rows(u, 26.0, l.len(), |u, rows| for j in rows { let (i, e, o) = &l[j]; let (z, y) = u.allocate_exact_size(vec2(wide, 26.0 - u.spacing().item_spacing.y), Sense::click()); let p = u.painter().clone(); if y.hovered() || pointed == Some(*i) { p.rect_filled(z, 2, OVER); } if y.hovered() { over = Some(*i); } let (ink, name) = shape(&e.kind); let t = s.turns.iter().rfind(|t| t.from <= e.k);
        p.circle_filled(z.left_center() + vec2(8.0, 0.0), 4.0, ink); p.text(z.left_center() + vec2(20.0, 0.0), Align2::LEFT_CENTER, name, plain(13.0), TEXT); p.text(z.left_center() + vec2(70.0, 0.0), Align2::LEFT_CENTER, t.map_or(String::new(), |t| format!("{}R {}", t.n, clock(((e.k - t.live) / d.rate).max(0.0)))), plain(12.0), DIM); line(&p, z.left_center() + vec2(136.0, 0.0), wide - 136.0 - 70.0, &d.players[e.p as usize].name, plain(13.0), side(o.team), Align2::LEFT_CENTER); let (a, b) = (e.path[0], e.path[flown(e) - 1]); p.text(z.right_center() - vec2(6.0, 0.0), Align2::RIGHT_CENTER, format!("{:.0}m", ((a[1] - b[1]).hypot(a[2] - b[2])) * 0.0254), plain(12.0), DIM); if y.on_hover_cursor(CursorIcon::PointingHand).clicked() { acts.push(start(e)); } }); m.pointed = over;
}

/// Who got whom how often.
fn duels(ui: &mut Ui, s: &Sum) {
    let d = &s.demo; let first = s.turns.first().map_or(0.0, |t| t.from); let mut n: HashMap<(i32, i32), Vec<usize>> = HashMap::new(); for (i, k) in d.kills.iter().enumerate().filter(|k| k.1.k >= first) { n.entry((k.a, k.v)).or_default().push(i); }
    ui.colored_label(DIM, tr!("How often the player on the left killed the one at the top, and was killed. Point at a cell to see the weapons.", "왼쪽 선수가 위쪽 선수를 잡은 수와 잡힌 수입니다. 칸에 마우스를 올리면 무기가 나옵니다.")); ui.add_space(10.0); let (a, b) = (&s.teams[0], &s.teams[1]); if a.is_empty() || b.is_empty() { return; }
    let head = 170.0; let cw = ((ui.available_width() - head) / b.len() as f32).min(170.0); let rh = 58.0; let (r, _) = ui.allocate_exact_size(vec2(head + cw * b.len() as f32, 34.0 + rh * a.len() as f32), Sense::hover()); let p = ui.painter().clone();
    for (j, y) in b.iter().enumerate() { line(&p, pos2(r.left() + head + (j as f32 + 0.5) * cw, r.top() + 14.0), cw - 10.0, &y.name, bold(13.0), CT, Align2::CENTER_CENTER); } for (i, x) in a.iter().enumerate() { let y0 = r.top() + 34.0 + i as f32 * rh; line(&p, pos2(r.left() + 4.0, y0 + rh / 2.0), head - 14.0, &x.name, bold(13.0), T, Align2::LEFT_CENTER);
        for (j, y) in b.iter().enumerate() { let q = Rect::from_min_size(pos2(r.left() + head + j as f32 * cw, y0), vec2(cw, rh)).shrink(2.0); let get = |a: usize, b: usize| n.get(&(a as i32, b as i32)).map_or(&[][..], |v| v); let (w, l) = (get(x.slot, y.slot), get(y.slot, x.slot)); let lead = w.len() as i32 - l.len() as i32; p.rect_filled(q, 4, if lead == 0 { PLATE } else { (if lead > 0 { T } else { CT }).gamma_multiply((0.16 + 0.12 * lead.abs() as f32).min(0.7)) });
            p.text(q.center() - vec2(9.0, 0.0), Align2::RIGHT_CENTER, w.len(), bold(18.0), if lead >= 0 { TEXT } else { DIM }); p.text(q.center(), Align2::CENTER_CENTER, ":", plain(15.0), DIM); p.text(q.center() + vec2(9.0, 0.0), Align2::LEFT_CENTER, l.len(), bold(18.0), if lead <= 0 { TEXT } else { DIM });
            let y_ = ui.interact(q, ui.scope_id().with(("duel", i, j)), Sense::hover()); if !w.is_empty() || !l.is_empty() { y_.on_hover_ui(|ui| for (who, v) in [(&x.name, w), (&y.name, l)] { if !v.is_empty() { ui.label(format!("{who}: {}", v.iter().map(|k| { let k = &d.kills[*k]; format!("{}{}", gun(d.eq(k.w)), if k.hs { " HS" } else { "" }) }).collect::<Vec<_>>().join(", "))); } }); } } }
}

/// What a weapon did.
#[derive(Default, Clone)]
struct Tool { kills: usize, heads: usize, hurt: f32, shots: usize, hits: usize }
fn tools(s: &Sum, team: u8, who: Option<usize>) -> Vec<(i32, Tool)> {
    let d = &s.demo; let first = s.turns.first().map_or(0.0, |t| t.from); let ok = |k: f64, p: i32| usize::try_from(p).is_ok_and(|p| k >= first && who.is_none_or(|w| w == p) && (team == 0 || d.sample(k, p).is_some_and(|o| o.team == team))); let mut l: BTreeMap<i32, Tool> = BTreeMap::new();
    for k in &d.kills { if k.a != k.v && ok(k.k, k.a) { let x = l.entry(d.eq(k.w)).or_default(); x.kills += 1; x.heads += k.hs as usize; } } for e in &d.fire { let eq = d.eq(e.w); if eq < 400 && ok(e.k, e.p as i32) { l.entry(eq).or_default().shots += 1; } }
    // Several pellets of one shot are one hit.
    for (v, h) in d.hurts.iter().enumerate() { let mut last = (-9.0, -1); for h in h { if h.a < 0 || h.a as usize == v || !ok(h.k, h.a) { continue; } let same = d.sample(h.k, v).zip(d.sample(h.k, h.a as usize)).is_some_and(|(a, b)| a.team == b.team); if same { continue; } let x = l.entry(d.eq(h.w)).or_default(); x.hurt += h.d.min(100.0); if (h.k, h.a) != last { x.hits += 1; } last = (h.k, h.a); } }
    let mut l: Vec<_> = l.into_iter().filter(|x| x.0 != 0 && (x.1.kills > 0 || x.1.shots > 0 || x.1.hurt > 0.0)).collect(); l.sort_by(|a, b| b.1.kills.cmp(&a.1.kills).then(b.1.hurt.total_cmp(&a.1.hurt))); l
}
fn guns(ui: &mut Ui, m: &mut More, s: &Sum) {
    ui.horizontal(|ui| { let (mut a, mut b) = (m.team, m.who); choose(ui, s, &mut a, &mut b); (m.team, m.who) = (a, b); }); ui.add_space(8.0); let l = tools(s, m.team, m.who); let most = l.iter().map(|x| x.1.kills).max().unwrap_or(1).max(1) as f32; let cols = [(tr!("Kills", "킬"), 70.0), (tr!("Headshots", "헤드샷"), 90.0), (tr!("Damage", "피해"), 90.0), (tr!("Shots", "발사"), 90.0), (tr!("Hits", "명중"), 90.0), (tr!("Accuracy", "명중률"), 90.0)]; let name = 170.0; let bar = 260.0;
    let (h, _) = ui.allocate_exact_size(vec2(name + bar + 540.0, 26.0), Sense::hover()); let p = ui.painter().clone(); let mut x = h.left() + name + bar; for (t, w) in cols { x += w; p.text(pos2(x - 6.0, h.center().y), Align2::RIGHT_CENTER, t, plain(12.0), DIM); }
    egui::ScrollArea::vertical().auto_shrink(false).id_salt("guns").show(ui, |ui| for (eq, t) in &l { let (r, _) = ui.allocate_exact_size(vec2(name + bar + 540.0, 28.0), Sense::hover()); let p = ui.painter().clone(); p.line_segment([r.left_bottom(), r.right_bottom()], Stroke::new(1.0, Color32::from_rgb(0x1f, 0x28, 0x24))); line(&p, pos2(r.left() + 4.0, r.center().y), name - 10.0, match gun(*eq) { "" => tr!("Other", "그 밖"), n => n }, plain(14.0), TEXT, Align2::LEFT_CENTER); p.rect_filled(Rect::from_min_size(pos2(r.left() + name, r.center().y - 5.0), vec2((bar - 20.0) * t.kills as f32 / most, 10.0)), 3, Color32::from_rgb(0xb6, 0xc2, 0xb5));
        let pc = |a: usize, b: usize| if b == 0 { "-".into() } else { format!("{:.0}%", 100.0 * a as f32 / b as f32) }; let v = [t.kills.to_string(), pc(t.heads, t.kills), format!("{:.0}", t.hurt), if t.shots > 0 { t.shots.to_string() } else { "-".into() }, t.hits.to_string(), if t.shots > 0 { pc(t.hits.min(t.shots), t.shots) } else { "-".into() }]; let mut x = r.left() + name + bar; for (i, v) in v.iter().enumerate() { x += cols[i].1; p.text(pos2(x - 6.0, r.center().y), Align2::RIGHT_CENTER, v, plain(14.0), if i == 0 { TEXT } else { DIM }); } });
}

/// What things cost, from the game's own list as of December 2026.
fn price(eq: i32) -> u32 { match eq { 1 | 2 | 9 | 401 | 504 => 200, 3 | 6 | 505 | 506 => 300, 4 => 700, 5 | 7 | 8 | 503 => 500, 10 => 600, 101 | 107 => 1400, 102 => 1250, 103 | 203 => 1300, 104 | 202 => 1050, 105 => 1200, 106 => 2350, 201 => 1100, 204 => 2000, 205 => 5200, 206 | 306 => 1700, 301 => 1800, 302 => 1950, 303 => 2700, 304 | 305 => 2900, 307 => 3000, 308 => 3300, 309 => 4750, 310 | 311 => 5000, 501 => 50, 502 => 400, _ => 0 } }
/// What each team has in its hands when a round begins, and what is left of its money.
fn worth(s: &Sum) -> Vec<[(u32, u32); 2]> {
    let d = &s.demo; s.turns.iter().map(|t| std::array::from_fn(|g| { let (mut all, mut left) = (0, 0); for r in &s.teams[g] { let Some(o) = d.sample(t.live + 0.5 * d.rate, r.slot).filter(|o| o.alive && o.team > 1) else { continue }; left += o.money as u32; all += d.carried(r.slot, t.live + 0.5 * d.rate).iter().map(|w| price(d.eq(*w))).sum::<u32>(); if o.armor > 0 { all += if o.has(crate::demo::flag::HELMET) { 1000 } else { 650 }; } if o.also(extra::KIT) { all += 400; } } (all, left) })).collect()
}
fn bought(v: u32, first: bool) -> &'static str { if first { tr!("Pistol round", "권총 라운드") } else if v < 5000 { tr!("Eco", "이코") } else if v < 10000 { tr!("Half buy", "반구매") } else if v < 20000 { tr!("Light buy", "부족한 구매") } else { tr!("Full buy", "풀바이") } }
fn money(ui: &mut Ui, s: &Sum, play: Play, acts: &mut Vec<Act>) {
    let l = worth(s); if l.is_empty() { return; } let names: [String; 2] = std::array::from_fn(|g| if s.names[g].is_empty() { [tr!("Started as T", "테러리스트로 시작"), tr!("Started as CT", "대테러리스트로 시작")][g].into() } else { s.names[g].clone() });
    ui.colored_label(DIM, tr!("The value of the weapons, armour and grenades a team has when the round starts. One team is above, the other below; the solid bar won the round. Click to watch from that round.", "라운드가 시작될 때 팀이 가진 무기, 방탄복, 수류탄의 값입니다. 위와 아래가 한 팀씩이고, 진한 막대가 그 라운드를 이긴 팀입니다. 누르면 그 라운드부터 봅니다.")); ui.add_space(10.0);
    let top = l.iter().flatten().map(|x| x.0).max().unwrap_or(1).max(20000) as f32; let head = 200.0; let w = ui.available_width(); let cw = ((w - head) / l.len() as f32).min(54.0); let half = ((ui.available_height() - 60.0) / 2.0).clamp(90.0, 210.0); let (r, _) = ui.allocate_exact_size(vec2(head + cw * l.len() as f32, half * 2.0 + 30.0), Sense::hover()); let p = ui.painter().clone(); let mid = r.top() + half + 15.0;
    for g in 0..2 { let up = g == 0; let y = if up { mid - 15.0 - half / 2.0 } else { mid + 15.0 + half / 2.0 }; line(&p, pos2(r.left() + 2.0, y), head - 50.0, &names[g], bold(13.0), TEXT, Align2::LEFT_CENTER); for v in [10000.0f32, 20000.0, 30000.0] { if v > top { continue; } let y = if up { mid - 15.0 - half * v / top } else { mid + 15.0 + half * v / top }; p.line_segment([pos2(r.left() + head - 6.0, y), pos2(r.right(), y)], Stroke::new(1.0, Color32::from_rgb(0x20, 0x29, 0x25))); p.text(pos2(r.left() + head - 12.0, y), Align2::RIGHT_CENTER, format!("${}k", v / 1000.0), plain(11.0), DIM); } }
    for (i, v) in l.iter().enumerate() { let t = &s.turns[i]; let c = Rect::from_min_size(pos2(r.left() + head + i as f32 * cw, r.top()), vec2(cw, r.height())); let y = ui.interact(c, ui.scope_id().with(("money", i)), Sense::click()).on_hover_cursor(CursorIcon::PointingHand); if y.hovered() { p.rect_filled(c, 2, OVER); } p.text(pos2(c.center().x, mid), Align2::CENTER_CENTER, t.n, if y.hovered() { bold(12.0) } else { plain(12.0) }, if y.hovered() { TEXT } else { DIM });
        for g in 0..2 { let h = (half * v[g].0 as f32 / top).max(1.0); let q = if g == 0 { Rect::from_min_max(pos2(c.left() + 3.0, mid - 15.0 - h), pos2(c.right() - 3.0, mid - 15.0)) } else { Rect::from_min_max(pos2(c.left() + 3.0, mid + 15.0), pos2(c.right() - 3.0, mid + 15.0 + h)) }; p.rect_filled(q, 3, hue(t.sides[g]).gamma_multiply(if t.won == Some(g) { 1.0 } else { 0.42 })); }
        let first = i == 0 || t.sides != s.turns[i - 1].sides && s.turns.len() > 12 && i <= 15; if y.on_hover_ui(|ui| { ui.label(egui::RichText::new(trf!("Round {}", "{}라운드", t.n)).font(bold(14.0))); for g in 0..2 { ui.label(trf!("{}: ${} ({}), ${} left{}", "{}: ${} ({}), 남은 돈 ${}{}", names[g], v[g].0, bought(v[g].0, first), v[g].1, if t.won == Some(g) { tr!("  won", "  승리") } else { "" })); } }).clicked() { acts.push(play(Some(t.live - 2.0 * s.demo.rate), None)); } }
}

fn chat(ui: &mut Ui, s: &Sum, play: Play, acts: &mut Vec<Act>) {
    let d = &s.demo; egui::ScrollArea::vertical().auto_shrink(false).id_salt("chat").show(ui, |ui| for e in d.events("chat") { let (r, y) = ui.allocate_exact_size(vec2(ui.available_width(), 26.0), Sense::click()); let p = ui.painter().clone(); if y.hovered() { p.rect_filled(r, 2, OVER); } let t = s.turns.iter().rfind(|t| t.from <= e.k); p.text(r.left_center() + vec2(6.0, 0.0), Align2::LEFT_CENTER, t.map_or(tr!("Before the start", "시작 전").into(), |t| trf!("Round {} {}", "{}라운드 {}", t.n, clock(((e.k - t.live) / d.rate).max(0.0)))), plain(12.0), DIM);
        let n = line(&p, r.left_center() + vec2(120.0, 0.0), 180.0, d.players.get(e.p.max(0) as usize).map_or("", |p| p.name.as_str()), bold(13.0), now_side(d, e.k, e.p), Align2::LEFT_CENTER); line(&p, pos2(n.right() + 12.0, r.center().y), r.right() - n.right() - 20.0, &e.text, plain(14.0), TEXT, Align2::LEFT_CENTER); if y.on_hover_cursor(CursorIcon::PointingHand).clicked() { acts.push(play(Some(e.k - 2.0 * d.rate), usize::try_from(e.p).ok())); } });
}

// ---- files ---------------------------------------------------------------------------------

/// Tables for a spreadsheet, and all of it again in one file. Returns how many files there are.
pub fn write(s: &Sum, dir: &Path) -> std::io::Result<usize> {
    use serde_json::json; let d = &s.demo; std::fs::create_dir_all(dir)?; let cell = |t: &str| if t.contains([',', '"', '\n']) { format!("\"{}\"", t.replace('"', "\"\"")) } else { t.to_string() }; let name = |i: i32| d.players.get(i.max(0) as usize).filter(|_| i >= 0).map_or("", |p| p.name.as_str()); let team = |g: usize| if s.names[g].is_empty() { trf!("Team {}", "팀 {}", g + 1) } else { s.names[g].clone() }; let turn = |k: f64| s.turns.iter().rfind(|t| t.from <= k); let mut n = 0;
    // With a mark at the beginning, or Excel would not read Korean.
    let mut table = |file: &str, head: &str, rows: Vec<Vec<String>>| -> std::io::Result<()> { let mut t = format!("\u{feff}{head}\r\n"); for r in rows { t += &r.iter().map(|c| cell(c)).collect::<Vec<_>>().join(","); t += "\r\n"; } n += 1; std::fs::write(dir.join(file), t) };
    let people: Vec<Vec<String>> = (0..2).flat_map(|g| s.teams[g].iter().map(move |r| (g, r))).map(|(g, r)| vec![team(g), r.name.clone(), d.players[r.slot].steam.clone(), r.kills.to_string(), r.deaths.to_string(), r.assists.to_string(), format!("{:.1}", r.damage), format!("{:.1}", 100.0 * r.heads as f32 / r.kills.max(1) as f32), format!("{:.1}", r.kast * 100.0), format!("{:.2}", r.rating), r.first[0].to_string(), r.first[1].to_string()]).map(|v| { let x = s.ranks.get(&v[2]); v.into_iter().chain([x.map_or("", |x| x.mode()).into(), x.map_or(String::new(), |x| x.name()), x.and_then(|x| x.later()).unwrap_or_default(), x.map_or(String::new(), |x| x.wins.to_string())]).collect() }).collect(); table(tr!("players.csv", "선수.csv"), tr!("Team,Name,Steam ID,Kills,Deaths,Assists,ADR,Headshot %,KAST %,Rating,First kills,First deaths,Mode,Rank,Rank after,Wins", "팀,이름,Steam ID,킬,데스,도움,ADR,헤드샷 %,KAST %,평점,첫 킬,첫 데스,모드,랭크,경기 후 랭크,승수"), people.clone())?;
    let w = worth(s); let rounds: Vec<Vec<String>> = s.turns.iter().zip(&w).map(|(t, w)| vec![t.n.to_string(), format!("{:.0}", t.live), t.won.map_or(String::new(), team), t.won.map_or("", |_| why(t.why)).to_string(), t.site.clone(), w[0].0.to_string(), w[1].0.to_string(), w[0].1.to_string(), w[1].1.to_string()]).collect(); table(tr!("rounds.csv", "라운드.csv"), &trf!("Round,Start tick,Winner,How,Site,{0} equipment,{1} equipment,{0} money left,{1} money left", "라운드,시작 틱,이긴 팀,방법,지점,{0} 장비 값,{1} 장비 값,{0} 남은 돈,{1} 남은 돈", cell(&team(0)), cell(&team(1))), rounds.clone())?;
    let first = s.turns.first().map_or(0.0, |t| t.from); let kills: Vec<Vec<String>> = d.kills.iter().filter(|k| k.k >= first).map(|k| { let t = turn(k.k); vec![t.map_or(String::new(), |t| t.n.to_string()), t.map_or(String::new(), |t| format!("{:.1}", (k.k - t.live) / d.rate)), format!("{:.0}", k.k), name(k.a).into(), name(k.v).into(), name(k.s).into(), gun(d.eq(k.w)).into(), (k.hs as u8).to_string(), (k.wall as u8).to_string(), (k.smoke as u8).to_string(), (k.noscope as u8).to_string(), (k.blind as u8).to_string()] }).collect(); table(tr!("kills.csv", "킬.csv"), tr!("Round,Time (s),Tick,Killer,Victim,Assist,Weapon,Headshot,Wallbang,Through smoke,No-scope,Blind", "라운드,시각(초),틱,잡은 선수,죽은 선수,도움,무기,헤드샷,월샷,연막 너머,노스코프,섬광 상태"), kills.clone())?;
    let nades: Vec<Vec<String>> = d.events("nade").iter().filter(|e| e.k >= first && e.path.len() > 2).map(|e| { let t = turn(e.k); let (a, b) = (e.path[0], e.path[flown(e) - 1]); vec![t.map_or(String::new(), |t| t.n.to_string()), t.map_or(String::new(), |t| format!("{:.1}", (e.k - t.live) / d.rate)), format!("{:.0}", e.k), name(e.p).into(), shape(&e.kind).1.into(), format!("{:.0} {:.0} {:.0}", a[1], a[2], a[3]), format!("{:.0} {:.0} {:.0}", b[1], b[2], b[3])] }).collect(); table(tr!("grenades.csv", "수류탄.csv"), tr!("Round,Time (s),Tick,Player,Kind,Thrown from,Landed at", "라운드,시각(초),틱,선수,종류,던진 곳,떨어진 곳"), nades.clone())?;
    let tools: Vec<Vec<String>> = tools(s, 0, None).iter().map(|(eq, t)| vec![gun(*eq).into(), t.kills.to_string(), t.heads.to_string(), format!("{:.0}", t.hurt), t.shots.to_string(), t.hits.to_string()]).collect(); table(tr!("weapons.csv", "무기.csv"), tr!("Weapon,Kills,Headshots,Damage,Shots,Hits", "무기,킬,헤드샷,피해,발사,명중"), tools.clone())?;
    let j = json!({ "map": d.map, "game": d.meta.game, "demo": d.meta.name, "score": s.score, "teams": [team(0), team(1)], "tickrate": d.rate,
        "players": people.iter().map(|r| json!({ "team": r[0], "name": r[1], "steam": r[2], "kills": r[3].parse::<i32>().ok(), "deaths": r[4].parse::<i32>().ok(), "assists": r[5].parse::<i32>().ok(), "adr": r[6].parse::<f32>().ok(), "hs": r[7].parse::<f32>().ok(), "kast": r[8].parse::<f32>().ok(), "rating": r[9].parse::<f32>().ok(), "rank": s.ranks.get(&r[2]).map(|x| json!({ "type": x.kind, "before": x.rank, "after": x.after, "wins": x.wins })) })).collect::<Vec<_>>(),
        "rounds": s.turns.iter().zip(&w).map(|(t, w)| json!({ "n": t.n, "tick": t.live, "winner": t.won, "reason": t.why, "site": t.site, "equipment": [w[0].0, w[1].0], "money": [w[0].1, w[1].1] })).collect::<Vec<_>>(),
        "kills": d.kills.iter().filter(|k| k.k >= first).map(|k| json!({ "tick": k.k, "killer": name(k.a), "victim": name(k.v), "assister": name(k.s), "weapon": gun(d.eq(k.w)), "headshot": k.hs, "wallbang": k.wall, "smoke": k.smoke, "noscope": k.noscope })).collect::<Vec<_>>() });
    std::fs::write(dir.join("match.json"), serde_json::to_vec_pretty(&j)?)?; Ok(n + 1)
}
