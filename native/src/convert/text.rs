//! The written forms of KeyValues: the third kind, as it stands inside other files, and the old one of the item list.
use crate::kv3::Kv;
use std::collections::HashMap;

/// Reads KeyValues3 as text.
pub fn kv3(t: &str) -> Kv {
    let b = t.as_bytes(); let mut p = t.find("-->").map_or(0, |i| i + 3);
    value(b, &mut p)
}
fn skip(b: &[u8], p: &mut usize) { loop { while *p < b.len() && (b[*p].is_ascii_whitespace() || b[*p] == b',') { *p += 1; } if b[*p.min(&mut b.len().clone())..].starts_with(b"//") { while *p < b.len() && b[*p] != b'\n' { *p += 1; } } else { return; } } }
fn string(b: &[u8], p: &mut usize) -> String {
    if b[*p..].starts_with(b"\"\"\"") { *p += 3; let from = *p; while *p < b.len() && !b[*p..].starts_with(b"\"\"\"") { *p += 1; } let s = String::from_utf8_lossy(&b[from..*p]).trim_matches('\n').to_string(); *p = (*p + 3).min(b.len()); return s; }
    let mut s = vec![]; *p += 1;
    while *p < b.len() && b[*p] != b'"' { if b[*p] == b'\\' && *p + 1 < b.len() { *p += 1; } s.push(b[*p]); *p += 1; }
    *p += 1;
    String::from_utf8_lossy(&s).into()
}
fn word<'a>(b: &'a [u8], p: &mut usize) -> &'a str { let a = *p; while *p < b.len() && !b[*p].is_ascii_whitespace() && !b",=[]{}".contains(&b[*p]) { *p += 1; } std::str::from_utf8(&b[a..*p]).unwrap_or("") }
fn value(b: &[u8], p: &mut usize) -> Kv {
    skip(b, p);
    match b.get(*p) {
        None => Kv::Null,
        Some(b'"') => Kv::Text(string(b, p)),
        Some(b'[') => { *p += 1; let mut l = vec![]; loop { skip(b, p); match b.get(*p) { None => break, Some(b']') => { *p += 1; break; } _ => l.push(value(b, p)) } } Kv::List(l) }
        Some(b'{') => { *p += 1; let mut m = HashMap::new(); loop { skip(b, p); match b.get(*p) { None => break, Some(b'}') => { *p += 1; break; } Some(b'"') => { let k = string(b, p); skip(b, p); *p += 1; m.insert(k, value(b, p)); } _ => { let at = *p; let k = word(b, p).to_string(); skip(b, p); if b.get(*p) == Some(&b'=') { *p += 1; } if *p == at { *p += 1; continue; } m.insert(k, value(b, p)); } } } Kv::Map(m) }
        Some(b'#') if b.get(*p + 1) == Some(&b'[') => { while *p < b.len() && b[*p] != b']' { *p += 1; } *p += 1; Kv::Null }
        _ => {
            let at = *p; let w = word(b, p);
            if let Some(i) = w.find(":\"") { *p = at + i + 1; return Kv::Text(string(b, p)); } // resource_name:"..."
            if w.is_empty() { *p += 1; return Kv::Null; }
            match w { "true" => Kv::Bool(true), "false" => Kv::Bool(false), "null" => Kv::Null, _ => w.parse().map(Kv::Float).unwrap_or_else(|_| Kv::Text(w.into())) }
        }
    }
}

/// Valve's older text: words in pairs, or a word and a block. Blocks of the same name are put together, as the game does, and everything keeps its order.
#[derive(Default, Debug)]
pub struct Node { pub text: String, pub kids: Vec<(String, Node)>, place: HashMap<String, usize> }
impl Node {
    pub fn get(&self, k: &str) -> Option<&Node> { self.place.get(k).map(|i| &self.kids[*i].1) }
    pub fn str(&self, k: &str) -> Option<&str> { self.get(k).map(|n| n.text.as_str()) }
    fn child(&mut self, k: &str) -> &mut Node { let i = *self.place.entry(k.to_string()).or_insert_with(|| { self.kids.push((k.into(), Node::default())); self.kids.len() - 1 }); &mut self.kids[i].1 }
}
pub fn keyvalues(t: &str) -> Node {
    fn token<'a>(b: &'a [u8], p: &mut usize) -> Option<(std::borrow::Cow<'a, str>, bool)> {
        loop {
            while *p < b.len() && b[*p].is_ascii_whitespace() { *p += 1; }
            if b[(*p).min(b.len())..].starts_with(b"//") { while *p < b.len() && b[*p] != b'\n' { *p += 1; } continue; }
            break;
        }
        let c = *b.get(*p)?;
        if c == b'{' || c == b'}' { *p += 1; return Some((if c == b'{' { "{" } else { "}" }.into(), true)); }
        if c == b'"' { let a = *p + 1; *p = a; while *p < b.len() && b[*p] != b'"' { if b[*p] == b'\\' { *p += 1; } *p += 1; } let s = String::from_utf8_lossy(&b[a..(*p).min(b.len())]); *p += 1; return Some((s, false)); }
        let a = *p; while *p < b.len() && !b[*p].is_ascii_whitespace() && !b"\"{}".contains(&b[*p]) { *p += 1; }
        Some((String::from_utf8_lossy(&b[a..*p]), false))
    }
    fn fill(n: &mut Node, b: &[u8], p: &mut usize) { while let Some((k, mark)) = token(b, p) { if mark { if k == "}" { return; } continue; } match token(b, p) { Some((v, true)) if v == "{" => fill(n.child(&k), b, p), Some((_, true)) => return, Some((v, false)) => n.child(&k).text = v.into(), None => return } } }
    let (mut root, mut p) = (Node::default(), 0);
    fill(&mut root, t.trim_start_matches('\u{feff}').as_bytes(), &mut p);
    root
}
