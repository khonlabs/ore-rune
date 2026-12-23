//! Work done on a few workers at once, in the order it was asked for: a message with a hundred
//! pictures on the web, or a list of senders from as many companies, doesn't open a hundred
//! connections at once. A worker starts when work waits and fewer than the most are at it, and
//! stops once nothing waits; what each finishes comes back to the window, which it wakes.

use std::cell::Cell;
use std::collections::VecDeque;
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use rune::time::Instant;

use super::wake::Wake;

/// Workers doing `J`obs, each finished as a `D`.
pub(crate) struct Workers<J, D> {
    /// The workers' thread name.
    name: &'static str,
    /// The most at work at once.
    at_once: usize,
    work: Arc<dyn Fn(J) -> D + Send + Sync>,
    queue: Arc<Mutex<Queue<J>>>,
    done: Sender<D>,
    finished: Receiver<D>,
    /// How many of the jobs asked have yet to be taken in, finished or not.
    unanswered: Cell<usize>,
    wake: Wake,
}

/// The jobs waiting for a worker, and how many workers are taking them.
struct Queue<J> {
    waiting: VecDeque<J>,
    workers: usize,
}

impl<J: Send + 'static, D: Send + 'static> Workers<J, D> {
    /// Up to `at_once` workers named `name`, each doing a job with `work`, waking the window
    /// through `wake` with what they finish.
    pub(crate) fn new(
        name: &'static str,
        at_once: usize,
        wake: Wake,
        work: impl Fn(J) -> D + Send + Sync + 'static,
    ) -> Self {
        let (done, finished) = mpsc::channel();
        let queue = Arc::new(Mutex::new(Queue { waiting: VecDeque::new(), workers: 0 }));
        Self { name, at_once, work: Arc::new(work), queue, done, finished, unanswered: Cell::new(0), wake }
    }

    /// Has `job` done after those asked before it, starting a worker when fewer than the most are
    /// at work. The job back when none is at work and none could start, so it won't be done.
    pub(crate) fn ask(&self, job: J) -> Result<(), J> {
        let mut queue = lock(&self.queue);
        if queue.workers < self.at_once {
            let worker = Worker {
                work: self.work.clone(),
                queue: self.queue.clone(),
                done: self.done.clone(),
                wake: self.wake.clone(),
            };
            // The worker takes its first job once this lets go of the queue, the job in it.
            match rune::task::spawn(self.name, move || worker.run()) {
                Ok(()) => queue.workers += 1,
                Err(_) if queue.workers == 0 => return Err(job),
                Err(_) => {}
            }
        }
        queue.waiting.push_back(job);
        self.unanswered.update(|jobs| jobs + 1);
        Ok(())
    }

    /// Has `done` come with the next look, as if a worker had finished it: what comes of a job that
    /// none could start, say.
    pub(crate) fn answer(&self, done: D) {
        // The other end is this one's own.
        if self.done.send(done).is_ok() {
            self.unanswered.update(|jobs| jobs + 1);
            self.wake.wake();
        }
    }

    /// Whether every job asked has been done, or dropped, and what came of it taken in.
    pub(crate) fn is_idle(&self) -> bool {
        self.unanswered.get() == 0
    }

    /// Drops the jobs still waiting that `unwanted` picks: no longer needed. Those under way
    /// finish.
    pub(crate) fn drop_waiting(&self, unwanted: impl Fn(&J) -> bool) {
        let mut queue = lock(&self.queue);
        let waiting = queue.waiting.len();
        queue.waiting.retain(|job| !unwanted(job));
        let dropped = waiting - queue.waiting.len();
        self.unanswered.update(|jobs| jobs - dropped);
    }

    /// What the workers finished since the last look.
    pub(crate) fn finished(&self) -> impl Iterator<Item = D> + '_ {
        self.finished.try_iter().inspect(|_| self.unanswered.update(|jobs| jobs - 1))
    }

    /// The next job a worker finishes, waiting for it until `deadline`, and past it no longer: one
    /// finished by then is given all the same. `None` when none is, at once where none was left to
    /// do. For the window closing, which has no later look to wait for.
    pub(crate) fn wait(&self, deadline: Instant) -> Option<D> {
        if self.is_idle() {
            return None;
        }
        let left = deadline.saturating_duration_since(rune::time::now());
        let done = self.finished.recv_timeout(left).ok()?;
        self.unanswered.update(|jobs| jobs - 1);
        Some(done)
    }
}

/// Takes jobs off the queue, one at a time, until none are waiting.
struct Worker<J, D> {
    work: Arc<dyn Fn(J) -> D + Send + Sync>,
    queue: Arc<Mutex<Queue<J>>>,
    done: Sender<D>,
    wake: Wake,
}

impl<J, D> Worker<J, D> {
    fn run(self) {
        while let Some(job) = self.next() {
            // Sending fails only once the window has gone, and with it anyone to work for.
            if self.done.send((self.work)(job)).is_err() {
                return;
            }
            self.wake.wake();
        }
    }

    /// The next job; `None` when none is waiting, this worker then no longer counted.
    fn next(&self) -> Option<J> {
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
fn lock<J>(queue: &Mutex<Queue<J>>) -> MutexGuard<'_, Queue<J>> {
    queue.lock().unwrap_or_else(PoisonError::into_inner)
}

#[cfg(test)]
mod tests;
