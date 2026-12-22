//! Watching a [`DemoServer`](super::DemoServer): each change made to it elsewhere is news of its one
//! scope, the whole account. The watch waits on the server itself, so stopping it, or the server
//! starting to fail, ends the wait at once. A silent server ends it before it waits.

use std::sync::{Arc, Condvar, Mutex, PoisonError};

use ore_core::SyncScope;
use ore_net::stream::HangUp;

use super::{Server, lock};
use crate::{Unwatched, Watch, WatchHandle};

/// A watch of a [`DemoServer`](super::DemoServer).
pub struct DemoWatch {
    server: Arc<Mutex<Server>>,
    changed: Arc<Condvar>,
    /// How many changes made elsewhere it has heard of.
    heard: u64,
}

impl DemoWatch {
    /// A watch of `server`, woken by `changed`, which hears of what changes from now on.
    pub(super) fn new(server: Arc<Mutex<Server>>, changed: Arc<Condvar>) -> Self {
        let heard = lock(&server).outside;
        Self { server, changed, heard }
    }
}

impl Watch for DemoWatch {
    fn watch(&mut self, handle: &WatchHandle, news: &mut dyn FnMut(SyncScope)) -> Unwatched {
        // Woken while it holds the server, so that it is told even between looking and waiting.
        let (server, changed) = (self.server.clone(), self.changed.clone());
        handle.hang_up_with(HangUp::new(move || {
            let _held = lock(&server);
            changed.notify_all();
        }));
        let mut server = lock(&self.server);
        if server.silent {
            return Unwatched::Unsupported;
        }
        loop {
            if handle.is_stopped() {
                return Unwatched::Stopped;
            }
            // What changed before the server failed is news all the same.
            if server.outside != self.heard {
                self.heard = server.outside;
                drop(server);
                news(SyncScope::Account);
                server = lock(&self.server);
                continue;
            }
            if let Some(failure) = &server.failure {
                return Unwatched::Failed(failure.clone());
            }
            server = self.changed.wait(server).unwrap_or_else(PoisonError::into_inner);
        }
    }
}

#[cfg(test)]
mod tests;
