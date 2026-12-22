//! What a composer asks of the person, one thing at a time, over the window while it is in front:
//! where the message goes from (the From menu, built with its field), how it answers (the menu
//! beside who an answer goes to, built with it), when to send it later (the
//! Schedule Send menu, built with its button, and the time picked), what colour to give text (the
//! Text Colour menu, built with its button), where a link goes, whether to throw the draft
//! away, close a message kept nowhere or before its files have come, whether to go on with one whose
//! draft was dealt with elsewhere, whether to send one that might not be what they meant, and what
//! they have to know. A minimized composer's question waits until
//! it is in front again.

use ore_ui::{Scheme, space, widgets};
use rune::{El, TextEdit, row, text};
use rune_kit::{Button, ButtonVariant, DateTimeFieldState, Dialog};

use ore_core::Doubt;

use crate::dock::ComposerId;
use crate::following::go_on_anyway;
use crate::leaving::{Asked, Going, close_as_is, go, let_go};
use crate::writing::Field;
use crate::{ComposerHost, discard, link, scheduling};

#[derive(Clone, Debug)]
pub(crate) enum Asking {
    /// Where it goes from: the From menu is open.
    From,
    /// How it answers: the menu of Reply, Reply All and Forward is open.
    Answering,
    /// When to send it later: the Schedule Send menu is open.
    Schedule,
    /// What colour to give text: the Text Colour menu is open.
    Colour,
    /// Where a link goes, typed here.
    Link(Box<TextEdit>),
    /// When to send it, any time to come: as far as the field holding it reads.
    PickTime(DateTimeFieldState),
    /// Whether to send a message that might not be what the person meant to send, as `going`
    /// says.
    SendAnyway { doubt: Doubt, going: Going },
    /// Whether to throw the draft away.
    Discard,
    /// Whether to close a message kept nowhere: its account has no Drafts, or is gone with no other
    /// left.
    Close,
    /// Whether to close a message whose files are still on their way, keeping it without them.
    CloseWithoutFiles,
    /// Whether to go on with a message whose draft left Drafts by other hands: sent, deleted or
    /// changed elsewhere.
    Left,
    /// Something to read under its title, why it can't be sent or what it started without; then the
    /// field to put right, if there is one.
    Alert { title: String, message: String, then: Option<Field> },
}

impl Asking {
    pub(crate) fn alert(title: impl Into<String>, message: impl Into<String>) -> Self {
        Self::Alert { title: title.into(), message: message.into(), then: None }
    }
}

/// The question of the composer in front, as a dialog over the window.
pub(crate) fn overlays<H: ComposerHost>(host: &H, scheme: &Scheme, layer: &mut Vec<El>) {
    let Some(id) = host.dock().front() else { return };
    match host.dock().composer(id).and_then(|composer| composer.asking.as_ref()) {
        Some(Asking::Discard) => confirm::<H>(id, &DISCARD, discard, stop_asking, scheme, layer),
        Some(Asking::Close) => confirm::<H>(id, &CLOSE, discard, stop_asking, scheme, layer),
        Some(Asking::CloseWithoutFiles) => {
            confirm::<H>(id, &CLOSE_WITHOUT_FILES, close_as_is, stop_asking, scheme, layer);
        }
        Some(Asking::Left) => confirm::<H>(id, &LEFT, let_go, go_on_anyway, scheme, layer),
        Some(Asking::Alert { title, message, .. }) => alert::<H>(id, title, message, scheme, layer),
        Some(Asking::SendAnyway { doubt, going }) => send_anyway::<H>(id, doubt, *going, scheme, layer),
        Some(Asking::PickTime(when)) => scheduling::dialog::<H>(id, when, &scheme.kit, layer),
        Some(Asking::Link(address)) => {
            if let Some(writing) = host.dock().writing(id) {
                link::dialog::<H>(id, address, writing.edit(Field::Body), &scheme.kit, layer);
            }
        }
        Some(Asking::From | Asking::Answering | Asking::Schedule | Asking::Colour) | None => {}
    }
}

/// A question whose yes loses something of the message, with no way back: keeping it is the
/// default.
struct Confirm {
    /// The dialog's key, after its composer's.
    key: &'static str,
    title: &'static str,
    said: &'static str,
    /// What the button that goes ahead says.
    act: &'static str,
    /// What the button that keeps it says.
    keep: &'static str,
}

const DISCARD: Confirm = Confirm {
    key: "discard",
    title: "Discard this draft?",
    said: "The message is deleted here and from the server’s Drafts.",
    act: "Discard Draft",
    keep: "Cancel",
};

const CLOSE: Confirm = Confirm {
    key: "close",
    title: "Close this message?",
    said: "There’s nowhere to keep it as a draft, so it can’t be recovered.",
    act: "Close Message",
    keep: "Cancel",
};

const CLOSE_WITHOUT_FILES: Confirm = Confirm {
    key: "close-without-files",
    title: "Close without the files?",
    said: "They’re still being attached. The draft is kept without them.",
    act: "Close Anyway",
    keep: "Cancel",
};

const LEFT: Confirm = Confirm {
    key: "left",
    title: "This draft is no longer in Drafts",
    said: "It was deleted, or sent or changed somewhere else, such as on your phone. Keep writing to save what’s here \
           in Drafts again.",
    act: "Close Message",
    keep: "Keep Writing",
};

/// `asked` of composer `id` as a dialog over the window: `go_ahead` does it, and `stay` keeps it,
/// as closing the dialog does.
fn confirm<H: ComposerHost>(
    id: ComposerId,
    asked: &Confirm,
    go_ahead: fn(&mut H, ComposerId),
    stay: fn(&mut H, ComposerId),
    scheme: &Scheme,
    layer: &mut Vec<El>,
) {
    let k = &scheme.kit;
    let footer = row()
        .gap(space::SM)
        .child(
            Button::new(asked.act)
                .variant(ButtonVariant::Danger)
                .on_press(move |host: &mut H| go_ahead(host, id))
                .build(k)
                .key(id.key(&format!("{}-confirm", asked.key))),
        )
        .child(
            Button::new(asked.keep)
                .variant(ButtonVariant::Submit)
                .on_press(move |host: &mut H| stay(host, id))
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
        .on_close(move |host: &mut H| stay(host, id))
        .build(k, layer);
}

/// Whether to send a message that might not be what the person meant, as Gmail asks: going ahead
/// sends it as `going` says, Cancel goes back to it.
fn send_anyway<H: ComposerHost>(id: ComposerId, doubt: &Doubt, going: Going, scheme: &Scheme, layer: &mut Vec<El>) {
    let k = &scheme.kit;
    let (title, message) = match doubt {
        Doubt::Empty => {
            ("Send without a subject or text?", "This message has no subject and nothing written in it.".to_owned())
        }
        Doubt::NoFiles { said } => (
            "Did you mean to attach files?",
            format!("You wrote “{said}” in your message, but there are no files attached."),
        ),
    };
    let act = match going {
        Going::Now => "Send Anyway",
        Going::At(_) => "Schedule Anyway",
    };
    let footer = row()
        .gap(space::SM)
        .child(
            Button::new(act)
                .variant(ButtonVariant::Submit)
                .on_press(move |host: &mut H| {
                    stop_asking(host, id);
                    go(host, id, going, Asked::Anyway);
                })
                .build(k)
                .key(id.key("send-anyway-confirm"))
                .default_button()
                .autofocus(),
        )
        .child(
            Button::new("Cancel")
                .on_press(move |host: &mut H| stop_asking(host, id))
                .build(k)
                .key(id.key("send-anyway-cancel")),
        );
    let said = text(message).font(k.ty.ui).color(k.c.text_base).wrap();
    Dialog::new(id.key("send-anyway"), title)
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
