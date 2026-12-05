use std::sync::{Condvar, mpsc};
use std::time::Duration;

use super::*;

/// A web that holds every request until the test opens the gate, noting how many it holds.
#[derive(Default)]
struct Gate {
    open: Mutex<bool>,
    opened: Condvar,
    held: Mutex<usize>,
    holding: Condvar,
}

impl Gate {
    /// Waits until the gate holds `n` requests.
    fn wait_holding(&self, n: usize) {
        let held = self.held.lock().unwrap();
        let (held, timeout) = self.holding.wait_timeout_while(held, Duration::from_secs(10), |held| *held < n).unwrap();
        assert!(!timeout.timed_out(), "the gate holds {} requests, not {n}", *held);
    }

    fn open(&self) {
        *self.open.lock().unwrap() = true;
        self.opened.notify_all();
    }
}

impl Fetch for Gate {
    fn picture(&self, _: &str) -> Result<Vec<u8>, FetchError> {
        *self.held.lock().unwrap() += 1;
        self.holding.notify_all();
        let open = self.open.lock().unwrap();
        drop(self.opened.wait_while(open, |open| !*open).unwrap());
        *self.held.lock().unwrap() -= 1;
        Ok(vec![1])
    }
}

fn job(message: u64, source: u32) -> Job {
    Job { message: MessageId(message), source: SourceId(source), href: Href::parse("https://x.example/p.png").unwrap() }
}

/// A fetcher through `web`, waking a channel the test waits on.
fn fetcher(web: Arc<dyn Fetch>) -> (Fetcher, mpsc::Receiver<()>) {
    let (wake, woken) = mpsc::channel();
    let waker = Wake::default();
    waker.set(Arc::new(move || wake.send(()).unwrap_or(())));
    (Fetcher::new(web, waker), woken)
}

/// Waits for `n` pictures to come.
fn finished(fetcher: &Fetcher, woken: &mpsc::Receiver<()>, n: usize) -> Vec<Fetched> {
    let mut fetched = Vec::new();
    while fetched.len() < n {
        woken.recv_timeout(Duration::from_secs(10)).expect("a fetched picture wakes the window");
        fetched.extend(fetcher.finished());
    }
    fetched
}

#[test]
fn a_few_pictures_are_fetched_at_once_and_forgotten_ones_never() {
    let gate = Arc::new(Gate::default());
    let (fetcher, woken) = fetcher(gate.clone());
    for source in 0..10 {
        assert!(fetcher.fetch(job(1, source)));
    }
    gate.wait_holding(AT_ONCE);
    assert_eq!(lock(&fetcher.queue).waiting.len(), 10 - AT_ONCE, "the rest wait their turn");

    // The reader moved on: those still waiting are dropped, those under way finish.
    fetcher.forget(MessageId(1));
    gate.open();
    let fetched = finished(&fetcher, &woken, AT_ONCE);
    let mut sources: Vec<_> = fetched.iter().map(|fetched| fetched.source.0).collect();
    sources.sort();
    assert_eq!(sources, [0, 1, 2, 3], "the first asked, first fetched");
    assert!(fetched.iter().all(|fetched| fetched.message == MessageId(1) && fetched.bytes == Ok(vec![1])));

    // The workers stop once nothing waits; the next picture asked for starts one again.
    assert!(fetcher.fetch(job(2, 0)));
    let fetched = finished(&fetcher, &woken, 1);
    assert_eq!((fetched[0].message, fetched[0].source), (MessageId(2), SourceId(0)));
}
