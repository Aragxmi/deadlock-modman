//! Run slow work on other threads, and bring the result back to the interface.

use super::App;
use eframe::egui::Context;
use std::collections::VecDeque;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

use crate::service::lock;

type Done = Box<dyn FnOnce(&mut App) + Send>;
type Work = Box<dyn FnOnce() + Send>;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Lane {
    /// Short requests to GameBanana.
    Net,
    /// Pictures. The newest request goes first, because it is what the user sees.
    Image,
    /// Downloads and installs.
    Download,
    /// Changes to the mod files. One at a time, in order.
    Files,
    /// The search list. This can take a minute, so nothing else may wait for it.
    Index,
}

struct Queue {
    waiting: Mutex<VecDeque<Work>>,
    ready: Condvar,
    newest_first: bool,
    /// Work that waits or runs.
    count: AtomicUsize,
}

/// Can send a result to the interface from any thread.
#[derive(Clone)]
pub struct Post {
    tx: Sender<Done>,
    ctx: Context,
}

impl Post {
    pub fn send(&self, done: impl FnOnce(&mut App) + Send + 'static) {
        if self.tx.send(Box::new(done)).is_ok() {
            self.ctx.request_repaint();
        }
    }
}

pub struct Tasks {
    post: Post,
    rx: Receiver<Done>,
    lanes: [Arc<Queue>; 5],
}

impl Tasks {
    pub fn new(ctx: &Context) -> Self {
        let (tx, rx) = channel();
        let lane = |threads: usize, newest_first: bool| {
            let q = Arc::new(Queue { waiting: Mutex::default(), ready: Condvar::new(), newest_first, count: AtomicUsize::new(0) });
            for _ in 0..threads {
                let q = q.clone();
                std::thread::spawn(move || work_on(&q));
            }
            q
        };
        Self { post: Post { tx, ctx: ctx.clone() }, rx, lanes: [lane(4, false), lane(6, true), lane(2, false), lane(1, false), lane(2, false)] }
    }

    pub fn post(&self) -> Post {
        self.post.clone()
    }

    /// Run `work` on another thread, then `done` on the interface thread.
    pub fn run<T: Send + 'static>(&self, lane: Lane, work: impl FnOnce() -> T + Send + 'static, done: impl FnOnce(&mut App, T) + Send + 'static) {
        let post = self.post();
        let job: Work = Box::new(move || match catch_unwind(AssertUnwindSafe(work)) {
            Ok(result) => post.send(move |app| done(app, result)),
            Err(_) => post.send(App::work_failed),
        });
        let q = &self.lanes[lane as usize];
        q.count.fetch_add(1, Ordering::SeqCst);
        lock(&q.waiting).push_back(job);
        q.ready.notify_one();
    }

    pub fn next_done(&self) -> Option<Done> {
        self.rx.try_recv().ok()
    }

    pub fn files_busy(&self) -> bool {
        self.lanes[Lane::Files as usize].count.load(Ordering::SeqCst) > 0
    }

    /// Wait for changes to the mod files, so that the app never stops in the middle of one.
    pub fn finish_files(&self, installs: bool) {
        let start = Instant::now();
        let busy = |lane: Lane| self.lanes[lane as usize].count.load(Ordering::SeqCst) > 0;
        while (busy(Lane::Files) || installs && busy(Lane::Download)) && start.elapsed() < Duration::from_secs(20) {
            std::thread::sleep(Duration::from_millis(20));
        }
    }
}

fn work_on(q: &Queue) {
    loop {
        let mut waiting = lock(&q.waiting);
        let job = loop {
            let next = if q.newest_first { waiting.pop_back() } else { waiting.pop_front() };
            match next {
                Some(job) => break job,
                None => waiting = q.ready.wait(waiting).unwrap_or_else(std::sync::PoisonError::into_inner),
            }
        };
        drop(waiting);
        job();
        q.count.fetch_sub(1, Ordering::SeqCst);
    }
}
