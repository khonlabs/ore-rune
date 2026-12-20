//! A system without a web view Ore shows pages in ([`crate::SUPPORTED`]): no page opens, so every
//! message is drawn.

use std::convert::Infallible;
use std::sync::Arc;

use raw_window_handle::HasWindowHandle;

use crate::{Error, Page, PageEvent, Pictures};

/// A page shown in a web view, which this system never has.
pub struct WebPage {
    never: Infallible,
}

impl WebPage {
    /// Never opens: [`Error::Unsupported`].
    pub fn open(
        _parent: &impl HasWindowHandle,
        _page: &Page,
        _pictures: Arc<dyn Pictures>,
        _told: impl Fn(PageEvent) + 'static,
    ) -> Result<Self, Error> {
        Err(Error::Unsupported)
    }

    pub fn set_zoom(&self, _zoom: f32) -> Result<(), Error> {
        match self.never {}
    }
}
