//! How a message leaves its composer: closed and kept as a draft, thrown away, sent, or scheduled
//! to be sent later.

use ore_core::{Draft, Timestamp, Typed, Unsendable, parse_typed};

use crate::asking::{Asking, ask};
use crate::autosave::{Effect, Event};
use crate::dock::{ComposerId, Stage};
use crate::start::listed;
use crate::writing::{Field, Writing};
use crate::{ComposerHost, bring_forward, close_pane, following};

/// Closes composer `id`, keeping its draft as it now stands: saved if it changed since it was last
/// kept, and thrown away if nothing is left in it, so no empty draft stays in Drafts. A message
/// kept nowhere, its account gone with no other left, asks first: closing loses it.
pub(crate) fn close<H: ComposerHost>(host: &mut H, id: ComposerId) {
    let lost = host.dock().writing(id).is_some_and(|writing| writing.draft.has_content());
    if lost && !following::is_kept_somewhere(host, id) {
        // Its question shows while it is in front: it may be closed from elsewhere in the window.
        bring_forward(host, id);
        return ask(host, id, Asking::Close);
    }
    let Some(writing) = take(host, id) else { return };
    let Writing { mut saving, draft, taken_from, .. } = *writing;
    if !draft.has_content() {
        host.discard_draft(&draft.id, taken_from);
    } else if saving.step(Event::Leave) == Effect::Save {
        host.save_draft(draft, taken_from);
    }
}

/// Throws composer `id`'s draft away after asking, when there is anything in it to lose.
pub(crate) fn ask_to_discard<H: ComposerHost>(host: &mut H, id: ComposerId) {
    match host.dock().writing(id) {
        Some(writing) if writing.draft.has_content() => ask(host, id, Asking::Discard),
        _ => discard(host, id),
    }
}

/// Closes composer `id` and throws its draft away, here and wherever it was kept.
pub(crate) fn discard<H: ComposerHost>(host: &mut H, id: ComposerId) {
    if let Some(writing) = take(host, id) {
        host.discard_draft(&writing.draft.id, writing.taken_from);
    }
}

/// When a message is to go.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Going {
    /// Now: Send.
    Now,
    /// At a time to come: Schedule Send.
    At(Timestamp),
}

/// Whether to ask about a message that could go but might not be what the person meant to send
/// ([`ore_core::Doubt`]), or send it as they already said to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Asked {
    /// Not yet: ask first.
    Not,
    /// They said to send it anyway.
    Anyway,
}

/// Sends composer `id`'s message, or says why it can't go as it is.
pub(crate) fn send<H: ComposerHost>(host: &mut H, id: ComposerId) {
    go(host, id, Going::Now, Asked::Not);
}

/// Schedules composer `id`'s message to be sent at `at`, or says why it can't go as it is.
pub(crate) fn schedule<H: ComposerHost>(host: &mut H, id: ComposerId, at: Timestamp) {
    go(host, id, Going::At(at), Asked::Not);
}

/// Sends composer `id`'s message as `going` says, once it can go and, unless `asked` already,
/// the person meant to send it as it is.
pub(crate) fn go<H: ComposerHost>(host: &mut H, id: ComposerId, going: Going, asked: Asked) {
    let Some(draft) = ready(host, id, going, asked) else { return };
    match going {
        Going::Now => host.send(draft),
        Going::At(at) => host.schedule(draft, at),
    }
}

/// Composer `id`'s message, out of its composer and kept in Drafts, for it to go as `going`
/// says: or `None`, saying why it can't go as it is (no account left to send it from, no one to
/// send it to, or an entry in To, Cc or Bcc that names no address), or, unless `asked` already,
/// asking whether to send it as it is, as Gmail asks: with nothing in it, or a file spoken of
/// but none attached.
fn ready<H: ComposerHost>(host: &mut H, id: ComposerId, going: Going, asked: Asked) -> Option<Draft> {
    let writing = host.dock().writing(id)?;
    if !writing.can_send() {
        return None;
    }
    let Some(account) = host.store().account(writing.draft.account) else {
        let message = "There’s no account to send this message from. Add one in Settings, then send it.";
        ask(host, id, Asking::alert("Couldn’t Send", message));
        return None;
    };
    let problem = match writing.draft.outgoing(account) {
        Ok(_) => None,
        Err(Unsendable::NoRecipients) => Some(Asking::Alert {
            title: "Couldn’t Send".to_owned(),
            message: "Add at least one recipient.".to_owned(),
            then: Some(Field::To),
        }),
        Err(Unsendable::Unreadable(entries)) => Some(Asking::Alert {
            title: "Couldn’t Send".to_owned(),
            message: format!("Check the recipient addresses: {}.", listed(&entries)),
            then: first_unreadable(&writing.draft),
        }),
    };
    let doubt = match asked {
        Asked::Not => writing.draft.doubt(),
        Asked::Anyway => None,
    };
    if let Some(problem) = problem.or_else(|| doubt.map(|doubt| Asking::SendAnyway { doubt, going })) {
        ask(host, id, problem);
        return None;
    }
    let Writing { draft, taken_from, .. } = *take(host, id)?;
    host.save_draft(draft.clone(), taken_from);
    Some(draft)
}

/// The first of To, Cc and Bcc holding an entry that names no address a server would take.
fn first_unreadable(draft: &Draft) -> Option<Field> {
    [(Field::To, &draft.to), (Field::Cc, &draft.cc), (Field::Bcc, &draft.bcc)].into_iter().find_map(|(field, typed)| {
        parse_typed(typed)
            .into_iter()
            .any(|entry| match entry {
                Typed::Address(address) => !ore_core::is_envelope_path(&address.email),
                Typed::Unreadable(_) => true,
            })
            .then_some(field)
    })
}

/// Takes composer `id` out of the window, and gives back what it was writing, if it had started.
fn take<H: ComposerHost>(host: &mut H, id: ComposerId) -> Option<Box<Writing>> {
    match close_pane(host, id)?.stage {
        Stage::Writing(writing) => Some(writing),
        Stage::Preparing(_) => None,
    }
}
