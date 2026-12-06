//! How a message leaves its composer: closed and kept as a draft, thrown away, or sent.

use ore_core::{AccountId, Draft, Typed, Unsendable, parse_typed};

use crate::ComposerHost;
use crate::asking::{Asking, ask};
use crate::autosave::{Effect, Event};
use crate::dock::{ComposerId, Opened, Stage};
use crate::start::listed;
use crate::writing::{Field, Writing};

/// Closes composer `id`, keeping its draft as it now stands: saved if it changed since it was last
/// kept, and thrown away if nothing is left in it, so no empty draft stays in Drafts.
pub(crate) fn close<H: ComposerHost>(host: &mut H, id: ComposerId) {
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

/// Closes every composer of `account`: writing from it, or getting ready to answer one of its
/// messages or to go on with one of its drafts. Nothing in them is kept: the account is going,
/// with its drafts.
pub(crate) fn forget_account<H: ComposerHost>(host: &mut H, account: AccountId) {
    let store = host.store();
    let of_account: Vec<ComposerId> = host
        .dock()
        .composers()
        .iter()
        .filter(|composer| match (composer.writing(), composer.opened_for) {
            (Some(writing), _) => writing.draft.account == account,
            (None, Opened::Answer(message, _) | Opened::Edit(message)) => {
                store.message(message).is_some_and(|message| message.account == account)
            }
            (None, Opened::New) => false,
        })
        .map(|composer| composer.id)
        .collect();
    for id in of_account {
        host.dock_mut().remove(id);
    }
}

/// Sends composer `id`'s message, or says why it can't go as it is: no account left to send it
/// from, no one to send it to, or an entry in To, Cc or Bcc that names no address.
pub(crate) fn send<H: ComposerHost>(host: &mut H, id: ComposerId) {
    let Some(writing) = host.dock().writing(id) else { return };
    if !writing.can_send() {
        return;
    }
    let Some(account) = host.store().account(writing.draft.account) else {
        let message = "There’s no account to send this message from. Add one in Settings, then send it.";
        return ask(host, id, Asking::alert("Couldn’t Send", message));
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
    if let Some(problem) = problem {
        return ask(host, id, problem);
    }
    let Some(writing) = take(host, id) else { return };
    let Writing { draft, taken_from, .. } = *writing;
    host.save_draft(draft.clone(), taken_from);
    host.send(draft);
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

/// Takes composer `id` out of the dock, and gives back what it was writing, if it had started.
fn take<H: ComposerHost>(host: &mut H, id: ComposerId) -> Option<Box<Writing>> {
    match host.dock_mut().remove(id)?.stage {
        Stage::Writing(writing) => Some(writing),
        Stage::Preparing => None,
    }
}
