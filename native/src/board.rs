//! What is shown before a demo plays: who played, how it ended, and what happened in every round.
use crate::lang::Says;
use crate::app::{Act, clock};
use crate::demo::{Demo, Kill, Meta, after};
use crate::ranks::{Rank, Ranks};
use crate::ui::{CT, DIM, HIT, INK, LIST, OVER, RULE, T, TEXT, bold, button, day, line, plain, why, width};
use egui::{Align2, Color32, CursorIcon, Key, Painter, Pos2, Rect, Sense, Stroke, Ui, pos2, vec2};
use std::rc::Rc;

/// One player in one round.
#[derive(Clone, Default)]
pub struct Cell { pub there: bool, pub died: bool, pub kills: Vec<usize> }
#[derive(Clone, Default)]
pub struct Row { pub slot: usize, pub name: String, pub kills: usize, pub deaths: usize, pub assists: usize, pub heads: usize, pub first: [usize; 2], pub damage: f32, pub kast: f32, pub rating: f32, pub cells: Vec<Cell> }
/// `sides`: on which side each of the two teams was. `won`: which of them won it.
#[derive(Clone)]
pub struct Turn { pub n: usize, pub from: f64, pub live: f64, pub end: f64, pub sides: [u8; 2], pub won: Option<usize>, pub why: i32, pub site: String }
/// Something worth seeing at once.
#[derive(Clone)]
pub struct Best { pub turn: usize, pub slot: usize, pub name: String, pub text: String, pub tick: f64, worth: f32 }
pub struct Sum { pub teams: [Vec<Row>; 2], pub names: [String; 2], pub score: [usize; 2], /// Counted from the rounds, and what the demo says at its end.
    pub counted: [usize; 2], pub told: Option<[usize; 2]>, pub parts: Vec<[usize; 2]>, pub turns: Vec<Turn>, pub best: Vec<Best>, pub seconds: f64, pub demo: Rc<Demo>, /// By Steam numbers, once they have been read.
    pub ranks: std::collections::HashMap<String, Rank> }

/// How long after a death its avenging still counts, in seconds.
const TRADE: f64 = 5.0;

impl Sum {
    pub fn new(d: &Rc<Demo>) -> Sum {
        let slots = d.players.len(); let side = |tick: f64, s: usize| d.sample(tick, s).map_or(0, |o| o.team);
        // Rounds that were played; what comes before the first is not one of them.
        let next = |i: usize| d.rounds.get(i + 1).map_or(f64::INFINITY, |r| r.k); let list: Vec<_> = d.rounds.iter().enumerate().filter(|(i, r)| (r.live.is_some() || r.end.is_some()) && (matches!(r.win, 2 | 3) && r.end.is_some() || *i + 1 == d.rounds.len() && d.kills.iter().any(|k| k.k >= r.k && k.k < next(*i)))).collect(); // nor is one that was called off, and only the last may be cut short
        // Teams change sides, their players stay together. The first round says who belongs to whom, and later ones who came in.
        let mut group: Vec<Option<usize>> = vec![None; slots]; let mut turns: Vec<Turn> = vec![];
        for (_, r) in &list {
            let live = r.live.unwrap_or(r.k); let at = live + d.rate; let now: Vec<u8> = (0..slots).map(|s| side(at, s)).collect();
            let vote: i32 = (0..slots).map(|s| match (group[s], now[s]) { (Some(g), t @ 2..=3) => if (t == 2) == (g == 0) { 1 } else { -1 }, _ => 0 }).sum(); let sides: [u8; 2] = if vote < 0 { [3, 2] } else { [2, 3] };
            for s in 0..slots { if group[s].is_none() && now[s] > 1 { group[s] = Some((now[s] != sides[0]) as usize); } }
            turns.push(Turn { n: turns.len() + 1, from: r.k, live, end: r.end.unwrap_or(f64::INFINITY), sides, won: (r.end.is_some() && matches!(r.win, 2 | 3)).then(|| (r.win as u8 != sides[0]) as usize), why: r.why, site: r.site.clone() });
        }
        let until = |i: usize| list.get(i + 1).map_or(f64::INFINITY, |x| x.1.k); let of = |s: i32| usize::try_from(s).ok().and_then(|s| group.get(s).copied().flatten());
        let mut rows: Vec<Row> = d.players.iter().enumerate().map(|(slot, p)| Row { slot, name: p.name.clone(), cells: vec![Cell::default(); turns.len()], ..Default::default() }).collect(); let mut best: Vec<Best> = vec![]; let (mut kast, mut worth): (Vec<usize>, Vec<f32>) = (vec![0; slots], vec![0.0; slots]);
        for (i, t) in turns.iter().enumerate() {
            let (from, end) = (t.from, until(i)); let start = after(&d.kills, from - 1.0); let kills: Vec<(usize, &Kill)> = d.kills.iter().enumerate().skip(start).take_while(|k| k.1.k < end).collect(); let foe = |k: &Kill| k.a >= 0 && k.a != k.v && of(k.a).is_some() && of(k.a) != of(k.v);
            for s in 0..slots { rows[s].cells[i].there = side(t.live + d.rate, s) > 1; }
            let (mut opened, mut helped) = (false, vec![false; slots]);
            for (n, k) in &kills {
                let (a, v) = (k.a.max(0) as usize, k.v.max(0) as usize); if v < slots && k.v >= 0 { rows[v].deaths += 1; rows[v].cells[i].died = true; }
                if foe(k) { rows[a].kills += 1; rows[a].heads += k.hs as usize; rows[a].cells[i].kills.push(*n); helped[a] = true; if !opened { opened = true; rows[a].first[0] += 1; if v < slots { rows[v].first[1] += 1; } } }
                if k.s >= 0 && (k.s as usize) < slots && of(k.s) != of(k.v) { rows[k.s as usize].assists += 1; helped[k.s as usize] = true; }
            }
            for s in 0..slots { if !rows[s].cells[i].there { continue; }
                let died = kills.iter().find(|k| k.1.v == s as i32); let traded = died.is_some_and(|(_, x)| x.a >= 0 && kills.iter().any(|(_, y)| y.v == x.a && y.k >= x.k && y.k - x.k <= TRADE * d.rate && of(y.a) == of(x.v)));
                if helped[s] || died.is_none() || traded { kast[s] += 1; }
                // Three kills and more in a round.
                let l = &rows[s].cells[i].kills; if l.len() >= 3 { let (all, foes) = (l.len(), (0..slots).filter(|x| of(*x as i32).is_some() && of(*x as i32) != of(s as i32) && rows[*x].cells[i].there).count()); let ace = all >= 5 || all >= foes && foes >= 3; let tick = d.kills[l[0]].k;
                    best.push(Best { turn: i, slot: s, name: rows[s].name.clone(), text: if ace { tr!("Ace", "에이스").into() } else { trf!("{all} kills", "{all}킬") }, tick, worth: if ace { 100.0 } else { all as f32 * 12.0 } }); } }
            // One against several, and won.
            if let Some(w) = t.won {
                let mut up: [Vec<usize>; 2] = std::array::from_fn(|g| (0..slots).filter(|s| of(*s as i32) == Some(g) && rows[*s].cells[i].there).collect()); let mut alone: Option<(usize, usize, f64)> = None; let stop = t.end;
                for (_, k) in kills.iter().filter(|k| k.1.k <= stop) { for u in &mut up { u.retain(|s| *s as i32 != k.v); } if alone.is_none() && up[w].len() == 1 && up[1 - w].len() >= 2 { alone = Some((up[w][0], up[1 - w].len(), k.k)); } }
                if let Some((s, n, k)) = alone { best.push(Best { turn: i, slot: s, name: rows[s].name.clone(), text: trf!("1v{n} clutch", "1대{n} 클러치"), tick: k, worth: 18.0 + 16.0 * n as f32 }); }
            }
        }
        // What was hit counts up to the health there was.
        for (v, l) in d.hurts.iter().enumerate().take(slots) { let (mut left, mut turn) = (100.0f32, usize::MAX); for h in l { let Some(i) = turns.iter().rposition(|t| t.from <= h.k) else { continue }; if i != turn { turn = i; left = 100.0; } let hit = h.d.min(left).max(0.0); left -= hit; if h.a >= 0 && (h.a as usize) < slots && of(h.a).is_some() && of(h.a) != of(v as i32) { worth[h.a as usize] += hit; } } }
        for r in &mut rows {
            let n = r.cells.iter().filter(|c| c.there).count().max(1) as f32; r.damage = worth[r.slot] / n; r.kast = kast[r.slot] as f32 / n;
            let (k, a, x) = (r.kills as f32 / n, r.assists as f32 / n, r.deaths as f32 / n); r.rating = (0.73 * r.kast + 0.3591 * k - 0.5329 * x + 0.2372 * (2.13 * k + 0.42 * a - 0.41) + 0.0032 * r.damage + 0.1587).max(0.0);
        }
        let mut teams = [vec![], vec![]]; for r in rows { if let Some(g) = group[r.slot].filter(|_| r.cells.iter().any(|c| c.there)) { teams[g].push(r); } }
        // The score: counted, and what the demo says itself where the last round is cut off.
        let count = |l: &[Turn]| { let mut n = [0; 2]; for t in l { if let Some(w) = t.won { n[w] += 1; } } n }; let mut score = count(&turns);
        let told = d.events("score"); let last = told.last().zip(turns.last()).map(|(e, t)| { let n = |i: usize| e.s.get(i).and_then(|v| v.as_u64()).unwrap_or(0) as usize; if t.sides[0] == 2 { [n(0), n(1)] } else { [n(1), n(0)] } }); if let Some(l) = last.filter(|l| l[0] + l[1] > score[0] + score[1]) { score = l; }
        let mut names = [String::new(), String::new()]; for e in told { let Some(t) = turns.iter().rev().find(|t| t.from <= e.k).or(turns.first()) else { break }; for i in 0..2 { if let Some(n) = e.names.get(i).filter(|n| !n.is_empty()) { names[(t.sides[0] != 2 + i as u8) as usize] = n.clone(); } } }
        // Parts: as long as nobody changes sides. Overtime begins on the sides of the second half, so it is told from it by its length.
        let half = (1..turns.len()).find(|i| turns[*i].sides != turns[0].sides).unwrap_or(turns.len()); let whole = matches!(half, 8 | 12 | 15);
        let mut parts: Vec<[usize; 2]> = vec![]; let mut from = 0; while from < turns.len() { let to = if from == 0 { half } else if whole { if from == half { 2 * half } else { from + 6 } } else { (from + 1..turns.len()).find(|i| turns[*i].sides != turns[from].sides).unwrap_or(turns.len()) }.min(turns.len()); parts.push(count(&turns[from..to])); from = to; }
// An ace that was a clutch as well is one scene.
        let mut l: Vec<Best> = vec![]; for b in best { match l.iter_mut().find(|x| x.turn == b.turn && x.slot == b.slot) { Some(x) => { x.text = format!("{}, {}", x.text, b.text); x.tick = x.tick.min(b.tick); x.worth += b.worth; } None => l.push(b) } }
        let mut best = l; best.sort_by(|a, b| b.worth.total_cmp(&a.worth)); best.truncate(10); best.sort_by_key(|b| b.turn);
        let counted = count(&turns); Sum { counted, told: last, teams, names, score, parts, turns, best, seconds: (d.last - d.first) / d.rate, demo: d.clone(), ranks: Default::default() }
    }
    pub fn rank(&self, r: &Row) -> Option<&Rank> { self.ranks.get(&self.demo.players[r.slot].steam) }
}

/// The page of one demo. `sort`: by which column.
pub struct Board { pub meta: Meta, pub sum: Option<Sum>, pub failed: Option<String>, pub rounds: usize, pub began: std::time::Instant, sort: usize, pub more: crate::tabs::More, ranks: Ranks }
impl Board {
    /// Goes on with the page and the order that the one before had.
    pub fn keep(&mut self, was: Board) { self.sort = was.sort; self.more.tab = was.more.tab; }
    pub fn new(home: &std::path::Path, meta: Meta) -> Board { Board { ranks: Ranks::start(home, &meta), meta, sum: None, failed: None, rounds: 0, began: std::time::Instant::now(), sort: 7, more: Default::default() } } }

/// Lighter for more kills; one tint throughout, as it is an amount.
fn shade(n: usize) -> (Color32, Color32) { match n { 0 => (Color32::TRANSPARENT, DIM), 1 => (Color32::from_rgb(0x33, 0x40, 0x39), TEXT), 2 => (Color32::from_rgb(0x53, 0x65, 0x5b), TEXT), 3 => (Color32::from_rgb(0x82, 0x96, 0x89), INK), 4 => (Color32::from_rgb(0xb6, 0xc2, 0xb5), INK), _ => (Color32::from_rgb(0xf1, 0xec, 0xdc), INK) } }
pub fn hue(side: u8) -> Color32 { if side == 2 { T } else { CT } }

/// How a round was decided: a cross for a team that was wiped out, a dot for an explosion, a ring for a bomb that was defused, a bar for the time.
fn sign(p: &Painter, c: Pos2, why: i32, ink: Color32) {
    let s = Stroke::new(1.6, ink);
    match why { 1 => { p.circle_filled(c, 3.6, ink); } 7 => { p.circle_stroke(c, 3.4, s); } 8 | 9 => { let d = 3.2; p.line_segment([c + vec2(-d, -d), c + vec2(d, d)], s); p.line_segment([c + vec2(-d, d), c + vec2(d, -d)], s); } _ => { p.line_segment([c - vec2(3.8, 0.0), c + vec2(3.8, 0.0)], s); } }
}

const COLUMNS: [(Says, Says, f32); 9] = [(Says("K", "킬"), Says("Opponents killed", "상대를 잡은 수"), 40.0), (Says("D", "데스"), Says("Times died", "죽은 수"), 42.0), (Says("A", "도움"), Says("Assists", "어시스트"), 42.0), (Says("+/−", "차이"), Says("Kills minus deaths", "킬에서 데스를 뺀 값"), 44.0), (Says("ADR", "ADR"), Says("Damage per round", "라운드마다 준 피해"), 50.0), (Says("HS", "HS"), Says("Share of kills that were headshots", "킬 가운데 헤드샷의 비율"), 50.0), (Says("KAST", "KAST"), Says("Share of rounds with a kill, an assist, survival, or a trade within 5 seconds", "킬, 도움, 생존, 5초 안의 복수 가운데 하나라도 있던 라운드의 비율"), 52.0), (Says("Rating", "평점"), Says("An estimate close to HLTV Rating 2.0. 1.00 is average.", "HLTV 평점 2.0에 가깝게 어림한 값입니다. 1.00이 보통입니다."), 50.0), (Says("First", "첫 킬"), Says("First kills : first deaths of a round", "라운드의 첫 킬 : 첫 데스"), 58.0)];
fn value(r: &Row, c: usize) -> (String, f32) {
    match c { 0 => (r.kills.to_string(), r.kills as f32), 1 => (r.deaths.to_string(), -(r.deaths as f32)), 2 => (r.assists.to_string(), r.assists as f32), 3 => { let d = r.kills as i32 - r.deaths as i32; (format!("{d:+}"), d as f32) } 4 => (format!("{:.0}", r.damage), r.damage), 5 => { let h = r.heads as f32 / r.kills.max(1) as f32; (format!("{:.0}%", h * 100.0), h) } 6 => (format!("{:.0}%", r.kast * 100.0), r.kast), 7 => (format!("{:.2}", r.rating), r.rating), _ => (format!("{} : {}", r.first[0], r.first[1]), r.first[0] as f32) }
}

pub fn page(ui: &mut Ui, b: &mut Board, notes: &mut crate::library::Notes, near: &[Option<Meta>; 2], acts: &mut Vec<Act>) {
    let full = ui.max_rect(); ui.painter().rect_filled(full, 0, INK); let p = ui.painter().clone();
    let w = 1360f32.min(full.width() - 48.0); let area = Rect::from_min_max(pos2(full.center().x - w / 2.0, full.top() + 26.0), pos2(full.center().x + w / 2.0, full.bottom()));
    b.ranks.look(ui.ctx()); if let Some(s) = &mut b.sum && s.ranks.len() != b.ranks.of.len() { s.ranks = b.ranks.of.clone(); }
    let play = |tick: Option<f64>, slot: Option<usize>| Act::Begin(b.meta.clone(), tick, slot);
    if button(ui, Rect::from_min_size(area.min, vec2(64.0, 34.0)), "board back", tr!("Back", "목록"), false).on_hover_text(tr!("Back to the list of demos (Esc)", "데모 목록으로 돌아갑니다 (Esc)")).clicked() || !ui.ctx().egui_wants_keyboard_input() && ui.input(|i| i.key_pressed(Key::Escape)) { acts.push(Act::Shut); }
    let go = Rect::from_min_size(pos2(area.right() - 150.0, area.top()), vec2(150.0, 42.0)); let x = ui.interact(go, ui.scope_id().with("board go"), Sense::click()).on_hover_cursor(CursorIcon::PointingHand).on_hover_text(tr!("Watch from the first round (Enter)", "첫 라운드부터 봅니다 (Enter)"));
    p.rect_filled(go, 4, if x.hovered() { Color32::WHITE } else { TEXT }); p.text(go.center(), Align2::CENTER_CENTER, tr!("Play from the start", "처음부터 재생"), bold(14.0), INK); if x.clicked() || !ui.ctx().egui_wants_keyboard_input() && ui.input(|i| i.key_pressed(Key::Enter)) { acts.push(play(None, None)); }
    for (i, (t, k, h)) in [(tr!("Prev", "이전"), Key::OpenBracket, tr!("The demo above this one in the list ( [ )", "목록에서 바로 위에 있는 데모 ( [ )")), (tr!("Next", "다음"), Key::CloseBracket, tr!("The demo below this one in the list ( ] )", "목록에서 바로 아래에 있는 데모 ( ] )"))].into_iter().enumerate() { let r = Rect::from_min_size(area.min + vec2(72.0 + i as f32 * 56.0, 0.0), vec2(52.0, 34.0)); match &near[i] { Some(m) => if button(ui, r, &format!("board near {i}"), t, false).on_hover_text(format!("{h}\n{} · {}", m.map, m.name)).clicked() || !ui.ctx().egui_wants_keyboard_input() && ui.input(|i| i.key_pressed(k)) { acts.push(Act::Board(m.clone())); }, None => { p.text(r.center(), Align2::CENTER_CENTER, t, plain(14.0), RULE); } } }
    let left = area.left() + 200.0; let title = p.text(pos2(left, area.top() - 4.0), Align2::LEFT_TOP, if b.meta.map.is_empty() { tr!("Unknown map", "알 수 없는 맵") } else { &b.meta.map }, bold(24.0), TEXT);
    let long = b.sum.as_ref().map_or(String::new(), |s| trf!("  ·  {:.0} min", "  ·  {:.0}분", s.seconds / 60.0)); line(&p, pos2(left, title.bottom() + 2.0), go.left() - left - 20.0, &format!("{}  ·  {}  ·  {}{long}", if b.meta.game == "csgo" { "CS:GO" } else { "CS2" }, day(b.meta.date, true), b.meta.name), plain(13.0), DIM, Align2::LEFT_TOP);
    let on = notes.star(&b.meta.id); let q = Rect::from_center_size(pos2(title.right() + 20.0, title.center().y + 1.0), vec2(28.0, 28.0)); let x = ui.interact(q, ui.scope_id().with("board star"), Sense::click()).on_hover_cursor(CursorIcon::PointingHand); crate::ui::star(&p, q.center(), 9.0, if on { T } else if x.hovered() { TEXT } else { DIM }, on); if x.on_hover_text(if on { tr!("Remove the star", "별표 떼기") } else { tr!("Add a star", "별표 붙이기") }).clicked() { notes.turn(&b.meta.id); }
    let mut t = notes.text(&b.meta.id).to_string(); let f = ui.put(Rect::from_min_size(pos2(q.right() + 8.0, title.top() + 2.0), vec2(320.0, 26.0)), egui::TextEdit::singleline(&mut t).hint_text(tr!("Note", "메모")).frame(egui::Frame::NONE).align(egui::Align2::LEFT_CENTER).text_color(TEXT)); if f.changed() { notes.set(&b.meta.id, crate::library::Note { star: on, text: t }); }
    let Some(s) = &b.sum else {
        let (text, ink) = match &b.failed { Some(e) => (trf!("The demo could not be read. {e}", "데모를 읽지 못했습니다. {e}"), HIT), None if b.rounds > 0 => (trf!("Reading the demo. {} rounds so far.", "데모를 읽는 중입니다. {}라운드까지 읽었습니다.", b.rounds), DIM), None => (tr!("Reading the demo.", "데모를 읽는 중입니다.").into(), DIM) };
        if b.failed.is_some() || b.began.elapsed().as_millis() > 250 { line(&p, pos2(area.center().x, full.center().y), w, &text, plain(14.0), ink, Align2::CENTER_CENTER); } return;
    };
    // The pages about this demo, and taking all of it along as files.
    let y = crate::tabs::names(ui, &mut b.more, s, pos2(area.left(), area.top() + 56.0), area.right()); let w_ = width(ui, tr!("Export", "내보내기"), plain(14.0)) + 24.0; if button(ui, Rect::from_min_size(pos2(area.right() - w_, area.top() + 56.0), vec2(w_, 28.0)), "board export", tr!("Export", "내보내기"), false).on_hover_text(tr!("Saves tables of players, rounds, kills, grenades and weapons as CSV, which opens in Excel, and JSON", "선수, 라운드, 킬, 수류탄, 무기 표를 엑셀에서 열리는 CSV와 JSON으로 저장합니다")).clicked() { crate::tabs::export(&mut b.more, s, &b.meta.name); }
    if let Some(t) = crate::tabs::note(&b.more) { p.text(pos2(area.right() - w_ - 12.0, area.top() + 70.0), Align2::RIGHT_CENTER, t, plain(13.0), TEXT); }
    let body = Rect::from_min_max(pos2(area.left(), y + 14.0), pos2(area.right(), full.bottom())); let mut inner = ui.new_child(egui::UiBuilder::new().max_rect(body).id_salt("board"));
    if b.more.tab != crate::tabs::Tab::Score { crate::tabs::page(&mut inner, &mut b.more, s, &play, acts); return; } let mut sort = b.sort; egui::ScrollArea::vertical().auto_shrink(false).show(&mut inner, |ui| table(ui, s, &b.ranks, &mut sort, w, &play, acts)); b.sort = sort;
}

/// Behind the other columns when it is about the order, though it stands before them.
const RANK: usize = COLUMNS.len();

fn table(ui: &mut Ui, s: &Sum, ranks: &Ranks, sort: &mut usize, w: f32, play: &dyn Fn(Option<f64>, Option<usize>) -> Act, acts: &mut Vec<Act>) {
    let (n, d) = (s.turns.len(), &s.demo); let p = ui.painter().clone(); let names: [String; 2] = std::array::from_fn(|g| if s.names[g].is_empty() { [tr!("Started as T", "테러리스트로 시작"), tr!("Started as CT", "대테러리스트로 시작")][g].into() } else { s.names[g].clone() });
    // The result.
    let (r, _) = ui.allocate_exact_size(vec2(w, 96.0), Sense::hover()); let c = pos2(r.center().x, r.top() + 34.0); p.text(c, Align2::CENTER_CENTER, ":", bold(36.0), DIM);
    for g in 0..2 { let k = if g == 0 { -1.0 } else { 1.0 }; let (to, side) = if g == 0 { (Align2::RIGHT_CENTER, Align2::RIGHT_CENTER) } else { (Align2::LEFT_CENTER, Align2::LEFT_CENTER) }; let ahead = s.score[g] >= s.score[1 - g]; let q = p.text(c + vec2(20.0 * k, 0.0), to, s.score[g], bold(46.0), if ahead { TEXT } else { DIM });
        let x = if g == 0 { q.left() - 22.0 } else { q.right() + 22.0 }; let q = line(&p, pos2(x, c.y), w / 2.0 - 160.0, &names[g], bold(17.0), if ahead { TEXT } else { DIM }, side); let x = if g == 0 { q.left() - 14.0 } else { q.right() + 14.0 }; p.rect_filled(Rect::from_center_size(pos2(x, c.y), vec2(4.0, 20.0)), 1, hue(2 + g as u8)); }
    let parts: Vec<String> = s.parts.iter().enumerate().map(|(i, x)| format!("{} {} : {}", match i { 0 => tr!("1st half", "전반").into(), 1 => tr!("2nd half", "후반").into(), i if s.parts.len() > 3 => trf!("Overtime {}", "{}차 연장", i - 1), _ => tr!("Overtime", "연장").into() }, x[0], x[1])).collect(); p.text(pos2(c.x, r.top() + 72.0), Align2::CENTER_CENTER, parts.join("     "), plain(13.0), DIM);
    // One table for each team, with a square for every round.
    let stats: f32 = COLUMNS.iter().map(|c| c.2).sum(); let name = 176.0; let badge = if ranks.any() { 74.0 } else { 0.0 }; let grid = name + badge + stats + 18.0; let row = 30.0; let swaps: Vec<usize> = (0..n).map(|i| (1..=i).filter(|j| s.turns[*j].sides != s.turns[*j - 1].sides).count()).collect(); let cw = ((w - grid - 8.0 * swaps.last().copied().unwrap_or(0) as f32) / n.max(1) as f32).min(30.0); let at = |r: Rect, i: usize| Rect::from_min_size(pos2(r.left() + grid + i as f32 * cw + 8.0 * swaps[i] as f32, r.top()), vec2(cw, r.height()));
    for g in 0..2 {
        let mut l: Vec<&Row> = s.teams[g].iter().collect(); let by = |r: &Row| if *sort == RANK { s.rank(r).map_or(-1.0, |x| x.rank as f32) } else { value(r, *sort).1 }; l.sort_by(|a, b| by(b).total_cmp(&by(a)).then(b.rating.total_cmp(&a.rating)));
        // What the columns are. Between the teams stands who won each round.
        let (h, _) = ui.allocate_exact_size(vec2(w, 26.0), Sense::hover()); p.rect_filled(Rect::from_min_size(pos2(h.left(), h.center().y - 7.0), vec2(4.0, 14.0)), 1, hue(2 + g as u8)); line(&p, pos2(h.left() + 12.0, h.center().y), name - 20.0, &names[g], bold(13.0), TEXT, Align2::LEFT_CENTER); let mut x = h.left() + name;
        if badge > 0.0 { let q = Rect::from_min_size(pos2(x, h.top()), vec2(badge, h.height())); let y = ui.interact(q, ui.scope_id().with(("col", g, RANK)), Sense::click()).on_hover_cursor(CursorIcon::PointingHand).on_hover_text(tr!("Rank before the match. An arrow shows that the match changed it.", "경기 전 랭크입니다. 화살표는 이 경기로 랭크가 바뀌었다는 뜻입니다.")); p.text(q.left_center(), Align2::LEFT_CENTER, tr!("Rank", "랭크"), if *sort == RANK { bold(12.0) } else { plain(12.0) }, if *sort == RANK || y.hovered() { TEXT } else { DIM }); if y.clicked() { *sort = RANK; } x += badge; }
        for (i, (t, about, wide)) in COLUMNS.iter().enumerate() { let q = Rect::from_min_size(pos2(x, h.top()), vec2(*wide, h.height())); let y = ui.interact(q, ui.scope_id().with(("col", g, i)), Sense::click()).on_hover_cursor(CursorIcon::PointingHand).on_hover_text(about.now()); p.text(q.right_center() - vec2(4.0, 0.0), Align2::RIGHT_CENTER, t.now(), if *sort == i { bold(12.0) } else { plain(12.0) }, if *sort == i || y.hovered() { TEXT } else { DIM }); if y.clicked() { *sort = i; } x += wide; }
        for (i, t) in s.turns.iter().enumerate() { if g == 0 { let q = at(h, i); let y = ui.interact(q, ui.scope_id().with(("turn", i)), Sense::click()).on_hover_cursor(CursorIcon::PointingHand); if y.hovered() { p.rect_filled(q.shrink(1.0), 2, OVER); } p.text(q.center(), Align2::CENTER_CENTER, t.n, plain(if cw < 18.0 { 9.0 } else { 11.0 }), if y.hovered() { TEXT } else { DIM }); if y.on_hover_text(trf!("Watch from round {}", "{}라운드부터 보기", t.n)).clicked() { acts.push(play(Some(t.live - 2.0 * d.rate), None)); } } }
        for r in l {
            let (q, _) = ui.allocate_exact_size(vec2(w, row - ui.spacing().item_spacing.y), Sense::hover()); let q = q.expand2(vec2(0.0, ui.spacing().item_spacing.y / 2.0)); p.line_segment([q.left_bottom(), q.right_bottom()], Stroke::new(1.0, Color32::from_rgb(0x1f, 0x28, 0x24)));
            let y = ui.interact(Rect::from_min_size(q.min, vec2(name + badge + stats, q.height())), ui.scope_id().with(("row", r.slot)), Sense::click()).on_hover_cursor(CursorIcon::PointingHand); if y.hovered() { p.rect_filled(q, 0, Color32::from_rgb(0x18, 0x20, 0x1d)); }
            line(&p, pos2(q.left() + 12.0, q.center().y), name - 20.0, &r.name, plain(14.0), TEXT, Align2::LEFT_CENTER); let rank = s.rank(r); let on = Rect::from_min_size(pos2(q.left() + name, q.top()), vec2(badge, q.height())); let over = rank.is_some() && ui.input(|i| i.pointer.hover_pos()).is_some_and(|m| on.contains(m)); if let Some(x) = rank { ranks.show(&p, on, x); ui.interact(on, ui.scope_id().with(("rank", r.slot)), Sense::hover()).on_hover_text(x.told()); }
            if (if over { y } else { y.on_hover_text(trf!("Watch {} from the start", "{}의 시점으로 처음부터 보기", r.name)) }).clicked() { acts.push(play(None, Some(r.slot))); }
            let mut x = q.left() + name + badge; for (i, (_, _, wide)) in COLUMNS.iter().enumerate() { p.text(pos2(x + wide - 4.0, q.center().y), Align2::RIGHT_CENTER, value(r, i).0, if *sort == i { bold(14.0) } else { plain(14.0) }, if *sort == i || i < 2 { TEXT } else { DIM }); x += wide; }
            for (i, c) in r.cells.iter().enumerate().filter(|c| c.1.there) {
                let t = &s.turns[i]; let z = at(q, i).shrink2(vec2(1.0, 3.0)); let k = c.kills.len(); let (fill, ink) = shade(k); let y = ui.interact(at(q, i), ui.scope_id().with(("cell", r.slot, i)), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
                if k > 0 { p.rect_filled(z, 3, fill); p.text(z.center(), Align2::CENTER_CENTER, k, bold(if cw < 18.0 { 10.0 } else { 12.0 }), ink); } else if !c.died { p.circle_filled(z.center(), 1.5, RULE); }
                if c.died { p.rect_filled(Rect::from_center_size(pos2(z.center().x, z.bottom() - 1.0), vec2((cw * 0.42).max(5.0), 2.0)), 0, HIT); } if y.hovered() { p.rect_stroke(z, 3, Stroke::new(1.0, TEXT), egui::StrokeKind::Inside); }
                let first = c.kills.first().map(|k| d.kills[*k].k); if y.on_hover_ui(|ui| told(ui, d, t, r, c)).clicked() { acts.push(play(Some(first.map_or(t.live - 2.0 * d.rate, |k| (k - 4.0 * d.rate).max(t.live - 2.0 * d.rate))), Some(r.slot))); }
            }
        }
        if g == 0 {
            ui.add_space(6.0); let (h, _) = ui.allocate_exact_size(vec2(w, 40.0), Sense::hover()); p.text(pos2(h.left() + grid - 14.0, h.center().y), Align2::RIGHT_CENTER, tr!("Round won", "라운드 승리"), plain(12.0), DIM);
            for (i, t) in s.turns.iter().enumerate() { let q = at(h, i); let Some(v) = t.won else { continue }; let z = Rect::from_min_max(pos2(q.left() + 1.0, if v == 0 { q.top() } else { q.center().y + 1.0 }), pos2(q.right() - 1.0, if v == 0 { q.center().y - 1.0 } else { q.bottom() })); p.rect_filled(z, 3, hue(t.sides[v])); sign(&p, z.center(), t.why, INK);
                let y = ui.interact(q, ui.scope_id().with(("won", i)), Sense::click()).on_hover_cursor(CursorIcon::PointingHand); if y.on_hover_text(trf!("Round {}  {}\n{}{}", "{}라운드  {}\n{}{}", t.n, names[v], why(t.why), if matches!(t.why, 1 | 7) && !t.site.is_empty() { trf!(", site {}", ", {} 지점", t.site) } else { String::new() })).clicked() { acts.push(play(Some(t.live - 2.0 * d.rate), None)); } }
            ui.add_space(6.0);
        }
    }
    // What the signs mean.
    ui.add_space(6.0); let (h, _) = ui.allocate_exact_size(vec2(w, 22.0), Sense::hover()); let mut x = h.left() + grid; let y = h.center().y; let say = |x: &mut f32, t: &str| { let q = p.text(pos2(*x, y), Align2::LEFT_CENTER, t, plain(12.0), DIM); *x = q.right() + 16.0; };
    for (v, t) in [(8, tr!("Elimination", "섬멸")), (1, tr!("Bomb exploded", "폭발")), (7, tr!("Bomb defused", "해체")), (12, tr!("Time ran out", "시간 종료"))] { sign(&p, pos2(x + 4.0, y), v, DIM); x += 14.0; say(&mut x, t); }
    for k in 1..=5 { let (f, i) = shade(k); let q = Rect::from_center_size(pos2(x + 8.0, y), vec2(17.0, 17.0)); p.rect_filled(q, 3, f); p.text(q.center(), Align2::CENTER_CENTER, k, bold(11.0), i); x += 19.0; } x += 4.0; say(&mut x, tr!("Kill", "킬")); p.rect_filled(Rect::from_center_size(pos2(x + 6.0, y + 4.0), vec2(12.0, 2.0)), 0, HIT); x += 18.0; say(&mut x, tr!("Died", "사망"));
    // Scenes to begin with.
    if !s.best.is_empty() {
        ui.add_space(12.0); ui.label(egui::RichText::new(tr!("Best moments", "주요 장면")).font(bold(16.0))); ui.add_space(2.0);
        ui.horizontal_wrapped(|ui| { ui.set_width(w); ui.spacing_mut().item_spacing = vec2(8.0, 8.0); for b in &s.best {
            let (a, c) = (trf!("Round {}", "{}라운드", s.turns[b.turn].n), format!("{}  {}", b.name, b.text)); let (wa, wc) = (width(ui, &a, plain(12.0)), width(ui, &c, plain(14.0)).min(320.0)); let (q, y) = ui.allocate_exact_size(vec2(wa + wc + 36.0, 34.0), Sense::click()); let y = y.on_hover_cursor(CursorIcon::PointingHand);
            ui.painter().rect(q, 4, if y.hovered() { OVER } else { LIST }, Stroke::new(1.0, RULE), egui::StrokeKind::Inside); let p = ui.painter(); p.text(q.left_center() + vec2(12.0, 0.0), Align2::LEFT_CENTER, a, plain(12.0), DIM); line(p, q.left_center() + vec2(wa + 22.0, 0.0), 320.0, &c, plain(14.0), TEXT, Align2::LEFT_CENTER);
            if y.on_hover_text(tr!("Watch from this moment", "이 장면부터 보기")).clicked() { acts.push(play(Some((b.tick - 4.0 * d.rate).max(s.turns[b.turn].from)), Some(b.slot))); }
        } });
    }
    ui.add_space(24.0);
}

/// What a player did in a round, word for word.
fn told(ui: &mut Ui, d: &Demo, t: &Turn, r: &Row, c: &Cell) {
    ui.label(egui::RichText::new(trf!("Round {}  {}", "{}라운드  {}", t.n, r.name)).font(bold(13.0))); let at = |k: f64| clock(((d.round_at(k).map_or(115.0, |r| r.limit)) - (k - t.live) / d.rate).max(0.0)); let name = |s: i32| usize::try_from(s).ok().and_then(|s| d.players.get(s)).map_or("", |p| p.name.as_str());
    for k in &c.kills { let k = &d.kills[*k]; let mut how = vec![]; if k.hs { how.push(tr!("headshot", "헤드샷")); } if k.noscope { how.push(tr!("no-scope", "노스코프")); } if k.wall { how.push(tr!("wallbang", "관통")); } if k.smoke { how.push(tr!("through smoke", "연막 너머")); } if k.blind { how.push(tr!("while blind", "눈먼 채")); } ui.label(format!("{}  {}  {}{}", at(k.k), name(k.v), d.weapons.get(k.w).map_or("", |w| w.name.as_str()), if how.is_empty() { String::new() } else { format!("  {}", how.join(", ")) })); }
    if c.died { if let Some(k) = d.kills.iter().find(|k| k.v == r.slot as i32 && k.k >= t.from) { ui.colored_label(HIT, if k.a >= 0 && k.a != k.v { trf!("{}  killed by {}  {}", "{}  {}에게 사망  {}", at(k.k), name(k.a), d.weapons.get(k.w).map_or("", |w| w.name.as_str())) } else { trf!("{}  died", "{}  사망", at(k.k)) }); } } else if c.kills.is_empty() { ui.colored_label(DIM, tr!("Survived without a kill.", "킬 없이 살아남았습니다.")); }
    ui.colored_label(DIM, if c.kills.is_empty() { tr!("Click to watch this round through this player's eyes.", "누르면 이 라운드를 이 선수 시점으로 봅니다.") } else { tr!("Click to watch from 4 seconds before the first kill.", "누르면 첫 킬 4초 전부터 봅니다.") });
}
