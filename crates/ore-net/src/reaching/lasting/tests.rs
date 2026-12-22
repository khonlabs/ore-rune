use std::io;

use ureq::unversioned::transport::LazyBuffers;

use super::*;

/// A connection no more goes out of, on which this is still to be read.
#[derive(Debug)]
struct Broken {
    buffers: LazyBuffers,
    said: Option<u8>,
}

impl Broken {
    fn saying(said: Option<u8>) -> Self {
        Self { buffers: LazyBuffers::new(8, 8), said }
    }
}

impl Transport for Broken {
    fn buffers(&mut self) -> &mut dyn Buffers {
        &mut self.buffers
    }

    fn transmit_output(&mut self, _: usize, _: NextTimeout) -> Result<(), Error> {
        Err(io::Error::from(io::ErrorKind::BrokenPipe).into())
    }

    fn await_input(&mut self, _: NextTimeout) -> Result<bool, Error> {
        let Some(said) = self.said.take() else { return Ok(false) };
        self.buffers.input_append_buf()[0] = said;
        self.buffers.input_appended(1);
        Ok(true)
    }

    fn is_open(&mut self) -> bool {
        true
    }
}

fn is_not_asked<T>(result: &Result<T, Error>) -> bool {
    matches!(result, Err(Error::Other(why)) if why.is::<NotAsked>())
}

#[test]
fn what_came_before_a_request_broke_off_is_read_and_then_it_was_not_asked() {
    let request = Going::default();
    let mut way = Lasting::new(Broken::saying(Some(b'4')), request.clone());
    request.set(true);
    assert!(way.transmit_output(1, NextTimeout::default()).is_ok());
    assert!(way.transmit_output(1, NextTimeout::default()).is_ok(), "the rest is let fall");
    assert!(matches!(way.await_input(NextTimeout::default()), Ok(true)));
    assert_eq!(way.buffers().input(), b"4");
    assert!(is_not_asked(&way.await_input(NextTimeout::default())));
    assert!(!way.is_open(), "it carries no other request");
}

#[test]
fn a_connection_that_breaks_once_a_request_went_says_nothing_of_it() {
    // TLS answers what its peer asks of it as the answer is read.
    let mut way = Lasting::new(Broken::saying(None), Going::default());
    let sent = way.transmit_output(1, NextTimeout::default());
    assert!(sent.is_err() && !is_not_asked(&sent), "the server may have done what was asked: {sent:?}");
}
