//! What a player's hands are doing, from the numbers the game records, and which clips show it.
use crate::demo::{At, Demo, Event, after};

/// One thing the hands do. `first` is where it began when it goes on from the one before.
#[derive(Clone, Debug, Default)]
pub struct Act { pub k: f64, pub s: i32, pub h: Option<f32>, pub off: bool, pub n: u32, pub from: f64, pub end: Option<f64>, pub first: Option<usize>, pub last: Option<usize>, pub kind: &'static str }
impl At for Act { fn k(&self) -> f64 { self.k } }

fn kind(s: i32) -> &'static str {
    match s { 11 => "draw", 100 => "shoot", 101 => "shoot2", 102 => "dryfire", 103 => "prepare", 200 => "pin", 201 => "charge", 202 => "throw", 300 => "plant", 500 => "hit", 501 => "miss", 502 => "stab_hit", 503 => "stab_miss", 504 => "back", 505 => "stab_back", 800 => "reload", 802 => "reload_silent", 1000 => "look", 600 => "silencer_on", 601 => "silencer_off", _ => "" }
}
/// The second half of something: 801 ends the reload that 800 began. Screwing the silencer on or off is reported again when it is done.
fn goes_on(s: i32) -> Option<i32> { match s { 801 => Some(800), 803 => Some(802), 1001 => Some(1000), 600 | 601 => Some(s), _ => None } }
fn stays(k: &str) -> bool { matches!(k, "pin" | "charge" | "charge_mid" | "charge_low" | "plant") } // held at the last frame
fn at_once(k: &str) -> bool { matches!(k, "draw" | "draw_silenced" | "shoot" | "shoot2" | "shoot_empty" | "shoot2_empty") }
fn instead(k: &str) -> Option<&'static str> {
    Some(match k { "shoot2_empty" => "shoot_empty", "shoot_empty" | "shoot2" => "shoot", "reload_empty" | "reload_silent" => "reload", "draw_silenced" => "draw", "miss2" => "miss", "hit2" | "back" => "hit", "charge_mid" | "charge_low" => "charge", "charge" => "pin", "throw_low" => "throw", "stab_hit" => "stab_miss", "stab_back" => "stab_hit", "idle_empty" => "idle", _ => return None })
}
const FADE: f64 = 0.2;

/// Links an action to the one before it, as it arrives.
pub fn chain(list: &mut Vec<Act>, e: &Event) {
    let (s, me) = (e.s.as_i64().unwrap_or(0) as i32, list.len());
    let mut a = Act { k: e.k, s, h: (e.h != 0.0 || s == 201 || s == 202).then_some(e.h), off: e.off.as_bool().unwrap_or(e.off.as_f64().is_some_and(|x| x != 0.0)), n: list.last().map_or(1, |l| l.n + 1), from: e.k, kind: kind(s), ..Default::default() };
    if let Some(l) = list.last_mut() {
        l.end = Some(e.k);
        if goes_on(s).is_some_and(|b| l.s == b || l.s == s) { a.from = l.from; a.kind = l.kind; a.first = Some(l.first.unwrap_or(me - 1)); }
    }
    if let Some(f) = a.first { list[f].last = Some(me); }
    list.push(a);
}

/// The exact variant of every action: empty magazine, side of the swing, height of the throw.
pub fn settle(demo: &Demo, slot: usize, list: &mut [Act]) { for i in 0..list.len() { settle_one(demo, slot, list, i); } }
pub fn settle_one(demo: &Demo, slot: usize, list: &mut [Act], i: usize) {
    {
        if let Some(f) = list[i].first { list[i].kind = list[f].kind; return; }
        let a = &list[i];
        let (low, side) = (a.h.is_some_and(|h| h < 0.3), a.n & 1 == 0);
        let empty = || demo.sample(a.k, slot).is_some_and(|o| o.ammo == 0);
        list[i].kind = match a.s {
            11 => if a.off { "draw" } else { "draw_silenced" },
            100 => if empty() { "shoot_empty" } else { a.kind }, 101 => if empty() { "shoot2_empty" } else { a.kind },
            201 => if low { "charge_low" } else if a.h.is_some_and(|h| h < 0.7) { "charge_mid" } else { "charge" },
            202 => if low { "throw_low" } else { "throw" },
            500 => if side { "hit2" } else { "hit" }, 501 => if side { "miss2" } else { "miss" },
            800 => if empty() { "reload_empty" } else { "reload" },
            _ => a.kind,
        };
    }
}

/// Whether what a player held has left their hand: it has as soon as the thrown one is on its way.
pub fn thrown(demo: &Demo, slot: usize, tick: f64) -> bool {
    let Some(a) = demo.acts.get(slot).and_then(|l| l[..after(l, tick)].last()).filter(|a| a.s == 202) else { return false };
    let l = demo.events("nade"); let from = after(l, a.k - 1.0);
    let off = l[from..].iter().take_while(|e| e.k < a.k + demo.rate * 0.5).find(|e| e.p == slot as i32).map_or(a.k + demo.rate * 0.1, |e| e.k);
    tick >= off
}

/// Since when somebody draws back the hammer of their revolver, in seconds.
pub fn cocks(demo: &Demo, slot: usize, tick: f64) -> Option<f32> { let l = demo.acts.get(slot)?; let a = l[..after(l, tick)].last().filter(|a| a.s == 103)?; Some(((tick - a.k) / demo.rate) as f32).filter(|t| *t < 1.0) }

/// Whether the last shot came from the gun in the left hand.
pub fn left_hand(demo: &Demo, slot: usize, tick: f64) -> bool { demo.acts.get(slot).is_some_and(|l| l[..after(l, tick)].iter().rev().find(|a| matches!(a.s, 100..=102)).is_some_and(|a| a.s == 101)) }

/// How far the left arm is before the eyes of somebody who has been blinded, from 0 to 1. It goes up at once and comes down as soon as something can be seen again; it never stays halfway. Whoever shoots, reloads or draws needs that hand. `busy`: what the hands do.
pub fn shields(demo: &Demo, tick: f64, slot: usize, busy: &[Laid]) -> f32 {
    let Some(b) = demo.blinds.get(slot).and_then(|l| l[..l.partition_point(|b| b.k <= tick)].last()).filter(|b| tick < b.end) else { return 0.0 };
    let soft = |x: f64| { let x = x.clamp(0.0, 1.0); (x * x * (3.0 - 2.0 * x)) as f32 }; let left = b.s - (tick - b.k) / demo.rate; let up = soft((tick - b.first) / demo.rate / 0.17) * soft((left - 0.4) / 0.3); if up <= 0.0 { return 0.0; }
    // The hand is back on the gun before the next shot, and stays there for a moment after the last one.
    let l = demo.shots.get(slot).map_or(&[][..], |l| l); let n = after(l, tick); let shot = n.checked_sub(1).map_or(1.0, |i| soft(((tick - l[i].k) / demo.rate - 0.45) / 0.35)).min(l.get(n).map_or(1.0, |s| soft(((s.k - tick) / demo.rate - 0.06) / 0.24)));
    busy.iter().filter(|x| !x.kind.starts_with("shoot")).fold(up * shot, |a, x| a * (1.0 - x.w.clamp(0.0, 1.0)))
}

/// How much somebody looks at what they hold, from 0 to 1, for a lens that goes along: `long` seconds until it is there, and as long to get back.
/// Most of the time the key is only hit on the way to another weapon; what is broken off that soon does not count. `length`: seconds the clip takes with what is held at a moment.
pub fn admires(demo: &Demo, slot: usize, tick: f64, long: f64, length: &mut dyn FnMut(f64) -> f32) -> f32 {
    let Some(l) = demo.acts.get(slot).filter(|_| demo.sample(tick, slot).is_some_and(|o| o.alive)) else { return 0.0 }; let (now, rate) = (after(l, tick), demo.rate); let mut spans: Vec<(f64, f64, f64)> = vec![];
    for i in (now.saturating_sub(24)..(now + 6).min(l.len())).filter(|i| l[*i].s == 1000) { let a = &l[i];
        let end = a.end.unwrap_or(f64::INFINITY).min(a.k + length(a.k) as f64 * rate); if end <= a.k { continue; }
        let lead = if l.get(i + 1).is_some_and(|n| (100..=102).contains(&n.s) && n.k <= end) { 1.0 } else { 0.3 }; // whoever shoots is already looking at the other one
        match spans.last_mut() { Some(s) if a.k - s.1 < rate * 0.35 => (s.1, s.2) = (end, lead), _ => spans.push((a.k, end, lead)) } // pressed again, it goes on
    }
    let soft = |x: f64| { let x = x.clamp(0.0, 1.0); x * x * (3.0 - 2.0 * x) };
    spans.iter().filter(|s| s.1 - s.0 >= rate * 0.6).map(|s| soft((tick - s.0) / rate / long) * (1.0 - soft((tick - s.1) / rate / long + s.2))).fold(0.0, f64::max) as f32
}

/// How far somebody is from looking through a scope: 0 while they do, 1 a fifth of a second after it.
pub fn unscoped(demo: &Demo, tick: f64, slot: usize) -> f32 {
    let n = (demo.rate * 0.2).round().max(1.0) as i32; let free = (0..n).filter(|i| demo.sample(tick - *i as f64, slot).is_none_or(|o| !o.has(crate::demo::flag::SCOPED))).count() as f32 / n as f32; free * free * (3.0 - 2.0 * free)
}

/// Name of the clip that is there for a kind.
pub fn pick(has: &dyn Fn(&str) -> bool, kind: &'static str) -> Option<&'static str> {
    let mut k = Some(kind).filter(|k| !k.is_empty());
    while let Some(x) = k { if has(x) { return k; } k = instead(x); }
    None
}

/// A clip to lay over the idle pose: seconds into it, and how strongly.
#[derive(Clone, Debug)]
pub struct Laid { pub kind: &'static str, pub t: f32, pub w: f32, pub clip: String }

/// Seconds until the hands have changed over to something they do, as the game's own graph for the first person has them. A shot, a swing or a throw is there at once.
fn takes(k: &str, from_rest: bool) -> f64 {
    match k { "look" | "look_draw" => if from_rest { 0.4 } else { 0.65 }, k if k.starts_with("reload") || k.starts_with("silencer") || matches!(k, "plant" | "dryfire" | "prepare" | "pin") => 0.2, _ => 0.0 }
}
/// Slow at both ends.
fn ease(t: f64) -> f64 { if t < 0.5 { 2.0 * t * t } else { 1.0 - 2.0 * (1.0 - t) * (1.0 - t) } }

/// The same as `actions_at` for the hands in front of the camera. Whatever they did before goes on until they have changed over.
pub fn hands_at(demo: &Demo, slot: usize, tick: f64, length: &dyn Fn(&str) -> f32, again: &mut dyn FnMut(&str) -> Option<(f32, f32)>) -> Vec<Laid> {
    let mut out = Vec::new(); let Some(list) = demo.acts.get(slot) else { return out }; let (now, rate) = (after(list, tick), demo.rate);
    let mut newer: Option<usize> = None;
    for i in (0..now).rev().take(6) {
        let a = &list[i];
        // Halves of one action are one; the newer half already shows them.
        if newer.is_some_and(|n| list[n].first.is_some_and(|f| f == a.first.unwrap_or(i))) { newer = Some(i); continue; }
        newer = Some(i);
        let head = &list[a.first.unwrap_or(i)]; let age = (tick - head.k) / rate; let mut all_in = age > 0.65;
        if let Some(kind) = pick(&|k| length(k) > 0.0, a.kind) {
            let len = length(kind) as f64; let mut t = (tick - a.from) / rate;
            if kind.starts_with("reload") { if let Some((from, to)) = again(kind) {
                let (from, to) = (from as f64, to as f64); let last = head.last.map_or(a, |l| &list[l]); let all = (last.end.unwrap_or(f64::INFINITY) - a.from) / rate;
                if all > len && t > to { t = if all - t > len - to { from + (t - from) % (to - from) } else { len - (all - t).max(0.0) }; }
            } }
            // At rest means that whatever came before was over by then.
            let before = a.first.unwrap_or(i).checked_sub(1).map(|p| &list[p]); let rest = before.is_none_or(|b| pick(&|k| length(k) > 0.0, b.kind).is_none_or(|k| !stays(k) && (head.k - b.from) / rate > length(k) as f64 + 0.1));
            let long = takes(kind, rest); let into = if long > 0.0 { (age / long).min(1.0) } else { 1.0 }; all_in = into >= 1.0;
            let mut w = if kind.starts_with("look") { ease(into) } else { into };
            // The game calls an action done a tenth of a second before its end, and takes two to get back.
            if !stays(kind) { w *= ((len + 0.1 - t) / 0.2).clamp(0.0, 1.0); }
            if a.first.is_some() && a.s == 1001 { w *= (1.0 - (tick - a.k) / rate / 0.2).max(0.0); }
            if w > 0.001 { out.push(Laid { kind, t: t as f32, w: w as f32, clip: String::new() }); }
        }
        if all_in || a.s == 11 { break; }
    }
    out.reverse();
    out
}

/// Clips at a moment, oldest first. `length` gives the seconds of a clip or 0, `again` the part that repeats while shells go in.
pub fn actions_at(demo: &Demo, slot: usize, tick: f64, length: &dyn Fn(&str) -> f32, again: &mut dyn FnMut(&str) -> Option<(f32, f32)>) -> Vec<Laid> {
    let mut out = Vec::new();
    let Some(list) = demo.acts.get(slot) else { return out };
    let (now, rate) = (after(list, tick), demo.rate);
    for (n, i) in (0..now).rev().take(4).enumerate() {
        let (a, next, over) = (&list[i], list.get(i + 1), n > 0);
        // Continued actions are one; the newer half already shows them.
        if over && next.and_then(|x| x.first).is_some_and(|f| f == a.first.unwrap_or(i)) { continue; }
        let gone = if over { next.map_or(0.0, |x| (tick - x.k) / rate) } else { 0.0 };
        if gone > FADE { break; }
        if let Some(kind) = pick(&|k| length(k) > 0.0, a.kind) {
            let head = &list[a.first.unwrap_or(i)];
            let (len, age) = (length(kind) as f64, (tick - head.k) / rate);
            let (mut t, mut w) = ((tick - a.from) / rate, if at_once(kind) { 1.0 } else { (age / 0.08).min(1.0) });
            if kind.starts_with("reload") { if let Some((from, to)) = again(kind) {
                let (from, to) = (from as f64, to as f64);
                let last = head.last.map_or(a, |l| &list[l]);
                let all = (last.end.unwrap_or(f64::INFINITY) - a.from) / rate;
                if all > len && t > to { t = if all - t > len - to { from + (t - from) % (to - from) } else { len - (all - t).max(0.0) }; }
            } }
            if !stays(kind) { w *= ((len - t) / 0.15).clamp(0.0, 1.0); }
            if a.first.is_some() && a.s == 1001 { w *= (1.0 - (tick - a.k) / rate / 0.35).max(0.0); }
            w *= 1.0 - gone / FADE;
            if w > 0.001 { out.push(Laid { kind, t: t as f32, w: w as f32, clip: String::new() }); }
        }
        if a.s == 11 { break; } // nothing carries over from the weapon before
    }
    out.reverse();
    out
}

/// Calls `play(event, tick)` for every sound the hands make between two ticks. `list` gives the sounds of a kind of clip.
pub fn hand_sounds<'a>(demo: &Demo, slot: usize, from: f64, tick: f64, list: &dyn Fn(&str) -> Option<&'a Vec<(f32, String, i32)>>, length: &dyn Fn(&str) -> f32, play: &mut dyn FnMut(&'a (f32, String, i32), f64)) {
    let Some(acts) = demo.acts.get(slot) else { return };
    for i in (0..after(acts, tick)).rev() {
        let a = &acts[i];
        if a.from <= from - demo.rate * 9.0 { break; }
        if a.first.is_some() { continue; }
        if let Some(kind) = pick(&|k| list(k).is_some(), a.kind) {
            let (n, end) = (length(kind) as f64 * demo.rate, a.last.map_or(a, |l| &acts[l]).end.unwrap_or(f64::INFINITY));
            for e in list(kind).into_iter().flatten() { let at = a.from + e.0 as f64 * n; if at > from && at <= tick && at <= end { play(e, at); } }
        }
        if a.s == 11 { break; }
    }
}

/// The silencer is taken off.
pub fn bare_muzzle(demo: &Demo, slot: usize, tick: f64) -> bool { demo.acts.get(slot).and_then(|l| l[..after(l, tick)].last()).is_some_and(|a| a.off) }

/// CS2 only began to record what hands do in the summer of 2025. In demos from before, every action is there without its name; what else the demo tells is enough to find out most of them:
/// shots, throws and slashes, the magazine that is out, a change of weapon, the silencer, and the bomb. Only looks at the weapon and stabs that miss leave no trace.
pub fn recover(demo: &Demo, slot: usize, noted: &[Act]) -> Vec<Act> {
    let rate = demo.rate; let mut l: Vec<(f64, i32, f32)> = vec![]; let off = |k: f64| noted[..after(noted, k)].last().is_some_and(|a| a.off);
    let held = |k: f64| demo.sample(k, slot).filter(|o| o.alive).map(|o| o.weapon);
    // What was noted without a name is a change of weapon, or of its silencer.
    let mut before: Option<&Act> = None;
    for a in noted {
        let same = before.is_some_and(|b| b.off != a.off && held(b.k + 1.0).is_some_and(|w| held(a.k + 1.0) == Some(w) && matches!(demo.eq(w), 9 | 305)));
        if same { let s = if a.off { 601 } else { 600 }; l.push((a.k - rate * if demo.eq(held(a.k + 1.0).unwrap_or(0)) == 9 { 2.9 } else { 1.9 }, s, 0.0)); l.push((a.k, s, 0.0)); } else { l.push((a.k, 11, 0.0)); }
        before = Some(a);
    }
    let draws: Vec<f64> = l.iter().filter(|x| x.1 == 11).map(|x| x.0).collect(); let drawn = |k: f64| draws[..draws.partition_point(|d| *d <= k)].last().copied().unwrap_or(f64::NEG_INFINITY);
    let shots = demo.shots.get(slot).map_or(&[][..], |s| s); let mut left = false;
    for x in shots {
        match demo.eq(x.w) {
            405 => l.push((x.k, if demo.hurts.iter().flatten().any(|h| h.a == slot as i32 && (h.k - x.k).abs() <= 3.0 && demo.eq(h.w) == 405) { 500 } else { 501 }, 0.0)),
            501..=506 => {
                let n = demo.events("nade"); let how = n[after(n, x.k - 2.0)..].iter().take_while(|e| e.k < x.k + rate * 0.4).find(|e| e.p == slot as i32).and_then(|e| { let (a, b) = (e.path.first()?, e.path.get(1)?); let d = ((b[1] - a[1]).powi(2) + (b[2] - a[2]).powi(2) + (b[3] - a[3]).powi(2)).sqrt() as f64 / (b[0] - a[0]).max(1.0) as f64 * rate; Some(if d < 420.0 { 0.0 } else if d < 640.0 { 0.5 } else { 1.0 }) }).unwrap_or(1.0f32);
                let pin = (x.k - rate * 0.8).max(drawn(x.k - 1.0) + rate * 0.55); if pin < x.k - rate * 0.12 { l.push((pin, 200, 0.0)); } l.push((x.k, 202, how));
            }
            6 => { l.push((x.k, if left { 101 } else { 100 }, 0.0)); left = !left; }
            10 => { l.push((x.k - rate * 0.2, 103, 0.0)); l.push((x.k, 100, 0.0)); }
            _ if crate::zeus::empty(demo, x) => {}
            _ => l.push((x.k, 100, 0.0)),
        }
    }
    // Demos say nothing of a stab, unless it hurts somebody.
    for h in demo.hurts.iter().flatten().filter(|h| h.a == slot as i32 && demo.eq(h.w) == 405 && !shots.iter().any(|x| (x.k - h.k).abs() <= 3.0)) { l.push((h.k, if h.d > 90.0 { 505 } else { 502 }, 0.0)); }
    for (k, on) in demo.reloading(slot) { if on { l.push((k, 800, 0.0)); } else if drawn(k + 1.0) < k - 1.0 { l.push((k, 801, 0.0)); } }
    for (kind, s) in [("plant_begin", 300), ("plant_abort", 50)] { for e in demo.events(kind).iter().filter(|e| e.p == slot as i32) { l.push((e.k, s, 0.0)); } }
    l.sort_by(|a, b| a.0.total_cmp(&b.0).then((b.1 == 11).cmp(&(a.1 == 11))));
    let mut out = vec![]; for (k, s, h) in l { chain(&mut out, &Event { k, s: s.into(), h: if s == 202 { h.max(0.001) } else { 0.0 }, off: off(k).into(), ..Default::default() }); } out
}
/// For checks: how many of the actions a demo names are found without their names, and how many ticks they are apart in the middle.
pub fn compare(demo: &Demo) {
    let mut by = std::collections::BTreeMap::<i32, (u32, u32, Vec<f64>)>::new();
    for (slot, l) in demo.acts.iter().enumerate() {
        let mut bare: Vec<Act> = vec![]; let mut last = None; for a in l { let w = demo.sample(a.k + 1.0, slot).map(|o| o.weapon); if a.s == 11 || last != Some((w, a.off)) { bare.push(Act { k: a.k, off: a.off, ..Default::default() }); } last = Some((w, a.off)); }
        let made = recover(demo, slot, &bare);
        for a in l.iter().filter(|a| a.s != 50) { let e = by.entry(a.s).or_default(); e.0 += 1; if let Some(d) = made.iter().filter(|m| m.s == a.s).map(|m| (m.k - a.k).abs()).min_by(f64::total_cmp).filter(|d| *d < demo.rate * 0.3) { e.1 += 1; e.2.push(d); } }
    }
    for (s, (n, m, mut d)) in by { d.sort_by(f64::total_cmp); println!("{s:>5} {:<10} {n:>5} noted, {m:>5} found, {:.0} ticks apart", kind(s), d.get(d.len() / 2).copied().unwrap_or(0.0)); }
}
