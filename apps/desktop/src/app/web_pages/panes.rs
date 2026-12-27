//! The web views the reader's pages show in, each in a host the reader places where its page goes. A page
//! holds the one it shows in until it is let go of, and the next page takes it from there.
//!
//! The system makes a web view on the window's thread, which draws nothing meanwhile: some frames that
//! anything moving would be seen to miss. So one is made, or let go of, only once the window has been at
//! rest a while ([`REST`]), and ahead of the mail it is for: while the person has web views show their mail,
//! one is there for the next message they open.

use std::rc::Rc;
use std::sync::Arc;

use ore_webview::{Engine, Error, Page, Pictures, ViewEvent};
use rune::NativeView;

/// How long after a message opens the window is taken to be at rest, in seconds: past all that comes in
/// with it.
const REST: f64 = 0.5;

/// What opens web views: the system's browser engine, or a stand-in in tests.
pub(crate) trait Views {
    /// Whether the window has taken `host` in, so a web view opens in it.
    fn is_hosted(&self, host: &NativeView) -> bool;

    /// Opens a web view in `host`, its pages' pictures from `pictures`, telling `told` what happens in it.
    fn open(
        &mut self,
        host: &NativeView,
        pictures: Arc<dyn Pictures>,
        told: Box<dyn Fn(ViewEvent)>,
    ) -> Result<Box<dyn View>, Error>;
}

/// A web view, there until dropped.
pub(crate) trait View {
    /// Shows `page` in place of what it showed.
    fn show(&self, page: &Page) -> Result<(), Error>;

    /// Draws its pages' CSS pixels `scale` points each.
    fn set_scale(&self, scale: f32) -> Result<(), Error>;
}

impl Views for Engine {
    fn is_hosted(&self, host: &NativeView) -> bool {
        host.in_window()
    }

    fn open(
        &mut self,
        host: &NativeView,
        pictures: Arc<dyn Pictures>,
        told: Box<dyn Fn(ViewEvent)>,
    ) -> Result<Box<dyn View>, Error> {
        Ok(Box::new(Self::open(self, host, pictures, told)?))
    }
}

impl View for ore_webview::WebView {
    fn show(&self, page: &Page) -> Result<(), Error> {
        Self::show(self, page)
    }

    fn set_scale(&self, scale: f32) -> Result<(), Error> {
        Self::set_scale(self, scale)
    }
}

/// A web view in its host, the `number`th opened. It goes before the host it is in.
pub(crate) struct Pane {
    pub number: u64,
    pub view: Box<dyn View>,
    pub host: NativeView,
}

/// The web views open, and the next.
pub(crate) struct Panes {
    /// What opens them; none on a system with nothing to, or once that couldn't.
    views: Option<Box<dyn Views>>,
    open: Vec<Rc<Pane>>,
    /// The host of the one to open next, for the window to take in, while there are to be more.
    next: Option<NativeView>,
    /// How many there are to be.
    wanted: usize,
    /// How many have opened.
    opened: u64,
    /// When the window has been at rest long enough, by its clock.
    rests_at: f64,
}

/// What a web view opened is given: where its pages' pictures come from, and whom it tells what happens in
/// it.
pub(crate) type Listening = (Arc<dyn Pictures>, Box<dyn Fn(ViewEvent)>);

impl Panes {
    pub fn new(views: Option<Box<dyn Views>>) -> Self {
        Self { views, open: Vec::new(), next: None, wanted: 0, opened: 0, rests_at: 0.0 }
    }

    /// Whether web views open here.
    pub fn can_open(&self) -> bool {
        self.views.is_some()
    }

    /// One that shows no page.
    pub fn free(&self) -> Option<Rc<Pane>> {
        self.open.iter().find(|pane| is_free(pane)).cloned()
    }

    /// The host of the next one, for the window to take in.
    pub fn next_host(&self) -> Option<&NativeView> {
        self.next.as_ref()
    }

    /// Something moves, `now` by the window's clock: nothing opens or goes until it has come to rest.
    pub fn stir(&mut self, now: f64) {
        self.rests_at = now + REST;
    }

    /// When the window comes to rest for one to open or go then, by its clock at `now`.
    pub fn next_due(&self, now: f64) -> Option<f64> {
        (self.open.len() != self.wanted).then_some(self.rests_at).filter(|due| *due > now)
    }

    /// Brings the web views to as many as are `wanted`, no fewer than pages show in: one at a time, `now` by
    /// the window's clock, once it is at rest. One that opens is given what `listening` makes for its number.
    /// Whether one opened, or the next one's host is another.
    pub fn settle(&mut self, wanted: usize, now: f64, listening: impl FnOnce(u64) -> Listening) -> Result<bool, Error> {
        let Some(views) = &mut self.views else { return Ok(false) };
        self.wanted = wanted;
        let is_at_rest = now >= self.rests_at;
        if self.open.len() >= wanted {
            let spare = self.open.iter().position(is_free).filter(|_| self.open.len() > wanted);
            if let Some(spare) = spare.filter(|_| is_at_rest) {
                self.open.swap_remove(spare);
                self.stir(now);
            }
            return Ok(self.next.take().is_some());
        }
        let hosted = self.next.take_if(|host| is_at_rest && views.is_hosted(host));
        let changed = hosted.is_some() || self.next.is_none();
        if let Some(host) = hosted {
            self.opened += 1;
            let number = self.opened;
            let (pictures, told) = listening(number);
            let view = views.open(&host, pictures, told)?;
            self.open.push(Rc::new(Pane { number, host, view }));
            self.stir(now);
        }
        // The window takes the next host in as it draws, by the time it is at rest again.
        if self.next.is_none() && self.open.len() < wanted {
            self.next = Some(NativeView::new());
            self.stir(now);
        }
        Ok(changed)
    }

    /// Lets go of them all, for good.
    pub fn close(&mut self) {
        *self = Self::new(None);
    }
}

/// Whether no page shows in `pane`.
fn is_free(pane: &Rc<Pane>) -> bool {
    Rc::strong_count(pane) == 1
}
