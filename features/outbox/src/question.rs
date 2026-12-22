//! The question before a message is sent again, when it may already have arrived, or before a
//! message or a draft is thrown away. Doing nothing is the default: Cancel is the emphasised
//! button, and Return, Space and Escape all keep things as they are.

use ore_core::{MailStore, display_subject};
use ore_ui::{space, widgets};
use rune::{El, row};
use rune_kit::{Button, ButtonVariant, Dialog, Kit};

use crate::list::keeps_sent;
use crate::{Event, Listed, OutboxHost, Question, act};

/// What the dialog says and offers: its title, what it says under it, and the button that does it.
struct Asked {
    title: String,
    detail: &'static str,
    yes: &'static str,
    variant: ButtonVariant,
}

/// The dialog asking `asked`, laid in `layer`. Nothing, should what it is about be gone.
pub(crate) fn view<H: OutboxHost>(store: &MailStore, asked: Question, k: &Kit, layer: &mut Vec<El>) {
    let Some(Asked { title, detail, yes, variant }) = said(store, asked) else { return };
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
        .child(widgets::dialog_text(k, detail))
        .footer(footer)
        .fit()
        .open(true)
        .on_close(|host: &mut H| act(host, Event::Cancel))
        .build(k, layer);
}

/// What asking `asked` says, from what the store holds of what it is about.
fn said(store: &MailStore, asked: Question) -> Option<Asked> {
    let discard = |title: String, detail| Asked { title, detail, yes: "Discard", variant: ButtonVariant::Danger };
    Some(match asked {
        Question::SendAgain(id) => {
            let queued = store.queued(id)?;
            let detail = if keeps_sent(store, queued) {
                "It may already have been sent. Check Sent first: sending it again could deliver it twice."
            } else {
                "It may already have been sent, and its server kept no copy to check. Sending it again could deliver \
                 it twice."
            };
            let title = format!("Send “{}” again?", display_subject(&queued.draft.subject));
            Asked { title, detail, yes: "Send Again", variant: ButtonVariant::Neutral }
        }
        Question::Discard(Listed::Message(id)) => {
            let queued = store.queued(id)?;
            let detail = if queued.phase.maybe_sent() {
                "If it wasn’t sent after all, it’s gone for good."
            } else {
                "It hasn’t been sent, and it can’t be recovered."
            };
            discard(format!("Discard “{}”?", display_subject(&queued.draft.subject)), detail)
        }
        Question::Discard(Listed::Draft(message)) => {
            let draft = store.draft(message)?;
            let detail = if store.server_copy(message).is_some() {
                "It’s deleted from this computer and from the server’s Drafts, and it can’t be recovered."
            } else {
                "It isn’t on the server, and it can’t be recovered."
            };
            discard(format!("Discard “{}”?", display_subject(&draft.subject)), detail)
        }
    })
}
