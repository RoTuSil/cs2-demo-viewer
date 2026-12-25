//! When the computer runs out of memory. Windows promises all programs together only so much (RAM and paging file). Once another program has taken most of it, the next wish of this one is refused, and a program in Rust ends right there without a word.
//! So this one looks at what is left and takes less while that is little (`gfx::free`, `Stage::relieve`), waits for a moment when it is refused something, and asks before it gives up.
use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering::SeqCst};

#[link(name = "kernel32")]
unsafe extern "system" {
    fn GlobalMemoryStatusEx(m: *mut u64) -> i32;
    fn VirtualAlloc(at: usize, n: usize, how: u32, may: u32) -> usize;
    fn VirtualFree(at: usize, n: usize, how: u32) -> i32;
    fn Sleep(ms: u32);
    fn GetCurrentProcess() -> isize;
    fn TerminateProcess(p: isize, code: u32) -> i32;
}
#[link(name = "user32")]
unsafe extern "system" { fn MessageBoxW(window: isize, text: *const u16, title: *const u16, kind: u32) -> i32; }

/// What other programs should still find when this one has taken all it wants.
pub const LEAVE: u64 = 3 << 30;
/// Below this much things are dropped that can be missed.
pub const LOW: u64 = 2 << 30;
/// Below this much it is about to go wrong.
pub const LAST: u64 = 1200 << 20;
/// Set aside at the start and given back when something is refused, so that there is enough to make room with.
const ASIDE: usize = 192 << 20;

static KEPT: AtomicUsize = AtomicUsize::new(0);
static REFUSED: AtomicBool = AtomicBool::new(false);
static ASKING: AtomicBool = AtomicBool::new(false);
/// Whether there was still something to give up the last time room was made.
static HOPE: AtomicBool = AtomicBool::new(true);
static WORDS: OnceLock<[Vec<u16>; 2]> = OnceLock::new();

fn status() -> [u64; 8] { let mut m = [0u64; 8]; m[0] = 64; unsafe { GlobalMemoryStatusEx(m.as_mut_ptr()); } m }
/// Bytes that Windows can still promise. With MOST in the environment (megabytes) as if there were only so much for this program, to try out what happens; `8000,5000,12` stands for 8000 at first and 5000 after 12 seconds.
pub fn left() -> u64 {
    static MOST: OnceLock<(std::time::Instant, Vec<u64>)> = OnceLock::new();
    let (begun, most) = MOST.get_or_init(|| (std::time::Instant::now(), std::env::var("MOST").map_or(vec![], |v| v.split(',').filter_map(|x| x.parse().ok()).collect())));
    let m = status()[4]; let most = match most[..] { [a] => a, [a, b, s] => if begun.elapsed().as_secs() < s { a } else { b }, _ => return m }; m.min(most.saturating_sub(crate::memory().0) << 20)
}
/// Bytes another process could use without pushing anything out.
pub fn ram() -> u64 { let m = status(); m[2].min(m[4]) }

/// `window`: somebody is there who can be asked.
pub fn begin(window: bool) {
    keep(); if !window { return; }
    let wide = |s: &str| s.encode_utf16().chain([0]).collect::<Vec<u16>>();
    let _ = WORDS.set([wide(tr!("The computer's memory is full, so it cannot go on.\n\nClose other programs and press \"Retry\" to continue.\n\"Cancel\" ends the Demo Viewer.", "컴퓨터의 메모리가 가득 차서 더 진행할 수 없습니다.\n\n다른 프로그램을 닫고 \"다시 시도\"를 누르면 이어서 진행합니다.\n\"취소\"를 누르면 데모 상영실을 끝냅니다.")), wide(tr!("Demo Viewer", "데모 상영실"))]);
}
fn keep() { if KEPT.load(SeqCst) == 0 { let at = unsafe { VirtualAlloc(0, ASIDE, 0x3000, 4) }; if at != 0 && KEPT.compare_exchange(0, at, SeqCst, SeqCst).is_err() { unsafe { VirtualFree(at, 0, 0x8000); } } } }

/// Whether something has been refused since the last `settle`.
pub fn refused() -> bool { REFUSED.load(SeqCst) }
/// To be called when room has been made, or there is plenty again. `more`: there may be more to give up.
pub fn settle(more: bool) { REFUSED.store(false, SeqCst); HOPE.store(more, SeqCst); if left() > LEAVE + (1 << 30) { keep(); } }
/// Whether work that can wait should do so, because somebody is making room.
pub fn tight() -> bool { refused() || HOPE.load(SeqCst) && left() < LAST }

#[cold]
#[inline(never)]
fn again(n: usize, get: &dyn Fn() -> *mut u8) -> *mut u8 {
    // Nobody can have that much, and whoever asks for it reckons with a no.
    if n > 8 << 30 { return std::ptr::null_mut(); }
    loop {
        REFUSED.store(true, SeqCst);
        let at = KEPT.swap(0, SeqCst); if at != 0 { unsafe { VirtualFree(at, 0, 0x8000); } }
        for _ in 0..160 { let p = get(); if !p.is_null() { return p; } unsafe { Sleep(25); } }
        if !ask(n) { return std::ptr::null_mut(); }
    }
}
/// Returns whether to try once more.
fn ask(n: usize) -> bool {
    // One question is enough for all threads.
    if ASKING.swap(true, SeqCst) { while ASKING.load(SeqCst) { unsafe { Sleep(50); } } return true; }
    static NOTED: AtomicBool = AtomicBool::new(false);
    if !NOTED.swap(true, SeqCst) { let when = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |t| t.as_secs()); crate::note_crash(&format!("{when} out of memory: {n} bytes refused, {} MB left on the computer, {:?} MB held here\n", status()[4] >> 20, crate::memory())); }
    // Try again and cancel, with a warning sign, before all other windows.
    let yes = WORDS.get().map(|w| unsafe { MessageBoxW(0, w[0].as_ptr(), w[1].as_ptr(), 0x5_0035) } == 4);
    if yes == Some(false) { unsafe { TerminateProcess(GetCurrentProcess(), 3); } }
    ASKING.store(false, SeqCst); yes == Some(true)
}

/// The ordinary memory of the program, except that a no is not the last word.
pub struct Patient;
unsafe impl GlobalAlloc for Patient {
    unsafe fn alloc(&self, l: Layout) -> *mut u8 { let p = unsafe { System.alloc(l) }; if p.is_null() { again(l.size(), &|| unsafe { System.alloc(l) }) } else { p } }
    unsafe fn alloc_zeroed(&self, l: Layout) -> *mut u8 { let p = unsafe { System.alloc_zeroed(l) }; if p.is_null() { again(l.size(), &|| unsafe { System.alloc_zeroed(l) }) } else { p } }
    unsafe fn dealloc(&self, p: *mut u8, l: Layout) { unsafe { System.dealloc(p, l) } }
    unsafe fn realloc(&self, old: *mut u8, l: Layout, n: usize) -> *mut u8 { let p = unsafe { System.realloc(old, l, n) }; if p.is_null() { again(n, &|| unsafe { System.realloc(old, l, n) }) } else { p } }
}
