//! Reads every demo that has not been read yet, several at a time, and stays out of the way of whoever is watching meanwhile.
use crate::demo::Meta;
use crate::folders::Folders;
use crate::library::{parsed, to_parse};
use std::os::windows::io::AsRawHandle;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering::Relaxed};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// What a parsed demo takes compared with the demo itself: measured over 41 of them.
const SHARE: f64 = 0.17;
/// So much of a disk stays free.
const SPARE: u64 = 3 << 30;

/// How many demos have not been read yet, and about how many bytes they will take once they are.
pub fn left(home: &Path, list: &[Meta]) -> (usize, u64) {
    let there = Folders::read(home).names(home);
    let l: Vec<&Meta> = list.iter().filter(|d| !there.contains(&d.id)).collect();
    (l.len(), (l.iter().map(|d| d.size).sum::<u64>() as f64 * SHARE) as u64)
}

pub struct All {
    pub all: usize, pub done: AtomicUsize, pub failed: AtomicUsize, pub over: AtomicBool, pub stop: AtomicBool, pub watching: AtomicBool, pub trouble: Mutex<String>,
    bytes: u64, read: AtomicU64, next: AtomicUsize, running: AtomicUsize, began: Instant, todo: Vec<Meta>, home: PathBuf, job: Job,
}

impl All {
    pub fn start(home: &Path, list: &[Meta], most: usize) -> Arc<All> {
        let there = Folders::read(home).names(home);
        let todo: Vec<Meta> = list.iter().filter(|d| !there.contains(&d.id)).take(most).cloned().collect();
        let lanes = (std::thread::available_parallelism().map_or(4, |n| n.get()) / 3).clamp(1, 5);
        let a = Arc::new(All { all: todo.len(), done: AtomicUsize::new(0), failed: AtomicUsize::new(0), over: AtomicBool::new(false), stop: AtomicBool::new(false), watching: AtomicBool::new(false), trouble: Mutex::default(), bytes: todo.iter().map(|d| d.size).sum(), read: AtomicU64::new(0), next: AtomicUsize::new(0), running: AtomicUsize::new(lanes), began: Instant::now(), todo, home: home.to_path_buf(), job: Job::new() });
        for lane in 0..lanes { let a = a.clone(); std::thread::spawn(move || { a.work(lane); if a.running.fetch_sub(1, Relaxed) == 1 { a.over.store(true, Relaxed); } }); }
        a
    }

    /// Seconds that are left, once enough has been read to tell.
    pub fn seconds(&self) -> Option<f64> {
        let (read, t) = (self.read.load(Relaxed), self.began.elapsed().as_secs_f64());
        (self.done.load(Relaxed) + self.failed.load(Relaxed) >= 5 && t > 10.0).then(|| t * self.bytes.saturating_sub(read) as f64 / read.max(1) as f64)
    }

    fn halt(&self, why: &str) { *self.trouble.lock().unwrap() = why.into(); self.stop.store(true, Relaxed); }

    fn work(&self, lane: usize) {
        loop {
            // The first goes on in any case; the others wait while somebody is watching or memory is short.
            while lane > 0 && !self.stop.load(Relaxed) && self.next.load(Relaxed) < self.todo.len() && (self.watching.load(Relaxed) || crate::short::ram() < 2 << 30) { std::thread::sleep(Duration::from_millis(300)); }
            if self.stop.load(Relaxed) { return; }
            let Some(d) = self.todo.get(self.next.fetch_add(1, Relaxed)) else { return };
            // Somebody may have opened it meanwhile, here or in another window.
            if parsed(&self.home, &d.id).is_some() { self.done.fetch_add(1, Relaxed); self.read.fetch_add(d.size, Relaxed); continue; }
            let done = to_parse(&self.home, &d.id);
            if crate::folders::free(done.parent().unwrap()) < SPARE { return self.halt(tr!("Stopped because the disk is nearly full. Choose another disk under \"Folders\".", "디스크 공간이 부족해서 멈췄습니다. \"폴더\"에서 다른 디스크를 고를 수 있습니다.")); }
            match self.one(d, &done) { Some(true) => { self.done.fetch_add(1, Relaxed); } Some(false) => { self.failed.fetch_add(1, Relaxed); } None => return }
            self.read.fetch_add(d.size, Relaxed);
        }
    }

    /// Reads one demo. None when it was told to stop.
    fn one(&self, d: &Meta, done: &Path) -> Option<bool> {
        let part = done.with_extension(format!("{}.all.part", std::process::id()));
        let mut good = false;
        // The current parser reads CS2 demos. Where it cannot, the last version that read both games may still know an old one.
        for exe in if d.game == "csgo" { vec!["parse-csgo.exe"] } else { vec!["parse-cs2.exe", "parse-csgo.exe"] } {
            let _ = std::fs::create_dir_all(part.parent().unwrap()); let Ok(f) = std::fs::File::create(&part) else { self.halt(tr!("The parsed file could not be saved.", "파싱한 파일을 저장하지 못했습니다.")); return None };
            // Without a window, and only with what the computer has to spare.
            let Ok(mut c) = Command::new(self.home.join("bin").join(exe)).arg(&d.file).stdin(Stdio::null()).stdout(f).stderr(Stdio::null()).creation_flags(0x0800_0000 | 0x40).spawn() else { break };
            self.job.take(&c);
            let begun = Instant::now();
            let code = loop {
                if self.stop.load(Relaxed) { let _ = c.kill(); let _ = c.wait(); let _ = std::fs::remove_file(&part); return None; }
                match c.try_wait() { Ok(Some(s)) => break s.code(), Err(_) => break None, Ok(None) => {} }
                if begun.elapsed() > Duration::from_secs(600) { let _ = c.kill(); let _ = c.wait(); break None; } // the older one can hang on demos it does not know
                std::thread::sleep(Duration::from_millis(50));
            };
            // A broken demo may give nothing but its heading: that is not worth keeping.
            if code == Some(0) && part.metadata().is_ok_and(|m| m.len() > 2000) {
                good = std::fs::rename(&part, done).is_ok() || done.is_file();
                // Another place may have been chosen meanwhile.
                let now = to_parse(&self.home, &d.id); if good && now != *done { let _ = crate::folders::shift(done, &now); }
            }
            if code != Some(4) { break; }
        }
        let _ = std::fs::remove_file(&part);
        Some(good)
    }
}

/// Whatever is started here ends when this program does, however it ends.
struct Job(usize);
unsafe extern "system" {
    fn CreateJobObjectW(a: *const u8, name: *const u16) -> usize;
    fn SetInformationJobObject(job: usize, class: i32, info: *const u8, size: u32) -> i32;
    fn AssignProcessToJobObject(job: usize, process: usize) -> i32;
    fn CloseHandle(h: usize) -> i32;
}
impl Job {
    fn new() -> Job {
        // JOBOBJECT_EXTENDED_LIMIT_INFORMATION on 64 bits: 144 bytes, the flags at 16. 0x2000: end all when the job is closed.
        let mut info = [0u64; 18]; info[2] = 0x2000;
        unsafe { let j = CreateJobObjectW(std::ptr::null(), std::ptr::null()); SetInformationJobObject(j, 9, info.as_ptr() as *const u8, 144); Job(j) }
    }
    fn take(&self, c: &std::process::Child) { unsafe { AssignProcessToJobObject(self.0, c.as_raw_handle() as usize); } }
}
impl Drop for Job { fn drop(&mut self) { unsafe { CloseHandle(self.0); } } }
