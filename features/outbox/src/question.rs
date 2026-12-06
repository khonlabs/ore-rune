//! The question before a message is sent again, when it may already have arrived, or thrown away.
//! Doing nothing is the default: Cancel is the emphasised button, and Return, Space and Escape all
//! keep things as they are.

use ore_core::{MailStore, Phase, display_subject};
use ore_ui::{space, widgets};
use rune::{El, el, row, text};
use rune_kit::{Button, ButtonVariant, Dialog, Kit};

use crate::{Event, OutboxHost, Question, act};

/// The dialog asking `asked`, laid in `layer`. Nothing, should its message be gone.
pub(crate) fn view<H: OutboxHost>(store: &MailStore, asked: Question, k: &Kit, layer: &mut Vec<El>) {
    let Some(queued) = store.queued(asked.message()) else { return };
    let subject = display_subject(&queued.draft.subject);
    let maybe_sent = matches!(queued.phase, Phase::Unsent { maybe_sent: true, .. });
    let (title, detail, yes, variant) = match asked {
        Question::SendAgain(_) => (
            format!("Send “{subject}” again?"),
            "It may already have been sent. Check Sent first: sending it again could deliver it twice.",
            "Send Again",
            ButtonVariant::Neutral,
        ),
        Question::Discard(_) => (
            format!("Discard “{subject}”?"),
            if maybe_sent {
                "If it wasn’t sent after all, it’s gone for good."
            } else {
                "It hasn’t been sent, and it can’t be recovered."
            },
            "Discard",
            ButtonVariant::Danger,
        ),
    };
    let footer = row()
        .gap(space::SM)
        .child(
            Button::new(yes)
                .variant(variant)
                .on_press(|host: &mut H| act(host, Event::Confirm))
                .build(k)
                .key("outbox-question-confirm"),
        )
        .child(
            Button::new("Cancel")
                .variant(ButtonVariant::Submit)
                .on_press(|host: &mut H| act(host, Event::Cancel))
                .build(k)
                .key("outbox-question-cancel")
                .default_button()
                .autofocus(),
        );
    Dialog::new("outbox-question", title)
        .child(widgets::dialog_body(k, el().w_full().child(text(detail).font(k.ty.ui).color(k.c.text_base).wrap())))
        .footer(footer)
        .fit()
        .open(true)
        .on_close(|host: &mut H| act(host, Event::Cancel))
        .build(k, layer);
}
