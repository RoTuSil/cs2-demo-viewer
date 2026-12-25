//! Turns what is installed of the game into the files the viewer reads.
pub mod clips;
pub mod dress;
pub mod props;
pub mod fx;
pub mod ents;
pub mod looks;
pub mod map;
pub mod matl;
pub mod model;
pub mod objects;
pub mod models;
pub mod pack;
pub mod parts;
pub mod skins;
pub mod sounds;
pub mod svg;
pub mod text;

use crate::files::{GameFiles, find_game, game_version};
use anyhow::{Result, ensure};
use std::path::Path;

/// The data part of a file of the game.
pub fn kv_data(b: &[u8]) -> Option<crate::kv3::Kv> { crate::kv3::parse(crate::files::block(b, b"DATA")?).ok() }

/// Converts a map with everything that belongs to it.
pub fn whole(name: &str, out: &Path, tell: &dyn Fn(&str)) -> Result<()> {
    ensure!(name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_'), "bad map name");
    let game = find_game()?; let list = map::packages(&game, name);
    ensure!(game.join("csgo/maps").join(format!("{name}.vpk")).is_file(), tr!("The installed CS2 has no map {name}.", "설치된 CS2에 {name} 맵이 없습니다."));
    let files = GameFiles::open(&game, &list)?;
    let version = game_version(&game); let stamp = format!("{}.{version}", map::FORMAT);
    // The description comes last in every step: a map that was only half converted is converted again.
    for f in ["map", "ground", "probes", "collide", "mood"] { let _ = std::fs::remove_file(out.join(format!("{f}.json"))); }
    let r = map::convert(&files, &version, name, out, false, tell)?;
    let (_, _, ents) = map::world(&files, name)?;
    tell(tr!("Reading collision, floors, lighting and colours", "충돌면, 바닥, 조명, 색감을 읽는 중"));
    let ((a, b), (c, d)) = rayon::join(|| rayon::join(|| parts::collision(&files, &stamp, name, out), || parts::ground(&r, &stamp, out)), || rayon::join(|| parts::probes(&files, &ents, &stamp, name, out), || parts::mood(&files, &ents, &stamp, out)));
    tell(&trf!("{} collision faces, {} kinds of floor, {} zones of light for characters, colours {}", "충돌면 {}개, 바닥 {}종, 캐릭터 조명 {}구역, 색감 {}", a?, b?, c?, d?));
    Ok(())
}

/// Converts what all maps and demos share, unless it is there already.
pub fn shared(cache: &Path, tell: &dyn Fn(&str)) -> Result<()> {
    let game = find_game()?; let (files, version) = (GameFiles::open(&game, &[])?, game_version(&game));
    // Parts that are there already, from this version of the game, stay as they are.
    let old = |d: &str, f: &str, n: u32| !crate::library::fresh(&cache.join(d).join(f), n, &version);
    if old("models", "models.json", models::FORMAT) { models::convert(&files, &version, &cache.join("models"), tell)?; }
    if old("skins", "index.json", skins::FORMAT) { skins::convert(&files, &version, &cache.join("skins"), tell)?; }
    if old("sounds", "sounds.json", sounds::FORMAT) { sounds::convert(&files, &version, &cache.join("sounds"), tell)?; }
    if old("fx", "fx.json", fx::FORMAT) { fx::convert(&files, &version, &cache.join("fx"), tell)?; }
    Ok(())
}
