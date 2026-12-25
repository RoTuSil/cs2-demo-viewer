//! What lies over the picture: the list of demos, the search for highlights, and everything one needs while watching.
use crate::app::{Act, Order, Reel, Shelf, Tab, Want, Watch, clock};
use crate::demo::{Demo, State, after, extra, flag};
use crate::library::{Area, GUNS, KINDS, Match, Moment, gun};
use crate::stage::{Cam, QUALITIES};
use crate::studio::Do;
use crate::weather::{PRESETS, Weather};
use crate::world::Camera;
use egui::{Align2, Color32, CornerRadius, CursorIcon, FontFamily, FontId, Id, Key, Painter, Pos2, Rect, Response, Sense, Shape, Stroke, StrokeKind, Ui, pos2, vec2};
use std::sync::atomic::Ordering;

pub const INK: Color32 = Color32::from_rgb(0x11, 0x16, 0x14); pub const PANEL: Color32 = Color32::from_rgba_premultiplied(0x16, 0x1d, 0x1a, 0xe8); pub const RULE: Color32 = Color32::from_rgb(0x2d, 0x38, 0x33); pub const TEXT: Color32 = Color32::from_rgb(0xe9, 0xe4, 0xd4); pub const DIM: Color32 = Color32::from_rgb(0x9a, 0xa6, 0x9d);
pub const T: Color32 = Color32::from_rgb(0xe0, 0xa3, 0x3e); pub const CT: Color32 = Color32::from_rgb(0x6a, 0xa6, 0xdc); pub const HIT: Color32 = Color32::from_rgb(0xd9, 0x58, 0x3f); pub const PLATE: Color32 = Color32::from_rgb(0x24, 0x30, 0x29); pub const OVER: Color32 = Color32::from_rgb(0x2f, 0x3e, 0x36); pub const LIST: Color32 = Color32::from_rgb(0x1d, 0x26, 0x22);

pub fn plain(size: f32) -> FontId { FontId::proportional(size) }
pub fn bold(size: f32) -> FontId { FontId::new(size, FontFamily::Name("bold".into())) }
pub fn side(team: u8) -> Color32 { if team == 2 { T } else { CT } }

/// The game's fonts are not needed: Windows has everything, and its files are only looked into, not kept in memory.
pub fn fonts() -> egui::FontDefinitions {
    let mut f = egui::FontDefinitions::default();
    let (mut own, mut strong) = (vec![], vec![]);
    for (name, file, heavy) in [("segoe", "segoeui.ttf", false), ("malgun", "malgun.ttf", false), ("yahei", "msyh.ttc", false), ("seguisb", "seguisb.ttf", true), ("malgunbd", "malgunbd.ttf", true), ("yaheibd", "msyhbd.ttc", true)] {
        let dir = std::env::var("WINDIR").unwrap_or_else(|_| "C:/Windows".into());
        let Some(m) = std::fs::File::open(format!("{dir}/Fonts/{file}")).ok().and_then(|f| unsafe { memmap2::Mmap::map(&f) }.ok()) else { continue };
        let bytes: &'static [u8] = &Box::leak(Box::new(m))[..];
        f.font_data.insert(name.into(), std::sync::Arc::new(egui::FontData::from_static(bytes)));
        if heavy { strong.push(name.to_string()); } else { own.push(name.to_string()); }
    }
    let rest = f.families[&FontFamily::Proportional].clone();
    strong.extend(own.iter().cloned()); own.extend(rest.iter().cloned()); strong.extend(rest);
    f.families.insert(FontFamily::Proportional, own); f.families.insert(FontFamily::Name("bold".into()), strong);
    f
}

pub fn style(ctx: &egui::Context) {
    ctx.set_theme(egui::Theme::Dark);
    ctx.all_styles_mut(|s| {
        s.interaction.selectable_labels = false; s.spacing.item_spacing = vec2(8.0, 6.0); s.spacing.button_padding = vec2(11.0, 5.0); s.spacing.scroll.floating = true;
        for (t, z) in [(egui::TextStyle::Body, 14.0), (egui::TextStyle::Button, 14.0), (egui::TextStyle::Small, 12.0), (egui::TextStyle::Heading, 20.0)] { s.text_styles.insert(t, plain(z)); }
        let v = &mut s.visuals;
        v.override_text_color = Some(TEXT); v.panel_fill = INK; v.window_fill = LIST; v.extreme_bg_color = Color32::from_rgb(0x18, 0x20, 0x1d); v.window_stroke = Stroke::new(1.0, Color32::from_rgb(0x3a, 0x48, 0x41)); v.selection.bg_fill = Color32::from_rgb(0x4a, 0x5c, 0x52); v.selection.stroke = Stroke::new(1.0, TEXT);
        for (w, fill) in [(&mut v.widgets.inactive, PLATE), (&mut v.widgets.hovered, OVER), (&mut v.widgets.active, OVER), (&mut v.widgets.open, OVER)] { w.bg_fill = fill; w.weak_bg_fill = fill; w.bg_stroke = Stroke::new(1.0, RULE); w.corner_radius = CornerRadius::same(4); w.fg_stroke = Stroke::new(1.0, TEXT); w.expansion = 0.0; }
    });
}

/// One line of text that ends in dots where it does not fit. Returns where it is.
pub fn line(p: &Painter, at: Pos2, width: f32, text: &str, font: FontId, color: Color32, align: Align2) -> Rect {
    let mut job = egui::text::LayoutJob::single_section(text.into(), egui::TextFormat::simple(font, color));
    job.wrap = egui::text::TextWrapping { max_width: width.max(1.0), max_rows: 1, break_anywhere: true, overflow_character: Some('…') };
    let g = p.fonts_mut(|f| f.layout_job(job));
    let r = align.anchor_size(at, g.size());
    p.galley(r.min, g, color);
    r
}

pub fn button(ui: &Ui, r: Rect, id: &str, text: &str, on: bool) -> Response {
    let x = ui.interact(r, ui.scope_id().with(id), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
    let (fill, ink) = if on { (TEXT, INK) } else if x.hovered() { (OVER, TEXT) } else { (PLATE, TEXT) };
    ui.painter().rect(r, 4, fill, Stroke::new(1.0, if on { TEXT } else { RULE }), StrokeKind::Inside);
    ui.painter().text(r.center(), Align2::CENTER_CENTER, text, plain(14.0), ink);
    x
}
/// How wide a button is: `ko` was measured for the Korean words, others get what they need.
pub fn room(ui: &Ui, text: &str, ko: f32) -> f32 { if crate::lang::korean() { ko } else { width(ui, text, plain(14.0)).ceil() + 15.0 } }
pub fn width(ui: &Ui, text: &str, font: FontId) -> f32 { ui.painter().layout_no_wrap(text.into(), font, TEXT).size().x }

/// A named value that is pulled along a line. Returns whether it was changed.
pub fn pull(ui: &mut Ui, name: &str, v: &mut f32, (lo, hi): (f32, f32), shown: &str, wide: f32) -> bool {
    let (r, _) = ui.allocate_exact_size(vec2(wide, 24.0), Sense::hover()); let p = ui.painter().clone();
    p.text(r.left_center(), Align2::LEFT_CENTER, name, plain(14.0), DIM); p.text(r.right_center(), Align2::RIGHT_CENTER, shown, plain(12.0), DIM);
    let q = Rect::from_min_max(pos2(r.left() + if crate::lang::korean() { 84.0 } else { 108.0 }, r.top()), pos2(r.right() - 48.0, r.bottom())); let x = ui.interact(q, ui.scope_id().with(("pull", name)), Sense::click_and_drag()).on_hover_cursor(CursorIcon::PointingHand);
    let was = *v; if let Some(m) = x.interact_pointer_pos().filter(|_| x.is_pointer_button_down_on() || x.dragged()) { *v = lo + ((m.x - q.left() - 6.0) / (q.width() - 12.0)).clamp(0.0, 1.0) * (hi - lo); }
    let (mid, x0, x1) = (q.center().y, q.left() + 6.0, q.right() - 6.0); let k = x0 + (x1 - x0) * ((*v - lo) / (hi - lo)).clamp(0.0, 1.0);
    p.line_segment([pos2(x0, mid), pos2(x1, mid)], Stroke::new(3.0, Color32::from_rgb(0x37, 0x44, 0x3d))); p.line_segment([pos2(x0, mid), pos2(k, mid)], Stroke::new(3.0, TEXT)); p.circle_filled(pos2(k, mid), 6.0, TEXT);
    was != *v
}

/// Everything about the weather: ready-made kinds, and each part of it by itself. Returns whether something was changed.
pub fn sky(ui: &mut Ui, w: &mut Weather, wide: f32) -> bool {
    let was = *w;
    ui.horizontal_wrapped(|ui| {
        ui.set_width(wide); ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
        for (name, p) in PRESETS { let on = if p.on { *w == Weather { sound: w.sound, toward: w.toward, ..p } } else { !w.on }; if chip(ui, name.now(), on) { *w = Weather { sound: w.sound, toward: w.toward, ..p }; } }
    });
    ui.add_space(6.0);
    let share = |v: f32| format!("{:.0}%", v * 100.0); let mut moved = false;
    for (name, part) in [(tr!("Clouds", "구름"), 0), (tr!("Rain", "비"), 1), (tr!("Snow", "눈"), 2), (tr!("Sand", "모래"), 3), (tr!("Fog", "안개"), 4), (tr!("On the ground", "땅에 쌓임"), 5), (tr!("Wind", "바람"), 6), (tr!("Darkness", "어두움"), 7), (tr!("Thunder", "천둥"), 8)] {
        let v = match part { 0 => &mut w.clouds, 1 => &mut w.rain, 2 => &mut w.snow, 3 => &mut w.sand, 4 => &mut w.fog, 5 => &mut w.ground, 6 => &mut w.wind, 7 => &mut w.dark, _ => &mut w.thunder };
        let text = share(*v); let name = if part == 5 { if was.snow > 0.02 { tr!("Lying snow", "쌓인 눈") } else { tr!("Wet ground", "젖은 땅") } } else { name };
        moved |= pull(ui, name, v, (0.0, 1.0), &text, wide);
    }
    let text = format!("{:.0}°", w.toward); moved |= pull(ui, tr!("Wind from", "바람 방향"), &mut w.toward, (0.0, 359.0), &text, wide);
    let text = share(w.sound); pull(ui, tr!("Weather sound", "날씨 소리"), &mut w.sound, (0.0, 1.0), &text, wide);
    if moved { w.on = true; }
    was != *w
}

/// In steps of a twentieth, and sticking to what the game does.
pub fn notched(k: f32) -> f32 { let k = (k * 20.0).round() / 20.0; if (k - 1.0).abs() < 0.08 { 1.0 } else { k } }
/// How a kill is told of in the picture.
pub fn marks(ui: &mut Ui, m: &mut crate::marks::Way, wide: f32) {
    ui.label(egui::RichText::new(tr!("Kill marks", "킬 표시")).font(bold(15.0)));
    ui.horizontal_wrapped(|ui| { ui.set_width(wide); ui.spacing_mut().item_spacing = vec2(6.0, 6.0); for (v, t, _) in crate::marks::WAYS { if chip(ui, t.now(), *m == v) { *m = v; } } });
    ui.label(egui::RichText::new(crate::marks::WAYS.iter().find(|w| w.0 == *m).map_or("", |w| w.2.now())).size(12.0).color(DIM));
}
/// How far shots lift the front of the gun for a camera on the head or the chest.
pub fn flips(ui: &mut Ui, up: &mut f32, wide: f32) { let text = format!("{:.0}%", *up * 100.0); let mut v = *up; if pull(ui, tr!("Muzzle rise", "총구 들림"), &mut v, crate::recoil::FLIPS, &text, wide) { *up = notched(v); } }
/// How strong the recoil is for a camera on the head or the chest: `k` for what is seen, `p` for the gun and the arms, `up` for the muzzle.
fn recoil(ui: &mut Ui, k: &mut f32, p: &mut f32, up: &mut f32, third: &mut f32, wide: f32) {
    ui.label(egui::RichText::new(tr!("Recoil", "반동 크기")).font(bold(15.0)));
    let text = format!("{:.0}%", *k * 100.0); let mut v = *k; if pull(ui, tr!("View", "화면"), &mut v, crate::recoil::RANGE, &text, wide) { *k = notched(v); }
    let text = format!("{:.0}%", *p * 100.0); let mut v = *p; if pull(ui, tr!("Gun and arms", "총과 팔"), &mut v, crate::recoil::RANGE, &text, wide) { *p = notched(v); } flips(ui, up, wide);
    ui.horizontal_wrapped(|ui| { ui.set_width(wide); ui.spacing_mut().item_spacing.y = 6.0; for (t, a, b, c) in [(tr!("None", "없음"), 0.0, 0.0, 0.0), (tr!("As in game", "게임 그대로"), 1.0, 0.0, 0.0), (tr!("Default", "기본"), crate::recoil::MORE, 1.0, 1.0), (tr!("Strong", "크게"), 2.5, 1.8, 1.4), (tr!("Very strong", "아주 크게"), 4.0, 3.0, 2.0)] { if chip(ui, t, (*k - a).abs() < 0.01 && (*p - b).abs() < 0.01 && (*up - c).abs() < 0.01) { *k = a; *p = b; *up = c; } } });
    ui.label(egui::RichText::new(tr!("The three above are for the head view and the bodycam.", "위 세 가지는 머리 시점과 바디캠에 쓰입니다.")).size(12.0).color(DIM));
    let text = format!("{:.0}%", *third * 100.0); let mut v = *third; if pull(ui, tr!("Third person", "3인칭"), &mut v, crate::recoil::RANGE, &text, wide) { *third = notched(v); }
    ui.label(egui::RichText::new(tr!("For the guns of all players seen from outside; 100% is as in the game. None of these changes where bullets go or where the crosshair is.", "밖에서 보이는 모든 선수의 총에 쓰이고, 100%가 게임 그대로입니다. 탄착점과 조준점은 어느 것으로도 바뀌지 않습니다.")).size(12.0).color(DIM));
}

/// Whose movements the hands show to a camera on the head or the chest, and how much a knife moves along with the body.
pub fn hands(ui: &mut Ui, arms: &mut crate::actors::Arms, loose: &mut f32, wide: f32) {
    use crate::actors::Arms; ui.label(egui::RichText::new(tr!("Hands in head view and bodycam", "머리·바디캠의 손")).font(bold(15.0)));
    ui.horizontal_wrapped(|ui| { ui.set_width(wide); ui.spacing_mut().item_spacing.y = 6.0; for (a, t, h) in [(Arms::Some, tr!("Knife, grenades", "칼·수류탄만 1인칭"), tr!("Guns move as in third person; knives, grenades and the bomb as in first person", "총은 3인칭 동작 그대로, 칼과 수류탄과 폭탄은 1인칭 동작으로 보입니다")), (Arms::First, tr!("All first person", "1인칭 합성"), tr!("Everything, guns too, moves with the game's first-person arms. Shakes least", "총까지 모두 게임의 1인칭 팔 동작으로 보입니다. 흔들림이 가장 적습니다")), (Arms::Third, tr!("Third person", "3인칭 유지"), tr!("Everything moves as in third person. Knives and grenades are hardly seen, as the hands are beside the hips", "모두 3인칭 동작 그대로 보입니다. 칼과 수류탄은 손이 허리 옆에 있어 거의 보이지 않습니다"))] { if told_chip(ui, t, *arms == a, h) { *arms = a; } } });
    if *arms != Arms::Third { let text = format!("{:.0}%", *loose * 100.0); if pull(ui, tr!("Knife sway", "칼 움직임"), loose, crate::carry::RANGE, &text, wide) { *loose = notched(*loose); } ui.label(egui::RichText::new(tr!("How much the arm with a knife, grenade or bomb moves with the steps and the body in the bodycam.", "바디캠에서 칼, 수류탄, 폭탄을 든 팔이 걸음과 몸을 따라 움직이는 정도입니다.")).size(12.0).color(DIM)); }
}
/// When a gun comes up to the camera on the chest, and how unsteady it is there.
pub fn aims(ui: &mut Ui, aims: &mut crate::irons::Aim, shake: &mut f32, wide: f32) {
    ui.horizontal_wrapped(|ui| { ui.set_width(wide); ui.spacing_mut().item_spacing.y = 6.0; ui.label(egui::RichText::new(tr!("Bodycam aiming", "바디캠 조준")).font(bold(15.0))); use crate::irons::Aim; for (a, h) in [(Aim::Off, tr!("The gun stays in front of the body", "총을 몸 앞에 든 그대로 봅니다")), (Aim::Shots, tr!("Raises the gun to the eye just before shooting and lowers it afterwards", "쏘기 직전에 총을 눈앞으로 올리고, 다 쏘면 내립니다")), (Aim::Always, tr!("Always looks over the sights, except while reloading or drawing", "장전하거나 총을 꺼낼 때만 빼고 늘 가늠쇠 너머로 봅니다"))] { if told_chip(ui, a.name(), *aims == a, h) { *aims = a; } } });
    if *aims != crate::irons::Aim::Off { let text = format!("{:.0}%", *shake * 100.0); if pull(ui, tr!("Aim sway", "조준 흔들림"), shake, crate::irons::RANGE, &text, wide) { *shake = notched(*shake); } ui.label(egui::RichText::new(tr!("How much the sights move with recoil, breath and steps while aiming. 0% keeps them still.", "조준하는 동안 반동과 숨, 걸음에 가늠쇠와 조준경이 흔들리는 정도입니다. 0%는 고정입니다.")).size(12.0).color(DIM)); }
}
/// How strongly the light of lamps spreads into a plus.
pub fn stars(ui: &mut Ui, star: &mut f32, wide: f32) {
    ui.label(egui::RichText::new(tr!("Light flares (+)", "조명 빛 번짐 (+)")).font(bold(15.0))); let text = if *star <= 0.0 { tr!("Off", "끄기").into() } else { format!("{:.0}%", *star * 100.0) }; if pull(ui, tr!("Strength", "세기"), star, crate::stars::RANGE, &text, wide) { *star = notched(*star); }
    ui.label(egui::RichText::new(tr!("In the head view and the bodycam the light of lamps and the sun spreads in the shape of a plus.", "머리 시점과 바디캠에서 조명과 해의 빛이 더하기 모양으로 번집니다.")).size(12.0).color(DIM));
}
/// How big a mark of a kill is, and how far it is turned towards the camera.
pub fn mark_ways(ui: &mut Ui, m: crate::marks::Way, size: &mut f32, open: &mut f32, wide: f32) {
    if m != crate::marks::Way::Off { let text = format!("{:.0}%", *size * 100.0); if pull(ui, tr!("Size", "크기"), size, (0.4, 2.5), &text, wide) { *size = notched(*size); } }
    if m == crate::marks::Way::Gun { let text = format!("{open:.0}°"); if pull(ui, tr!("Turn", "회전"), open, (0.0, 90.0), &text, wide) { *open = open.round(); } ui.label(egui::RichText::new(tr!("How far it is turned towards you around its upright axis. 0° is parallel to the side of the gun, 90° faces you.", "수직축으로 화면 쪽으로 돌린 각도입니다. 0°는 총 옆면과 평행하고, 90°는 정면입니다.")).size(12.0).color(DIM)); }
}

/// How the lens is set: whether it blurs at all, what is sharp, and how much the rest is not. `now`: where the focus stands.
pub fn focus(ui: &mut Ui, l: &mut crate::lens::Lens, now: Option<f32>, wide: f32) {
    ui.horizontal(|ui| { ui.label(egui::RichText::new(tr!("Depth of field", "피사계 심도")).font(bold(15.0))); if chip(ui, tr!("On", "켜기"), l.on) { l.on = true; } if chip(ui, tr!("Off", "끄기"), !l.on) { l.on = false; } });
    ui.horizontal(|ui| { ui.label(egui::RichText::new(tr!("Focus", "초점")).color(DIM)); for (v, t, h) in crate::lens::WAYS { let r = ui.scope(|ui| chip(ui, t.now(), l.way == v)); r.response.on_hover_text(h.now()); if r.inner { l.way = v; l.on = true; } } });
    let mut moved = false; let text = format!("{:.0}%", l.much * 100.0); moved |= pull(ui, tr!("Blur", "흐림 세기"), &mut l.much, (0.05, 1.0), &text, wide);
    if l.way == crate::lens::On::Fixed { let mut v = l.far.ln(); let text = format!("{:.1} m", l.far); if pull(ui, tr!("Focus distance", "초점 거리"), &mut v, (0.6f32.ln(), 60f32.ln()), &text, wide) { l.far = v.exp(); moved = true; } }
    else { let text = format!("{:.0}%", l.quick * 100.0); moved |= pull(ui, tr!("Follow speed", "따라가기"), &mut l.quick, (0.05, 1.0), &text, wide); }
    if ui.checkbox(&mut l.hands, tr!("Blur your own hands and gun too", "1인칭의 손과 총도 흐리게")).changed() { moved = true; } if ui.checkbox(&mut l.gun, tr!("Focus on the weapon while inspecting it", "무기를 살펴볼 때 무기에 초점")).on_hover_text(tr!("In first person, head view and bodycam the focus goes to the weapon while it is inspected, and the background blurs more. It stays where it is if the inspection is broken off at once.", "1인칭, 머리, 바디캠에서 무기를 살펴보는 동안 초점이 무기로 옮겨 가고 배경이 더 흐려집니다. 금방 그만두면 옮겨 가지 않습니다.")).changed() { moved = true; } if moved { l.on = true; }
    ui.label(egui::RichText::new(match now { Some(m) if l.on => trf!("Focus now: {m:.1} m", "지금 초점: {m:.1} m"), _ => tr!("It is off.", "꺼져 있습니다.").into() }).color(DIM));
}

/// Year, month and day of a moment in milliseconds since 1970, in this computer's time.
pub fn day(ms: i64, year: bool) -> String {
    #[repr(C)] #[derive(Default)] struct Parts { v: [i32; 9] }
    unsafe extern "C" { fn _localtime64_s(to: *mut Parts, t: *const i64) -> i32; }
    let mut p = Parts::default();
    unsafe { _localtime64_s(&mut p, &(ms / 1000)); }
    let month = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"][p.v[4].clamp(0, 11) as usize];
    if !crate::lang::korean() { return if year { format!("{month} {}, {}", p.v[3], p.v[5] + 1900) } else { format!("{month} {}", p.v[3]) }; }
    if year { format!("{}년 {}월 {}일", p.v[5] + 1900, p.v[4] + 1, p.v[3]) } else { format!("{}월 {}일", p.v[4] + 1, p.v[3]) }
}

// ---- lists ---------------------------------------------------------------------------------

/// The first page: all demos, and the search for highlights.
pub fn shelf(ui: &mut Ui, s: &mut Shelf, acts: &mut Vec<Act>) {
    if s.board.is_some() {
        // Its neighbours in the list.
        let l = listed(s); let at = s.board.as_ref().and_then(|b| l.iter().position(|i| s.demos[*i].id == b.meta.id)); let near = [at.and_then(|i| i.checked_sub(1)), at.map_or((!l.is_empty()).then_some(0), |i| Some(i + 1).filter(|i| *i < l.len()))].map(|i| i.map(|i| s.demos[l[i]].clone()));
        if let Some(b) = &mut s.board { crate::board::page(ui, b, &mut s.notes, &near, acts); } return;
    }
    let full = ui.max_rect();
    ui.painter().rect_filled(full, 0, INK);
    let w = 1040f32.min(full.width() - 48.0);
    let area = Rect::from_min_size(pos2(full.center().x - w / 2.0, full.top() + 40.0), vec2(w, full.height() - 40.0));
    let p = ui.painter().clone();
    p.text(area.min, Align2::LEFT_TOP, tr!("Demo Viewer", "데모 상영실"), bold(30.0), TEXT);
    p.text(area.min + vec2(1.0, 46.0), Align2::LEFT_TOP, if s.note.is_empty() { tr!("Choose a demo, or drop one onto this window.", "데모를 고르거나 이 창에 끌어다 놓으세요.") } else { &s.note }, plain(14.0), if s.note.is_empty() { DIM } else { HIT });
    let open = Rect::from_min_size(pos2(area.right() - 116.0, area.top() + 10.0), vec2(116.0, 42.0));
    let x = ui.interact(open, ui.scope_id().with("open"), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
    p.rect_filled(open, 4, if x.hovered() { Color32::WHITE } else { TEXT }); p.text(open.center(), Align2::CENTER_CENTER, tr!("Open a demo", "데모 열기"), bold(14.0), INK);
    if x.clicked() { acts.push(Act::Browse); }
    let mut end = open.left() - 22.0;
    for (ko, name) in [(true, "한국어"), (false, "English")] {
        let on = crate::lang::korean() == ko; let f = if on { bold(14.0) } else { plain(14.0) }; let r = Rect::from_min_size(pos2(end - width(ui, name, f.clone()), open.top()), vec2(width(ui, name, f.clone()), open.height()));
        let x = ui.interact(r, ui.scope_id().with(name), Sense::click()).on_hover_cursor(CursorIcon::PointingHand); p.text(r.left_center(), Align2::LEFT_CENTER, name, f, if on || x.hovered() { TEXT } else { DIM });
        if x.clicked() && !on { acts.push(Act::Speak(ko)); } end = r.left() - 14.0;
    }

    let y = area.top() + 90.0; let mut x0 = area.left();
    for (t, name) in [(Tab::Demos, tr!("Demos", "데모")), (Tab::Maps, tr!("Maps", "맵")), (Tab::People, tr!("Players", "선수")), (Tab::Finds, tr!("Find highlights", "하이라이트 찾기")), (Tab::Films, tr!("Frag movies", "프랙무비")), (Tab::Folders, tr!("Folders", "폴더"))] {
        if t == Tab::Maps && !crate::play::shown() { continue; }
        let on = s.tab == t; let f = if on { bold(16.0) } else { plain(16.0) };
        let r = Rect::from_min_size(pos2(x0, y), vec2(width(ui, name, f.clone()), 36.0));
        let x = ui.interact(r, ui.scope_id().with(name), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
        p.text(r.left_center(), Align2::LEFT_CENTER, name, f, if on || x.hovered() { TEXT } else { DIM });
        if on { p.line_segment([r.left_bottom(), r.right_bottom()], Stroke::new(2.0, TEXT)); }
        if x.clicked() { s.tab = t; }
        x0 = r.right() + 22.0;
    }
    p.line_segment([pos2(area.left(), y + 36.0), pos2(area.right(), y + 36.0)], Stroke::new(1.0, RULE));
    let body = Rect::from_min_max(pos2(area.left(), y + 52.0), pos2(area.right(), full.bottom()));
    let mut inner = ui.new_child(egui::UiBuilder::new().max_rect(body).id_salt(("tab", s.tab as u8)));
    match s.tab { Tab::Demos => demos(&mut inner, s, acts), Tab::Maps => maps(&mut inner, s, acts), Tab::People => people(&mut inner, s, acts), Tab::Finds => finds(&mut inner, s, acts), Tab::Films => crate::studio::shelf(&mut inner, &s.films, &mut s.sure, acts), Tab::Folders => folders(&mut inner, s, acts) }
}

/// How long something will still take, in words.
pub fn roughly(s: f64) -> String { if s < 60.0 { tr!("less than a minute left", "1분 안에 끝납니다").into() } else if s < 5400.0 { trf!("about {:.0} minutes left", "약 {:.0}분 남았습니다", s / 60.0) } else { trf!("about {:.1} hours left", "약 {:.1}시간 남았습니다", s / 3600.0) } }

/// Offers to read all demos that have not been read yet, and shows how far that is.
fn parse_bar(ui: &mut Ui, s: &Shelf, acts: &mut Vec<Act>) {
    let v = &s.folders; let mut share = None;
    let (text, bad) = if let Some(a) = &s.all {
        let n = a.done.load(Ordering::Relaxed) + a.failed.load(Ordering::Relaxed); share = Some(n as f32 / a.all.max(1) as f32);
        (if a.stop.load(Ordering::Relaxed) { tr!("Stopping.", "멈추는 중입니다.").into() } else { trf!("Parsing demos. {n}/{}{}. You can watch demos meanwhile.", "데모를 파싱하는 중입니다. {n}/{}{}. 그동안 데모를 봐도 됩니다.", a.all, a.seconds().map_or(String::new(), |t| format!(", {}", roughly(t)))) }, false)
    } else if !s.all_note.0.is_empty() { s.all_note.clone() } else if v.left > 0 {
        let short = v.free < v.need + (3 << 30);
        (trf!("Demos not parsed yet: {}. Parsing them all takes about {}.{}", "아직 파싱하지 않은 데모가 {}개 있습니다. 모두 파싱하면 약 {}를 씁니다.{}", v.left, amount(v.need), if short { trf!(" {} are free.", " 남은 공간은 {}입니다.", amount(v.free)) } else { String::new() }), short)
    } else { return };
    ui.add_space(8.0);
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 34.0), Sense::hover());
    let p = ui.painter().clone();
    line(&p, r.left_center(), r.width() - 130.0, &text, plain(14.0), if bad { HIT } else { DIM }, Align2::LEFT_CENTER);
    let on = s.all.is_some();
    if on || v.left > 0 && !s.scanning { let name = if on { tr!("Stop", "멈추기") } else { tr!("Parse all", "모두 파싱") }; let w = width(ui, name, plain(14.0)) + 24.0; if button(ui, Rect::from_min_size(pos2(r.right() - w, r.top() + 1.0), vec2(w, 32.0)), "all", name, false).clicked() { acts.push(Act::ParseAll(!on)); } }
    if let Some(n) = share { let y = r.bottom() + 5.0; p.line_segment([pos2(r.left(), y), pos2(r.right(), y)], Stroke::new(2.0, PLATE)); p.line_segment([pos2(r.left(), y), pos2(r.left() + r.width() * n, y)], Stroke::new(2.0, TEXT)); }
}

/// A star, filled or as an outline.
pub fn star(p: &Painter, c: Pos2, r: f32, ink: Color32, full: bool) {
    let l: Vec<Pos2> = (0..10).map(|i| { let a = -std::f32::consts::FRAC_PI_2 + i as f32 * std::f32::consts::PI / 5.0; let r = if i % 2 == 0 { r } else { r * 0.45 }; c + vec2(a.cos(), a.sin()) * r }).collect();
    if full { for i in 0..5 { p.add(Shape::convex_polygon(vec![c, l[(i * 2 + 9) % 10], l[i * 2], l[i * 2 + 1]], ink, Stroke::NONE)); } } else { p.add(Shape::closed_line(l, Stroke::new(1.3, ink))); }
}

/// Everybody who was seen in any demo, and what one of them has done in all of them.
fn people(ui: &mut Ui, s: &mut Shelf, acts: &mut Vec<Act>) {
    let all = ui.available_rect_before_wrap(); let left = Rect::from_min_size(all.min, vec2(290.0, all.height())); let mut a = ui.new_child(egui::UiBuilder::new().max_rect(left).id_salt("people")); let mut pick = None;
    { let u = &mut a; let f = u.add(egui::TextEdit::singleline(&mut s.seek).hint_text(tr!("Player name or Steam ID", "선수 이름이나 Steam ID")).desired_width(270.0).margin(vec2(8.0, 7.0))); let _ = f; u.add_space(6.0); let l = s.highlights.as_ref().map(|h| h.people(&s.seek)).unwrap_or_default(); if l.is_empty() { u.colored_label(DIM, if s.seek.is_empty() { tr!("No demos have been analysed yet.", "아직 분석된 데모가 없습니다.") } else { tr!("There is no player with that name.", "그런 이름의 선수가 없습니다.") }); }
        for p in l { let (r, x) = u.allocate_exact_size(vec2(280.0, 38.0), Sense::click()); let on = s.career.as_ref().is_some_and(|c| c.0.id == p.id); if on || x.hovered() { u.painter().rect_filled(r, 4, if on { PLATE } else { OVER }); } line(u.painter(), r.left_center() + vec2(10.0, -7.0), 250.0, &p.name, bold(14.0), TEXT, Align2::LEFT_CENTER); line(u.painter(), r.left_center() + vec2(10.0, 9.0), 260.0, &trf!("Matches: {}, kills: {}{}{}", "{}경기 {}킬{}{}", p.demos, p.kills, if p.also.is_empty() { "" } else { "  ·  " }, p.also), plain(11.0), DIM, Align2::LEFT_CENTER); if x.on_hover_cursor(CursorIcon::PointingHand).clicked() { pick = Some(p); } } }
    if s.career.is_none() && pick.is_none() { pick = s.highlights.as_ref().and_then(|h| h.people("").into_iter().next()); }
    if let (Some(p), Some(h)) = (pick, &s.highlights) { let c = h.career(&s.demos, &p.id); s.career = Some((p, c)); }
    let Some((who, c)) = s.career.clone() else { return }; let body = Rect::from_min_max(pos2(left.right() + 30.0, all.top()), all.max); let mut u = ui.new_child(egui::UiBuilder::new().max_rect(body).id_salt("career")); let u = &mut u; let wide = body.width();
    u.horizontal(|u| { u.label(egui::RichText::new(&who.name).font(bold(24.0))); u.add_space(14.0); if u.add(egui::Button::new(tr!("Find this player's highlights", "이 선수의 하이라이트 찾기")).min_size(vec2(0.0, 30.0))).clicked() { s.chosen = vec![who.clone()]; s.stale = true; s.tab = Tab::Finds; } }); u.add_space(8.0);
    let (r, _) = u.allocate_exact_size(vec2(wide, 58.0), Sense::hover()); let p = u.painter().clone(); for (i, (t, v)) in [(tr!("Matches", "경기"), c.last.len().to_string()), (tr!("Kills", "킬"), c.kills.to_string()), (tr!("Deaths", "데스"), c.deaths.to_string()), ("K/D", format!("{:.2}", c.kills as f32 / c.deaths.max(1) as f32)), (tr!("Kills per match", "경기당 킬"), format!("{:.1}", c.kills as f32 / c.last.len().max(1) as f32)), (tr!("Headshots", "헤드샷"), format!("{:.0}%", 100.0 * c.heads as f32 / c.kills.max(1) as f32))].into_iter().enumerate() { let x = r.left() + i as f32 * 112.0; p.text(pos2(x, r.top()), Align2::LEFT_TOP, v, bold(24.0), TEXT); p.text(pos2(x, r.top() + 34.0), Align2::LEFT_TOP, t, plain(12.0), DIM); }
    egui::ScrollArea::vertical().auto_shrink(false).id_salt("career").show(u, |u| {
        if !c.feats.is_empty() { u.horizontal_wrapped(|u| { u.set_width(wide - 10.0); u.spacing_mut().item_spacing = vec2(16.0, 4.0); for (t, n) in &c.feats { u.label(egui::RichText::new(format!("{t} {n}")).font(plain(13.0)).color(DIM)); } }); u.add_space(12.0); }
        let half = (wide - 40.0) / 2.0; let top = u.cursor().top(); let x0 = u.max_rect().left(); let rows = c.maps.len().max(c.guns.len().min(12)).min(12); let (_, _) = u.allocate_exact_size(vec2(wide - 10.0, 26.0 + rows as f32 * 24.0 + 16.0), Sense::hover()); let p = u.painter().clone();
        p.text(pos2(x0, top), Align2::LEFT_TOP, tr!("Map", "맵"), bold(14.0), TEXT); for (k, t) in [(half - 130.0, tr!("Matches", "경기")), (half - 70.0, "K/D"), (half, tr!("Kills", "킬"))] { p.text(pos2(x0 + k, top + 2.0), Align2::RIGHT_TOP, t, plain(12.0), DIM); }
        for (i, m) in c.maps.iter().take(12).enumerate() { let y = top + 34.0 + i as f32 * 24.0; p.text(pos2(x0, y), Align2::LEFT_CENTER, &m.0, plain(13.0), TEXT); p.text(pos2(x0 + half - 130.0, y), Align2::RIGHT_CENTER, m.1, plain(13.0), DIM); p.text(pos2(x0 + half - 70.0, y), Align2::RIGHT_CENTER, format!("{:.2}", m.2 as f32 / m.3.max(1) as f32), plain(13.0), DIM); p.text(pos2(x0 + half, y), Align2::RIGHT_CENTER, m.2, plain(13.0), TEXT); }
        let x1 = x0 + half + 30.0; p.text(pos2(x1, top), Align2::LEFT_TOP, tr!("Weapons", "무기"), bold(14.0), TEXT); p.text(pos2(x1 + half - 60.0, top + 2.0), Align2::RIGHT_TOP, tr!("Kills", "킬"), plain(12.0), DIM); p.text(pos2(x1 + half - 6.0, top + 2.0), Align2::RIGHT_TOP, tr!("HS", "헤드샷"), plain(12.0), DIM); let most = c.guns.first().map_or(1, |g| g.1).max(1) as f32;
        for (i, g) in c.guns.iter().take(12).enumerate() { let y = top + 34.0 + i as f32 * 24.0; line(&p, pos2(x1, y), 108.0, match crate::library::gun(g.0) { "" => tr!("Other", "그 밖"), n => n }, plain(13.0), TEXT, Align2::LEFT_CENTER); p.rect_filled(Rect::from_min_size(pos2(x1 + 116.0, y - 4.0), vec2((half - 116.0 - 110.0).max(20.0) * g.1 as f32 / most, 8.0)), 2, Color32::from_rgb(0xb6, 0xc2, 0xb5)); p.text(pos2(x1 + half - 60.0, y), Align2::RIGHT_CENTER, g.1, plain(13.0), TEXT); p.text(pos2(x1 + half - 6.0, y), Align2::RIGHT_CENTER, format!("{:.0}%", 100.0 * g.2 as f32 / g.1.max(1) as f32), plain(13.0), DIM); }
        u.label(egui::RichText::new(tr!("Matches", "경기")).font(bold(14.0))); for (m, k, d) in c.last.iter().take(60) { let (r, x) = u.allocate_exact_size(vec2(wide - 10.0, 26.0), Sense::click()); let p = u.painter(); if x.hovered() { p.rect_filled(r, 2, OVER); } p.text(r.left_center() + vec2(4.0, 0.0), Align2::LEFT_CENTER, &m.map, bold(13.0), TEXT); p.text(r.left_center() + vec2(130.0, 0.0), Align2::LEFT_CENTER, format!("{k} : {d}"), plain(13.0), TEXT); p.text(r.left_center() + vec2(210.0, 0.0), Align2::LEFT_CENTER, day(m.date, true), plain(13.0), DIM); line(p, r.left_center() + vec2(350.0, 0.0), wide - 370.0, &m.name, plain(12.0), DIM, Align2::LEFT_CENTER); if x.on_hover_cursor(CursorIcon::PointingHand).clicked() { acts.push(Act::Board(m.clone())); } }
    });
}

/// Maps one can play on without a demo.
fn maps(ui: &mut Ui, s: &mut Shelf, acts: &mut Vec<Act>) {
    ui.horizontal(|ui| { ui.colored_label(DIM, tr!("Choose a map to go straight in without a demo, and move, shoot and record scenes yourself.", "맵을 고르면 데모 없이 바로 들어가 직접 움직이고 쏘며 장면을 찍습니다.")); ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| { if chip(ui, tr!("Start as Counter-Terrorist", "대테러리스트로 시작"), s.side == 3) { s.side = 3; } if chip(ui, tr!("Start as Terrorist", "테러리스트로 시작"), s.side == 2) { s.side = 2; } }); });
    ui.add_space(10.0); if s.bare.is_empty() { ui.add_space(14.0); ui.colored_label(DIM, tr!("No maps of an installed CS2 were found.", "설치된 CS2의 맵을 찾지 못했습니다.")); return; }
    egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| for (map, ready) in &s.bare {
        let (r, x) = ui.allocate_exact_size(vec2(ui.available_width(), 41.0 - ui.spacing().item_spacing.y), Sense::click()); let r = r.expand2(vec2(0.0, 3.0)); if x.hovered() { ui.painter().rect_filled(r, 0, Color32::from_rgb(0x18, 0x20, 0x1d)); }
        let p = ui.painter(); p.text(pos2(r.left() + 8.0, r.center().y), Align2::LEFT_CENTER, map, bold(14.0), TEXT); p.text(pos2(r.right() - 8.0, r.center().y), Align2::RIGHT_CENTER, if *ready { tr!("Opens at once", "바로 열림") } else { tr!("Converted once when first opened (about a minute)", "처음 열 때 한 번 변환 (1분쯤)") }, plain(14.0), DIM); p.line_segment([r.left_bottom(), r.right_bottom()], Stroke::new(1.0, Color32::from_rgb(0x1f, 0x28, 0x24)));
        if x.on_hover_cursor(CursorIcon::PointingHand).clicked() { acts.push(Act::Bare(map.clone(), s.side)); }
    });
}

/// The demos that the list shows, by map, words and stars, in its order.
fn listed(s: &Shelf) -> Vec<usize> { let q = s.file.to_lowercase(); (0..s.demos.len()).filter(|i| { let d = &s.demos[*i]; (s.map.is_empty() || d.map == s.map) && (q.is_empty() || d.name.to_lowercase().contains(&q) || s.notes.text(&d.id).to_lowercase().contains(&q)) && (!s.starred || s.notes.star(&d.id)) }).collect() }

fn demos(ui: &mut Ui, s: &mut Shelf, acts: &mut Vec<Act>) {
    ui.horizontal_wrapped(|ui| {
        ui.add(egui::TextEdit::singleline(&mut s.file).hint_text(tr!("Search file names and notes", "파일 이름이나 메모로 찾기")).desired_width(220.0).margin(vec2(6.0, 6.0)));
        ui.add_space(12.0);
        ui.spacing_mut().item_spacing.x = 4.0;
        let all = s.demos.len(); let n = s.notes.stars(); if n > 0 && ui.add(egui::Button::new(egui::RichText::new(trf!("Starred {n}", "별표 {n}")).color(if s.starred { T } else { DIM })).fill(if s.starred { PLATE } else { Color32::TRANSPARENT }).stroke(Stroke::NONE)).clicked() { s.starred = !s.starred; }
        for (m, n) in std::iter::once((String::new(), all)).chain(s.maps.iter().cloned()) {
            let on = s.map == m; let name = if m.is_empty() { trf!("All {n}", "전체 {n}") } else { format!("{} {n}", m.split_once('_').map_or(m.as_str(), |x| x.1)) };
            if ui.add(egui::Button::new(egui::RichText::new(name).color(if on { TEXT } else { DIM })).fill(if on { PLATE } else { Color32::TRANSPARENT }).stroke(Stroke::NONE)).clicked() { s.map = m; }
        }
    });
    parse_bar(ui, s, acts);
    ui.add_space(8.0);
    let shown = listed(s);
    if shown.is_empty() { ui.add_space(24.0); ui.colored_label(DIM, if s.scanning { tr!("Looking for demos.", "데모를 찾는 중입니다.") } else if s.demos.is_empty() { tr!("There are no demos yet. Open a .dem file or drop one here.", "아직 데모가 없습니다. .dem 파일을 열거나 끌어다 놓으세요.") } else { tr!("No demo matches.", "찾는 데모가 없습니다.") }); return; }
    egui::ScrollArea::vertical().auto_shrink(false).show_rows(ui, 41.0 - ui.spacing().item_spacing.y, shown.len(), |ui, rows| for i in rows {
        let d = &s.demos[shown[i]];
        let (r, x) = ui.allocate_exact_size(vec2(ui.available_width(), 41.0 - ui.spacing().item_spacing.y), Sense::click());
        let r = r.expand2(vec2(0.0, 3.0));
        if x.hovered() { ui.painter().rect_filled(r, 0, Color32::from_rgb(0x18, 0x20, 0x1d)); }
        let (p, y, mid) = (ui.painter(), r.center().y, (r.width() - 16.0 - 28.0 - 130.0 - 74.0 - 130.0 - 80.0 - 64.0).max(60.0)); let word = s.notes.text(&d.id); let shown_name = if word.is_empty() { d.name.clone() } else { format!("{word}  ·  {}", d.name) };
        let mut at = r.left() + 36.0;
        for (w, t, f, c, a) in [(130.0, if d.map.is_empty() { tr!("Unknown map", "알 수 없는 맵") } else { &d.map }, bold(14.0), TEXT, Align2::LEFT_CENTER), (mid, &shown_name, plain(14.0), if word.is_empty() { DIM } else { TEXT }, Align2::LEFT_CENTER), (74.0, if d.game == "csgo" { "CS:GO" } else { "CS2" }, plain(14.0), DIM, Align2::LEFT_CENTER), (130.0, &day(d.date, true), plain(14.0), DIM, Align2::LEFT_CENTER), (80.0, &format!("{:.0}MB", d.size as f64 / 1e6), plain(14.0), DIM, Align2::RIGHT_CENTER)] {
            line(p, pos2(if a == Align2::RIGHT_CENTER { at + w } else { at }, y), w, t, f, c, a); at += w + 16.0;
        }
        p.line_segment([r.left_bottom(), r.right_bottom()], Stroke::new(1.0, Color32::from_rgb(0x1f, 0x28, 0x24)));
        let on = s.notes.star(&d.id); let q = Rect::from_center_size(pos2(r.left() + 18.0, y), vec2(26.0, 30.0)); let z = ui.interact(q, ui.scope_id().with(("star", &d.id)), Sense::click()).on_hover_cursor(CursorIcon::PointingHand); if on || x.hovered() || z.hovered() { star(ui.painter(), q.center(), 7.5, if on { T } else if z.hovered() { TEXT } else { DIM }, on); } if z.on_hover_text(if on { tr!("Remove the star", "별표 떼기") } else { tr!("Add a star", "별표 붙이기") }).clicked() { s.notes.turn(&d.id); continue; }
        if crate::library::is_take(d) && (x.hovered() || x.contains_pointer() || s.sure_take == d.id) {
            let sure = s.sure_take == d.id; let t = if sure { tr!("Really delete", "정말 지우기") } else { tr!("Delete", "지우기") }; let w = width(ui, t, plain(13.0)) + 20.0; let q = Rect::from_center_size(pos2(r.right() - 348.0 - w / 2.0, y), vec2(w, 26.0)); if button(ui, q, &format!("drop {}", d.id), t, sure).clicked() { if sure { acts.push(Act::Forget(d.clone())); } else { s.sure_take = d.id.clone(); } continue; }
        }
        if x.on_hover_cursor(CursorIcon::PointingHand).clicked() { acts.push(Act::Board(d.clone())); }
    });
}

fn amount(b: u64) -> String { if b >= 1_000_000_000 { format!("{:.1}GB", b as f64 / 1e9) } else { format!("{:.0}MB", b as f64 / 1e6) } }

/// Where demos are looked for, and where parsed ones are kept.
fn folders(ui: &mut Ui, s: &mut Shelf, acts: &mut Vec<Act>) {
    let (v, area) = (s.folders.clone(), ui.max_rect()); let mut y = area.top() + 8.0;
    let p = ui.painter().clone();
    let press = |ui: &Ui, right: f32, y: f32, id: &str, text: &str| { let w = width(ui, text, plain(14.0)) + 24.0; button(ui, Rect::from_min_size(pos2(right - w, y), vec2(w, 32.0)), id, text, false).clicked() };
    let row = |y: f32, name: &str, about: &str, color: Color32, room: f32| {
        let mid = y + 22.0; let w = (area.width() - 230.0 - room).max(80.0);
        line(&p, pos2(area.left() + 8.0, mid), w, name, plain(14.0), TEXT, Align2::LEFT_CENTER);
        line(&p, pos2(area.left() + 8.0 + w + 16.0, mid), 200.0, about, plain(14.0), color, Align2::LEFT_CENTER);
        p.line_segment([pos2(area.left(), y + 44.0), pos2(area.right(), y + 44.0)], Stroke::new(1.0, Color32::from_rgb(0x1f, 0x28, 0x24)));
    };
    p.text(pos2(area.left(), y), Align2::LEFT_TOP, tr!("Folders with demos", "데모를 찾는 폴더"), bold(16.0), TEXT);
    if press(ui, area.right(), y - 5.0, "add", tr!("Add folder", "폴더 추가")) && !s.changing { acts.push(Act::PickFolder(Want::Add)); }
    y += 36.0;
    for (d, n) in &v.game { row(y, &d.to_string_lossy(), &trf!("Game folder, {n}", "게임 폴더, {n}개"), DIM, 90.0); y += 45.0; }
    for (i, (d, n, there)) in v.demos.iter().enumerate() {
        row(y, &d.to_string_lossy(), &if *there { trf!("Demos: {n}", "{n}개") } else { tr!("Not connected", "연결되어 있지 않음").into() }, if *there { DIM } else { HIT }, 90.0);
        if press(ui, area.right() - 4.0, y + 6.0, &format!("less{i}"), tr!("Remove", "빼기")) && !s.changing { acts.push(Act::Folder(Want::Remove, Some(d.clone()))); }
        y += 45.0;
    }
    y += 10.0;
    line(&p, pos2(area.left(), y), area.width(), tr!("Subfolders are searched too. Parsed files and highlights stay with a demo when you move it to another folder.", "하위 폴더까지 찾습니다. 데모를 다른 폴더로 옮겨도 파싱한 파일과 하이라이트는 그대로 이어집니다."), plain(14.0), DIM, Align2::LEFT_TOP);
    y += 58.0;
    p.text(pos2(area.left(), y), Align2::LEFT_TOP, tr!("Folder for parsed files", "파싱한 파일을 두는 폴더"), bold(16.0), TEXT);
    let idle = !s.changing && v.waiting == 0;
    if idle && press(ui, area.right(), y - 5.0, "keep", tr!("Change folder", "폴더 바꾸기")) { acts.push(Act::PickFolder(Want::Keep)); }
    if idle && v.own && press(ui, area.right() - 108.0, y - 5.0, "usual", tr!("Back to default", "처음 위치로")) { acts.push(Act::Folder(Want::Keep, None)); }
    y += 36.0;
    row(y, &v.parsed.to_string_lossy(), &trf!("Files: {}, {}", "{}개, {}", v.files, amount(v.bytes)), DIM, 0.0); y += 55.0;
    let trouble = s.trouble.lock().unwrap().clone();
    let (text, color) = if !trouble.is_empty() { (trouble, HIT) } else if s.changing { (tr!("Checking the folder.", "폴더를 확인하는 중입니다.").into(), TEXT) } else if let Some(m) = &v.missing { (trf!("The folder {} is not connected, so the default place is used.", "{} 폴더가 연결되어 있지 않아 처음 위치를 씁니다.", m.display()), HIT) }
        else if v.waiting > 0 { (trf!("Moving files. {} left. You can watch demos meanwhile.", "파일을 옮기는 중입니다. {}개 남았습니다. 그동안 데모를 봐도 됩니다.", v.waiting), TEXT) } else { (trf!("{} are free on this disk. When you change the folder, the files move along.", "이 디스크의 남은 공간은 {}입니다. 폴더를 바꾸면 있던 파일도 옮깁니다.", amount(v.free)), DIM) };
    line(&p, pos2(area.left(), y), area.width(), &text, plain(14.0), color, Align2::LEFT_TOP);
}

/// What is needed to draw areas on the picture of a map.
#[derive(Default)]
pub struct Drawing { pub open: bool, boxes: bool, low: bool, grab: Option<Grab>, plan: Option<(String, Overhead)>, dots: Option<egui::TextureHandle>, stale: bool }
enum Overhead { Coming(std::sync::mpsc::Receiver<Option<crate::library::Plan>>), There(egui::TextureHandle, Option<egui::TextureHandle>, crate::library::Plan), Missing }
#[derive(Clone, Copy)]
enum Grab { Move(usize, [f32; 2]), Pull(usize) }
impl Drawing { pub fn changed(&mut self) { self.stale = true; } }

/// The picture of the chosen map, with a dot for every moment. Circles and boxes drawn on it say where to look.
fn areas(ui: &mut Ui, s: &mut Shelf) {
    let n = s.query.areas.len();
    if s.query.map.is_empty() { s.drawing.open = false; ui.add_enabled(false, egui::Button::new(tr!("Draw areas", "구역 그리기"))).on_disabled_hover_text(tr!("Choose a map to draw areas on its picture.", "맵을 고르면 맵 그림 위에 구역을 그릴 수 있습니다.")); return; }
    let text = if n > 0 { trf!("Areas: {n}", "구역 {n}곳") } else { tr!("Draw areas", "구역 그리기").into() };
    let b = ui.add(egui::Button::new(egui::RichText::new(text).color(if n > 0 { Color32::from_rgb(0x1a, 0x14, 0x08) } else { TEXT })).fill(if n > 0 { T } else { ui.visuals().widgets.inactive.weak_bg_fill }));
    if b.clicked() { s.drawing.open = !s.drawing.open; }
    if n > 0 && ui.button(tr!("Delete", "지우기")).on_hover_text(tr!("Removes all drawn areas.", "그린 구역을 모두 지웁니다.")).clicked() { s.query.areas.clear(); }
    if !s.drawing.open { return; }
    let ctx = ui.ctx().clone(); let map = s.query.map.clone();
    if s.drawing.plan.as_ref().is_none_or(|p| p.0 != map) {
        let (tell, got) = std::sync::mpsc::channel(); let m = map.clone(); let c = ctx.clone();
        std::thread::spawn(move || { let _ = tell.send(crate::library::plan(&m)); c.request_repaint(); });
        s.drawing.plan = Some((map, Overhead::Coming(got))); s.drawing.low = false; s.drawing.stale = true;
    }
    if let Some((_, o)) = &mut s.drawing.plan { if let Overhead::Coming(got) = o { if let Ok(p) = got.try_recv() {
        *o = p.map_or(Overhead::Missing, |p| { let load = |n: &str, d: &[u8]| ctx.load_texture(n, egui::ColorImage::from_rgba_unmultiplied([p.size; 2], d), egui::TextureOptions::LINEAR); let (u, l) = (load("plan", &p.upper), p.lower.as_ref().map(|l| load("plan below", l))); Overhead::There(u, l, p) });
    } } }
    let screen = ctx.content_rect(); let top = b.rect.left_bottom() + vec2(0.0, 6.0);
    let side = (screen.bottom() - top.y - 112.0).clamp(260.0, 640.0); let left = top.x.min(screen.right() - side - 40.0).max(8.0);
    let area = egui::Area::new(Id::unique("areas")).order(egui::Order::Foreground).fixed_pos(pos2(left, top.y)).show(&ctx, |ui| {
        egui::Frame::new().fill(LIST).stroke(Stroke::new(1.0, Color32::from_rgb(0x3a, 0x48, 0x41))).corner_radius(6).inner_margin(10).show(ui, |ui| {
            ui.set_width(side);
            let d = &mut s.drawing;
            let two = matches!(&d.plan, Some((_, Overhead::There(_, Some(_), p))) if p.split.is_some());
            ui.horizontal(|ui| {
                for (v, t) in [(false, tr!("Circle", "동그라미")), (true, tr!("Box", "네모"))] { if ui.selectable_label(d.boxes == v, t).clicked() { d.boxes = v; } }
                ui.separator();
                for (v, t) in [(false, tr!("Player's place", "선수 위치")), (true, tr!("Opponent's place", "상대 위치"))] { if ui.selectable_label(s.query.theirs == v, t).clicked() { s.query.theirs = v; } }
                if two { ui.separator(); for (v, t) in [(false, tr!("Upper level", "위층")), (true, tr!("Lower level", "아래층"))] { if ui.selectable_label(d.low == v, t).clicked() { d.low = v; d.stale = true; } } }
            });
            ui.add_space(4.0);
            let (r, x) = ui.allocate_exact_size(vec2(side, side), Sense::click_and_drag());
            ui.painter().rect_filled(r, 0, INK);
            let Some((_, Overhead::There(upper, lower, p))) = &d.plan else { ui.painter().text(r.center(), Align2::CENTER_CENTER, if matches!(&d.plan, Some((_, Overhead::Missing))) { tr!("The game has no picture of this map.", "이 맵은 게임에 그림이 없습니다.") } else { tr!("Reading the map's picture", "맵 그림을 읽는 중") }, plain(14.0), DIM); return; };
            let low = d.low && two; let [cx, cy, cn] = p.crop.map(|v| v / p.size as f32); let part = Rect::from_min_size(pos2(cx, cy), vec2(cn, cn)); let k = p.scale * p.crop[2] / side; let (ox, oy) = (p.x + p.crop[0] * p.scale, p.y - p.crop[1] * p.scale);
            let z = match p.split.filter(|_| two) { Some(z) if low => [-1e9, z], Some(z) => [z, 1e9], None => [-1e9, 1e9] };
            let (to, from) = (|a: [f32; 2]| pos2(r.left() + (a[0] - ox) / k, r.top() + (oy - a[1]) / k), |q: Pos2| [ox + (q.x - r.left()) * k, oy - (q.y - r.top()) * k]);
            // All dots in one picture: there can be tens of thousands.
            if std::mem::take(&mut d.stale) || d.dots.is_none() {
                const N: usize = 512; let mut heat = vec![0u32; N * N]; let f = N as f32 / (p.scale * p.crop[2]);
                for q in &s.dots { if (q[2] as f32) < z[0] || q[2] as f32 >= z[1] { continue; } let (x, y) = (((q[0] as f32 - ox) * f) as i32, ((oy - q[1] as f32) * f) as i32); for (i, j, w) in [(0, 0, 3), (1, 0, 2), (-1, 0, 2), (0, 1, 2), (0, -1, 2), (1, 1, 1), (-1, 1, 1), (1, -1, 1), (-1, -1, 1)] { let (x, y) = (x + i, y + j); if x >= 0 && y >= 0 && x < N as i32 && y < N as i32 { heat[y as usize * N + x as usize] += w; } } }
                let px = heat.iter().map(|h| if *h == 0 { Color32::TRANSPARENT } else { let a = 1.0 - (-(*h as f32) * 0.28).exp(); Color32::from_rgba_unmultiplied(0xff, (0xd8 as f32 - 90.0 * (*h as f32 / 24.0).min(1.0)) as u8, (0x8a as f32 - 90.0 * (*h as f32 / 24.0).min(1.0)) as u8, (a * 235.0) as u8) }).collect();
                d.dots = Some(ctx.load_texture("dots", egui::ColorImage::new([N, N], px), egui::TextureOptions::LINEAR));
            }
            let art = ui.painter().with_clip_rect(r);
            art.image(if low { lower.as_ref().unwrap_or(upper) } else { upper }.id(), r, part, Color32::from_gray(210));
            if let Some(t) = &d.dots { art.image(t.id(), r, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE); }
            // Pressing the rim or a corner changes the size, pressing inside moves, anywhere else begins a new one.
            let l = &mut s.query.areas; let here = |a: &Area| a.z == z;
            let grab_at = |l: &Vec<Area>, q: Pos2| -> Option<Grab> {
                for (i, a) in l.iter().enumerate().rev().filter(|x| here(x.1)) {
                    let (m, w) = (to(a.a), from(q));
                    if a.round { let far = (q - m).length() - a.radius() / k; if far.abs() < 7.0 { return Some(Grab::Pull(i)); } if far < 0.0 { return Some(Grab::Move(i, [w[0] - a.a[0], w[1] - a.a[1]])); } }
                    else { let e = to(a.b); if [m, e, pos2(m.x, e.y), pos2(e.x, m.y)].iter().any(|c| (*c - q).length() < 9.0) { return Some(Grab::Pull(i)); } if Rect::from_two_pos(m, e).contains(q) { return Some(Grab::Move(i, [w[0] - a.a[0], w[1] - a.a[1]])); } }
                }
                None
            };
            if x.drag_started_by(egui::PointerButton::Primary) { if let Some(q) = ui.input(|i| i.pointer.press_origin()) {
                d.grab = grab_at(l, q);
                if let Some(Grab::Pull(i)) = d.grab { let a = &mut l[i]; if !a.round { // the corner across stays where it is
                    let (m, e) = (to(a.a), to(a.b)); let far = |u: f32, v: f32, c: f32| (u - c).abs() > (v - c).abs();
                    let (ax, bx) = if far(m.x, e.x, q.x) { (a.a[0], a.b[0]) } else { (a.b[0], a.a[0]) }; let (ay, by) = if far(m.y, e.y, q.y) { (a.a[1], a.b[1]) } else { (a.b[1], a.a[1]) }; (a.a, a.b) = ([ax, ay], [bx, by]); } }
                if d.grab.is_none() { let w = from(q); l.push(Area { round: !d.boxes, a: w, b: w, z }); d.grab = Some(Grab::Pull(l.len() - 1)); }
            } }
            if let (true, Some(g), Some(q)) = (x.dragged_by(egui::PointerButton::Primary), d.grab, x.interact_pointer_pos()) { let w = from(q.clamp(r.min, r.max)); match g {
                Grab::Pull(i) => if let Some(a) = l.get_mut(i) { a.b = w; },
                Grab::Move(i, o) => if let Some(a) = l.get_mut(i) { let by = [w[0] - o[0] - a.a[0], w[1] - o[1] - a.a[1]]; for c in [&mut a.a, &mut a.b] { c[0] += by[0]; c[1] += by[1]; } },
            } }
            if x.drag_stopped() { d.grab = None; l.retain(|a| if a.round { a.radius() / k > 4.0 } else { (a.a[0] - a.b[0]).abs().min((a.a[1] - a.b[1]).abs()) / k > 4.0 }); }
            if x.secondary_clicked() { if let Some(Grab::Move(i, _) | Grab::Pull(i)) = x.interact_pointer_pos().and_then(|q| grab_at(l, q)) { l.remove(i); } }
            if let Some(q) = x.hover_pos() { ctx.set_cursor_icon(match d.grab.or_else(|| grab_at(l, q)) { Some(Grab::Move(..)) => CursorIcon::Move, Some(Grab::Pull(_)) if d.grab.is_none() => CursorIcon::ResizeNwSe, _ => CursorIcon::Crosshair }); }
            for a in l.iter() {
                let (fill, edge) = if here(a) { (Color32::from_rgba_unmultiplied(0xe0, 0xa3, 0x3e, 46), Stroke::new(2.0, T)) } else { (Color32::TRANSPARENT, Stroke::new(1.0, Color32::from_rgba_unmultiplied(0xe0, 0xa3, 0x3e, 90))) };
                if a.round { art.circle(to(a.a), a.radius() / k, fill, edge); } else { let b = Rect::from_two_pos(to(a.a), to(a.b)); art.rect(b, 0, fill, edge, StrokeKind::Middle); if here(a) { for c in [b.left_top(), b.right_top(), b.left_bottom(), b.right_bottom()] { art.rect_filled(Rect::from_center_size(c, vec2(7.0, 7.0)), 1, T); } } }
            }
            ui.add_space(4.0);
            ui.horizontal(|ui| { ui.colored_label(DIM, tr!("Drag to draw, drag inside to move, drag the edge to resize, right-click to delete", "끌어서 그리기, 안쪽을 끌면 이동, 테두리를 끌면 크기, 오른쪽 클릭은 지우기")); ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| ui.label(trf!("Moments: {}", "{}장면", s.found.iter().map(|m| m.moments.len()).sum::<usize>()))); });
        });
    });
    let out = ui.input(|i| i.pointer.any_pressed()) && !area.response.contains_pointer() && !b.contains_pointer() && s.drawing.grab.is_none();
    if out || ui.input(|i| i.key_pressed(Key::Escape)) { s.drawing.open = false; }
}

/// A word that can be switched on and off.
pub fn chip(ui: &mut Ui, name: &str, on: bool) -> bool { chip_(ui, name, on).clicked() }
/// The same with words that explain it under the mouse.
pub fn told_chip(ui: &mut Ui, name: &str, on: bool, about: &str) -> bool { chip_(ui, name, on).on_hover_text(about).clicked() }
fn chip_(ui: &mut Ui, name: &str, on: bool) -> egui::Response {
    ui.add(egui::Button::new(egui::RichText::new(name).color(if on { Color32::from_rgb(0x1a, 0x14, 0x08) } else { Color32::from_rgb(0xc4, 0xc9, 0xba) })).fill(if on { T } else { Color32::TRANSPARENT }).stroke(Stroke::new(1.0, if on { T } else { RULE })))
}

/// The weapons the kills were made with, by group. Pressing the name of a group takes all of it.
fn arms(ui: &mut Ui, s: &mut Shelf) {
    let l = &mut s.query.guns;
    let text = match l.len() { 0 => tr!("All weapons", "모든 무기").into(), 1 => gun(l[0]).to_string(), 2 => format!("{}, {}", gun(l[0]), gun(l[1])), n => trf!("{} and {} more", "{} 외 {}종", gun(l[0]), n - 1) };
    let set = !l.is_empty();
    let b = ui.add(egui::Button::new(egui::RichText::new(text).color(if set { Color32::from_rgb(0x1a, 0x14, 0x08) } else { TEXT })).fill(if set { T } else { ui.visuals().widgets.inactive.weak_bg_fill })).on_hover_text(tr!("Finds kills with these weapons.", "킬한 무기로 찾습니다."));
    if b.clicked() { s.arming = !s.arming; }
    if set && ui.button(tr!("All weapons", "모든 무기")).clicked() { l.clear(); }
    if !s.arming { return; }
    let ctx = ui.ctx().clone(); let screen = ctx.content_rect(); let top = b.rect.left_bottom() + vec2(0.0, 6.0); let wide = (screen.width() - 40.0).min(600.0);
    let area = egui::Area::new(Id::unique("arms")).order(egui::Order::Foreground).fixed_pos(pos2(top.x.min(screen.right() - wide - 36.0).max(8.0), top.y)).show(&ctx, |ui| {
        egui::Frame::new().fill(LIST).stroke(Stroke::new(1.0, Color32::from_rgb(0x3a, 0x48, 0x41))).corner_radius(6).inner_margin(12).show(ui, |ui| {
            ui.set_width(wide);
            for (i, (name, guns)) in GUNS.iter().enumerate() {
                if i > 0 { ui.add_space(8.0); }
                ui.horizontal_top(|ui| {
                    let all = guns.iter().all(|g| l.contains(g));
                    let (r, x) = ui.allocate_exact_size(vec2(104.0, 26.0), Sense::click()); let x = x.on_hover_cursor(CursorIcon::PointingHand).on_hover_text(if all { tr!("Takes the whole group out.", "이 묶음을 모두 뺍니다.") } else { tr!("Takes the whole group.", "이 묶음을 모두 고릅니다.") });
                    ui.painter().text(r.left_center(), Align2::LEFT_CENTER, name.now(), bold(14.0), if all { T } else if x.hovered() { TEXT } else { DIM });
                    if x.clicked() { l.retain(|g| !guns.contains(g)); if !all { l.extend(*guns); } }
                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
                        for g in *guns { let on = l.contains(g); if chip(ui, gun(*g), on) { if on { l.retain(|x| x != g); } else { l.push(*g); } } }
                    });
                });
            }
        });
    });
    if ui.input(|i| i.key_pressed(Key::Escape)) || ui.input(|i| i.pointer.any_pressed()) && !area.response.contains_pointer() && !b.contains_pointer() { s.arming = false; }
}

fn finds(ui: &mut Ui, s: &mut Shelf, acts: &mut Vec<Act>) {
    let before = s.query.clone();
    ui.horizontal(|ui| {
        let field = ui.add(egui::TextEdit::singleline(&mut s.who).hint_text(tr!("Player names or Steam IDs", "선수 이름이나 Steam ID (여러 명 가능)")).desired_width(300.0).margin(vec2(10.0, 8.0)));
        if field.changed() || field.gained_focus() { s.people = s.highlights.as_ref().map(|h| h.people(&s.who)).unwrap_or_default(); s.choosing = true; }
        let pick = field.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)); let mut turn = None;
        if pick { if let Some(p) = s.people.first() { if s.chosen.iter().all(|c| c.id != p.id) { turn = Some(p.clone()); } s.who.clear(); } s.choosing = false; }
        if s.choosing {
            let at = field.rect.left_bottom() + vec2(0.0, 4.0);
            let area = egui::Area::new(Id::unique("people")).order(egui::Order::Foreground).fixed_pos(at).show(ui.ctx(), |ui| {
                let n = s.people.len().max(1) as f32;
                let (r, _) = ui.allocate_exact_size(vec2(460.0, n * 32.0 + 8.0), Sense::hover());
                ui.painter().rect(r, 6, LIST, Stroke::new(1.0, Color32::from_rgb(0x3a, 0x48, 0x41)), StrokeKind::Inside);
                if s.people.is_empty() { ui.painter().text(r.left_center() + vec2(14.0, 0.0), Align2::LEFT_CENTER, if s.who.trim().is_empty() { tr!("No demos have been analysed yet.", "아직 분석된 데모가 없습니다.") } else { tr!("There is no player with that name.", "그런 이름의 선수가 없습니다.") }, plain(14.0), DIM); }
                for (i, p) in s.people.clone().iter().enumerate() {
                    let row = Rect::from_min_size(r.min + vec2(4.0, 4.0 + i as f32 * 32.0), vec2(452.0, 32.0));
                    let x = ui.interact(row, Id::unique(("person", i)), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
                    if x.hovered() { ui.painter().rect_filled(row, 4, Color32::from_rgb(0x2b, 0x39, 0x32)); }
                    let end = line(ui.painter(), row.right_center() - vec2(10.0, 0.0), 140.0, &trf!("Matches: {}, kills: {}", "{}경기 {}킬", p.demos, p.kills), plain(12.0), DIM, Align2::RIGHT_CENTER);
                    // A tick in front of those that are chosen; the list stays open for more of them.
                    let on = s.chosen.iter().any(|c| c.id == p.id); let tick = Rect::from_center_size(row.left_center() + vec2(17.0, 0.0), vec2(14.0, 14.0)); ui.painter().rect(tick, 3, if on { T } else { Color32::TRANSPARENT }, Stroke::new(1.0, if on { T } else { DIM }), StrokeKind::Inside);
                    if on { ui.painter().line(vec![tick.min + vec2(3.0, 7.0), tick.min + vec2(6.0, 10.0), tick.min + vec2(11.0, 4.0)], Stroke::new(1.8, INK)); }
                    let name = line(ui.painter(), row.left_center() + vec2(32.0, 0.0), 190.0, &p.name, bold(14.0), if on { T } else { TEXT }, Align2::LEFT_CENTER);
                    line(ui.painter(), pos2(name.right() + 10.0, row.center().y), end.left() - name.right() - 20.0, &p.also, plain(12.0), DIM, Align2::LEFT_CENTER);
                    if x.clicked() { turn = Some(p.clone()); }
                }
            });
            if ui.input(|i| i.key_pressed(Key::Escape)) || ui.input(|i| i.pointer.any_pressed()) && !area.response.contains_pointer() && !field.contains_pointer() { s.choosing = false; }
        }
        if let Some(p) = turn { if let Some(i) = s.chosen.iter().position(|c| c.id == p.id) { s.chosen.remove(i); } else { s.chosen.push(p); } }
        let name = |m: &str| if m.is_empty() { tr!("All maps", "모든 맵").to_string() } else { m.to_string() };
        let names: Vec<String> = { let mut l: Vec<String> = s.maps.iter().map(|m| m.0.clone()).collect(); l.sort(); l };
        egui::ComboBox::from_id_salt("where").selected_text(name(&s.query.map)).height(400.0).show_ui(ui, |ui| for m in std::iter::once(String::new()).chain(names) { let n = name(&m); ui.selectable_value(&mut s.query.map, m, n); });
        if s.query.map != before.map { s.query.areas.clear(); }
        areas(ui, s);
        arms(ui, s);
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| if !s.found.is_empty() { ui.colored_label(DIM, trf!("Found {1} in {0} demos", "{}개 데모에서 {}장면", s.found.len(), s.found.iter().map(|m| m.moments.len()).sum::<usize>())); });
    });
    if !s.chosen.is_empty() {
        ui.add_space(6.0); let mut gone = None;
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
            for (i, p) in s.chosen.iter().enumerate() {
                let words = ui.painter().layout_no_wrap(p.name.chars().take(24).collect(), bold(13.0), INK); let (r, x) = ui.allocate_exact_size(vec2(words.size().x + 36.0, 26.0), Sense::click()); let x = x.on_hover_cursor(CursorIcon::PointingHand).on_hover_text(trf!("Remove {}", "{} 빼기", p.name));
                ui.painter().rect_filled(r, 13, if x.hovered() { T.gamma_multiply(0.8) } else { T }); ui.painter().galley(pos2(r.left() + 12.0, r.center().y - words.size().y * 0.5), words, INK);
                let c = pos2(r.right() - 14.0, r.center().y); for d in [vec2(3.5, 3.5), vec2(3.5, -3.5)] { ui.painter().line_segment([c - d, c + d], Stroke::new(1.6, INK)); } if x.clicked() { gone = Some(i); }
            }
            if s.chosen.len() > 1 && ui.button(tr!("All players", "모든 선수")).on_hover_text(tr!("Removes all chosen players.", "고른 선수를 모두 뺍니다.")).clicked() { gone = Some(usize::MAX); }
        });
        match gone { Some(usize::MAX) => s.chosen.clear(), Some(i) => { s.chosen.remove(i); } None => {} }
    }
    s.query.players = s.chosen.iter().map(|p| p.id.clone()).collect();
    ui.add_space(6.0);
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
        for (k, name, _) in KINDS {
            let on = s.query.kinds.contains(&k);
            if chip(ui, name.now(), on) { if on { s.query.kinds.retain(|x| *x != k); } else { s.query.kinds.push(k); } }
        }
    });
    if s.query != before { s.stale = true; }
    let (total, done, failed) = (s.demos.iter().filter(|d| !crate::library::is_take(d)).count(), s.highlights.as_ref().map_or(0, |h| h.done.load(Ordering::Relaxed)), s.highlights.as_ref().map_or(0, |h| h.failed.load(Ordering::Relaxed)));
    let left = total.saturating_sub(done + failed);
    ui.add_space(6.0);
    ui.horizontal(|ui| {
        ui.label(egui::RichText::new(if left > 0 { trf!("{done} of {total} demos analysed. The rest is being analysed in the background.", "데모 {total}개 중 {done}개 분석됨. 나머지는 뒤에서 계속 분석합니다.") } else { trf!("Searching {done} demos.{}", "데모 {done}개에서 찾습니다.{}", if failed > 0 { trf!(" {failed} could not be read.", " {failed}개는 읽지 못했습니다.") } else { String::new() }) }).size(13.0).color(DIM));
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| { let mut whole = s.whole; if ui.checkbox(&mut whole, tr!("Add as one scene", "프랙무비에 통째로 담기")).on_hover_text(tr!("On: a highlight becomes one unbroken scene from before the first kill until after the last.\nOff: long gaps between kills are skipped, and it is split into several scenes around the kills.", "켜면 하이라이트를 첫 킬 전부터 마지막 킬 뒤까지 끊지 않고 한 장면으로 담습니다.\n끄면 킬 사이가 길 때 그 사이를 건너뛰고, 킬 주변만 여러 장면으로 나누어 담습니다.")).changed() { s.whole = whole; let _ = std::fs::write(crate::home().join("cache/whole.txt"), if whole { "1" } else { "0" }); } });
    });
    if left > 0 { ui.ctx().request_repaint_after(std::time::Duration::from_secs(1)); }
    if s.found.len() > 1 {
        let n = s.found.iter().filter(|m| s.picked.contains(&m.meta.id)).count();
        let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 52.0), Sense::hover());
        for y in [r.top(), r.bottom()] { ui.painter().line_segment([pos2(r.left(), y), pos2(r.right(), y)], Stroke::new(1.0, RULE)); }
        let mut row = ui.new_child(egui::UiBuilder::new().max_rect(r).layout(egui::Layout::left_to_right(egui::Align::Center)));
        let mut every = n == s.found.len();
        if row.add(egui::Checkbox::new(&mut every, if n > 0 { trf!("Demos chosen: {n}", "{n}개 데모 선택됨") } else { tr!("Choose all demos", "모든 데모 선택").into() }).indeterminate(n > 0 && n < s.found.len())).changed() { s.picked = if every { s.found.iter().map(|m| m.meta.id.clone()).collect() } else { Default::default() }; }
        row.add_space(16.0); row.colored_label(DIM, tr!("Order", "순서"));
        let was = s.order;
        egui::ComboBox::from_id_salt("order").width(190.0).selected_text(s.order.name()).show_ui(&mut row, |ui| for o in [Order::New, Order::Old, Order::Map, Order::Best] { ui.selectable_value(&mut s.order, o, o.name()); });
        if s.order != was { s.sort(); }
        let chosen: Vec<&Match> = if n > 0 { s.found.iter().filter(|m| s.picked.contains(&m.meta.id)).collect() } else { s.found.iter().collect() };
        let text = trf!("Play {2} moments ({0} demos: {1})", "{} 데모 {}개, {}장면 이어 보기", if n > 0 { tr!("chosen", "선택한") } else { tr!("all", "모든") }, chosen.len(), chosen.iter().map(|m| m.moments.len()).sum::<usize>());
        let w = width(ui, &text, bold(14.0)) + 32.0;
        let b = Rect::from_center_size(pos2(r.right() - w / 2.0, r.center().y), vec2(w, 36.0));
        let x = ui.interact(b, ui.scope_id().with("roll"), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
        ui.painter().rect_filled(b, 4, if x.hovered() { Color32::from_rgb(0xf0, 0xb1, 0x50) } else { T }); ui.painter().text(b.center(), Align2::CENTER_CENTER, text, bold(14.0), Color32::from_rgb(0x1a, 0x14, 0x08));
        let film = tr!("Add to frag movie", "프랙무비에 담기"); let fw = width(ui, film, plain(14.0)) + 24.0; let q = Rect::from_center_size(pos2(b.left() - 10.0 - fw / 2.0, r.center().y), vec2(fw, 32.0));
        if button(ui, q, "film all", film, false).on_hover_text(tr!("Makes a frag movie of these moments, or adds them to one.", "이 장면들로 프랙무비를 만들거나, 만들던 것에 더합니다.")).clicked() { acts.push(Act::Studio(Do::TakeAll(chosen.iter().map(|m| (*m).clone()).collect()))); }
        if x.clicked() { acts.push(Act::Roll(chosen.into_iter().cloned().collect(), 0, 0)); }
    }
    if s.found.is_empty() { ui.add_space(20.0); ui.colored_label(DIM, if done > 0 { tr!("Nothing matches. Try other players, weapons or kinds.", "조건에 맞는 장면이 없습니다. 선수, 무기, 종류를 바꿔 보세요.") } else { tr!("Analysing demos. Moments appear here as they are found.", "데모를 분석하는 중입니다. 찾은 장면부터 여기에 나옵니다.") }); return; }
    // The list can hold thousands of moments: only what is in view gets drawn.
    const ROW: f32 = 28.0;
    let rows: Vec<Vec<usize>> = s.found.iter().map(|m| if s.unfolded.contains(&m.meta.id) || m.moments.len() <= 6 { (0..m.moments.len()).collect() } else { let mut l: Vec<usize> = (0..m.moments.len()).collect(); l.sort_by(|a, b| m.moments[*b].score.total_cmp(&m.moments[*a].score)); l.truncate(5); l.sort(); l }).collect();
    let high = |i: usize| 16.0 + 34.0 + (rows[i].len() + (rows[i].len() < s.found[i].moments.len()) as usize) as f32 * ROW + 14.0;
    let total: f32 = (0..rows.len()).map(high).sum();
    let (mut toggles, mut unfold) = (vec![], None);
    egui::ScrollArea::vertical().auto_shrink(false).show_viewport(ui, |ui, view| {
        ui.set_height(total); let base = ui.min_rect().min; let w = ui.available_width();
        let mut y = 0.0;
        for (i, m) in s.found.iter().enumerate() {
            let h = high(i);
            if y + h >= view.top() && y <= view.bottom() {
                let r = Rect::from_min_size(base + vec2(0.0, y + 16.0), vec2(w, 34.0));
                let mut on = s.picked.contains(&m.meta.id);
                if ui.put(Rect::from_min_size(r.min + vec2(0.0, 4.0), vec2(18.0, 20.0)), egui::Checkbox::without_text(&mut on)).changed() { toggles.push(m.meta.id.clone()); }
                let p = ui.painter().clone();
                let label = trf!("Play all ({})", "{}장면 이어 보기", m.moments.len()); let bw = width(ui, &label, bold(14.0)) + 24.0;
                let b = Rect::from_min_size(pos2(r.right() - bw, r.top()), vec2(bw, 28.0));
                let x = ui.interact(b, ui.scope_id().with(("all", &m.meta.id)), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
                p.rect_filled(b, 4, if x.hovered() { Color32::WHITE } else { TEXT }); p.text(b.center(), Align2::CENTER_CENTER, label, bold(14.0), INK);
                if x.clicked() { acts.push(Act::Roll(vec![m.clone()], 0, 0)); }
                let q = Rect::from_min_size(pos2(b.left() - 58.0, r.top()), vec2(50.0, 28.0)); if button(ui, q, &format!("take {}", m.meta.id), tr!("Add", "담기"), false).on_hover_text(tr!("Adds this demo's moments to a frag movie. To add a single one, right-click its line.", "이 데모의 장면을 프랙무비에 담습니다. 장면 하나만 담으려면 그 줄을 오른쪽 클릭하세요.")).clicked() { acts.push(Act::Studio(Do::Take(m.clone(), None))); }
                let b = q; let cy = r.top() + 14.0;
                let a = p.text(pos2(r.left() + 32.0, cy), Align2::LEFT_CENTER, &m.meta.map, bold(16.0), TEXT);
                let c = p.text(pos2(a.right() + 14.0, cy), Align2::LEFT_CENTER, format!("{}  {}:{}{}", day(m.meta.date, true), m.score[0], m.score[1], if m.meta.game == "csgo" { "  CS:GO" } else { "" }), plain(14.0), DIM);
                line(&p, pos2(c.right() + 14.0, cy), b.left() - c.right() - 28.0, &m.meta.name, plain(12.0), DIM, Align2::LEFT_CENTER);
                for (j, &k) in rows[i].iter().enumerate() {
                    let row = Rect::from_min_size(pos2(r.left(), r.bottom() + j as f32 * ROW), vec2(w, ROW));
                    let x = ui.interact(row, ui.scope_id().with(("moment", &m.meta.id, k)), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
                    if x.hovered() { p.rect_filled(row, 4, Color32::from_rgb(0x18, 0x20, 0x1d)); }
                    let q: &Moment = &m.moments[k]; let cy = row.center().y;
                    line(&p, pos2(row.left() + 8.0, cy), 70.0, &trf!("Round {}", "{}라운드", q.r), plain(14.0), DIM, Align2::LEFT_CENTER); line(&p, pos2(row.left() + 90.0, cy), 190.0, &q.title, bold(14.0), TEXT, Align2::LEFT_CENTER);
                    line(&p, pos2(row.left() + 292.0, cy), 170.0, &q.name, plain(14.0), TEXT, Align2::LEFT_CENTER); line(&p, pos2(row.left() + 474.0, cy), w - 482.0, &described(s, q), plain(14.0), DIM, Align2::LEFT_CENTER);
                    if x.clicked() { acts.push(Act::Roll(vec![m.clone()], 0, k)); }
                    if x.secondary_clicked() { acts.push(Act::Studio(Do::Take(m.clone(), Some(k)))); }
                }
                if rows[i].len() < m.moments.len() {
                    let row = Rect::from_min_size(pos2(r.left(), r.bottom() + rows[i].len() as f32 * ROW), vec2(w, ROW));
                    let x = ui.interact(row, ui.scope_id().with(("fold", &m.meta.id)), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
                    p.text(row.left_center() + vec2(8.0, 0.0), Align2::LEFT_CENTER, trf!("Show {} more", "나머지 {}장면 펼치기", m.moments.len() - rows[i].len()), plain(14.0), if x.hovered() { TEXT } else { DIM });
                    if x.clicked() { unfold = Some(m.meta.id.clone()); }
                }
                p.line_segment([base + vec2(0.0, y + h), base + vec2(w, y + h)], Stroke::new(1.0, Color32::from_rgb(0x1f, 0x28, 0x24)));
            }
            y += h;
        }
    });
    for t in toggles { if !s.picked.remove(&t) { s.picked.insert(t); } }
    s.unfolded.extend(unfold);
}

/// What a moment was, and where: with the places of the victims when those are asked for.
fn described(s: &Shelf, q: &Moment) -> String {
    let l = if s.query.theirs { &q.theirs } else { &q.at };
    let mut z: Vec<String> = l.iter().take(3).map(|z| s.place(z)).collect(); if l.len() > 3 { z.push(trf!("{} more", "외 {}곳", l.len() - 3)); }
    [z.join(", "), q.detail.clone()].into_iter().filter(|t| !t.is_empty()).collect::<Vec<_>>().join("  ·  ")
}

/// A page with a few words and how far it is: while something loads, or when it did not work.
pub struct Wait<'a> { pub which: &'a str, pub text: &'a str, pub note: &'a str, pub share: Option<f32>, pub skip: bool, pub out: bool }
pub fn wait(ui: &mut Ui, w: &Wait, acts: &mut Vec<Act>) {
    let (r, p) = (ui.max_rect(), ui.painter().clone());
    p.rect_filled(r, 0, INK);
    let mut y = r.center().y - 40.0;
    if !w.which.is_empty() { p.text(pos2(r.center().x, y - 26.0), Align2::CENTER_CENTER, w.which, plain(14.0), T); }
    line(&p, pos2(r.center().x, y), r.width() - 60.0, w.text, plain(14.0), TEXT, Align2::CENTER_CENTER);
    y += 28.0;
    if let Some(s) = w.share { let b = Rect::from_center_size(pos2(r.center().x, y), vec2(300.0, 3.0)); p.rect_filled(b, 0, Color32::from_rgb(0x37, 0x44, 0x3d)); p.rect_filled(Rect::from_min_size(b.min, vec2(300.0 * s.clamp(0.0, 1.0), 3.0)), 0, TEXT); }
    line(&p, pos2(r.center().x, y + 22.0), r.width() - 60.0, w.note, plain(12.0), DIM, Align2::CENTER_CENTER);
    let mut x = r.center().x - if w.skip { 122.0 } else { 45.0 };
    for (on, text, wide, act) in [(w.skip, tr!("Skip this demo", "이 데모 건너뛰기"), 150.0, Act::Skip), (w.out, tr!("To the list", "목록으로"), 86.0, Act::Back)] { if on { if button(ui, Rect::from_min_size(pos2(x, y + 48.0), vec2(wide, 30.0)), text, text, false).clicked() { acts.push(act); } x += wide + 8.0; } }
}

// ---- while watching ------------------------------------------------------------------------

fn short(name: &str) -> &str { match name { "Smoke Grenade" => tr!("Smoke", "연막"), "Flashbang" => tr!("Flash", "섬광"), "HE Grenade" => tr!("HE grenade", "수류탄"), "Molotov" => tr!("Molotov", "화염병"), "Incendiary Grenade" => tr!("Incendiary", "소이탄"), "Decoy Grenade" => tr!("Decoy", "유인탄"), n => n } }
pub fn why(w: i32) -> &'static str { match w { 1 => tr!("Bomb exploded", "폭탄 폭발"), 7 => tr!("Bomb defused", "폭탄 해체"), 8 => tr!("Counter-Terrorists won by elimination", "대테러리스트 섬멸승"), 9 => tr!("Terrorists won by elimination", "테러리스트 섬멸승"), 12 => tr!("Time ran out", "시간 종료"), _ => tr!("Round over", "라운드 종료") } }

/// Everybody who takes part, terrorists first.
pub fn players(d: &Demo, tick: f64) -> Vec<(usize, State)> { let mut l: Vec<_> = (0..d.players.len()).filter_map(|i| Some((i, d.sample(tick, i).filter(|o| o.team > 1)?))).collect(); l.sort_by_key(|p| p.1.team); l }
/// From the first round to the end: what the timeline shows.
pub fn span(d: &Demo) -> [f64; 2] { let a = d.rounds.first().map_or(d.first, |r| r.k); [a, d.last.max(a + 1.0)] }

/// The upper right corner, where the opponent's view goes, in points.
pub fn pip(full: Rect) -> Rect { let w = (full.width() * 0.26).min(400.0); Rect::from_min_size(pos2(full.right() - 14.0 - w, full.top() + 14.0), vec2(w, w * 9.0 / 16.0)) }

pub struct Extras<'a> { pub camera: Camera, pub seen: &'a [crate::actors::Seen], pub rival: Option<usize>, /// What the player aims at, while the camera sits in their head.
    pub aim: Option<glam::Vec3>, pub stats: String, pub xray: bool, pub skin: &'a dyn Fn(i32) -> String, pub shop: Option<crate::wardrobe::Shop<'a>> }

/// The crosshair of the player in view.
pub fn crosshair(p: &Painter, full: Rect, d: &Demo, slot: usize, tick: f64, o: &State) {
    // Sniper rifles have none of their own.
    let g = d.eq(o.weapon); if g == 306 || (309..=311).contains(&g) || o.has(flag::SCOPED) { return; }
    let c = d.crosses.get(slot).copied().flatten().unwrap_or_default();
    // Styles that move open up with speed, in the air and with every shot.
    let speed = d.sample(tick - 4.0, slot).map_or(0.0, |b| (o.x - b.x).hypot(o.y - b.y) * d.rate as f32 / 4.0); let fall = d.sample(tick - 4.0, slot).map_or(0.0, |b| (o.z - b.z).abs() * d.rate as f32 / 4.0);
    let shots: f32 = d.fire[..after(&d.fire, tick)].iter().rev().take_while(|f| tick - f.k < d.rate * 0.6).filter(|f| f.p == slot).map(|f| 1.0 - ((tick - f.k) / d.rate / 0.6) as f32).sum();
    let spread = (((speed - 70.0) / 150.0).clamp(0.0, 1.0) * if c.style == 5 { 0.0 } else { 26.0 } + if fall > 90.0 && c.style != 5 { 40.0 } else { 0.0 } + shots * 7.0) * c.high / 1080.0;
    c.draw(p, full, spread);
}

pub fn hud(ui: &mut Ui, w: &mut Watch, e: &Extras, acts: &mut Vec<Act>) {
    let (full, p, d, tick, rate) = (ui.max_rect(), ui.painter().clone(), w.demo.clone(), w.tick, w.demo.rate);
    // The picture itself can be dragged to look around; whatever is drawn later lies over it.
    let view = ui.interact(full, ui.scope_id().with("view"), Sense::click_and_drag());
    if view.dragged() { let m = view.drag_delta(); let free = w.cam == Cam::Free; let k = if free { 0.15 } else { 0.3 }; let (yaw, pitch) = if free { (&mut w.free.yaw, &mut w.free.pitch) } else { (&mut w.orbit.yaw, &mut w.orbit.pitch) }; *yaw -= m.x * k; *pitch = (*pitch + m.y * k).clamp(-85.0, 85.0); w.dirty = true; }
    if view.hovered() { let s = ui.input(|i| i.events.iter().map(|e| if let egui::Event::MouseWheel { delta, .. } = e { delta.y } else { 0.0 }).sum::<f32>()); if s != 0.0 { w.orbit.dist = (w.orbit.dist * if s < 0.0 { 1.12 } else { 0.89 }).clamp(1.2, 12.0); w.dirty = true; } }

    let now = players(&d, tick);
    w.order = now.iter().map(|p| p.0).collect();
    let me = now.iter().find(|p| p.0 == w.focus).map(|p| p.1);
    let eyes = me.filter(|o| w.cam == Cam::Eyes && o.alive);
    if let Some(o) = eyes { crosshair(&p, full, &d, w.focus, tick, &o); }
    if w.press { if let Some(o) = me.filter(|o| o.alive) { pressed(&p, full, &d, w.focus, tick, &o, 262.0, 1.0); } }
    go_to(ui, full, w, &d, acts);
    // From within the head, what a player aims at does not lie in the middle.
    if let (Cam::Head, Some(o), Some(a)) = (w.cam, me.filter(|o| o.alive), e.aim) { let q = e.camera.projection() * e.camera.view() * a.extend(1.0); if q.w > 0.0 { crosshair(&p, full.translate(vec2(q.x / q.w * full.width() * 0.5, -q.y / q.w * full.height() * 0.5)), &d, w.focus, tick, &o); } }
    if !matches!(w.cam, Cam::Eyes | Cam::Head | Cam::Body) {
        let m = e.camera.projection() * e.camera.view();
        for s in e.seen.iter().filter(|s| !s.dead) {
            let q = m * s.at.extend(1.0);
            if q.w <= 0.0 || q.x.abs() > q.w || q.y.abs() > q.w { continue; }
            let at = pos2(full.left() + (q.x / q.w + 1.0) / 2.0 * full.width(), full.top() + (1.0 - q.y / q.w) / 2.0 * full.height());
            let name = d.players.get(s.slot).map_or("", |p| p.name.as_str());
            p.text(at + vec2(1.0, 1.0), Align2::CENTER_BOTTOM, name, plain(12.0), Color32::from_black_alpha(220)); p.text(at, Align2::CENTER_BOTTOM, name, plain(12.0), if s.team == 2 { Color32::from_rgb(0xf2, 0xc2, 0x73) } else { Color32::from_rgb(0xa9, 0xcd, 0xf0) });
        }
    }
    if w.bare { frame_of_rival(&p, full, &d, tick, e); return; }

    score(&p, full, &d, tick);
    radar(&p, full, w, &d, tick, &now, me);
    if w.cam == Cam::Body { recording(&p, full, &d, w.focus, tick); }
    frame_of_rival(&p, full, &d, tick, e);
    feed(&p, full, &d, w.focus, tick, &now, e.rival.map(|_| pip(full).bottom()), 1.0);

    rosters(ui, full, w, &d, tick, &now, acts);
    if let Some(o) = me.filter(|o| o.alive && w.cam != Cam::Free) {
        let gun = d.weapons.get(o.weapon).filter(|x| x.eq != 0);
        let kit = d.item_at(w.focus, tick).map_or(0, |i| i.kit);
        let parts = [(d.players[w.focus].name.clone(), bold(16.0), TEXT), (o.hp.to_string(), bold(22.0), TEXT), (trf!("Armour {}{}", "방탄 {}{}", o.armor, if o.has(flag::HELMET) { tr!(" + helmet", " + 헬멧") } else { "" }), plain(14.0), DIM),
            (gun.map_or(String::new(), |g| { let s = if kit != 0 { (e.skin)(kit) } else { String::new() }; format!("{}{}{}", g.name, if s.is_empty() { s } else { format!(" | {s}") }, if g.eq < 400 { format!("  {} / {}", o.ammo, o.reserve) } else { String::new() }) }), plain(14.0), DIM)];
        let g: Vec<_> = parts.into_iter().filter(|x| !x.0.is_empty()).map(|(t, f, c)| (p.layout_no_wrap(t, f, c), c)).collect();
        let wide = g.iter().map(|g| g.0.size().x).sum::<f32>() + 20.0 * (g.len() - 1) as f32 + 36.0;
        let r = Rect::from_center_size(pos2(full.center().x, full.bottom() - 128.0), vec2(wide, 44.0));
        p.rect_filled(r, 6, PANEL);
        let mut x = r.left() + 18.0;
        for (g, c) in g { let s = g.size(); p.galley(pos2(x, r.center().y - s.y / 2.0), g, c); x += s.x + 20.0; }
    }
    reel(ui, full, w, acts);
    deck(ui, full, w, e, &d, tick, rate, acts);
}

fn score(p: &Painter, full: Rect, d: &Demo, tick: f64) {
    let s = { let l = d.events("score"); l[..after(l, tick)].last() };
    let n = |i: usize| s.and_then(|s| s.s.get(i)?.as_i64()).unwrap_or(0);
    let name = |i: usize, other: &str| s.and_then(|s| s.names.get(i)).filter(|n| !n.is_empty()).cloned().unwrap_or_else(|| other.into());
    let (mut time, mut what, mut bomb) = ("--:--".to_string(), String::new(), false);
    if let Some(r) = d.round_at(tick) {
        let (planted, over, live) = (r.planted.filter(|p| *p <= tick), r.end.is_some_and(|e| e <= tick), r.live.filter(|l| *l <= tick));
        time = if over { "0:00".into() } else if let Some(p) = planted { clock(40.0 - (tick - p) / d.rate) } else if let Some(l) = live { clock(r.limit - (tick - l) / d.rate) } else { r.live.map_or(time, |l| clock((l - tick) / d.rate)) };
        what = if over { why(r.why).into() } else if planted.is_some() { trf!("Bomb at {}", "{} 지점 폭탄", r.site) } else if r.live.is_some_and(|l| tick < l) { tr!("Freeze time", "준비 시간").into() } else { trf!("Round {}", "{}라운드", r.n) };
        bomb = planted.is_some() && !over;
    }
    let mid = Rect::from_center_size(pos2(full.center().x, full.top() + 26.0), vec2(124.0, 52.0));
    p.rect_filled(mid.expand2(vec2(150.0, 0.0)), CornerRadius { nw: 0, ne: 0, sw: 6, se: 6 }, PANEL);
    p.text(mid.center_top() + vec2(0.0, 4.0), Align2::CENTER_TOP, time, bold(20.0), if bomb { HIT } else { TEXT }); p.text(mid.center_bottom() - vec2(0.0, 5.0), Align2::CENTER_BOTTOM, what, plain(12.0), DIM);
    let a = p.text(mid.left_center() - vec2(12.0, 0.0), Align2::RIGHT_CENTER, n(0), bold(24.0), T); let b = p.text(mid.right_center() + vec2(12.0, 0.0), Align2::LEFT_CENTER, n(1), bold(24.0), CT);
    line(p, pos2(a.left() - 14.0, mid.center().y), 96.0, &name(0, tr!("T", "테러리스트")), plain(14.0), DIM, Align2::RIGHT_CENTER); line(p, pos2(b.right() + 14.0, mid.center().y), 96.0, &name(1, tr!("CT", "대테러리스트")), plain(14.0), DIM, Align2::LEFT_CENTER);
}

/// What a camera on somebody's chest writes into its picture: that it records, whose it is, and its clock.
fn recording(p: &Painter, full: Rect, d: &Demo, slot: usize, tick: f64) {
    let t = ((tick - d.first) / d.rate).max(0.0); let (x, mut y) = (full.left() + 18.0, full.top() + 304.0); let font = plain(13.0); let say = |y: f32, x: f32, s: &str| { p.text(pos2(x + 1.0, y + 1.0), Align2::LEFT_CENTER, s, font.clone(), Color32::from_black_alpha(200)); p.text(pos2(x, y), Align2::LEFT_CENTER, s, font.clone(), Color32::from_gray(235)); };
    if t.fract() < 0.6 { p.circle_filled(pos2(x + 5.0, y), 5.0, Color32::from_rgb(0xe5, 0x2f, 0x2a)); } say(y, x + 16.0, &format!("REC  BODYCAM {:02}", slot + 1)); y += 18.0;
    say(y, x, &format!("{:02}:{:02}:{:05.2}", t as u32 / 3600, t as u32 / 60 % 60, t % 60.0)); y += 18.0; say(y, x, d.players.get(slot).map_or("", |p| p.name.as_str()));
}

fn radar(p: &Painter, full: Rect, w: &Watch, d: &Demo, tick: f64, now: &[(usize, State)], me: Option<State>) {
    let Some(m) = &w.radar else { return };
    const S: f32 = 220.0;
    let r = Rect::from_min_size(full.min + vec2(14.0, 14.0), vec2(S, S)); let p = p.with_clip_rect(r);
    p.rect_filled(r, 6, PANEL);
    let picture = m.lower.as_ref().filter(|_| m.split.is_some_and(|s| me.is_some_and(|o| o.z < s))).unwrap_or(&m.upper);
    p.image(picture.id(), r, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
    let at = |x: f32, y: f32| r.min + vec2((x - m.x) / m.scale / 1024.0 * S, (m.y - y) / m.scale / 1024.0 * S);
    let l = d.events("smoke");
    for e in l[..after(l, tick)].iter().rev().take_while(|e| tick - e.k < 19.0 * d.rate) { p.circle_filled(at(e.pos[0], e.pos[1]), 144.0 / m.scale / 1024.0 * S, Color32::from_rgba_unmultiplied(0xd5, 0xdb, 0xdc, 0x88)); }
    for f in &d.blazes { if let Some(b) = f.list.iter().rev().find(|x| x.0 <= tick).filter(|_| (f.end <= 0.0 || f.end > tick) && tick - f.list.last().unwrap().0 < d.rate * 2.0) { for q in &b.1 { p.circle_filled(at(q[0], q[1]), 2.5, Color32::from_rgba_unmultiplied(0xe8, 0x79, 0x2f, 0xaa)); } } }
    let b = d.events("bomb");
    if let Some(b) = b[..after(b, tick)].last().filter(|b| b.pos[0] != 0.0) { p.rect_filled(Rect::from_center_size(at(b.pos[0], b.pos[1]), vec2(6.0, 4.0)), 0, HIT); }
    for (slot, o) in now.iter().filter(|x| x.1.alive) {
        let (c, turn, on) = (at(o.x, o.y), -o.yaw.to_radians(), *slot == w.focus);
        let mut l = vec![c + vec2(turn.cos(), turn.sin()) * 8.0];
        for i in 0..=14 { let a = turn + 0.6 + i as f32 / 14.0 * (std::f32::consts::TAU - 1.2); l.push(c + vec2(a.cos(), a.sin()) * 4.5); }
        p.add(Shape::convex_polygon(l, side(o.team), Stroke::new(if on { 1.5 } else { 0.8 }, if on { Color32::WHITE } else { Color32::from_black_alpha(153) })));
        if o.also(extra::BOMB) { p.rect_filled(Rect::from_center_size(c, vec2(3.0, 3.0)), 0, HIT); }
    }
}

fn frame_of_rival(p: &Painter, full: Rect, d: &Demo, tick: f64, e: &Extras) { if let Some(s) = e.rival { frame_of(p, pip(full), d, tick, s, 1.0); } }
/// What is drawn around the small picture of a player's view: a line, their name and what they hold.
pub fn frame_of(p: &Painter, r: Rect, d: &Demo, tick: f64, slot: usize, k: f32) {
    let Some(o) = d.sample(tick, slot) else { return };
    p.rect_stroke(r, 0, Stroke::new(2.0 * k, Color32::from_rgba_unmultiplied(0x0a, 0x0d, 0x0c, 0xcc)), StrokeKind::Outside);
    let foot = Rect::from_min_max(pos2(r.left(), r.bottom() - 34.0 * k), r.max);
    let mut m = egui::Mesh::default();
    for (q, a) in [(foot.left_top(), 0), (foot.right_top(), 0), (foot.right_bottom(), 0xd0), (foot.left_bottom(), 0xd0)] { m.colored_vertex(q, Color32::from_rgba_unmultiplied(0x0a, 0x0d, 0x0c, a)); }
    m.add_triangle(0, 1, 2); m.add_triangle(0, 2, 3); p.add(Shape::mesh(m));
    let n = line(p, pos2(r.left() + 10.0 * k, r.bottom() - 13.0 * k), r.width() * 0.5, &d.players[slot].name, bold(13.0 * k), if o.team == 2 { Color32::from_rgb(0xf2, 0xc2, 0x73) } else { Color32::from_rgb(0xa9, 0xcd, 0xf0) }, Align2::LEFT_CENTER);
    line(p, pos2(n.right() + 10.0 * k, r.bottom() - 13.0 * k), r.right() - n.right() - 20.0 * k, &if o.alive { format!("{} HP  {}", o.hp, d.weapons.get(o.weapon).map_or("", |w| &w.name)) } else { tr!("Died", "사망").into() }, plain(13.0 * k), Color32::from_rgb(0xd9, 0xd6, 0xc8), Align2::LEFT_CENTER);
}

/// The kills of the last seconds. `big` is the size of the words, for films that are larger than the window.
#[allow(clippy::too_many_arguments)]
pub fn feed(p: &Painter, full: Rect, d: &Demo, me: usize, tick: f64, now: &[(usize, State)], under: Option<f32>, big: f32) {
    let mut y = if let Some(y) = under { y + 10.0 * big } else { full.top() + 14.0 * big };
    let color = |s: i32| now.iter().find(|p| p.0 as i32 == s).map_or(DIM, |p| side(p.1.team));
    let name = |s: i32| d.players.get(s.max(0) as usize).map_or(String::new(), |p| p.name.clone());
    let mut l: Vec<_> = d.kills[..after(&d.kills, tick)].iter().rev().take_while(|k| tick - k.k < 7.0 * d.rate).take(6).collect(); l.reverse();
    for k in l {
        let mut job = egui::text::LayoutJob::default();
        let mut add = |t: String, c: Color32| job.append(&t, 0.0, egui::TextFormat::simple(plain(13.0 * big), c));
        if k.a >= 0 && k.a != k.v { add(name(k.a), color(k.a)); }
        if k.s >= 0 { add(" + ".into(), TEXT); add(name(k.s), color(k.s)); }
        let how: Vec<&str> = [(k.hs, tr!("headshot", "헤드샷")), (k.wall, tr!("wallbang", "관통")), (k.smoke, tr!("through smoke", "연막 너머")), (k.noscope, tr!("no-scope", "노스코프")), (k.blind, tr!("blind", "실명 중"))].iter().filter(|x| x.0).map(|x| x.1).collect();
        let gun = d.weapons.get(k.w).filter(|g| g.eq != 0).map_or(tr!("fell", "낙사"), |g| &g.name);
        add(format!("  {gun}{}  ", if how.is_empty() { String::new() } else { format!(" ({})", how.join(", ")) }), DIM);
        add(name(k.v), color(k.v));
        let g = p.fonts_mut(|f| f.layout_job(job)); let s = g.size();
        let r = Rect::from_min_size(pos2(full.right() - 14.0 * big - s.x - 20.0 * big, y), vec2(s.x + 20.0 * big, s.y + 8.0 * big));
        p.rect_filled(r, 4.0 * big, PANEL);
        if k.a == me as i32 || k.v == me as i32 { p.rect_filled(Rect::from_min_size(r.min, vec2(2.0 * big, r.height())), 0, TEXT); }
        p.galley(r.min + vec2(10.0, 4.0) * big, g, TEXT);
        y += r.height() + 4.0 * big;
    }
}

fn rosters(ui: &Ui, full: Rect, w: &mut Watch, d: &Demo, tick: f64, now: &[(usize, State)], acts: &mut Vec<Act>) {
    let (p, wide) = (ui.painter(), if full.width() < 900.0 { 170.0 } else { 238.0 });
    for team in [2u8, 3] {
        let l: Vec<_> = now.iter().enumerate().filter(|x| x.1.1.team == team).collect();
        let mut y = full.bottom() - 104.0 - l.len() as f32 * 51.0 + 3.0;
        for (i, (slot, o)) in l {
            let r = Rect::from_min_size(pos2(if team == 2 { full.left() + 14.0 } else { full.right() - 14.0 - wide }, y), vec2(wide, 48.0));
            y += 51.0;
            let x = ui.interact(r, ui.scope_id().with(("player", slot)), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
            let k = if o.alive { 1.0 } else { 0.45 }; let c = |c: Color32| c.gamma_multiply(k);
            p.rect_filled(r, 4, if x.hovered() { Color32::from_rgb(0x26, 0x31, 0x2c) } else { PANEL.gamma_multiply(k) });
            p.text(r.min + vec2(10.0, 7.0), Align2::LEFT_TOP, (i + 1) % 10, plain(12.0), c(DIM));
            if o.alive { p.text(pos2(r.right() - 10.0, r.top() + 5.0), Align2::RIGHT_TOP, o.hp, bold(14.0), TEXT); }
            line(p, r.min + vec2(34.0, 5.0), wide - 34.0 - 48.0, &d.players[*slot].name, plain(14.0), c(TEXT), Align2::LEFT_TOP);
            let bag: Vec<&crate::demo::Weapon> = d.carried(*slot, tick).iter().filter_map(|w| d.weapons.get(*w)).collect();
            let main = bag.iter().find(|w| w.eq > 100 && w.eq < 400).or_else(|| bag.iter().find(|w| w.eq < 400));
            let gear = if !o.alive { tr!("Died", "사망").into() } else { main.map(|w| w.name.as_str()).into_iter().chain(if o.also(extra::BOMB) { Some("C4") } else if o.also(extra::KIT) { Some(tr!("Defuse kit", "해체 키트")) } else { None }).chain(bag.iter().filter(|w| w.eq > 500).map(|w| short(&w.name))).collect::<Vec<_>>().join(" · ") };
            let m = p.text(pos2(r.right() - 10.0, r.bottom() - 7.0), Align2::RIGHT_BOTTOM, format!("${}", o.money), plain(12.0), c(DIM));
            line(p, r.left_bottom() + vec2(34.0, -7.0), m.left() - r.left() - 42.0, &gear, plain(12.0), c(DIM), Align2::LEFT_BOTTOM);
            if o.alive { p.rect_filled(Rect::from_min_size(r.left_bottom() - vec2(0.0, 2.0), vec2(wide * o.hp as f32 / 100.0, 2.0)), 0, side(team)); }
            if *slot == w.focus { p.rect_stroke(r, 4, Stroke::new(1.0, TEXT), StrokeKind::Inside); }
            if x.clicked() { acts.push(Act::Follow(*slot)); }
        }
    }
}

/// The bar with the moment being shown, and the list of all of them.
fn reel(ui: &mut Ui, full: Rect, w: &mut Watch, acts: &mut Vec<Act>) {
    let Some(r) = w.reel.as_mut() else { return };
    let p = ui.painter().clone();
    let m = r.moment().clone(); let many = r.tape.len() > 1;
    let (before, total) = (r.tape[..r.d].iter().map(|t| t.moments.len()).sum::<usize>(), r.tape.iter().map(|t| t.moments.len()).sum::<usize>());
    let bits = [(format!("{} / {total}", before + r.i + 1), plain(14.0), DIM), (m.title.clone(), bold(14.0), T), (format!("{} · {}", m.name, m.detail), plain(14.0), DIM), (if many { trf!("Demo {}/{}", "데모 {}/{}", r.d + 1, r.tape.len()) } else { String::new() }, plain(14.0), DIM)];
    let most = 620f32.min(full.width() * 0.5);
    let own: f32 = bits.iter().filter(|b| !b.0.is_empty()).map(|b| width(ui, &b.0, b.1.clone()) + 10.0).sum::<f32>() + 14.0;
    let wide = (own + 34.0 * 2.0 + 62.0).min(most);
    let bar = Rect::from_min_size(pos2(full.center().x - wide / 2.0, full.top() + 68.0), vec2(wide, 34.0));
    p.rect_filled(bar, 6, PANEL);
    let knob = |x: f32, w: f32, t: &str, f: f32, on: bool, c: Color32| { let q = Rect::from_min_size(pos2(x, bar.top()), vec2(w, 34.0)); let s = ui.interact(q, ui.scope_id().with(("reel", t)), if on { Sense::click() } else { Sense::hover() }); if on && s.hovered() { p.rect_filled(q, 6, Color32::from_rgb(0x2b, 0x39, 0x32)); } p.text(q.center(), Align2::CENTER_CENTER, t, plain(f), if on { c } else { c.gamma_multiply(0.3) }); s.clicked() };
    if knob(bar.left(), 34.0, "‹", 20.0, r.i > 0 || r.d > 0, TEXT) { acts.push(Act::Step(-1)); }
    if knob(bar.right() - 96.0, 34.0, "›", 20.0, r.i + 1 < r.tape[r.d].moments.len() || r.d + 1 < r.tape.len(), TEXT) { acts.push(Act::Step(1)); }
    if knob(bar.right() - 62.0, 62.0, tr!("End", "끝내기"), 12.0, true, DIM) { acts.push(Act::EndReel); }
    let mid = Rect::from_min_max(pos2(bar.left() + 34.0, bar.top()), pos2(bar.right() - 96.0, bar.bottom()));
    let x = ui.interact(mid, ui.scope_id().with("reel-now"), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
    if x.hovered() { p.rect_filled(mid, 0, Color32::from_rgb(0x2b, 0x39, 0x32)); }
    if x.clicked() { r.open = !r.open; r.show = true; }
    let end = if many { line(&p, mid.right_center() - vec2(8.0, 0.0), 120.0, &bits[3].0, bits[3].1.clone(), DIM, Align2::RIGHT_CENTER).left() - 10.0 } else { mid.right() - 8.0 };
    let mut at = mid.left() + 8.0;
    for b in &bits[..3] { let q = line(&p, pos2(at, bar.center().y), end - at, &b.0, b.1.clone(), b.2, Align2::LEFT_CENTER); at = q.right() + 10.0; }
    if r.open { reel_list(ui, full, bar, r, acts); }
}

fn reel_list(ui: &mut Ui, full: Rect, bar: Rect, r: &mut Reel, acts: &mut Vec<Act>) {
    enum Row { Demo(usize), Moment(usize, usize) }
    let many = r.tape.len() > 1;
    let mut rows = vec![];
    for (d, t) in r.tape.iter().enumerate() { if many { rows.push(Row::Demo(d)); } if !many || r.unfolded.contains(&d) { rows.extend((0..t.moments.len()).map(|i| Row::Moment(d, i))); } }
    let place = rows.iter().position(|x| matches!(x, Row::Moment(d, i) if *d == r.d && *i == r.i));
    let high = (rows.len() as f32 * 30.0 + 8.0).min(full.height() * 0.45);
    let area = Rect::from_min_size(bar.left_bottom() + vec2(0.0, 4.0), vec2(bar.width().max(460.0), high));
    ui.painter().rect_filled(area, 6, LIST);
    let mut inner = ui.new_child(egui::UiBuilder::new().max_rect(area.shrink(4.0)).id_salt("reel-list"));
    inner.spacing_mut().item_spacing.y = 0.0;
    let mut s = egui::ScrollArea::vertical().auto_shrink(false);
    if std::mem::take(&mut r.show) { if let Some(k) = place { s = s.vertical_scroll_offset((k as f32 * 30.0 - high / 2.0).max(0.0)); } }
    let (mut fold, mut to) = (None, None);
    s.show_rows(&mut inner, 30.0, rows.len(), |ui, range| for k in range {
        let (q, x) = ui.allocate_exact_size(vec2(ui.available_width(), 30.0), Sense::click());
        let (p, cy) = (ui.painter(), q.center().y);
        match rows[k] {
            Row::Demo(d) => { let t = &r.tape[d]; p.rect_filled(q, 0, if x.hovered() { OVER } else { PLATE }); line(p, pos2(q.left() + 9.0, cy), 40.0, &(d + 1).to_string(), plain(14.0), DIM, Align2::LEFT_CENTER); line(p, pos2(q.left() + 57.0, cy), 150.0, &t.meta.map, bold(14.0), if d == r.d { T } else { TEXT }, Align2::LEFT_CENTER); line(p, pos2(q.left() + 215.0, cy), q.width() - 224.0, &trf!("{}, {} moments", "{}, {}장면", day(t.meta.date, false), t.moments.len()), plain(14.0), DIM, Align2::LEFT_CENTER); if x.clicked() { fold = Some(d); } }
            Row::Moment(d, i) => { let m = &r.tape[d].moments[i]; if x.hovered() { p.rect_filled(q, 4, Color32::from_rgb(0x2b, 0x39, 0x32)); } if d == r.d && i == r.i { p.rect_filled(Rect::from_min_size(q.min, vec2(2.0, 30.0)), 0, T); } line(p, pos2(q.left() + 9.0, cy), 40.0, &format!("{}R", m.r), plain(14.0), DIM, Align2::LEFT_CENTER); line(p, pos2(q.left() + 57.0, cy), 150.0, &m.title, bold(14.0), TEXT, Align2::LEFT_CENTER); line(p, pos2(q.left() + 215.0, cy), q.width() - 224.0, &format!("{} · {}", m.name, m.detail), plain(14.0), DIM, Align2::LEFT_CENTER); if x.clicked() { to = Some((d, i)); } }
        }
    });
    if let Some(d) = fold { if !r.unfolded.remove(&d) { r.unfolded.insert(d); } }
    if let Some((d, i)) = to { r.open = false; acts.push(Act::Jump(d, i)); }
}

/// The keys a player holds, worked out from how they move against where they look, and how fast they are.
/// `foot`: how far above the lower edge, `k`: how large.
pub fn pressed(p: &Painter, full: Rect, d: &Demo, slot: usize, tick: f64, o: &State, foot: f32, k: f32) {
    let v = |k: f64| d.velocity(slot, k); let now = v(tick); let flat = glam::vec2(now.z, now.x) / crate::world::UNIT; let speed = flat.length(); let more = { let a = v(tick + 3.0); let b = v(tick - 3.0); glam::vec2(a.z - b.z, a.x - b.x) / crate::world::UNIT / (6.0 / d.rate as f32) };
    // What is wished for is seen in what the speed does, and at full speed in the speed itself.
    let (s, c) = o.yaw.to_radians().sin_cos(); let (ahead, right) = (glam::vec2(c, s), glam::vec2(s, -c)); let wish = more * 0.10 + if more.length() > 500.0 { glam::Vec2::ZERO } else { flat * 0.35 }; let on = |a: glam::Vec2| wish.dot(a) > 26.0; let air = o.has(flag::AIRBORNE); let fire = d.last_shot(slot, tick).is_some_and(|x| tick - x.k < d.rate * 0.12);
    let z = 30.0 * k; let g = 4.0 * k; let mid = pos2(full.center().x, full.bottom() - foot); let key = |c: Pos2, w: f32, t: &str, on: bool| { let r = Rect::from_center_size(c, vec2(w, z)); p.rect_filled(r, 4.0 * k, if on { Color32::from_rgba_unmultiplied(0xf1, 0xec, 0xdc, 230) } else { Color32::from_black_alpha(120) }); p.text(r.center(), Align2::CENTER_CENTER, t, bold(if w > 40.0 * k { 11.0 * k } else { 14.0 * k }), if on { INK } else { DIM }); };
    key(mid, z, "W", on(ahead)); for (i, (t, a)) in [("A", -right), ("S", -ahead), ("D", right)].into_iter().enumerate() { key(mid + vec2((i as f32 - 1.0) * (z + g), z + g), z, t, on(a)); } key(mid + vec2(-(z + g) * 2.0 - 10.0 * k, z + g), 48.0 * k, tr!("Crouch", "앉기"), o.duck > 0.4); key(mid + vec2(0.0, (z + g) * 2.0), 3.0 * z + 2.0 * g, tr!("Jump", "점프"), air && now.y > 0.4); key(mid + vec2((z + g) * 2.0 + 10.0 * k, z + g), 48.0 * k, tr!("Fire", "사격"), fire);
    let t = format!("{speed:.0}"); p.text(mid + vec2(k, -z - k), Align2::CENTER_CENTER, &t, bold(20.0 * k), Color32::from_black_alpha(200)); p.text(mid + vec2(0.0, -z - 2.0 * k), Align2::CENTER_CENTER, &t, bold(20.0 * k), TEXT);
}
/// A small field for going to a round, a time or a tick.
fn go_to(ui: &mut Ui, full: Rect, w: &mut Watch, d: &Demo, acts: &mut Vec<Act>) {
    let Some(mut t) = w.goto.take() else { return }; let r = Rect::from_center_size(pos2(full.center().x, full.center().y + 90.0), vec2(330.0, 74.0)); ui.painter().rect_filled(r, 6, INK); ui.painter().rect_stroke(r, 6, Stroke::new(1.0, RULE), StrokeKind::Inside); let mut u = ui.new_child(egui::UiBuilder::new().max_rect(r.shrink(10.0)).id_salt("goto")); let f = u.add(egui::TextEdit::singleline(&mut t).hint_text(tr!("12 or 12 1:05 or a tick", "12 또는 12 1:05 또는 틱")).desired_width(300.0).margin(vec2(8.0, 6.0))); u.colored_label(DIM, tr!("A round, a round and the time into it, or a tick (from 1000)", "라운드, 라운드와 지난 시간, 또는 틱(1000부터)")); f.request_focus();
    if ui.input(|i| i.key_pressed(Key::Escape)) { return; } if ui.input(|i| i.key_pressed(Key::Enter)) && !t.is_empty() { if let Some(k) = moment(d, &t) { acts.push(Act::Seek(k)); } return; } w.goto = Some(t);
}
/// What somebody means by a few numbers.
pub fn moment(d: &Demo, t: &str) -> Option<f64> {
    let time = |t: &str| -> Option<f64> { let (m, s) = t.split_once(':')?; Some(m.trim().parse::<f64>().ok()? * 60.0 + s.trim().parse::<f64>().ok()?) }; let l: Vec<&str> = t.split_whitespace().collect();
    match l[..] { [a] if a.contains(':') => Some(d.first + time(a)? * d.rate), [a] => { let n: f64 = a.trim_end_matches(['R', 'r']).parse().ok()?; if n >= 1000.0 { Some(n) } else { let r = d.rounds.get((n as usize).checked_sub(1)?)?; Some(r.live.map_or(r.k, |l| l - d.rate * 2.0)) } } [a, b] => { let n: usize = a.trim_end_matches(['R', 'r']).parse().ok()?; let r = d.rounds.get(n.checked_sub(1)?)?; Some(r.live.unwrap_or(r.k) + time(b)? * d.rate) } _ => None }
}

/// Timeline and buttons at the lower edge.
#[allow(clippy::too_many_arguments)]
fn deck(ui: &mut Ui, full: Rect, w: &mut Watch, e: &Extras, d: &Demo, tick: f64, rate: f64, acts: &mut Vec<Act>) {
    let r = Rect::from_min_max(pos2(full.left(), full.bottom() - 90.0), full.max);
    let p = ui.painter().clone();
    ui.interact(r, ui.scope_id().with("deck"), Sense::click()); // so that dragging here does not turn the camera
    p.rect_filled(r, 0, PANEL);
    let (l, [a, b]) = (Rect::from_min_size(r.min + vec2(16.0, 10.0), vec2(r.width() - 32.0, 30.0)), span(d));
    let at = |k: f64| l.left() + ((k - a) / (b - a)) as f32 * l.width();
    let cur = d.round_at(tick).map_or(0, |r| r.n);
    for (i, x) in d.rounds.iter().enumerate() {
        let q = Rect::from_min_max(pos2(at(x.k), l.top() + 8.0), pos2(d.rounds.get(i + 1).map_or(l.right(), |n| at(n.k)) - 2.0, l.bottom() - 8.0));
        let c = match x.win { 2 => Color32::from_rgb(0x7a, 0x5c, 0x28), 3 => Color32::from_rgb(0x3a, 0x60, 0x7f), _ => Color32::from_rgb(0x37, 0x44, 0x3d) };
        let c = if x.n == cur { Color32::from_rgb((c.r() as f32 * 1.35) as u8, (c.g() as f32 * 1.35) as u8, (c.b() as f32 * 1.35) as u8) } else { c };
        p.rect_filled(q, 0, c); p.with_clip_rect(q).text(q.left_center() + vec2(4.0, 0.0), Align2::LEFT_CENTER, x.n, plain(11.0), TEXT);
        if x.n == cur { for k in d.kills.iter().filter(|k| k.k >= x.k && d.rounds.get(i + 1).is_none_or(|n| k.k < n.k)) { p.rect_filled(Rect::from_min_size(pos2(at(k.k), l.top() + 3.0), vec2(2.0, 4.0)), 0, HIT); } }
    }
    if let Some(r) = &w.reel { for (i, m) in r.tape[r.d].moments.iter().enumerate() { p.circle_filled(pos2(at(m.k), l.bottom() - 4.0), 3.0, if i == r.i { Color32::WHITE } else { T.gamma_multiply(0.75) }); } }
    if let (Some(a), b) = w.again { let q = Rect::from_min_max(pos2(at(a), l.top() + 1.0), pos2(at(b.unwrap_or(a)) + 2.0, l.top() + 5.0)); p.rect_filled(q, 0, T); p.text(q.left_top() - vec2(0.0, 1.0), Align2::CENTER_BOTTOM, "A", bold(10.0), T); if b.is_some() { p.text(q.right_top() - vec2(0.0, 1.0), Align2::CENTER_BOTTOM, "B", bold(10.0), T); } }
    p.rect_filled(Rect::from_min_size(pos2(at(tick) - 1.0, l.top() + 2.0), vec2(2.0, l.height() - 4.0)), 0, TEXT);
    let x = ui.interact(l, ui.scope_id().with("line"), Sense::click_and_drag()).on_hover_cursor(CursorIcon::PointingHand);
    if let Some(m) = x.hover_pos().or(x.interact_pointer_pos()) {
        let t = (a + ((m.x - l.left()) / l.width()) as f64 * (b - a)).clamp(d.first, d.last);
        if x.is_pointer_button_down_on() && ui.input(|i| i.pointer.primary_down()) && (x.dragged() || ui.input(|i| i.pointer.any_pressed())) { acts.push(Act::Seek(t)); }
        if let Some(q) = d.round_at(t) { let s = trf!("Round {} {}", "{}라운드 {}", q.n, clock((t - q.live.unwrap_or(q.k)) / rate)); let g = p.layout_no_wrap(s, plain(12.0), TEXT); let c = Rect::from_center_size(pos2(m.x, l.top() - 14.0), g.size() + vec2(16.0, 6.0)); p.rect_filled(c, 4, INK); p.galley(c.min + vec2(8.0, 3.0), g, TEXT); }
    }
    // Everything stands closer together where the window is narrow.
    let y = r.bottom() - 42.0; let mut at = r.left() + 16.0; let near = ((full.width() - 1510.0 - if w.cam == Cam::Body { 74.0 } else { 0.0 }) / 200.0).clamp(0.12, 1.0);
    let mut place = |w: f32, gap: f32| { let q = Rect::from_min_size(pos2(at, y), vec2(w, 30.0)); at += w + gap * near; q };
    if button(ui, place(room(ui, tr!("Back", "목록"), 56.0), 8.0), "back", tr!("Back", "목록"), false).on_hover_text(tr!("To the list (Esc)", "목록으로 (Esc)")).clicked() { acts.push(Act::Back); }
    if button(ui, place(room(ui, tr!("Prev", "이전"), 56.0), 8.0), "prev", tr!("Prev", "이전"), false).on_hover_text(tr!("Previous round (P)", "이전 라운드 (P)")).clicked() { acts.push(Act::Round(-1)); }
    if button(ui, place(if crate::lang::korean() { 84.0 } else { 58.0 }, 8.0), "play", if w.playing { tr!("Pause", "일시정지") } else { tr!("Play", "재생") }, false).on_hover_text(tr!("Play/pause (Space)", "재생/일시정지 (Space)")).clicked() { acts.push(Act::Toggle); }
    if button(ui, place(room(ui, tr!("Next", "다음"), 56.0), 14.0), "next", tr!("Next", "다음"), false).on_hover_text(tr!("Next round (N)", "다음 라운드 (N)")).clicked() { acts.push(Act::Round(1)); }
    let q = place(if crate::lang::korean() { 30.0 } else { width(ui, "Speed", plain(14.0)) }, 6.0); p.text(q.left_center(), Align2::LEFT_CENTER, tr!("Speed", "속도"), plain(14.0), DIM);
    let q = place(66.0, 20.0);
    let mut inner = ui.new_child(egui::UiBuilder::new().max_rect(q).id_salt("speed"));
    egui::ComboBox::from_id_salt("speed").width(66.0).selected_text(format!("{}", w.speed)).height(300.0).show_ui(&mut inner, |ui| for s in [0.1, 0.25, 0.5, 1.0, 2.0, 4.0, 8.0] { ui.selectable_value(&mut w.speed, s, format!("{s}")); });
    for (c, t, h, z) in [(Cam::Eyes, tr!("1st", "1인칭"), tr!("First person (V, choose players with 1 to 0)", "1인칭 (V, 1~0으로 선수 선택)"), 64.0), (Cam::Head, tr!("Head", "머리"), tr!("Fixed to the player's head: the body and limbs are seen, and the picture moves with every step (B)", "선수의 머리에 붙은 시점: 몸과 팔다리가 그대로 보이고, 걸음과 동작에 따라 화면이 흔들립니다 (B)"), 50.0), (Cam::Body, tr!("Bodycam", "바디캠"), tr!("A wide camera worn on the player's chest: the body turns a little later than the aim (J)", "선수가 가슴에 단 광각 카메라: 몸이 조준보다 조금 늦게 따라옵니다 (J)"), 64.0), (Cam::Chase, tr!("3rd", "3인칭"), tr!("Third person (C)", "3인칭 (C)"), 64.0), (Cam::Free, tr!("Free", "자유"), tr!("Free camera (F)", "자유 시점 (F)"), 54.0)] { if button(ui, place(room(ui, t, z), if c == Cam::Free { 16.0 } else { -1.0 }), t, t, w.cam == c).on_hover_text(h).clicked() { acts.push(Act::Cam(c)); } }
    let aim = if crate::lang::korean() { format!("조준 {}", w.aims.name()) } else { match w.aims { crate::irons::Aim::Off => "Aim", crate::irons::Aim::Shots => "Aim: shots", _ => "Aim: always" }.into() };
    if w.cam == Cam::Body && button(ui, place(room(ui, &aim, 72.0), 16.0), "aims", &aim, w.aims != crate::irons::Aim::Off).on_hover_text(tr!("Bodycam aiming: raises the gun to the eye and looks over its sights. Every press switches between off, when shooting and always. The gun goes down while reloading or drawing. (Z)", "바디캠 조준: 총을 눈앞으로 올려 가늠자와 가늠쇠 너머로 봅니다. 누를 때마다 끄기, 쏠 때, 항상으로 바뀝니다. 장전하거나 총을 꺼낼 때는 내려갑니다. (Z)")).clicked() { w.aims = w.aims.next(); w.dirty = true; }
    let q = place(if crate::lang::korean() { 30.0 } else { width(ui, "Sound", plain(14.0)) }, 6.0); p.text(q.left_center(), Align2::LEFT_CENTER, tr!("Sound", "소리"), plain(14.0), DIM);
    let q = place(if crate::lang::korean() { 76.0 } else { 62.0 }, 14.0); let mut v = w.volume;
    let x = ui.interact(q, ui.scope_id().with("volume"), Sense::click_and_drag()).on_hover_cursor(CursorIcon::PointingHand);
    if let Some(m) = x.interact_pointer_pos() { v = ((m.x - q.left() - 6.0) / (q.width() - 12.0)).clamp(0.0, 1.0); }
    let mid = q.center().y; let (x0, x1) = (q.left() + 6.0, q.right() - 6.0); let k = x0 + (x1 - x0) * v;
    p.line_segment([pos2(x0, mid), pos2(x1, mid)], Stroke::new(3.0, Color32::from_rgb(0x37, 0x44, 0x3d))); p.line_segment([pos2(x0, mid), pos2(k, mid)], Stroke::new(3.0, TEXT)); p.circle_filled(pos2(k, mid), 6.0, TEXT);
    if v != w.volume { w.volume = v; acts.push(Act::Volume(v)); }
    if button(ui, place(room(ui, tr!("Lean", "기울기"), 62.0), 8.0), "lean", tr!("Lean", "기울기"), w.lean).on_hover_text(tr!("Like in Half-Life the first-person picture leans with the speed to the side. When you stop it swings a little past and back. (L)", "하프라이프처럼 옆으로 움직이는 속도에 따라 1인칭 화면이 기울어집니다. 멈추면 살짝 넘어갔다 돌아옵니다. (L)")).clicked() { acts.push(Act::Lean(!w.lean)); }
    if button(ui, place(room(ui, tr!("Ray sound", "레이 사운드"), 86.0), 8.0), "rays", tr!("Ray sound", "레이 사운드"), w.rays).on_hover_text(tr!("Works out sound by ray tracing. Walls block it, it comes around corners, and every place echoes differently. (Y)", "소리를 레이트레이싱으로 계산합니다. 벽에 막히고, 모퉁이를 돌아 들리고, 장소마다 다르게 울립니다. (Y)")).clicked() { acts.push(Act::Rays(!w.rays)); }
    if button(ui, place(room(ui, tr!("Opponent", "상대 시점"), 86.0), 8.0), "rival", tr!("Opponent", "상대 시점"), w.rival).on_hover_text(tr!("Small view of the opponent (R)", "맞붙는 상대의 시점을 작게 보기 (R)")).clicked() { w.rival = !w.rival; w.dirty = true; }
    if button(ui, place(room(ui, tr!("X-ray", "투시"), 56.0), 8.0), "xray", tr!("X-ray", "투시"), e.xray).on_hover_text(tr!("See players behind walls (X)", "벽 너머 선수 보기 (X)")).clicked() { acts.push(Act::Xray); }
    let q = place(92.0, 8.0); let mut inner = ui.new_child(egui::UiBuilder::new().max_rect(q).id_salt("quality")); let was = w.quality; let mut now = was;
    egui::ComboBox::from_id_salt("quality").width(92.0).selected_text(QUALITIES[was as usize].1.now()).show_ui(&mut inner, |ui| for (v, t, h) in QUALITIES { ui.selectable_value(&mut now, v, t.now()).on_hover_text(h.now()); }).response.on_hover_text(tr!("Quality (G)", "화질 (G)")); if now != was { acts.push(Act::Quality(now)); }
    if button(ui, place(room(ui, tr!("Frag movie", "프랙무비"), 74.0), 8.0), "film", tr!("Frag movie", "프랙무비"), false).on_hover_text(tr!("Open the frag movie editor (M)", "프랙무비 편집 열기 (M)")).clicked() { acts.push(Act::Studio(Do::New)); }
    if button(ui, place(room(ui, tr!("Skins", "스킨"), 56.0), 8.0), "closet", tr!("Skins", "스킨"), w.closet.is_some()).on_hover_text(tr!("Change the skins, knife, gloves and agent of the player you are watching (K)", "보고 있는 선수의 스킨, 칼, 장갑, 에이전트 바꾸기 (K)")).clicked() { acts.push(Act::Closet); }
    if let Some(s) = e.shop.as_ref().filter(|_| w.closet.is_some()) { crate::wardrobe::page(ui, full, r.top(), w, s, false, acts); }
    let q = place(room(ui, tr!("Weather", "날씨"), 56.0), 8.0); let b = button(ui, q, "sky", tr!("Weather", "날씨"), w.weather.on).on_hover_text(tr!("Change the weather (T)", "날씨 바꾸기 (T)")); if b.clicked() { w.sky = !w.sky; }
    if w.sky {
        let tall = 424.0; let area = egui::Area::new(Id::unique("sky")).order(egui::Order::Foreground).fixed_pos(pos2((q.left() - 120.0).min(full.right() - 420.0).max(8.0), (r.top() - tall - 8.0).max(8.0))).show(&ui.ctx().clone(), |ui| {
            egui::Frame::new().fill(LIST).stroke(Stroke::new(1.0, Color32::from_rgb(0x3a, 0x48, 0x41))).corner_radius(6).inner_margin(12).show(ui, |ui| { let mut v = w.weather; if sky(ui, &mut v, 372.0) { w.weather = v; acts.push(Act::Weather(v)); } });
        });
        if ui.input(|i| i.pointer.any_pressed()) && !area.response.contains_pointer() && !b.contains_pointer() { w.sky = false; }
    }
    if crate::play::shown() && button(ui, place(room(ui, tr!("Record", "촬영"), 56.0), 8.0), "play by hand", tr!("Record", "촬영"), false).on_hover_text(tr!("Record a scene: from this moment you become the player you are watching, move and shoot. The scene can go into a frag movie.", "직접 촬영: 이 순간부터 보고 있는 선수가 되어 직접 움직이고 쏩니다. 찍은 장면은 프랙무비에 넣을 수 있습니다.")).clicked() { acts.push(Act::Shot(crate::play::Cut::Start)); }
    let q = place(room(ui, tr!("Settings", "설정"), 56.0), 8.0); let b = button(ui, q, "kick", tr!("Settings", "설정"), w.kicks).on_hover_text(tr!("Recoil, muzzle rise, light flares, bodycam hands and aiming, kill marks (U)", "반동 크기, 총구 들림, 조명 빛 번짐, 바디캠의 손과 조준, 킬 표시 (U)")); if b.clicked() { w.kicks = !w.kicks; }
    if w.kicks {
        let area = egui::Area::new(Id::unique("kick")).order(egui::Order::Foreground).fixed_pos(pos2((q.right() - 330.0).min(full.right() - 376.0).max(8.0), r.top() - 8.0)).pivot(Align2::LEFT_BOTTOM).show(&ui.ctx().clone(), |ui| {
            egui::Frame::new().fill(LIST).stroke(Stroke::new(1.0, Color32::from_rgb(0x3a, 0x48, 0x41))).corner_radius(6).inner_margin(12).show(ui, |ui| egui::ScrollArea::vertical().id_salt("kick page").max_height((r.top() - full.top() - 48.0).max(120.0)).show(ui, |ui| { ui.set_width(340.0); let (mut k, mut p, mut t) = (w.kick, w.push, w.third); let up = w.flip; recoil(ui, &mut k, &mut p, &mut w.flip, &mut t, 340.0); if up != w.flip { w.dirty = true; } if k != w.kick || p != w.push || t != w.third { acts.push(Act::Kick(k, p, t)); } ui.add_space(8.0);
                let was = (w.arms, w.loose, w.aims, w.shake, w.star); stars(ui, &mut w.star, 340.0); ui.add_space(8.0); hands(ui, &mut w.arms, &mut w.loose, 340.0); ui.add_space(8.0);
                aims(ui, &mut w.aims, &mut w.shake, 340.0); if was != (w.arms, w.loose, w.aims, w.shake, w.star) { w.dirty = true; } ui.add_space(8.0); ui.horizontal(|ui| { ui.label(egui::RichText::new(tr!("Keys and speed", "누른 키와 속도")).font(bold(15.0))); if chip(ui, tr!("Show", "보기"), w.press) { w.press = true; } if chip(ui, tr!("Off", "끄기"), !w.press) { w.press = false; } }).response.on_hover_text(tr!("Demos do not record keys; they are worked out from the movement", "데모에는 키가 적혀 있지 않아 움직임에서 알아낸 것입니다")); ui.add_space(8.0); let (mut m, mut size, mut open) = (w.marks, w.mark_size, w.mark_open); marks(ui, &mut m, 340.0);
                mark_ways(ui, m, &mut size, &mut open, 340.0);
                if m != w.marks || size != w.mark_size || open != w.mark_open { acts.push(Act::Marks(m, size, open)); } }));
        });
        if ui.input(|i| i.pointer.any_pressed()) && !area.response.contains_pointer() && !b.contains_pointer() { w.kicks = false; }
    }
    let q = Rect::from_min_size(pos2(at, y), vec2(room(ui, tr!("DOF", "심도"), 56.0), 30.0)); let b = button(ui, q, "lens", tr!("DOF", "심도"), w.lens.on).on_hover_text(tr!("Blur what is out of focus (O)", "초점이 맞지 않는 곳을 흐리게 하기 (O)")); if b.clicked() { w.lenses = !w.lenses; }
    if w.lenses {
        let area = egui::Area::new(Id::unique("lens")).order(egui::Order::Foreground).fixed_pos(pos2((q.right() - 330.0).min(full.right() - 356.0).max(8.0), r.top() - 218.0)).show(&ui.ctx().clone(), |ui| {
            egui::Frame::new().fill(LIST).stroke(Stroke::new(1.0, Color32::from_rgb(0x3a, 0x48, 0x41))).corner_radius(6).inner_margin(12).show(ui, |ui| { ui.set_width(310.0); let mut l = w.lens; focus(ui, &mut l, w.shown, 310.0); if l != w.lens { acts.push(Act::Lens(l)); } });
        });
        if ui.input(|i| i.pointer.any_pressed()) && !area.response.contains_pointer() && !b.contains_pointer() { w.lenses = false; }
    }
    p.text(pos2(r.right() - 16.0, r.top() + 9.0), Align2::RIGHT_CENTER, &e.stats, plain(11.0), DIM);
}

/// A few words over the picture that go away by themselves.
pub fn note(ui: &Ui, text: &str) {
    let r = ui.max_rect(); let g = ui.painter().layout_no_wrap(text.into(), plain(14.0), TEXT);
    let q = Rect::from_center_size(pos2(r.center().x, r.bottom() - 190.0), g.size() + vec2(28.0, 14.0));
    ui.painter().rect_filled(q, 6, PANEL); ui.painter().galley(q.min + vec2(14.0, 7.0), g, TEXT);
}
pub fn drop_here(ui: &Ui) { let r = ui.max_rect(); ui.painter().rect_filled(r, 0, Color32::from_rgba_unmultiplied(0x11, 0x16, 0x14, 0xd9)); ui.painter().text(r.center(), Align2::CENTER_CENTER, tr!("Drop it here to play it", "여기에 놓으면 바로 재생합니다"), plain(20.0), TEXT); }
