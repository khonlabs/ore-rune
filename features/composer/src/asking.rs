//! What a composer asks of the person, one thing at a time, over the window while it is expanded:
//! where the message goes from (the From menu, built with its field), whether to throw the draft
//! away, and what they have to know. A minimized composer's question waits until it is expanded.

use ore_ui::{Scheme, space, widgets};
use rune::{El, row, text};
use rune_kit::{Button, ButtonVariant, Dialog};

use crate::dock::ComposerId;
use crate::writing::Field;
use crate::{ComposerHost, discard};

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Asking {
    /// Where it goes from: the From menu is open.
    From,
    /// Whether to throw the draft away.
    Discard,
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
        Some(Asking::Discard) => discard_dialog::<H>(id, scheme, layer),
        Some(Asking::Alert { title, message, .. }) => alert::<H>(id, title, message, scheme, layer),
        Some(Asking::From) | None => {}
    }
}

/// Discarding deletes what was written, with no way back: keeping it is the default.
fn discard_dialog<H: ComposerHost>(id: ComposerId, scheme: &Scheme, layer: &mut Vec<El>) {
    let k = &scheme.kit;
    let footer = row()
        .gap(space::SM)
        .child(
            Button::new("Discard Draft")
                .variant(ButtonVariant::Danger)
                .on_press(move |host: &mut H| discard(host, id))
                .build(k)
                .key(id.key("discard-confirm")),
        )
        .child(
            Button::new("Cancel")
                .variant(ButtonVariant::Submit)
                .on_press(move |host: &mut H| stop_asking(host, id))
                .build(k)
                .key(id.key("discard-cancel"))
                .default_button()
                .autofocus(),
        );
    let said =
        text("The message is deleted here and from the server’s Drafts.").font(k.ty.ui).color(k.c.text_base).wrap();
    Dialog::new(id.key("discard"), "Discard this draft?")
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
