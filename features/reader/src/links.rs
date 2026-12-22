//! Following a link in a message: at once when nothing about it could mislead, else once the
//! person has seen where it really goes. A message has no address bar to check, so the reader
//! says it for them.

use ore_core::MessageId;
use ore_core::document::{ColorScheme, Href, LinkCheck};
use ore_ui::Scheme;
use ore_ui::widgets::LinkCheckDialog;
use rune::{El, Tx};

use crate::{Asking, ReaderHost};

/// The person pressed a link to `href` in `message`, read in a `window` of that colour scheme: it
/// opens, or waits for their word when something about it could mislead them, judged by how
/// every link to it in the message reads there. A link followed in the page as its sender laid it
/// out is checked the same way.
pub fn press<H: ReaderHost>(host: &mut H, message: MessageId, window: ColorScheme, href: &Href, tx: &mut Tx) {
    let document = host.reading(message).document().map(|document| document.in_window(window));
    let shown = document.map(|document| document.link_texts(href)).unwrap_or_default();
    match LinkCheck::of(href, shown) {
        None => host.open_link(href, tx),
        Some(check) => host.reader_mut().asking = Some(Asking::OpenLink(message, check)),
    }
}

/// The question whether to open the link waiting for the person's word, if one is.
pub(crate) fn dialog<H: ReaderHost>(host: &H, scheme: &Scheme, layer: &mut Vec<El>) {
    let Some(check) = host.reader().link_check() else { return };
    let dialog = LinkCheckDialog {
        key: "reader-link",
        address: check.href().as_str(),
        host: check.href().host_range(),
        reasons: check.reasons(),
    };
    dialog.build(&scheme.kit, open::<H>, |host: &mut H| host.reader_mut().stop_asking(), layer);
}

fn open<H: ReaderHost>(host: &mut H, tx: &mut Tx) {
    if let Some(Asking::OpenLink(_, check)) = host.reader_mut().asking.take() {
        host.open_link(check.href(), tx);
    }
}
