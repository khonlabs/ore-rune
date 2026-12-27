//! A designed message's page as the system's web view shows it, where the person has one show it
//! ([`ReaderHost::renderer`]). The app opens and keeps it, in a host this places in the message's card where
//! Ore would draw the page ([`ReaderHost::place_web_page`]); a chat, which shows only what each message says
//! itself, has none.
//!
//! Ore draws the page until the web view has it drawn, as tall as it is, so nothing jumps or blinks as
//! a message opens: the web view is made that tall behind it, unseen ([`unseen`]), so that showing the page
//! only uncovers it. Ore draws it again under whatever is asked over the window, where no web view shows.
//! What the page's web view hears is the window's all the same: the wheel moves the conversation
//! ([`turn_wheel`]).

use ore_core::chat::ConversationView;
use ore_core::document::{ColorScheme, Window};
use ore_core::{Document, MessageId};
use ore_ui::{Scheme, rgba};
use rune::{El, NativeView, ScrollPos, Tx, WheelCurve, col, el};

use crate::{Fold, ReaderHost, conversation, translation};

/// How tall a web view is while its page loads, in points: about a window's height, as a page may ask how
/// tall its window is.
const LOADING_HEIGHT: f32 = 600.0;

/// How much of a web view that isn't to be seen shows, in points, and how faintly. Rune puts no host in the
/// window that nothing shows of, and a page is laid out and drawn only once its host is there; on Windows
/// what a host holds is never faint.
const UNSEEN_SHOWS: f32 = 1.0;
const UNSEEN_OPACITY: f32 = 0.02;

/// How a message's page shows in a web view the app keeps for it.
#[derive(Clone, Copy, Debug)]
pub enum WebPage<'a> {
    /// Not yet, or not at all: the reader draws the page.
    Drawn,
    /// Not yet, but on its way in `view`, `height` points tall once that is known: the reader draws the page
    /// over it.
    Loading { view: &'a NativeView, height: Option<f32> },
    /// Drawn in `view`, `height` points tall; `covered` while something is asked over the window.
    Shown { view: &'a NativeView, height: f32, covered: bool },
}

/// Where the reader placed a message's page for a web view to show, and how it reads there.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WebPagePlace {
    /// The colour scheme it is read in.
    pub scheme: ColorScheme,
    /// What it is written on where it paints nothing behind itself, in sRGB, as Ore draws it.
    pub paper: [u8; 4],
    /// Its words' colour where it sets none, in sRGB, as Ore draws them.
    pub ink: [u8; 4],
    /// Where it is in the window, in points: its left, top, width and height.
    pub frame: [f32; 4],
}

/// The messages of the open conversation whose pages show in web views, oldest first: those a thread shows
/// in full, in their own words, that the person has a web view show ([`Renderer`](ore_core::renderer::Renderer)).
pub fn shown<H: ReaderHost>(host: &H) -> Vec<MessageId> {
    let Some(open) = host.selection().open() else { return Vec::new() };
    if host.conversation_view() == ConversationView::Chat {
        return Vec::new();
    }
    let shows = |&message: &MessageId| {
        host.reading(message).document().is_some_and(|document| host.renderer().in_web_view(document))
            && host.reader().fold(message, open) != Fold::Closed
            && translation::shown(host, message).is_none()
    };
    conversation::messages(host, open).into_iter().filter(shows).collect()
}

/// `message`'s page, `document`, in its web view, or `drawn` by Ore where that doesn't show it yet, keyed
/// `reader-web-page-<message>`; the host of its web view, `reader-web-view-<message>`.
pub(crate) fn view<H: ReaderHost>(
    host: &H,
    message: MessageId,
    document: &Document,
    drawn: impl FnOnce() -> El,
    scheme: &Scheme,
) -> El {
    let radius = scheme.kit.radius.md;
    let hosting = |view: &NativeView, height: f32| {
        el().key(format!("reader-web-view-{}", message.0)).w_full().h(height).radius(radius).native_view(view)
    };
    let page =
        col().key(format!("reader-web-page-{}", message.0)).w_full().child(placed::<H>(message, document, scheme));
    match host.web_page(message) {
        WebPage::Drawn => page.child(drawn()),
        WebPage::Loading { view, height } => {
            page.child(drawn()).child(unseen(hosting(view, height.unwrap_or(LOADING_HEIGHT))))
        }
        WebPage::Shown { view, height, covered: false } => page.child(hosting(view, height)),
        // Rune shows no host behind what is asked over the window, and one beside a menu lets the
        // press that closes it through.
        WebPage::Shown { view, height, covered: true } => {
            page.h(height).clip_rounded(radius).child(drawn()).child(hosting(view, height).absolute(0.0, 0.0).inert())
        }
    }
}

/// `hosting`, a web view's host, in the window with its web view at work in it, and unseen.
fn unseen(hosting: El) -> El {
    el().w_full().h(UNSEEN_SHOWS).clip_rounded(0.0).absolute(0.0, 0.0).opacity(UNSEEN_OPACITY).inert().child(hosting)
}

/// The host of a web view that isn't there yet, `view`, for the window to take in, where one opens.
pub fn taking_in(view: &NativeView) -> El {
    unseen(el().w_full().h(LOADING_HEIGHT).native_view(view)).key("reader-web-view-next")
}

/// What tells the app where `message`'s page, `document`, is in the window drawn with `scheme`, over all of
/// it. It is another for another look, as Rune tells where something is once it is there or has moved.
fn placed<H: ReaderHost>(message: MessageId, document: &Document, scheme: &Scheme) -> El {
    let document = document.in_window(Window::wide(ore_page::color_scheme(&scheme.kit)));
    let k = ore_page::kit(document, scheme);
    let read_in = document.color_scheme().unwrap_or_default();
    let [paper, ink] = [k.c.page, k.c.text_base].map(rgba);
    el().key(format!("reader-web-place-{read_in:?}-{paper:?}-{ink:?}"))
        .absolute(0.0, 0.0)
        .w_full()
        .h_full()
        .inert()
        .on_layout_tx(move |host: &mut H, frame, tx| {
            if !host.place_web_page(message, WebPagePlace { scheme: read_in, paper, ink, frame }) {
                tx.live_only();
            }
        })
}

/// `page`, the conversation scrolling, telling the reader how far as it does.
pub(crate) fn follow_scroll<H: ReaderHost>(page: El) -> El {
    page.on_scroll_offset_state(|host: &mut H, scrolled: ScrollPos, tx| {
        host.reader_mut().scrolled = scrolled;
        tx.live_only();
    })
}

/// Moves the conversation the reader shows as the wheel turned over a page in its web view, `by` so many
/// points down: gliding, by a wheel's whole notches (`notched`), as it does over the rest of the
/// conversation, or along with the fingers on a touchpad.
pub fn turn_wheel<H: ReaderHost>(host: &mut H, by: f32, notched: bool, tx: &mut Tx) {
    let Some(key) = conversation::scroll_key(host) else { return };
    let scrolled = &mut host.reader_mut().scrolled;
    // Notches turned faster than it glides add up.
    let [x, y] = scrolled.target.unwrap_or(scrolled.offset);
    let y = (y + by).min(scrolled.max[1]).max(0.0);
    scrolled.target = Some([x, y]);
    if notched {
        tx.scroll_to_with_hand(key, x, y, WheelCurve::FAST_START_SPRING);
    } else {
        tx.scroll_to_y(key, y);
    }
}

#[cfg(test)]
mod tests;
