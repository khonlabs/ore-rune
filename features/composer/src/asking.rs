//! What a composer asks of the person, one thing at a time, over the window while it is expanded:
//! where the message goes from (the From menu, built with its field), when to send it later (the
//! Schedule Send menu, built with its button, and the time picked), what colour to give text (the
//! Text Colour menu, built with its button), where a link goes, whether to throw the draft
//! away or close a message kept nowhere, and what they have to know. A minimized composer's
//! question waits until it is expanded.

use ore_ui::{Scheme, space, widgets};
use rune::{El, TextEdit, row, text};
use rune_kit::{Button, ButtonVariant, DateTimeFieldState, Dialog};

use crate::dock::ComposerId;
use crate::writing::Field;
use crate::{ComposerHost, discard, link, scheduling};

#[derive(Clone, Debug)]
pub(crate) enum Asking {
    /// Where it goes from: the From menu is open.
    From,
    /// When to send it later: the Schedule Send menu is open.
    Schedule,
    /// What colour to give text: the Text Colour menu is open.
    Colour,
    /// Where a link goes, typed here.
    Link(Box<TextEdit>),
    /// When to send it, any time to come: as far as the field holding it reads.
    PickTime(DateTimeFieldState),
    /// Whether to throw the draft away.
    Discard,
    /// Whether to close a message kept nowhere: its account is gone, with no other left.
    Close,
    /// Something to read under its title, why it can't be sent or what it started without; then the
    /// field to put right, if there is one.
    Alert { title: String, message: String, then: Option<Field> },
}

impl Asking {
    pub(crate) fn alert(title: impl Into<String>, message: impl Into<String>) -> Self {
        Self::Alert { title: title.into(), message: message.into(), then: None }
    }
}

/// The expanded composer's question, as a dialog over the window.
pub(crate) fn overlays<H: ComposerHost>(host: &H, scheme: &Scheme, layer: &mut Vec<El>) {
    let Some(id) = host.dock().expanded() else { return };
    match host.dock().composer(id).and_then(|composer| composer.asking.as_ref()) {
        Some(Asking::Discard) => confirm::<H>(id, &DISCARD, scheme, layer),
        Some(Asking::Close) => confirm::<H>(id, &CLOSE, scheme, layer),
        Some(Asking::Alert { title, message, .. }) => alert::<H>(id, title, message, scheme, layer),
        Some(Asking::PickTime(when)) => scheduling::dialog::<H>(id, when, &scheme.kit, layer),
        Some(Asking::Link(address)) => {
            if let Some(writing) = host.dock().writing(id) {
                link::dialog::<H>(id, address, writing.edit(Field::Body), &scheme.kit, layer);
            }
        }
        Some(Asking::From | Asking::Schedule | Asking::Colour) | None => {}
    }
}

/// A question whose yes loses what was written, with no way back: keeping it is the default.
struct Confirm {
    /// The dialog's key, after its composer's.
    key: &'static str,
    title: &'static str,
    said: &'static str,
    /// What the button that goes ahead says.
    act: &'static str,
}

const DISCARD: Confirm = Confirm {
    key: "discard",
    title: "Discard this draft?",
    said: "The message is deleted here and from the server’s Drafts.",
    act: "Discard Draft",
};

const CLOSE: Confirm = Confirm {
    key: "close",
    title: "Close this message?",
    said: "There’s nowhere to keep it as a draft, so it can’t be recovered.",
    act: "Close Message",
};

/// `asked` as a dialog over the window; going ahead throws composer `id`'s message away.
fn confirm<H: ComposerHost>(id: ComposerId, asked: &Confirm, scheme: &Scheme, layer: &mut Vec<El>) {
    let k = &scheme.kit;
    let footer = row()
        .gap(space::SM)
        .child(
            Button::new(asked.act)
                .variant(ButtonVariant::Danger)
                .on_press(move |host: &mut H| discard(host, id))
                .build(k)
                .key(id.key(&format!("{}-confirm", asked.key))),
        )
        .child(
            Button::new("Cancel")
                .variant(ButtonVariant::Submit)
                .on_press(move |host: &mut H| stop_asking(host, id))
                .build(k)
                .key(id.key(&format!("{}-cancel", asked.key)))
                .default_button()
                .autofocus(),
        );
    let said = text(asked.said).font(k.ty.ui).color(k.c.text_base).wrap();
    Dialog::new(id.key(asked.key), asked.title)
        .child(widgets::dialog_body(k, said))
        .footer(footer)
        .fit()
        .open(true)
        .on_close(move |host: &mut H| stop_asking(host, id))
        .build(k, layer);
}

fn alert<H: ComposerHost>(id: ComposerId, title: &str, message: &str, scheme: &Scheme, layer: &mut Vec<El>) {
    let k = &scheme.kit;
    let ok = Button::new("OK")
        .variant(ButtonVariant::Submit)
        .on_press(move |host: &mut H| answer_alert(host, id))
        .build(k)
        .key(id.key("alert-ok"))
        .default_button()
        .autofocus();
    let said = text(message.to_owned()).font(k.ty.ui).color(k.c.text_base).wrap();
    Dialog::new(id.key("alert"), title.to_owned())
        .child(widgets::dialog_body(k, said))
        .footer(row().child(ok))
        .fit()
        .open(true)
        .on_close(move |host: &mut H| answer_alert(host, id))
        .build(k, layer);
}

/// The person read the alert: it goes, and the field it was about takes the keyboard.
fn answer_alert<H: ComposerHost>(host: &mut H, id: ComposerId) {
    let Some(composer) = host.dock_mut().composer_mut(id) else { return };
    if let Some(Asking::Alert { then, .. }) = composer.asking.take()
        && let (Some(field), Some(writing)) = (then, composer.writing_mut())
    {
        writing.focus(field);
    }
}

pub(crate) fn stop_asking<H: ComposerHost>(host: &mut H, id: ComposerId) {
    if let Some(composer) = host.dock_mut().composer_mut(id) {
        composer.asking = None;
    }
}

pub(crate) fn ask<H: ComposerHost>(host: &mut H, id: ComposerId, asking: Asking) {
    if let Some(composer) = host.dock_mut().composer_mut(id) {
        composer.asking = Some(asking);
    }
}
