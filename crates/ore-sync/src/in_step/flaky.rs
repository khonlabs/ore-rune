//! A connection that breaks when it is told to: after so many more writes, before the last of them
//! reaches the server or after, so that what was asked may be done and never answered.

use std::io::{self, Read, Write};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use ore_net::stream::{Private, Wait};

/// When the connections that share it break.
#[derive(Clone, Debug, Default)]
pub(crate) struct Fuse {
    /// How many more times something is written before they do.
    left: Arc<Mutex<Option<usize>>>,
    /// How many connections it broke.
    broken: Arc<AtomicUsize>,
}

/// What the fuse makes of one thing written.
enum Fate {
    Goes,
    /// It reaches the server, whose answer never comes.
    GoesUnanswered,
    /// It never reaches the server.
    Lost,
}

impl Fuse {
    /// One that burns once, after `words` more words: the last is lost on its way there, or else on its
    /// way back.
    pub fn set_to(words: usize, lost_first: bool) -> Self {
        let fuse = Self::default();
        fuse.set(Some(words));
        fuse.broken.store(usize::from(lost_first), Ordering::Relaxed);
        fuse
    }

    /// Whether it broke what it was last set to break.
    pub fn has_burnt(&self) -> bool {
        self.left.lock().unwrap_or_else(PoisonError::into_inner).is_none()
    }

    pub fn set(&self, words: Option<usize>) {
        *self.left.lock().unwrap_or_else(PoisonError::into_inner) = words;
    }

    /// One more thing is written: the last of an even count is lost on its way, and of an odd one on
    /// its way back.
    fn burns(&self) -> Fate {
        let mut left = self.left.lock().unwrap_or_else(PoisonError::into_inner);
        match *left {
            None => Fate::Goes,
            Some(0 | 1) => {
                *left = None;
                if self.broken.fetch_add(1, Ordering::Relaxed).is_multiple_of(2) {
                    Fate::GoesUnanswered
                } else {
                    Fate::Lost
                }
            }
            Some(more) => {
                *left = Some(more - 1);
                Fate::Goes
            }
        }
    }
}

/// `connection`, until its fuse burns down.
pub(crate) struct Flaky<C> {
    connection: C,
    fuse: Fuse,
    is_broken: bool,
}

impl<C> Flaky<C> {
    pub fn new(connection: C, fuse: &Fuse) -> Self {
        Self { connection, fuse: fuse.clone(), is_broken: false }
    }

    fn broke() -> io::Error {
        io::Error::new(io::ErrorKind::ConnectionReset, "the way broke")
    }
}

impl<C: Read> Read for Flaky<C> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if self.is_broken { Err(Self::broke()) } else { self.connection.read(buf) }
    }
}

impl<C: Write + Read> Write for Flaky<C> {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        self.write_all(buf).map(|()| buf.len())
    }

    fn write_all(&mut self, buf: &[u8]) -> io::Result<()> {
        if self.is_broken {
            return Err(Self::broke());
        }
        match self.fuse.burns() {
            Fate::Goes => self.connection.write_all(buf),
            Fate::GoesUnanswered => {
                self.is_broken = true;
                self.connection.write_all(buf)?;
                self.connection.flush()?;
                // The server has done it once it answers.
                self.connection.read(&mut [0; 1 << 16])?;
                Ok(())
            }
            Fate::Lost => {
                self.is_broken = true;
                Err(Self::broke())
            }
        }
    }

    fn flush(&mut self) -> io::Result<()> {
        if self.is_broken { Ok(()) } else { self.connection.flush() }
    }
}

impl<C: Private> Private for Flaky<C> {}

impl<C: Wait> Wait for Flaky<C> {
    fn wait_up_to(&self, limit: Option<Duration>) -> io::Result<()> {
        self.connection.wait_up_to(limit)
    }
}
