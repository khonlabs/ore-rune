//! Following a link in a message: at once when nothing about it could mislead, else once the
//! person has seen where it really goes. A message has no address bar to check, so the reader
//! says it for them.

use ore_core::MessageId;
use ore_core::document::{Href, LinkRisk};
use ore_ui::{Scheme, space, widgets};
use rune::{El, Span, Tx, col, rich, row, text};
use rune_kit::{Button, ButtonVariant, Dialog};

use crate::{Asking, ReaderHost};

/// A link the person pressed, held because something about it could mislead them, until they
/// say whether to open it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LinkCheck {
    href: Href,
    risks: Vec<LinkRisk>,
}

impl LinkCheck {
    pub fn href(&self) -> &Href {
        &self.href
    }

    /// Why the link deserves a second look, a sentence for each risk. Where it really goes is
    /// the address under them, its host set apart as an address bar sets it.
    pub fn reasons(&self) -> Vec<String> {
        self.risks
            .iter()
            .map(|risk| match risk {
                LinkRisk::Credentials(user) => format!("“{user}” is only a user name here, not where the link goes."),
                LinkRisk::InternationalizedHost => {
                    "Its site's name has letters that can pass for another's.".to_owned()
                }
                LinkRisk::IpAddress => "It goes to a bare network address rather than a named site.".to_owned(),
                LinkRisk::MismatchedText(shown) => format!("The link reads “{shown}” but goes to another site."),
            })
            .collect()
    }
}

/// The person pressed a link to `href` in `message`: it opens, or waits for their word when
/// something about it could mislead them, judged by how every link to it in the message reads.
pub(crate) fn press<H: ReaderHost>(host: &mut H, message: MessageId, href: &Href, tx: &mut Tx) {
    let risks =
        href.risks(host.reading(message).document().map(|document| document.link_texts(href)).unwrap_or_default());
    if risks.is_empty() {
        host.open_link(href, tx);
    } else {
        host.reader_mut().asking = Some(Asking::OpenLink(LinkCheck { href: href.clone(), risks }));
    }
}

/// The question whether to open the link waiting for the person's word, if one is. Staying is
/// the default, as in a browser's warning: Cancel is the emphasised button, at the end where a
/// dialog's default goes. Return presses it, as does Space, as it holds the focus; Escape
/// closes the dialog. Only a deliberate press opens the link.
pub(crate) fn dialog<H: ReaderHost>(host: &H, scheme: &Scheme, layer: &mut Vec<El>) {
    let Some(check) = host.reader().link_check() else { return };
    let k = &scheme.kit;
    let c = &k.c;
    let reasons = check.reasons().into_iter().map(|reason| text(reason).font(k.ty.ui).color(c.text_base).wrap());
    // The host in full ink and bold, the rest of the address muted.
    let host = check.href.host_range().map(|range| Span::new(range.start, range.end).bold().color(c.text_base));
    let address = rich(check.href.to_string(), host.into_iter().collect())
        .key("reader-link-address")
        .font(k.ty.mono)
        .color(c.text_muted)
        .wrap_anywhere()
        .selectable(true);
    let footer = row()
        .gap(space::SM)
        .child(
            Button::new("Open Link")
                .on_press_tx(|host: &mut H, tx: &mut Tx| open(host, tx))
                .build(k)
                .key("reader-link-open"),
        )
        .child(
            Button::new("Cancel")
                .variant(ButtonVariant::Submit)
                .on_press(|host: &mut H| dismiss(host))
                .build(k)
                .key("reader-link-cancel")
                .default_button()
                .autofocus(),
        );
    Dialog::new("reader-link-check", "Open this link?")
        .child(widgets::dialog_body(k, col().gap(space::SM).children(reasons).child(address)))
        .footer(footer)
        .fit()
        .open(true)
        .on_close(|host: &mut H| dismiss(host))
        .build(k, layer);
}

fn open<H: ReaderHost>(host: &mut H, tx: &mut Tx) {
    if let Some(Asking::OpenLink(check)) = host.reader_mut().asking.take() {
        host.open_link(&check.href, tx);
    }
}

fn dismiss<H: ReaderHost>(host: &mut H) {
    host.reader_mut().stop_asking();
}

#[cfg(test)]
mod tests;
