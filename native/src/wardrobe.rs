//! The page on which a player's skins are changed while the demo plays: guns, knife, gloves and agent, with the game's own pictures. A click changes what is seen at once.
use crate::app::{Act, Watch};
use crate::icons::Icons;
use crate::store::{Index, Type};
use crate::swaps::{KNIFE, Paint, Swap, def_of};
use crate::ui::{DIM, LIST, OVER, PLATE, RULE, T, TEXT, bold, chip, line, plain};
use egui::{Align2, Color32, CursorIcon, Id, Rect, Sense, Stroke, StrokeKind, Ui, pos2, vec2};

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Tab { #[default] Gun, Knife, Gloves, Agent }
/// What is open on the page. `gun`: none for whatever is in hand. `wear` and `seed` follow what is worn until somebody pulls at them.
#[derive(Default)]
pub struct Closet { /// Somebody else than the one who is followed, for a film, where the scene says who that is; and who that was then.
    who: Option<(usize, usize)>, tab: Tab, gun: Option<i32>, knife: Option<i32>, gloves: Option<i32>, search: String, wear: f32, seed: i32, of: Option<(usize, Tab, i32, Paint)> }

/// Everything the page needs to know besides the demo.
pub struct Shop<'a> { pub index: &'a Index, pub icons: &'a Icons }

const RARE: [Color32; 8] = [Color32::from_rgb(0x6a, 0x74, 0x6e), Color32::from_rgb(0xb0, 0xc3, 0xd9), Color32::from_rgb(0x5e, 0x98, 0xd9), Color32::from_rgb(0x4b, 0x69, 0xff), Color32::from_rgb(0x88, 0x47, 0xff), Color32::from_rgb(0xd3, 0x2c, 0xe6), Color32::from_rgb(0xeb, 0x4b, 0x4b), Color32::from_rgb(0xe4, 0xae, 0x39)];
fn worn(w: f32) -> &'static str { if w < 0.07 { tr!("Factory New", "공장 출고") } else if w < 0.15 { tr!("Minimal Wear", "최소 마모") } else if w < 0.38 { tr!("Field-Tested", "필드 테스트") } else if w < 0.45 { tr!("Well-Worn", "마모 상태") } else { tr!("Battle-Scarred", "전투 흔적") } }

/// One thing to choose: its name and picture, how rare it is, and what choosing it means.
struct Card { name: String, image: String, rare: usize, pick: Pick, on: bool }
#[derive(Clone)]
enum Pick { Own, Kit(i32, i32), Agent(i32) }

/// Draws the page. Returns the place it takes, so that a click beside it can be told from one on it.
/// `film`: whom it is about is chosen here alone, and the picture stays with the player of the scene.
pub fn page(ui: &mut Ui, full: Rect, bottom: f32, w: &mut Watch, shop: &Shop, film: bool, acts: &mut Vec<Act>) {
    const WIDE: f32 = 396.0; const GAP: f32 = 6.0;
    let (d, tick) = (w.demo.clone(), w.tick); let Some(mut c) = w.closet.take() else { return }; let mut open = true;
    if c.who.is_some_and(|x| !film || x.1 != w.focus || x.0 >= d.players.len()) { c.who = None; } let slot = c.who.map_or(w.focus, |x| x.0);
    let all: Vec<usize> = if film || w.order.is_empty() { let mut l: Vec<(u8, usize)> = (0..d.players.len()).filter_map(|s| d.sample(tick, s).filter(|o| o.team >= 2).map(|o| (o.team, s))).collect(); l.sort(); l.into_iter().map(|x| x.1).collect() } else { w.order.clone() };
    let was = d.swap_of(slot); let mut now = was.clone(); let team = d.sample(tick, slot).map_or(2, |o| o.team);
    let high = (bottom - full.top() - 16.0).max(260.0);
    egui::Area::new(Id::unique("closet")).order(egui::Order::Foreground).fixed_pos(pos2(full.left() + 8.0, full.top() + 8.0)).show(&ui.ctx().clone(), |ui| egui::Frame::new().fill(LIST).stroke(Stroke::new(1.0, Color32::from_rgb(0x3a, 0x48, 0x41))).corner_radius(6).inner_margin(12).show(ui, |ui| {
        ui.set_width(WIDE); ui.set_height(high - 24.0); ui.spacing_mut().item_spacing = vec2(GAP, GAP);
        ui.horizontal(|ui| {
            ui.label(egui::RichText::new(tr!("Change skins", "스킨 바꾸기")).font(bold(17.0)));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.button(tr!("Close", "닫기")).on_hover_text(tr!("Close (K)", "닫기 (K)")).clicked() { open = false; }
                // Whoever is chosen here is followed as well, so that what is changed can be seen.
                egui::ComboBox::from_id_salt("closet who").width(190.0).selected_text(d.players.get(slot).map_or(String::new(), |p| p.name.clone())).height(420.0).show_ui(ui, |ui| for s in &all { if ui.selectable_label(*s == slot, &d.players[*s].name).clicked() { if film { c.who = Some((*s, w.focus)); } else { acts.push(Act::Follow(*s)); } } });
            });
        });
        ui.horizontal(|ui| for (t, n) in [(Tab::Gun, tr!("Guns", "총")), (Tab::Knife, tr!("Knife", "칼")), (Tab::Gloves, tr!("Gloves", "장갑")), (Tab::Agent, tr!("Agent", "에이전트"))] { if chip(ui, n, c.tab == t) && c.tab != t { c.tab = t; c.search.clear(); } });

        // Which gun, knife or pair of gloves it is about, what is worn now, and what the demo itself has.
        let types = |g: &str| shop.index.types.iter().filter(|t| t.group == g).collect::<Vec<&Type>>();
        let mut kind = 0; let mut of: Option<&Type> = None; let mut own = Paint::default(); let mut worn_: Option<Paint> = None;
        match c.tab {
            Tab::Gun => {
                let guns = d.guns_of(slot); let hand = d.sample(tick, slot).map_or(0, |o| d.eq(o.weapon)); let hand = if guns.iter().any(|g| g.0 == hand) { hand } else { guns.first().map_or(0, |g| g.0) };
                if c.gun.is_some_and(|g| guns.iter().all(|x| x.0 != g)) { c.gun = None; } kind = c.gun.unwrap_or(hand);
                let name = |e: i32| shop.index.types.iter().find(|t| t.def == def_of(e)).map_or(String::new(), |t| t.label.to_string());
                egui::ComboBox::from_id_salt("closet gun").width(WIDE - 8.0).selected_text(if c.gun.is_none() { trf!("Held now: {}", "지금 든 총: {}", name(kind)) } else { name(kind) }).height(420.0).show_ui(ui, |ui| { if ui.selectable_label(c.gun.is_none(), tr!("Held now", "지금 든 총")).clicked() { c.gun = None; } for g in &guns { if ui.selectable_label(c.gun == Some(g.0), format!("{}{}", name(g.0), if was.guns.contains_key(&g.0) { tr!("  (changed)", "  (바꿈)") } else { "" })).clicked() { c.gun = Some(g.0); } } });
                of = shop.index.types.iter().find(|t| t.def == def_of(kind)); worn_ = was.guns.get(&kind).cloned();
                if let Some(i) = guns.iter().find(|g| g.0 == kind).and_then(|g| g.1.clone()) { own = Paint { def: 0, kit: i.kit, seed: i.seed, wear: i.wear, bare: false }; }
            }
            Tab::Knife | Tab::Gloves => {
                let l = types(if c.tab == Tab::Knife { "knife" } else { "glove" }); let chosen = if c.tab == Tab::Knife { &mut c.knife } else { &mut c.gloves };
                if c.tab == Tab::Knife { worn_ = was.knife.clone(); if let Some(i) = d.knife_of(slot) { own = Paint { def: i.def, kit: i.kit, seed: i.seed, wear: i.wear, bare: false }; } } else { worn_ = was.gloves.clone(); if let Some(g) = d.gloves_of(slot) { own = Paint { def: g.def, kit: g.kit, seed: g.seed, wear: g.wear, bare: false }; } }
                kind = chosen.or(worn_.as_ref().map(|p| p.def)).filter(|k| l.iter().any(|t| t.def == *k)).or(Some(own.def).filter(|k| l.iter().any(|t| t.def == *k))).unwrap_or_else(|| l.first().map_or(0, |t| t.def));
                egui::ComboBox::from_id_salt("closet kind").width(WIDE - 8.0).selected_text(l.iter().find(|t| t.def == kind).map_or("", |t| &*t.label)).height(420.0).show_ui(ui, |ui| for t in &l { if ui.selectable_label(t.def == kind, &*t.label).clicked() { *chosen = Some(t.def); } });
                of = l.into_iter().find(|t| t.def == kind);
            }
            Tab::Agent => {}
        }
        ui.add(egui::TextEdit::singleline(&mut c.search).hint_text(tr!("Search by name", "이름으로 찾기")).desired_width(WIDE - 16.0).margin(vec2(8.0, 6.0)));

        // The list, the rarest first. What the demo has comes before everything else.
        let mut cards = vec![]; let image = |t: &Type, k: i32| shop.index.kits.get(&k).filter(|_| k != 0).map_or(format!("{}_png", t.name), |k| format!("{}_{}_light_png", t.name, k.name)); let label = |k: i32| shop.index.kits.get(&k).filter(|_| k != 0).map_or(tr!("Vanilla", "무도색").to_string(), |k| k.label.to_string());
        if c.tab == Tab::Agent {
            let mine = was.agents.get(&team).copied(); cards.push(Card { name: tr!("As in the demo", "데모 그대로").into(), image: String::new(), rare: 0, pick: Pick::Own, on: mine.is_none() });
            cards.extend(shop.index.agents.iter().filter(|a| a.team == team).map(|a| Card { name: a.label.to_string(), image: a.image.clone(), rare: 5, pick: Pick::Agent(a.def), on: mine == Some(a.def) }));
        } else if let Some(t) = of {
            let first = shop.index.types.iter().find(|x| x.def == own.def).unwrap_or(t); let has = c.tab == Tab::Gun || own.def != 0;
            cards.push(Card { name: if has { trf!("As in the demo: {}", "데모 그대로: {}", if c.tab == Tab::Gun || own.kit != 0 { label(own.kit) } else { first.label.to_string() }) } else { tr!("As in the demo: default", "데모 그대로: 기본").into() }, image: if has { image(if c.tab == Tab::Gun { t } else { first }, own.kit) } else { String::new() }, rare: shop.index.kits.get(&own.kit).map_or(0, |k| k.rare as usize), pick: Pick::Own, on: worn_.is_none() });
            let is = |k: i32| worn_.as_ref().is_some_and(|p| p.kit == k && (c.tab == Tab::Gun || p.def == t.def));
            if c.tab != Tab::Gloves { cards.push(Card { name: tr!("Vanilla", "무도색").into(), image: format!("{}_png", t.name), rare: 0, pick: Pick::Kit(t.def, 0), on: is(0) }); }
            let mut l: Vec<_> = t.kits.iter().filter_map(|k| Some((*k, shop.index.kits.get(k)?))).collect(); l.sort_by(|a, b| b.1.rare.cmp(&a.1.rare).then_with(|| (*a.1.label).cmp(&*b.1.label)));
            cards.extend(l.into_iter().map(|(k, x)| Card { name: x.label.to_string(), image: image(t, k), rare: x.rare as usize, pick: Pick::Kit(t.def, k), on: is(k) }));
        }
        let q = c.search.trim().to_lowercase(); if !q.is_empty() { cards.retain(|x| x.name.to_lowercase().contains(&q)); }
        let below = if c.tab == Tab::Agent { 40.0 } else { 118.0 }; let (each, tall) = (((WIDE - 8.0 - 2.0 * GAP) / 3.0).floor(), 112.0); let rows = cards.len().div_ceil(3);
        let mut picked = None; let room = (ui.available_height() - below).max(120.0);
        egui::ScrollArea::vertical().id_salt(("closet list", c.tab as i32, kind)).max_height(room).min_scrolled_height(room).auto_shrink([false, false]).show_rows(ui, tall, rows, |ui, range| for r in range { ui.horizontal(|ui| for x in cards.iter().skip(r * 3).take(3) { if card(ui, x, vec2(each, tall), shop.icons) { picked = Some(x.pick.clone()); } }); });
        if cards.is_empty() { ui.label(egui::RichText::new(tr!("No such name.", "찾는 이름이 없습니다.")).color(DIM)); }

        // Wear and pattern of whatever is worn; for what the demo has, a change of them makes it a choice of its own.
        let see = worn_.clone().unwrap_or(own.clone()); let kit = shop.index.kits.get(&see.kit).filter(|_| see.kit != 0); let limits = kit.and_then(|k| k.wear).unwrap_or([0.0, 1.0]);
        let me = (slot, c.tab, kind, see.clone()); if c.of.as_ref() != Some(&me) { c.wear = see.wear; c.seed = see.seed; c.of = Some(me); }
        let mut set = |p: Option<Paint>| match c.tab { Tab::Gun => { match p { Some(p) => { now.guns.insert(kind, Paint { def: 0, ..p }); } None => { now.guns.remove(&kind); } } } Tab::Knife => now.knife = p, Tab::Gloves => now.gloves = p, Tab::Agent => {} };
        match picked {
            Some(Pick::Own) => if c.tab == Tab::Agent { now.agents.remove(&team); } else { set(None); },
            Some(Pick::Agent(a)) => { now.agents.insert(team, a); }
            Some(Pick::Kit(def, k)) => { let l = shop.index.kits.get(&k).filter(|_| k != 0).and_then(|k| k.wear).unwrap_or([0.0, 1.0]); let before = worn_.as_ref().map_or(0.01, |p| p.wear); set(Some(Paint { def, kit: k, seed: see.seed, wear: before.clamp(l[0], l[1]), bare: see.bare })); }
            None => {}
        }
        if c.tab != Tab::Agent {
            ui.add_enabled_ui(kit.is_some(), |ui| {
                ui.horizontal(|ui| {
                    ui.label(egui::RichText::new(tr!("Wear", "마모")).color(DIM)); let s = ui.add(egui::Slider::new(&mut c.wear, limits[0]..=limits[1].max(limits[0] + 1e-4)).show_value(false)); ui.label(format!("{:.3}  {}", c.wear, worn(c.wear)));
                    // A paint is put together anew for every wear, so only once the hand lets go.
                    if !s.dragged() && !s.is_pointer_button_down_on() && (c.wear - see.wear).abs() > 5e-4 && kit.is_some() && !(see.wear < limits[0] || see.wear > limits[1]) { set(Some(Paint { wear: c.wear, ..see.clone() })); }
                });
                ui.horizontal(|ui| {
                    ui.label(egui::RichText::new(tr!("Pattern", "패턴")).color(DIM)); let s = ui.add(egui::DragValue::new(&mut c.seed).range(0..=1000)).on_hover_text(tr!("Where the pattern lies on it. From 0 to 1000.", "무늬가 놓이는 자리입니다. 0에서 1000까지 있습니다."));
                    if !s.dragged() && !s.has_focus() && c.seed != see.seed && kit.is_some() { set(Some(Paint { seed: c.seed, ..see.clone() })); }
                    if ui.button(tr!("Other pattern", "다른 무늬")).clicked() { set(Some(Paint { seed: (see.seed * 7 + 131) % 1001, ..see.clone() })); }
                });
            });
            ui.horizontal(|ui| {
                if c.tab == Tab::Gun { let mut bare = see.bare; ui.add_enabled_ui(worn_.is_some(), |ui| if ui.checkbox(&mut bare, tr!("Take off stickers and charm", "스티커와 참 떼기")).changed() { set(Some(Paint { bare, ..see.clone() })); }); }
            });
        }
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| if ui.add_enabled(!was.none(), egui::Button::new(tr!("Reset this player", "이 선수 모두 원래대로"))).clicked() { now = Swap::default(); });
        let _ = KNIFE;
    }));
    if now != was { acts.push(Act::Swap(slot, now)); } if open { w.closet = Some(c); }
}

fn card(ui: &mut Ui, x: &Card, size: egui::Vec2, icons: &Icons) -> bool {
    let (r, s) = ui.allocate_exact_size(size, Sense::click()); let s = s.on_hover_cursor(CursorIcon::PointingHand); if !ui.is_rect_visible(r) { return false; }
    let p = ui.painter(); p.rect(r, 5, if s.hovered() { OVER } else { PLATE }, Stroke::new(if x.on { 2.0 } else { 1.0 }, if x.on { T } else { RULE }), StrokeKind::Inside);
    let c = RARE[x.rare.min(7)]; p.rect_filled(Rect::from_min_size(pos2(r.left() + 8.0, r.bottom() - 6.0), vec2(r.width() - 16.0, 2.0)), 1, c);
    let room = Rect::from_min_max(r.min + vec2(6.0, 4.0), pos2(r.right() - 6.0, r.bottom() - 28.0));
    if !x.image.is_empty() { match icons.get(&x.image) {
        Some(t) => { let k = (room.width() / 4.0).min(room.height() / 3.0); p.image(t, Rect::from_center_size(room.center(), vec2(k * 4.0, k * 3.0)), Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE); }
        None if !icons.missing(&x.image) => ui.ctx().request_repaint_after(std::time::Duration::from_millis(30)), None => {}
    } }
    line(p, pos2(r.center().x, r.bottom() - 17.0), r.width() - 12.0, &x.name, plain(12.0), if x.on { TEXT } else { Color32::from_rgb(0xc4, 0xc9, 0xba) }, Align2::CENTER_CENTER);
    s.on_hover_text(&x.name).clicked()
}
