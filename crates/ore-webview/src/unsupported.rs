//! A system without a web view Ore shows pages in ([`crate::SUPPORTED`]): none opens, so Ore draws every
//! message.

use std::convert::Infallible;
use std::path::PathBuf;
use std::sync::Arc;

use raw_window_handle::HasWindowHandle;

use crate::{Error, Page, Pictures, ViewEvent};

/// The system's browser engine, which this system has none of.
#[derive(Debug)]
pub struct Engine;

impl Engine {
    pub fn new(_data: Option<PathBuf>) -> Self {
        Self
    }

    /// Never opens: [`Error::Unsupported`].
    pub fn open(
        &mut self,
        _parent: &impl HasWindowHandle,
        _pictures: Arc<dyn Pictures>,
        _told: impl Fn(ViewEvent) + 'static,
    ) -> Result<WebView, Error> {
        Err(Error::Unsupported)
    }
}

/// A web view, which this system never has.
pub struct WebView {
    never: Infallible,
}

impl WebView {
    pub fn show(&self, _page: &Page) -> Result<(), Error> {
        match self.never {}
    }

    pub fn set_scale(&self, _scale: f32) -> Result<(), Error> {
        match self.never {}
    }
}
