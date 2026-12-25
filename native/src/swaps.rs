//! What somebody wants to see instead of what a demo has: other paints, knives, gloves and agents for single players. The demo itself stays as it is; whoever asks it what a player holds or wears gets the other thing.
use crate::demo::{Demo, Gloves, Item, Look, after};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap};
use std::path::Path;
use std::sync::Arc;

/// A paint with its pattern and wear, on whatever has the item number `def` (none for guns: they stay what they are). `bare`: without the stickers and the charm.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Paint { pub def: i32, pub kit: i32, pub seed: i32, pub wear: f32, pub bare: bool }
/// Everything that was changed about one player: guns by their kind, and agents by team.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Swap { pub guns: BTreeMap<i32, Paint>, pub knife: Option<Paint>, pub gloves: Option<Paint>, pub agents: BTreeMap<u8, i32> }
impl Swap {
    pub fn none(&self) -> bool { *self == Swap::default() }
    fn of(&self, eq: i32) -> Option<&Paint> { if eq == KNIFE { self.knife.as_ref() } else { self.guns.get(&eq) } }
}
pub const KNIFE: i32 = 405;

/// All of it for one demo, and what comes of it: the items in people's hands, by player and number, and those that lie on the ground, by their place in the list.
#[derive(Default, Clone)]
pub struct Swaps { list: BTreeMap<usize, Swap>, hands: HashMap<(usize, i32), Arc<Item>>, lying: HashMap<usize, Arc<Item>> }

/// Guns by the game's item numbers and by the parser's.
const KINDS: [(i32, i32); 35] = [(1, 4), (2, 6), (3, 5), (4, 2), (7, 303), (8, 308), (9, 309), (10, 302), (11, 311), (13, 301), (14, 205), (16, 304), (17, 104), (19, 106), (23, 107), (24, 105), (25, 204), (26, 103), (27, 203), (28, 206), (29, 201), (30, 7), (31, 401), (32, 1), (33, 101), (34, 102), (35, 202), (36, 3), (38, 310), (39, 307), (40, 306), (60, 305), (61, 9), (63, 8), (64, 10)];
pub fn def_of(eq: i32) -> i32 { KINDS.iter().find(|k| k.1 == eq).map_or(0, |k| k.0) }
fn kind_of(def: i32) -> i32 { if def >= 500 && def < 600 || [41, 42, 59].contains(&def) { KNIFE } else { KINDS.iter().find(|k| k.0 == def).map_or(0, |k| k.1) } }

type Book = BTreeMap<String, BTreeMap<String, Swap>>;
const FILE: &str = "swaps.json";
fn book(home: &Path) -> Book { std::fs::read(home.join(FILE)).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default() }

impl Demo {
    /// Whom a line in the file is about. Bots have no number.
    fn sign(&self, slot: usize) -> String { let p = &self.players[slot]; if p.steam.len() > 4 { p.steam.clone() } else { format!("bot {}", p.name) } }
    fn kind(&self, slot: usize, id: i32, k: f64) -> i32 { match self.items.get(&id).map_or(0, |i| kind_of(i.def)) { 0 => self.sample(k, slot).map_or(0, |o| self.eq(o.weapon)), e => e } }

    pub fn swap_of(&self, slot: usize) -> Swap { self.swaps.read().unwrap().list.get(&slot).cloned().unwrap_or_default() }
    pub fn swapped(&self) -> bool { !self.swaps.read().unwrap().list.is_empty() }

    /// Takes over what was chosen for this demo before.
    pub fn read_swaps(&mut self, home: &Path) {
        let Some(mut all) = book(home).remove(&self.meta.id) else { return };
        let list = (0..self.players.len()).filter_map(|s| Some((s, all.remove(&self.sign(s))?))).collect(); self.dress(list);
    }
    /// Changes what is seen of a player, and writes it down for the next time.
    pub fn set_swap(&self, home: &Path, slot: usize, s: Swap) -> std::io::Result<()> {
        if slot >= self.players.len() || s == self.swap_of(slot) { return Ok(()); }
        let mut list = self.swaps.read().unwrap().list.clone(); if s.none() { list.remove(&slot); } else { list.insert(slot, s); }
        let mut b = book(home); let mine: BTreeMap<String, Swap> = list.iter().map(|(p, s)| (self.sign(*p), s.clone())).collect(); if mine.is_empty() { b.remove(&self.meta.id); } else { b.insert(self.meta.id.clone(), mine); }
        self.dress(list);
        let part = home.join(format!("{FILE}.part")); std::fs::write(&part, serde_json::to_vec_pretty(&b)?)?; std::fs::rename(part, home.join(FILE))
    }

    fn dress(&self, list: BTreeMap<usize, Swap>) {
        let mut new = Swaps { list, ..Default::default() }; if new.list.is_empty() { *self.swaps.write().unwrap() = new; return; }
        // A painted gun belongs to whoever had it first. Plain ones are all the same to the demo, so they belong to whoever holds them.
        let mut first = HashMap::<i32, (f64, usize)>::new();
        for (p, l) in self.holds.iter().enumerate() { for h in l { let e = first.entry(h.i).or_insert((h.k, p)); if h.k < e.0 { *e = (h.k, p); } } }
        let owner = |id: i32| self.items.get(&id).filter(|i| i.kit != 0).and_then(|_| first.get(&id)).map(|f| f.1);
        let make = |id: i32, p: usize, eq: i32| -> Option<Arc<Item>> {
            let c = new.list.get(&p).and_then(|s| s.of(eq)).or_else(|| new.list.get(&owner(id)?)?.of(eq))?; let was = self.items.get(&id).map(|i| (**i).clone()).unwrap_or_default();
            Some(Arc::new(if eq == KNIFE { Item { def: c.def, kit: c.kit, seed: c.seed, wear: c.wear, st: was.st.filter(|_| was.def >= 500), ..Default::default() } }
                else { Item { kit: c.kit, seed: c.seed, wear: c.wear, mesh: 0, stickers: if c.bare { vec![] } else { was.stickers }, charm: if c.bare { vec![] } else { was.charm }, ..was } }))
        };
        let mut hands = HashMap::new();
        for (p, l) in self.holds.iter().enumerate() { for h in l { if !hands.contains_key(&(p, h.i)) { if let Some(i) = make(h.i, p, self.kind(p, h.i, h.k)) { hands.insert((p, h.i), i); } } } }
        let mut lying = HashMap::new();
        for (n, l) in self.lying.iter().enumerate() {
            let Some(at) = l.path.first() else { continue }; let eq = self.eq(l.w);
            // Whoever had it and stood closest when it fell.
            let near = (0..self.holds.len()).filter(|p| { let l_ = &self.holds[*p]; l_[..after(l_, l.k + 8.0)].iter().any(|h| h.i == l.i) }).filter_map(|p| { let o = self.sample(l.k - 2.0, p)?; Some(((o.x - at.s[0]).hypot(o.y - at.s[1]), p)) }).min_by(|a, b| a.0.total_cmp(&b.0));
            if let Some(i) = near.and_then(|(_, p)| make(l.i, p, eq)) { lying.insert(n, i); }
        }
        (new.hands, new.lying) = (hands, lying); *self.swaps.write().unwrap() = new;
    }

    fn held(&self, slot: usize, tick: f64) -> Option<i32> { let l = self.holds.get(slot)?; Some(l[..after(l, tick)].last()?.i) }
    /// The weapon in a player's hands with its looks: the one from the demo, unless something else was chosen.
    pub fn item_at(&self, slot: usize, tick: f64) -> Option<Arc<Item>> { let id = self.held(slot, tick)?; self.swaps.read().unwrap().hands.get(&(slot, id)).or(self.items.get(&id)).cloned() }
    /// The same for the `n`th of the weapons that lie about.
    pub fn item_lying(&self, n: usize) -> Option<Arc<Item>> { self.swaps.read().unwrap().lying.get(&n).or(self.items.get(&self.lying[n].i)).cloned() }
    /// Agent and gloves of a player at a tick.
    pub fn look_at(&self, slot: usize, tick: f64) -> Option<Look> {
        let was = self.looks.get(slot).and_then(|l| l[..after(l, tick)].last().or(l.first())).cloned(); let all = self.swaps.read().unwrap(); let Some(s) = all.list.get(&slot) else { return was };
        let mut l = was.unwrap_or(Look { k: tick, agent: String::new(), gloves: None });
        if let Some(a) = self.sample(tick, slot).and_then(|o| s.agents.get(&o.team)) { l.agent = format!("def-{a}"); }
        if let Some(g) = &s.gloves { l.gloves = Some(Gloves { def: g.def, kit: g.kit, seed: g.seed, wear: g.wear }); }
        Some(l)
    }

    /// The kinds of guns a player holds at some time in the demo, in the order in which they first come up, each with its own looks from the demo.
    pub fn guns_of(&self, slot: usize) -> Vec<(i32, Option<Arc<Item>>)> {
        let mut out: Vec<(i32, Option<Arc<Item>>)> = vec![];
        for h in self.holds.get(slot).into_iter().flatten() { let e = self.kind(slot, h.i, h.k); if (1..402).contains(&e) && !out.iter().any(|o| o.0 == e) { out.push((e, self.items.get(&h.i).cloned())); } }
        out
    }
    /// The knife and the gloves a player has in the demo itself.
    pub fn knife_of(&self, slot: usize) -> Option<Arc<Item>> { self.holds.get(slot)?.iter().filter_map(|h| self.items.get(&h.i)).find(|i| kind_of(i.def) == KNIFE).cloned() }
    pub fn gloves_of(&self, slot: usize) -> Option<Gloves> { self.looks.get(slot)?.iter().find_map(|l| l.gloves.clone()) }
}
