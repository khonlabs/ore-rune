use std::sync::Condvar;
use std::time::Duration;

use super::*;

/// The most workers at once in these tests.
const AT_ONCE: usize = 4;

/// Holds every job until the test opens it, noting how many it holds.
#[derive(Default)]
struct Gate {
    open: Mutex<bool>,
    opened: Condvar,
    held: Mutex<usize>,
    holding: Condvar,
}

impl Gate {
    /// Waits until the gate holds `n` jobs.
    fn wait_holding(&self, n: usize) {
        let held = self.held.lock().unwrap();
        let (held, timeout) = self.holding.wait_timeout_while(held, Duration::from_secs(10), |held| *held < n).unwrap();
        assert!(!timeout.timed_out(), "the gate holds {} jobs, not {n}", *held);
    }

    fn open(&self) {
        *self.open.lock().unwrap() = true;
        self.opened.notify_all();
    }

    /// Holds a job until the gate opens.
    fn pass(&self) {
        *self.held.lock().unwrap() += 1;
        self.holding.notify_all();
        let open = self.open.lock().unwrap();
        drop(self.opened.wait_while(open, |open| !*open).unwrap());
        *self.held.lock().unwrap() -= 1;
    }
}

/// Workers that double each number once through `gate`, waking a channel the test waits on.
fn doubling(gate: Arc<Gate>) -> (Workers<u32, u32>, mpsc::Receiver<()>) {
    let (wake, woken) = mpsc::channel();
    let waker = Wake::default();
    waker.set(Arc::new(move || wake.send(()).unwrap_or(())));
    let workers = Workers::new("ore-test-worker", AT_ONCE, waker, move |n| {
        gate.pass();
        n * 2
    });
    (workers, woken)
}

/// Waits for `n` jobs to finish.
fn finished(workers: &Workers<u32, u32>, woken: &mpsc::Receiver<()>, n: usize) -> Vec<u32> {
    let mut done = Vec::new();
    while done.len() < n {
        woken.recv_timeout(Duration::from_secs(10)).expect("a finished job wakes the window");
        done.extend(workers.finished());
    }
    done.sort_unstable();
    done
}

#[test]
fn a_few_jobs_are_done_at_once_and_dropped_ones_never() {
    let gate = Arc::new(Gate::default());
    let (workers, woken) = doubling(gate.clone());
    for n in 0..10 {
        assert!(workers.ask(n).is_ok());
    }
    gate.wait_holding(AT_ONCE);
    assert_eq!(lock(&workers.queue).waiting.len(), 10 - AT_ONCE, "the rest wait their turn");

    // No longer needed: those still waiting are dropped, those under way finish.
    workers.drop_waiting(|_| true);
    gate.open();
    assert_eq!(finished(&workers, &woken, AT_ONCE), [0, 2, 4, 6], "the first asked, first done");

    // The workers stop once nothing waits; the next job asked for starts one again.
    assert!(workers.ask(21).is_ok());
    assert_eq!(finished(&workers, &woken, 1), [42]);
}

#[test]
fn workers_are_idle_once_what_came_of_every_job_is_taken_in() {
    let gate = Arc::new(Gate::default());
    let (workers, woken) = doubling(gate.clone());
    assert!(workers.is_idle(), "nothing was asked");
    for n in 0..AT_ONCE as u32 + 2 {
        assert!(workers.ask(n).is_ok());
    }
    gate.wait_holding(AT_ONCE);
    workers.drop_waiting(|_| true);
    assert!(!workers.is_idle(), "those under way are still to come");
    gate.open();
    assert_eq!(finished(&workers, &woken, AT_ONCE).len(), AT_ONCE);
    assert!(workers.is_idle(), "those dropped never come");

    // What is answered without a worker comes the same way.
    workers.answer(7);
    assert!(!workers.is_idle());
    assert_eq!(finished(&workers, &woken, 1), [7]);
    assert!(workers.is_idle());
}

#[test]
fn closing_waits_for_a_job_until_its_deadline_and_no_longer() {
    let gate = Arc::new(Gate::default());
    let (workers, _woken) = doubling(gate.clone());
    assert!(workers.ask(4).is_ok());
    gate.wait_holding(1);
    assert_eq!(workers.wait(rune::time::now() + Duration::from_millis(20)), None, "still under way");
    assert_eq!(workers.wait(rune::time::now()), None, "a deadline passed waits for nothing");

    gate.open();
    assert_eq!(workers.wait(rune::time::now() + Duration::from_secs(10)), Some(8));
    assert_eq!(workers.wait(rune::time::now() + Duration::from_secs(10)), None, "nothing is left to wait for");
}

#[test]
fn a_job_finished_before_its_deadline_passed_is_given_after_it() {
    let gate = Arc::new(Gate::default());
    let (workers, woken) = doubling(gate.clone());
    gate.open();
    assert!(workers.ask(4).is_ok());
    woken.recv_timeout(Duration::from_secs(10)).expect("a finished job wakes the window");
    assert_eq!(workers.wait(rune::time::now()), Some(8), "the wait was for another worker's");
}
