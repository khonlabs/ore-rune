//! Pictures fetched from the web on workers: at most [`AT_ONCE`] at a time, in the order asked,
//! so a message with a hundred pictures doesn't open a hundred connections at once.

use std::collections::VecDeque;
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use ore_core::MessageId;
use ore_core::document::{Href, SourceId};
use ore_net::{Fetch, FetchError};

use crate::app::wake::Wake;

/// The most pictures fetched at once.
const AT_ONCE: usize = 4;

/// A picture to fetch: picture `source` of `message`, at `href`.
pub(super) struct Job {
    pub(super) message: MessageId,
    pub(super) source: SourceId,
    pub(super) href: Href,
}

/// A picture fetched, or why it wasn't.
pub(super) struct Fetched {
    pub(super) message: MessageId,
    pub(super) source: SourceId,
    pub(super) bytes: Result<Vec<u8>, FetchError>,
}

pub(super) struct Fetcher {
    web: Arc<dyn Fetch>,
    queue: Arc<Mutex<Queue>>,
    done: Sender<Fetched>,
    finished: Receiver<Fetched>,
    wake: Wake,
}

/// The jobs waiting for a worker, and how many workers are taking them.
#[derive(Default)]
struct Queue {
    waiting: VecDeque<Job>,
    workers: usize,
}

impl Fetcher {
    pub(super) fn new(web: Arc<dyn Fetch>, wake: Wake) -> Self {
        let (done, finished) = mpsc::channel();
        Self { web, queue: Arc::default(), done, finished, wake }
    }

    /// Asks for `job`'s picture, starting a worker when fewer than [`AT_ONCE`] are at work. False
    /// when no worker is at work and none could start, so the picture won't come.
    pub(super) fn fetch(&self, job: Job) -> bool {
        let mut queue = lock(&self.queue);
        if queue.workers < AT_ONCE {
            let worker = Worker {
                web: self.web.clone(),
                queue: self.queue.clone(),
                done: self.done.clone(),
                wake: self.wake.clone(),
            };
            // The worker takes its first job once this lets go of the queue, the job in it.
            match rune::task::spawn("ore-fetch-picture", move || worker.run()) {
                Ok(()) => queue.workers += 1,
                Err(_) if queue.workers == 0 => return false,
                Err(_) => {}
            }
        }
        queue.waiting.push_back(job);
        true
    }

    /// Drops the jobs of `message` still waiting: the reader no longer needs its pictures.
    pub(super) fn forget(&self, message: MessageId) {
        lock(&self.queue).waiting.retain(|job| job.message != message);
    }

    /// The pictures fetched since the last look.
    pub(super) fn finished(&self) -> impl Iterator<Item = Fetched> + '_ {
        self.finished.try_iter()
    }
}

/// Takes jobs off the queue, one at a time, until none are waiting.
struct Worker {
    web: Arc<dyn Fetch>,
    queue: Arc<Mutex<Queue>>,
    done: Sender<Fetched>,
    wake: Wake,
}

impl Worker {
    fn run(self) {
        while let Some(job) = self.next() {
            let bytes = self.web.picture(job.href.as_str());
            // Sending fails only once the app has gone, and with it anyone to fetch for.
            if self.done.send(Fetched { message: job.message, source: job.source, bytes }).is_err() {
                return;
            }
            self.wake.wake();
        }
    }

    /// The next job; `None` when none is waiting, this worker then no longer counted.
    fn next(&self) -> Option<Job> {
        let mut queue = lock(&self.queue);
        let job = queue.waiting.pop_front();
        if job.is_none() {
            queue.workers -= 1;
        }
        job
    }
}

/// The queue, also after a worker panicked holding it: each change to it is a single step, so it
/// is never left half-changed.
fn lock(queue: &Mutex<Queue>) -> MutexGuard<'_, Queue> {
    queue.lock().unwrap_or_else(PoisonError::into_inner)
}

#[cfg(test)]
mod tests;
