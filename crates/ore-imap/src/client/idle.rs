//! Waiting for the server to say what changes in the mailbox chosen, unasked (IDLE, RFC 2177): mail
//! arriving or going, flags changed from elsewhere. The wait ends as soon as the server says
//! anything, or once it has kept quiet long enough that the wait is to be renewed: a server lets
//! go of a client that keeps silent for 30 minutes.
//!
//! The quiet is waited out before a byte of the server's next response is read, so a wait that
//! ends in quiet loses nothing of what the server says next.

use std::io::{self, BufRead, Read, Write};
use std::time::Duration;

use ore_net::stream::Wait;

use super::{Client, Waited, said_bye};
use crate::response::{Data, Response};
use crate::{Error, reader};

impl<S: Read + Write + Wait> Client<S> {
    /// Waits for the server to say something of the mailbox chosen, unasked, for up to `renew`:
    /// what it said, in order, once the wait is over; none when it kept quiet throughout. A
    /// server that doesn't wait so is [unsupported](Error::Unsupported).
    pub fn idle(&mut self, renew: Duration) -> Result<Vec<Data>, Error> {
        self.capabilities()?;
        if !self.offers("IDLE") {
            return Err(Error::Unsupported("The server doesn’t say when mail comes.".to_owned()));
        }
        let tag = self.next_tag();
        let mut data = Vec::new();
        self.write(format!("{tag} IDLE\r\n").as_bytes())?;
        if let Waited::Done(done) = self.wait(&tag, &mut data)? {
            // The server wouldn't wait, or ended the wait itself at once.
            return self.finish(done, data).map(|answer| answer.data);
        }
        // What came before the server was ready to wait is news already.
        if data.is_empty() && self.heard_within(renew)? {
            match self.read()? {
                Response::Untagged(item) => {
                    self.learn(&item);
                    data.push(item);
                    // A server that says goodbye has let go: nothing more is said to it.
                    if let Some(why) = said_bye(&data) {
                        return Err(Error::Closed(why));
                    }
                }
                Response::Tagged { tag: answered, state } if answered == tag => {
                    return self.finish(state, data).map(|answer| answer.data);
                }
                Response::Tagged { tag: answered, .. } => {
                    return Err(Error::Garbled(format!("The server answered “{answered}”, which Ore never sent.")));
                }
                Response::Continue(_) => {
                    return Err(Error::Garbled("The server asked for more while it waited.".to_owned()));
                }
            }
        }
        self.write(b"DONE\r\n")?;
        match self.wait(&tag, &mut data)? {
            Waited::Done(done) => self.finish(done, data).map(|answer| answer.data),
            Waited::GoAhead => Err(Error::Garbled("The server asked for more once it stopped waiting.".to_owned())),
        }
    }

    /// Waits up to `limit` for the server to say something, reading none of it: false when it kept
    /// quiet throughout. Each read waits as long as before afterwards.
    fn heard_within(&mut self, limit: Duration) -> Result<bool, Error> {
        if !self.connection.buffer().is_empty() {
            return Ok(true);
        }
        self.connection.get_ref().wait_up_to(Some(limit)).map_err(reader::broken)?;
        // An empty buffer is the connection's end, which the read that follows tells of.
        let heard = self.connection.fill_buf().map(|_| ());
        self.connection.get_ref().wait_up_to(None).map_err(reader::broken)?;
        match heard {
            Ok(()) => Ok(true),
            Err(error) if matches!(error.kind(), io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut) => Ok(false),
            Err(error) => Err(reader::broken(error)),
        }
    }
}

#[cfg(test)]
mod tests;
