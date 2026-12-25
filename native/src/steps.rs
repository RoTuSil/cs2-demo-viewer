//! Work in small steps. Loading the next map goes on between two pictures, on the thread that draws, because only that one may talk to the graphics card.
//! The work is written like any other; now and then it calls `pause`, which gives the thread back when the time is up. Called from elsewhere the same functions simply wait.
use corosensei::{Coroutine, CoroutineResult, Yielder, stack::DefaultStack};
use std::cell::Cell;
use std::sync::mpsc::{Receiver, TryRecvError, channel};
use std::time::{Duration, Instant};

type Way = Yielder<(), ()>;
thread_local! {
    static BACK: Cell<*const Way> = const { Cell::new(std::ptr::null()) }; // where to go on a pause; set only while a step runs
    static UNTIL: Cell<Option<Instant>> = const { Cell::new(None) }; // no time: carry on to the end
}

pub struct Steps<T: 'static> { work: Coroutine<(), (), T, DefaultStack>, way: std::rc::Rc<Cell<*const Way>> }

impl<T: 'static> Steps<T> {
    pub fn new(work: impl FnOnce() -> T + 'static) -> std::io::Result<Steps<T>> {
        let way = std::rc::Rc::new(Cell::new(std::ptr::null()));
        let own = way.clone();
        Ok(Steps { work: Coroutine::with_stack(DefaultStack::new(4 << 20)?, move |y: &Way, ()| { own.set(y); BACK.set(y); work() }), way })
    }
    /// Goes on for about so long, or to the end without a time. Returns what came out once it is done; after that it must not be called again.
    pub fn step(&mut self, time: Option<Duration>) -> Option<T> {
        loop {
            BACK.set(self.way.get()); UNTIL.set(time.map(|t| Instant::now() + t));
            let r = self.work.resume(());
            BACK.set(std::ptr::null()); UNTIL.set(None);
            match r { CoroutineResult::Return(v) => return Some(v), CoroutineResult::Yield(()) => if time.is_some() { return None; } }
        }
    }
}

/// Whether the caller is part of work in steps that has only a little time.
pub fn hurried() -> bool { !BACK.get().is_null() && UNTIL.get().is_some() }
fn back() {
    let y = BACK.get();
    // The way back lies on the stack of the work that is running right now, so it is there for as long as this call.
    if !y.is_null() { unsafe { (*y).suspend(()); } }
}
/// A place where work can be left for a while. Returns whether it was: settings of the graphics card may have changed since.
pub fn pause() -> bool { let late = hurried() && UNTIL.get().is_some_and(|u| Instant::now() >= u); if late { back(); } late }
/// Leaves the work until after the next picture, for steps that keep the graphics card busy rather than this thread.
pub fn leave() -> bool { let h = hurried(); if h { back(); } h }
/// Waits until something has happened elsewhere.
pub fn until(mut done: impl FnMut() -> bool) { while !done() { if hurried() { back(); } else { std::thread::yield_now(); } } }
/// The next thing another thread has made, or nothing when it has ended.
pub fn next<T>(from: &Receiver<T>) -> Option<T> {
    loop { if !hurried() { return from.recv().ok(); } match from.try_recv() { Ok(v) => return Some(v), Err(TryRecvError::Disconnected) => return None, Err(TryRecvError::Empty) => back() } }
}
/// Has something worked out on another processor when there is little time here.
pub fn away<T: Send + 'static>(f: impl FnOnce() -> T + Send + 'static) -> T {
    if !hurried() { return f(); }
    let (tell, got) = channel();
    std::thread::spawn(move || { let _ = tell.send(f()); });
    next(&got).expect("work on another thread has failed")
}
