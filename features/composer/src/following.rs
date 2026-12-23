//! What a composer does when where its message goes from goes away: the account removed, or an
//! address no longer one its account sends from. What was written isn't lost: the message moves
//! to what is left, and the composer says so. With no account left to keep it in, it stays open,
//! to be read or copied, kept nowhere: closing it asks first, and it goes to the next account
//! that can keep it, once that account's Drafts is listed. So does one from an account just added,
//! whose Drafts is yet to be listed: it is kept there once it is.
//!
//! The draft it was kept as may go too, by other hands: sent from the person's phone, deleted there
//! or in Ore's own list, or written over on the server's own page. The composer asks whether to go on
//! with what it holds, rather than put back what the person was done with, or send it a second time.
//! Back in Drafts by itself, the person having undone deleting it, it is gone on with unasked.

use ore_core::{Account, AccountId, MailStore, MailboxRole, MessageId};

use crate::answering::Carrying;
use crate::asking::{Alert, Asking, stop_asking, tell_anew};
use crate::autosave::{Effect, Event};
use crate::dock::{Composer, ComposerId, Opened};
use crate::{ComposerHost, save, start};

/// Moves the composers writing from `account`, which is being removed, to the first account that
/// stays and can keep drafts, keeping each there at once, and says so; with none, says that the
/// message is kept nowhere. Those getting ready to answer or go on with one of its messages have
/// nothing to start from any more: one the person wrote ahead in goes on as a new message, as if
/// from it, and the rest close. One made a forward of such a message, its files still
/// on their way, goes on without them, and says that too. Asked while `account` is still in the
/// host's store.
pub(crate) fn account_removed<H: ComposerHost>(host: &mut H, account: AccountId) {
    start_without(host, account);
    let store = host.store();
    let staying = store.accounts().iter().find(|staying| staying.id != account && keeps_drafts(store, staying.id));
    let staying = staying.cloned();
    let mut staying_open = Vec::new();
    for composer in host.dock().composers() {
        let Some(writing) = composer.writing() else { continue };
        let moves = writing.draft.account == account;
        let answers_it = composer.answers().is_some_and(|message| is_of(store, message, account));
        let loses_files = composer.carrying == Carrying::Asked && answers_it;
        if moves || loses_files {
            staying_open.push((composer.id, moves, loses_files));
        }
    }
    let moved = match &staying {
        Some(staying) => format!(
            "The account this message was from has been removed. It will be sent from {} instead.",
            staying.email
        ),
        None => "The account this message was from has been removed, and there’s no other to send it from or keep \
                 it in."
            .to_owned(),
    };
    for (id, moves, loses_files) in staying_open {
        if loses_files && let Some(composer) = host.dock_mut().composer_mut(id) {
            composer.carrying = Carrying::Carried(Vec::new());
        }
        if moves && let Some(staying) = &staying {
            move_to(host, id, staying);
        }
        let without = "It goes without the files of the message it forwards.";
        let message = match (moves, loses_files) {
            (true, true) => format!("{moved} {without}"),
            (true, false) => moved.clone(),
            (false, _) => format!("The account of the message this one forwards has been removed. {without}"),
        };
        tell_anew(host, id, Alert::new("Account Removed", message));
    }
}

/// Has each composer that waits for a message of `account` go on without it
/// ([`start::go_on_without`]).
fn start_without<H: ComposerHost>(host: &mut H, account: AccountId) {
    let store = host.store();
    let Some(removed) = store.account(account).cloned() else { return };
    let waits = |composer: &&Composer| match composer.opened_for {
        Opened::Answer(message, _) | Opened::Edit(message) => {
            composer.writing().is_none() && is_of(store, message, account)
        }
        Opened::New => false,
    };
    let waiting: Vec<ComposerId> = host.dock().composers().iter().filter(waits).map(|composer| composer.id).collect();
    for id in waiting {
        start::go_on_without(host, id, &removed);
    }
}

/// Whether `message` is one of `account`'s.
fn is_of(store: &MailStore, message: MessageId, account: AccountId) -> bool {
    store.message(message).is_some_and(|message| message.account == account)
}

/// Moves each composer on from what the host's accounts no longer offer, keeping it at once where
/// it goes: an address its account no longer sends from gives way to the account's own, saying
/// so, and a message kept nowhere, its account removed with none left, goes to the first account
/// that can keep it now. One whose own account had no Drafts is kept there now that it has. Asked
/// again with nothing gone or come, it changes nothing. True when a composer changed.
pub(crate) fn follow_accounts<H: ComposerHost>(host: &mut H) -> bool {
    let moved = leave_what_went(host);
    let kept = keep_unkept(host);
    moved || kept
}

/// Keeps each message there was nowhere to keep that has somewhere now. True when one had.
fn keep_unkept<H: ComposerHost>(host: &mut H) -> bool {
    let ids: Vec<ComposerId> = host.dock().composers().iter().map(|composer| composer.id).collect();
    let mut kept = false;
    for id in ids {
        if !is_kept_somewhere(host, id) {
            continue;
        }
        let Some(composer) = host.dock_mut().composer_mut(id) else { continue };
        // Kept now, it no longer asks whether to close it unkept.
        if matches!(composer.questions.asked(), Some(Asking::Close)) {
            composer.questions.settle();
            kept = true;
        }
        if composer.writing_mut().map(|writing| writing.saving.step(Event::SomewhereToKeep)) == Some(Effect::Save) {
            save(host, id);
            kept = true;
        }
    }
    kept
}

/// Has each composer whose draft left Drafts by other hands ask whether to go on with it, once it
/// asks nothing else, unless it holds nothing to go on with; and one whose draft is back there no
/// longer ask. True when one began to ask or no longer does.
pub(crate) fn follow_drafts<H: ComposerHost>(host: &mut H) -> bool {
    let store = host.store();
    let filed = host.dock().composers().iter().filter_map(|composer| {
        let writing = composer.writing().filter(|writing| keeps_drafts(store, writing.draft.account))?;
        Some((composer.id, store.is_draft(writing.filed?)))
    });
    let mut changed = false;
    for (id, there) in filed.collect::<Vec<_>>() {
        let Some(writing) = host.dock_mut().writing_mut(id) else { continue };
        if there == writing.has_left() {
            let effect = writing.saving.step(if there { Event::Back } else { Event::Left });
            if effect == Effect::Save {
                save(host, id);
            }
        }
        let Some(composer) = host.dock_mut().composer_mut(id) else { continue };
        let asks = composer.writing().is_some_and(|writing| writing.has_left() && writing.draft.has_content());
        match composer.questions.asked() {
            None if asks => composer.questions.ask(Asking::Left),
            Some(Asking::Left) if !asks => _ = composer.questions.settle(),
            _ => continue,
        }
        changed = true;
    }
    changed
}

/// The person goes on with composer `id`'s message though its draft had left Drafts: it is kept
/// there at once, as a draft of its own.
pub(crate) fn go_on_anyway<H: ComposerHost>(host: &mut H, id: ComposerId) {
    stop_asking(host, id);
    if host.dock_mut().writing_mut(id).map(|writing| writing.saving.step(Event::GoOn)) == Some(Effect::Save) {
        save(host, id);
    }
}

/// Moves each composer on from an account or an address that went. True when one had.
fn leave_what_went<H: ComposerHost>(host: &mut H) -> bool {
    let store = host.store();
    let gone: Vec<(ComposerId, Gone)> = host
        .dock()
        .composers()
        .iter()
        .filter_map(|composer| {
            let draft = &composer.writing()?.draft;
            let gone = match store.account(draft.account) {
                None => Gone::Account(store.accounts().iter().find(|account| keeps_drafts(store, account.id))?.clone()),
                Some(account) if !account.can_send_from(&draft.from) => {
                    Gone::Address { address: draft.from.clone(), account: account.clone() }
                }
                Some(_) => return None,
            };
            Some((composer.id, gone))
        })
        .collect();
    let changed = !gone.is_empty();
    for (id, gone) in gone {
        let (Gone::Account(account) | Gone::Address { account, .. }) = &gone;
        move_to(host, id, account);
        if let Gone::Address { address, account } = gone {
            let message = format!(
                "{address} is no longer one of this account’s addresses. The message will be sent from {} instead.",
                account.email
            );
            tell_anew(host, id, Alert::new("From Address Unavailable", message));
        }
    }
    changed
}

/// Has composer `id`'s message go from `account`'s own address, and keeps it there at once.
fn move_to<H: ComposerHost>(host: &mut H, id: ComposerId, account: &Account) {
    let moved = host.dock_mut().writing_mut(id).map(|writing| writing.moved_to(account, &account.email));
    if moved == Some(Effect::Save) {
        save(host, id);
    }
}

/// Whether composer `id`'s message has a Drafts to be kept in: none while its account is gone with
/// no other to take it, or is one whose Drafts isn't listed.
pub(crate) fn is_kept_somewhere<H: ComposerHost>(host: &H, id: ComposerId) -> bool {
    host.dock().writing(id).is_some_and(|writing| keeps_drafts(host.store(), writing.draft.account))
}

/// Whether `account` has a Drafts to keep messages in: one just added has none until its server's
/// mailboxes are listed.
fn keeps_drafts(store: &MailStore, account: AccountId) -> bool {
    store.mailbox_with_role(account, MailboxRole::Drafts).is_some()
}

/// What a composer wrote from that went.
enum Gone {
    /// Its account, removed while there was none to take the message: the first account that can
    /// keep it now takes it.
    Account(Account),
    /// The address it went from, no longer one `account` sends from.
    Address { address: String, account: Account },
}

#[cfg(test)]
mod tests;
