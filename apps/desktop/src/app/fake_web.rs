//! The web as tests see it: nothing a test runs reaches the real one.

use std::collections::HashMap;
use std::sync::Mutex;

use ore_net::{Fetch, FetchError};

/// What is at a few addresses, and every address asked for.
#[derive(Default)]
pub(crate) struct FakeWeb {
    pages: HashMap<String, Vec<u8>>,
    asked: Mutex<Vec<String>>,
}

impl FakeWeb {
    /// A web with `bytes` at `url` and nothing else.
    pub(crate) fn with(url: &str, bytes: &[u8]) -> Self {
        Self::holding([(url.to_owned(), bytes.to_vec())])
    }

    /// A web with `pages`, each at its address, and nothing else.
    pub(crate) fn holding(pages: impl IntoIterator<Item = (String, Vec<u8>)>) -> Self {
        Self { pages: pages.into_iter().collect(), ..Self::default() }
    }

    /// Every address asked for, in order of address.
    pub(crate) fn asked(&self) -> Vec<String> {
        let mut asked = self.asked.lock().unwrap_or_else(|poisoned| poisoned.into_inner()).clone();
        asked.sort();
        asked
    }
}

impl Fetch for FakeWeb {
    fn picture(&self, url: &str) -> Result<Vec<u8>, FetchError> {
        self.asked.lock().unwrap_or_else(|poisoned| poisoned.into_inner()).push(url.to_owned());
        self.pages.get(url).cloned().ok_or(FetchError::Status(404))
    }
}
