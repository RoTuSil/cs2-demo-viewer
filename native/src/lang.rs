//! The language of what is written on the screen: English, or Korean if that is chosen. Both stand side by side in the source.
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};

static KOREAN: AtomicBool = AtomicBool::new(false);
const FILE: &str = "cache/language.txt";

pub fn korean() -> bool { KOREAN.load(Relaxed) }
pub fn read(home: &Path) { KOREAN.store(std::fs::read_to_string(home.join(FILE)).is_ok_and(|s| s.trim() == "ko"), Relaxed); }
pub fn choose(home: &Path, korean: bool) { KOREAN.store(korean, Relaxed); if let Err(e) = std::fs::write(home.join(FILE), if korean { "ko" } else { "en" }) { eprintln!("{FILE}: {e}"); } }

/// A text in both languages, for tables that are fixed while compiling.
#[derive(Clone, Copy, PartialEq, Hash, Debug)]
pub struct Says(pub &'static str, pub &'static str);
impl Says { pub fn now(self) -> &'static str { if korean() { self.1 } else { self.0 } } }
impl std::fmt::Display for Says { fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result { f.write_str(self.now()) } }
impl std::ops::Deref for Says { type Target = str; fn deref(&self) -> &str { self.now() } }

/// What the game calls something, in both languages.
#[derive(Clone, Default, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Name(pub String, pub String);
impl std::ops::Deref for Name { type Target = str; fn deref(&self) -> &str { if korean() && !self.1.is_empty() { &self.1 } else { &self.0 } } }
impl<'de> serde::Deserialize<'de> for Name {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Name, D::Error> {
        #[derive(serde::Deserialize)] #[serde(untagged)] enum Way { Both(String, String), One(String) }
        Ok(match Way::deserialize(d)? { Way::Both(a, b) => Name(a, b), Way::One(a) => Name(a.clone(), a) })
    }
}

/// A text in English and Korean.
#[macro_export]
macro_rules! tr { ($en:literal, $ko:literal) => { if $crate::lang::korean() { $ko } else { $en } } }
/// The same with values in it, as `format!` has them.
#[macro_export]
macro_rules! trf { ($en:literal, $ko:literal $(, $($a:tt)*)?) => { if $crate::lang::korean() { format!($ko $(, $($a)*)?) } else { format!($en $(, $($a)*)?) } } }
