//! Draws the game's pictures that are made of outlines, large and smooth, and turns them into fields of distances, which stay sharp at any size.
use anyhow::{Result, ensure};
use glam::{Mat3, Vec2, vec2, vec3};

/// One filled shape: its rings, and whether rings within rings are holes. `dark`: it takes away from what lies below.
struct Shape { rings: Vec<Vec<Vec2>>, even: bool, dark: bool }

fn numbers(s: &str) -> Vec<f32> {
    let b = s.as_bytes(); let (mut out, mut i) = (vec![], 0);
    while i < b.len() {
        if !(b[i].is_ascii_digit() || matches!(b[i], b'-' | b'+' | b'.')) { i += 1; continue; } let from = i; let mut dot = b[i] == b'.'; i += 1;
        while i < b.len() && (b[i].is_ascii_digit() || b[i] == b'.' && !dot || matches!(b[i], b'e' | b'E') || matches!(b[i], b'-' | b'+') && matches!(b[i - 1], b'e' | b'E')) { dot |= b[i] == b'.'; i += 1; }
        if let Ok(x) = s[from..i].parse() { out.push(x); }
    } out
}
/// The outline of a path as straight pieces.
fn path(d: &str) -> Vec<Vec<Vec2>> {
    let mut rings: Vec<Vec<Vec2>> = vec![]; let (mut at, mut start, mut last, mut was) = (Vec2::ZERO, Vec2::ZERO, Vec2::ZERO, ' '); let mut rest = d;
    while let Some(i) = rest.find(|c: char| c.is_ascii_alphabetic() && c != 'e' && c != 'E') {
        let k = rest[i..].chars().next().unwrap(); rest = &rest[i + 1..]; let end = rest.find(|c: char| c.is_ascii_alphabetic() && c != 'e' && c != 'E').unwrap_or(rest.len()); let n = numbers(&rest[..end]); rest = &rest[end..];
        let (big, own) = (k.to_ascii_uppercase(), k.is_ascii_lowercase()); let size = match big { 'M' | 'L' | 'T' => 2, 'H' | 'V' => 1, 'C' => 6, 'S' | 'Q' => 4, 'A' => 7, _ => 0 };
        if big == 'Z' { at = start; was = 'Z'; continue; } if size == 0 { continue; }
        for (turn, v) in n.chunks_exact(size).enumerate() {
            let base = if own { at } else { Vec2::ZERO }; let p = |i: usize| base + vec2(v[i], v[i + 1]);
            if big == 'M' && turn == 0 { at = p(0); start = at; rings.push(vec![at]); was = 'M'; continue; } if was == 'Z' { rings.push(vec![at]); }
            let ring = rings.last_mut(); let Some(ring) = ring else { return rings }; let mut curve = |a: Vec2, b: Vec2, c: Vec2, from: Vec2| for i in 1..=24 { let t = i as f32 / 24.0; let u = 1.0 - t; ring.push(from * (u * u * u) + a * (3.0 * u * u * t) + b * (3.0 * u * t * t) + c * (t * t * t)); };
            match big {
                'M' | 'L' => { at = p(0); ring.push(at); } 'H' => { at.x = v[0] + base.x; ring.push(at); } 'V' => { at.y = v[0] + base.y; ring.push(at); }
                'C' => { let (a, b, c) = (p(0), p(2), p(4)); curve(a, b, c, at); last = b; at = c; }
                'S' => { let a = if matches!(was, 'C' | 'S') { at * 2.0 - last } else { at }; let (b, c) = (p(0), p(2)); curve(a, b, c, at); last = b; at = c; }
                'Q' | 'T' => { let q = if big == 'Q' { p(0) } else if matches!(was, 'Q' | 'T') { at * 2.0 - last } else { at }; let c = if big == 'Q' { p(2) } else { p(0) }; curve(at + (q - at) * (2.0 / 3.0), c + (q - c) * (2.0 / 3.0), c, at); last = q; at = c; }
                _ => { at = p(5); ring.push(at); }
            } was = big;
        }
    } rings
}
fn oval(c: Vec2, r: Vec2) -> Vec<Vec2> { (0..96).map(|i| { let a = i as f32 / 96.0 * std::f32::consts::TAU; c + r * vec2(a.cos(), a.sin()) }).collect() }

/// All shapes of a picture and its size. Masks and strokes are left out.
fn shapes(s: &str) -> (Vec<Shape>, Vec2) {
    let attr = |t: &str, n: &str| -> Option<String> { let i = t.find(&format!(" {n}=\"")).or_else(|| t.find(&format!("\t{n}=\"")))? + n.len() + 3; Some(t[i..].split('"').next()?.to_string()) };
    let (mut out, mut size, mut masked, mut turns) = (vec![], vec2(32.0, 32.0), false, vec![Mat3::IDENTITY]); let s = s.replace(['\n', '\r', '\t'], " ");
    for t in s.split('<').skip(1) {
        let t = t.split('>').next().unwrap_or(""); let tag = t.split([' ', '/']).find(|x| !x.is_empty()).unwrap_or(""); let closes = t.starts_with('/'); let one = |k: &str| attr(t, k).and_then(|v| numbers(&v).first().copied()).unwrap_or(0.0);
        if tag == "svg" && !closes { if let Some(v) = attr(t, "viewBox") { let v = numbers(&v); if v.len() == 4 { size = vec2(v[2], v[3]); } } }
        if tag == "mask" || tag == "defs" { masked = !closes; } if masked { continue; }
        let turn = attr(t, "transform").map(|m| numbers(&m)).filter(|m| m.len() == 6).map_or(Mat3::IDENTITY, |m| Mat3::from_cols(vec3(m[0], m[1], 0.0), vec3(m[2], m[3], 0.0), vec3(m[4], m[5], 1.0)));
        if tag == "g" { if closes { if turns.len() > 1 { turns.pop(); } } else if !t.ends_with('/') { turns.push(*turns.last().unwrap() * turn); } continue; } if closes { continue; }
        let mut rings = match tag { "path" => path(&attr(t, "d").unwrap_or_default()), "polygon" => vec![numbers(&attr(t, "points").unwrap_or_default()).chunks_exact(2).map(|p| vec2(p[0], p[1])).collect()], "circle" => vec![oval(vec2(one("cx"), one("cy")), Vec2::splat(one("r")))], "ellipse" => vec![oval(vec2(one("cx"), one("cy")), vec2(one("rx"), one("ry")))],
            "rect" => { let (a, b) = (vec2(one("x"), one("y")), vec2(one("width"), one("height"))); vec![vec![a, a + vec2(b.x, 0.0), a + b, a + vec2(0.0, b.y)]] } _ => continue };
        let m = *turns.last().unwrap() * turn; for p in rings.iter_mut().flatten() { *p = m.transform_point2(*p); }
        let fill = attr(t, "fill").unwrap_or_else(|| "white".into()); if fill == "none" { continue; } out.push(Shape { rings, even: attr(t, "fill-rule").is_some_and(|r| r == "evenodd"), dark: matches!(fill.as_str(), "black" | "#000" | "#000000") });
    } (out, size)
}

/// How much of every point of a square picture is covered. The drawing is moved so that it lies in the middle, `room` of the side being left free all around.
fn cover(shapes: &[Shape], side: usize, room: f32) -> Vec<f32> {
    let all = || shapes.iter().filter(|s| !s.dark).flat_map(|s| s.rings.iter().flatten()); let (lo, hi) = all().fold((Vec2::MAX, Vec2::MIN), |(a, b), p| (a.min(*p), b.max(*p))); let k = side as f32 * (1.0 - 2.0 * room) / (hi - lo).max_element().max(1e-6); let off = Vec2::splat(side as f32 / 2.0) - (lo + hi) / 2.0 * k;
    const ROWS: usize = 8; let mut out = vec![0.0f32; side * side];
    for s in shapes {
        let edges: Vec<(Vec2, Vec2)> = s.rings.iter().flat_map(|r| (0..r.len()).map(move |i| (r[i] * k + off, r[(i + 1) % r.len()] * k + off))).filter(|e| e.0.y != e.1.y).collect(); let mut mine = vec![0.0f32; side * side];
        for row in 0..side * ROWS {
            let y = (row as f32 + 0.5) / ROWS as f32; let mut cuts: Vec<(f32, i32)> = edges.iter().filter(|(a, b)| (a.y <= y) != (b.y <= y)).map(|(a, b)| (a.x + (b.x - a.x) * (y - a.y) / (b.y - a.y), if b.y > a.y { 1 } else { -1 })).collect(); cuts.sort_by(|a, b| a.0.total_cmp(&b.0));
            let mut wind = 0; for w in cuts.windows(2) { wind += w[0].1; if if s.even { wind & 1 == 0 } else { wind == 0 } { continue; } let (a, b) = (w[0].0.clamp(0.0, side as f32), w[1].0.clamp(0.0, side as f32)); let line = &mut mine[row / ROWS * side..(row / ROWS + 1) * side]; for x in a as usize..(b.ceil() as usize).min(side) { line[x] += (b.min(x as f32 + 1.0) - a.max(x as f32)).max(0.0) / ROWS as f32; } }
        }
        for (o, m) in out.iter_mut().zip(mine) { let m = m.min(1.0); *o = if s.dark { *o * (1.0 - m) } else { *o + m - *o * m }; }
    } out
}
/// Squares of the distances to the nearest point that is set, one line after the other.
fn nearest(f: &[f32]) -> Vec<f32> {
    let n = f.len(); let (mut v, mut z, mut k) = (vec![0usize; n], vec![0.0f32; n + 1], 0usize); z[0] = f32::NEG_INFINITY; z[1] = f32::INFINITY;
    for q in 1..n { loop { let p = v[k]; let s = ((f[q] + (q * q) as f32) - (f[p] + (p * p) as f32)) / (2.0 * (q as f32 - p as f32)); if s <= z[k] && k > 0 { k -= 1; continue; } if s > z[k] { k += 1; } v[k] = q; z[k] = s.max(f32::MIN); if k == 0 { z[0] = f32::NEG_INFINITY; } z[k + 1] = f32::INFINITY; break; } }
    let mut j = 0; (0..n).map(|q| { while z[j + 1] < q as f32 { j += 1; } let d = q as f32 - v[j] as f32; d * d + f[v[j]] }).collect()
}
fn distances(on: impl Fn(usize) -> bool, side: usize) -> Vec<f32> {
    let mut g: Vec<f32> = (0..side * side).map(|i| if on(i) { 0.0 } else { 1e12 }).collect();
    for x in 0..side { let l = nearest(&(0..side).map(|y| g[y * side + x]).collect::<Vec<_>>()); for y in 0..side { g[y * side + x] = l[y]; } } for y in 0..side { let l = nearest(&g[y * side..(y + 1) * side]); g[y * side..(y + 1) * side].copy_from_slice(&l); }
    g.into_iter().map(f32::sqrt).collect()
}

/// For every point of a picture with `side` points to each side how far it is within the drawing (above a half) or outside of it, the whole range being a quarter of the side.
pub fn field(b: &[u8], side: usize) -> Result<Vec<u16>> {
    let from = b.iter().position(|c| *c == b'<').unwrap_or(0); let text = String::from_utf8_lossy(&b[from..]); let (s, _) = shapes(&text); ensure!(!s.is_empty(), "no shapes"); let big = side * 2; let c = cover(&s, big, 0.14);
    let (out, inside) = (distances(|i| c[i] > 0.5, big), distances(|i| c[i] <= 0.5, big)); let near = |i: usize| if c[i] > 0.0 && c[i] < 1.0 { c[i] - 0.5 } else if c[i] > 0.5 { inside[i] - 0.5 } else { 0.5 - out[i] };
    Ok((0..side * side).map(|i| { let (x, y) = (i % side * 2, i / side * 2); let d = (0..4).map(|k| near((y + k / 2) * big + x + k % 2)).sum::<f32>() / 4.0; ((d / (big as f32 / 4.0) + 0.5).clamp(0.0, 1.0) * 65535.0).round() as u16 }).collect())
}

/// For checks: the drawing itself as a grey picture.
pub fn picture(b: &[u8], side: usize) -> Vec<u8> { let from = b.iter().position(|c| *c == b'<').unwrap_or(0); cover(&shapes(&String::from_utf8_lossy(&b[from..])).0, side, 0.08).into_iter().map(|x| (x.clamp(0.0, 1.0) * 255.0) as u8).collect() }
