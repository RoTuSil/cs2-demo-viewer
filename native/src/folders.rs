//! Where demos are looked for besides the game's own folders, and where what was read from them is kept. Both versions read `settings.json`.
use crate::demo::{Meta, STREAM_VERSION};
use anyhow::{Context, Result, bail, ensure};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

/// Folder made for parsed demos inside the one that was chosen, so that they never mix with somebody's own files.
const OWN: &str = "demoview";

#[derive(Serialize, Deserialize, Default, Clone, Debug)]
#[serde(default)]
pub struct Folders {
    pub demos: Vec<PathBuf>, pub parsed: Option<PathBuf>,
    /// Where parsed demos were kept before and may still wait to be moved.
    pub from: Vec<PathBuf>,
}

/// What the page about folders shows.
#[derive(Serialize, Default, Clone, Debug)]
pub struct View { pub game: Vec<(PathBuf, usize)>, pub demos: Vec<(PathBuf, usize, bool)>, pub parsed: PathBuf, pub files: usize, pub bytes: u64, pub free: u64, pub own: bool, pub missing: Option<PathBuf>, pub waiting: usize, pub left: usize, pub need: u64 }

fn usual(home: &Path) -> PathBuf { home.join("cache").join("demos") }
fn same(a: &Path, b: &Path) -> bool { let n = |p: &Path| p.to_string_lossy().replace('/', "\\").trim_end_matches('\\').to_lowercase(); n(a) == n(b) }
/// Whether a file is a parsed demo: its number, the version of the format, and nothing else.
fn is_parsed(name: &str) -> bool { let p: Vec<&str> = name.split('.').collect(); p.len() == 3 && p[2] == "bin" && p[0].len() == 16 && p[0].bytes().all(|c| c.is_ascii_hexdigit()) && p[1].strip_prefix('v').is_some_and(|v| !v.is_empty() && v.bytes().all(|c| c.is_ascii_digit())) }
fn parsed_in(dir: &Path) -> Vec<(PathBuf, u64)> { std::fs::read_dir(dir).into_iter().flatten().flatten().filter(|e| is_parsed(&e.file_name().to_string_lossy())).filter_map(|e| Some((e.path(), e.metadata().ok()?.len()))).collect() }

/// Free bytes of the disk a folder is on.
pub fn free(dir: &Path) -> u64 {
    use std::os::windows::ffi::OsStrExt;
    unsafe extern "system" { fn GetDiskFreeSpaceExW(dir: *const u16, mine: *mut u64, all: *mut u64, free: *mut u64) -> i32; }
    // Windows knows nothing of a folder that has yet to be made, so the nearest one above it is asked.
    let dir = dir.ancestors().find(|d| d.is_dir()).unwrap_or(dir);
    let (w, mut n): (Vec<u16>, u64) = (dir.as_os_str().encode_wide().chain([0]).collect(), 0);
    unsafe { GetDiskFreeSpaceExW(w.as_ptr(), &mut n, std::ptr::null_mut(), std::ptr::null_mut()); }
    n
}

/// Moves a file, also to another disk. It appears at its new place in one go.
pub fn shift(f: &Path, done: &Path) -> Result<()> {
    if std::fs::rename(f, done).is_ok() { return Ok(()); }
    let part = done.with_extension(format!("{}.part", std::process::id()));
    if let Err(e) = std::fs::copy(f, &part) { let _ = std::fs::remove_file(&part); return Err(e).context(tr!("The parsed files could not be moved", "파싱 파일을 옮기지 못했습니다")); }
    ensure!(part.metadata()?.len() == f.metadata()?.len(), tr!("The parsed files could not be moved", "파싱 파일을 옮기지 못했습니다"));
    std::fs::rename(&part, done)?; let _ = std::fs::remove_file(f);
    Ok(())
}

static WRITING: Mutex<()> = Mutex::new(());
impl Folders {
    pub fn read(home: &Path) -> Folders { std::fs::read(home.join("settings.json")).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default() }
    /// Changes the settings, starting from what the file holds now.
    fn change(home: &Path, f: impl FnOnce(&mut Folders)) -> Result<()> {
        let _one = WRITING.lock().unwrap();
        let mut s = Folders::read(home); f(&mut s);
        let (to, part) = (home.join("settings.json"), home.join(format!("settings.{}.part", std::process::id())));
        std::fs::write(&part, serde_json::to_string_pretty(&s)?)?; std::fs::rename(part, to).context(tr!("The settings could not be saved", "설정을 저장하지 못했습니다"))
    }

    /// Where a newly parsed demo goes. A disk that is not connected must not keep anybody from watching.
    pub fn place(&self, home: &Path) -> PathBuf { self.parsed.clone().filter(|p| p.is_dir() || std::fs::create_dir(p).is_ok()).unwrap_or_else(|| usual(home)) }
    /// All folders that may hold parsed demos.
    pub fn places(&self, home: &Path) -> Vec<PathBuf> { let mut l: Vec<PathBuf> = vec![]; for p in self.parsed.iter().chain(&self.from).chain([&usual(home)]) { if !l.iter().any(|q| same(p, q)) { l.push(p.clone()); } } l }
    /// Numbers of all demos that have been parsed.
    pub fn names(&self, home: &Path) -> HashSet<String> { let end = format!(".v{STREAM_VERSION}.bin"); self.places(home).iter().flat_map(|p| std::fs::read_dir(p).into_iter().flatten().flatten()).filter_map(|e| e.file_name().to_string_lossy().strip_suffix(&end).map(String::from)).collect() }
    pub fn find(&self, home: &Path, id: &str) -> Option<PathBuf> { self.places(home).into_iter().map(|p| p.join(format!("{id}.v{STREAM_VERSION}.bin"))).find(|p| p.is_file()) }

    pub fn view(home: &Path, list: &[Meta]) -> View {
        let list: Vec<Meta> = list.iter().filter(|m| !crate::library::is_take(m)).cloned().collect(); let list = &list[..];
        let s = Folders::read(home); let here = s.place(home); let files = parsed_in(&here);
        let within = |d: &Path| list.iter().filter(|m| m.file.starts_with(d)).count();
        let (left, need) = crate::parse_all::left(home, list);
        View {
            left, need,
            game: crate::library::game_dirs().into_iter().filter(|d| d.is_dir()).map(|d| { let n = list.iter().filter(|m| m.file.parent().is_some_and(|p| same(p, &d))).count(); (d, n) }).enumerate().filter(|(i, d)| *i == 0 || d.1 > 0).map(|d| d.1).collect(),
            demos: s.demos.iter().map(|d| (d.clone(), within(d), d.is_dir())).collect(),
            files: files.len(), bytes: files.iter().map(|f| f.1).sum(), free: free(&here), own: s.parsed.is_some(), missing: s.parsed.clone().filter(|p| !same(p, &here)),
            waiting: s.from.iter().filter(|f| !same(f, &here)).map(|f| parsed_in(f).len()).sum(), parsed: here,
        }
    }

    pub fn add(home: &Path, dir: &Path) -> Result<()> {
        ensure!(dir.is_absolute() && dir.is_dir(), tr!("There is no such folder.", "그런 폴더가 없습니다."));
        if crate::library::game_dirs().iter().any(|d| same(d, dir)) { bail!(tr!("The game's own folder is always searched. Please choose another one.", "게임 폴더는 항상 찾습니다. 다른 폴더를 골라 주세요.")); }
        let dir = PathBuf::from(dir.to_string_lossy().replace('/', "\\"));
        Folders::change(home, |s| if !s.demos.iter().any(|d| same(d, &dir)) { s.demos.push(dir); })
    }
    /// Stops looking there. The files stay where they are.
    pub fn remove(home: &Path, dir: &Path) -> Result<()> { Folders::change(home, |s| s.demos.retain(|d| !same(d, dir))) }

    /// Chooses another place for parsed demos, or the usual one again. `carry` then moves what is there already.
    pub fn keep_in(home: &Path, dir: Option<&Path>) -> Result<()> {
        let old = Folders::read(home); let now = old.place(home);
        let to = match dir {
            None => usual(home),
            Some(d) => { ensure!(d.is_absolute() && d.is_dir(), tr!("There is no such folder.", "그런 폴더가 없습니다.")); if d.file_name().is_some_and(|n| n.eq_ignore_ascii_case(OWN)) || same(d, &usual(home)) { d.to_path_buf() } else { PathBuf::from(d.to_string_lossy().replace('/', "\\")).join(OWN) } }
        };
        std::fs::create_dir_all(&to).context(tr!("That folder cannot be written to", "그 폴더에 쓸 수 없습니다"))?;
        let probe = to.join(format!("test.{}.part", std::process::id())); std::fs::write(&probe, b"x").context(tr!("That folder cannot be written to", "그 폴더에 쓸 수 없습니다"))?; let _ = std::fs::remove_file(probe);
        let need: u64 = old.places(home).iter().filter(|p| !same(p, &to)).flat_map(|p| parsed_in(p)).map(|f| f.1).sum();
        let apart = to.components().next() != now.components().next();
        if apart && free(&to) < need + (256 << 20) { let _ = std::fs::remove_dir(&to); bail!(trf!("There is not enough space. {:.1} GB are needed.", "공간이 부족합니다. {:.1}GB가 필요합니다.", (need + (256 << 20)) as f64 / 1e9)); }
        Folders::change(home, |s| {
            let mut from = s.places(home); from.retain(|p| !same(p, &to));
            s.from = from; s.parsed = if same(&to, &usual(home)) { None } else { Some(to) };
        })
    }

    /// Moves parsed demos to where they belong now, one by one. Whatever is not moved yet is still found; what was cut short goes on the next time.
    pub fn carry(home: &Path) -> Result<()> {
        static ONE: Mutex<()> = Mutex::new(());
        let Ok(_one) = ONE.try_lock() else { return Ok(()) };
        loop {
            let s = Folders::read(home); let to = s.place(home);
            if s.parsed.as_ref().is_some_and(|p| !same(p, &to)) { return Ok(()); } // not connected at the moment
            // Folders on disks that are not connected have to wait; those that are gone are done with.
            let Some(dir) = s.from.iter().find(|d| same(d, &to) || d.ancestors().last().is_some_and(Path::exists)).cloned() else { return Ok(()) };
            if !same(&dir, &to) {
                for (f, size) in parsed_in(&dir) {
                    // Somebody may choose yet another place meanwhile.
                    if !same(&Folders::read(home).place(home), &to) { break; }
                    let done = to.join(f.file_name().unwrap());
                    if done.metadata().is_ok_and(|m| m.len() == size) { let _ = std::fs::remove_file(&f); continue; }
                    shift(&f, &done)?;
                }
                if !same(&Folders::read(home).place(home), &to) { continue; }
                if dir.file_name().is_some_and(|n| n == OWN) { let _ = std::fs::remove_dir(&dir); } // only when nothing else is in it
                ensure!(parsed_in(&dir).is_empty(), tr!("Files that are in use are moved the next time you start.", "사용 중인 파일은 다음에 켤 때 옮깁니다."));
            }
            Folders::change(home, |s| s.from.retain(|d| !same(d, &dir)))?;
        }
    }
}

/// All demos in a folder and the folders in it, two levels down. The recycle bin and the like are left out.
pub fn demos_in(dir: &Path, deep: u32, out: &mut Vec<PathBuf>) {
    for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let (Ok(kind), name) = (e.file_type(), e.file_name().to_string_lossy().to_string()) else { continue };
        if kind.is_dir() { if deep > 0 && !name.starts_with(['$', '.']) { demos_in(&e.path(), deep - 1, out); } } else if name.to_lowercase().ends_with(".dem") { out.push(e.path()); }
    }
}
