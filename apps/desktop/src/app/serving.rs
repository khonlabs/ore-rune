//! A worker of its own for each connection Ore holds to a service: an account's mail server or its
//! calendar service, for its syncing, its downloads or its searches. The worker holds the
//! connection and does the jobs sent it one at a time, in order, handing back what came of each and
//! waking the window. It ends once the window no longer waits for what it does, and wakes the
//! window once more as it goes, however it goes, so a worker that stopped is found stopped.

use std::io;
use std::ops::ControlFlow;
use std::sync::mpsc::{self, Receiver, Sender, TryRecvError};

use super::wake::Wake;

/// The window's end of a worker, which does jobs `J` and hands back what comes of them, `D`.
pub(crate) struct Worker<J, D> {
    jobs: Sender<J>,
    done: Receiver<D>,
}

/// A worker stopped on its own: it panicked, and with it went the job it was at.
#[derive(Debug)]
pub(crate) struct Stopped;

impl<J, D> Worker<J, D> {
    /// Hands it `job`, for once it is done with those handed before.
    pub(crate) fn hand(&self, job: J) -> Result<(), Stopped> {
        self.jobs.send(job).map_err(|_| Stopped)
    }

    /// The next of what came of its jobs, once it has come.
    pub(crate) fn take(&self) -> Result<Option<D>, Stopped> {
        match self.done.try_recv() {
            Ok(done) => Ok(Some(done)),
            Err(TryRecvError::Empty) => Ok(None),
            Err(TryRecvError::Disconnected) => Err(Stopped),
        }
    }
}

/// Starts a worker named `name`, holding `session`: it does each job sent it with `work`, one at a
/// time, hands back what came of it and wakes the window through `wake`, and wakes it once more as
/// it ends.
pub(crate) fn serve<S, J, D>(
    name: &str,
    session: Box<S>,
    wake: &Wake,
    mut work: impl FnMut(&mut S, J) -> D + Send + 'static,
) -> io::Result<Worker<J, D>>
where
    S: ?Sized + Send + 'static,
    J: Send + 'static,
    D: Send + 'static,
{
    stream(name, session, wake, move |session: &mut S, job: J, tell: &mut dyn FnMut(D)| tell(work(session, job)))
}

/// [`serve`], for work that hands back what comes of a job a piece at a time: `work` tells each
/// piece as it comes, and the window is woken for each.
pub(crate) fn stream<S, J, D>(
    name: &str,
    session: Box<S>,
    wake: &Wake,
    mut work: impl FnMut(&mut S, J, &mut dyn FnMut(D)) + Send + 'static,
) -> io::Result<Worker<J, D>>
where
    S: ?Sized + Send + 'static,
    J: Send + 'static,
    D: Send + 'static,
{
    let (jobs, asked) = mpsc::channel();
    let (finished, done) = mpsc::channel();
    let mut held = Held { session, finished, wake: Waking(wake.clone()) };
    rune::task::serve(name, asked, move |job| held.take(job, &mut work))?;
    Ok(Worker { jobs, done })
}

/// What a worker holds. As it ends, however it ends, these go in this order: the window, woken
/// last, finds what came of its jobs no longer coming.
struct Held<S: ?Sized, D> {
    session: Box<S>,
    finished: Sender<D>,
    wake: Waking,
}

impl<S: ?Sized, D> Held<S, D> {
    /// Does `job` with `work`, handing back each piece of what came of it and waking the window.
    fn take<J>(&mut self, job: J, work: &mut impl FnMut(&mut S, J, &mut dyn FnMut(D))) -> ControlFlow<()> {
        let Self { session, finished, wake } = self;
        let mut unheard = false;
        work(session.as_mut(), job, &mut |piece| {
            // Sending fails only once no one waits for what it does: the worker's done.
            match finished.send(piece) {
                Ok(()) => wake.0.wake(),
                Err(_) => unheard = true,
            }
        });
        if unheard { ControlFlow::Break(()) } else { ControlFlow::Continue(()) }
    }
}

/// Wakes the window when it goes, as well as when asked.
pub(crate) struct Waking(pub(crate) Wake);

impl Drop for Waking {
    fn drop(&mut self) {
        self.0.wake();
    }
}
