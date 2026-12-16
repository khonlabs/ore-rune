//! What a composer does when where its message goes from goes away: the account removed, or an
//! address no longer one its account sends from. What was written isn't lost: the message moves
//! to what is left, and the composer says so. With no account left to keep it in, it stays open,
//! to be read or copied, kept nowhere: closing it asks first, and it goes to the next account
//! that can keep it, once that account's Drafts is listed.

use ore_core::{Account, AccountId, MailStore, MailboxRole};

use crate::asking::{Asking, ask, stop_asking};
use crate::autosave::Effect;
use crate::dock::{ComposerId, Opened};
use crate::{ComposerHost, close_pane, save};

/// Moves the composers writing from `account`, which is being removed, to the first account that
/// stays and can keep drafts, keeping each there at once, and says so; with none, says that the
/// message is kept nowhere. Those getting ready to answer or go on with one of its messages close: what they
/// would start from goes with it. Asked while `account` is still in the host's store.
pub(crate) fn account_removed<H: ComposerHost>(host: &mut H, account: AccountId) {
    let store = host.store();
    let staying = store.accounts().iter().find(|staying| staying.id != account && keeps_drafts(store, staying.id));
    let staying = staying.cloned();
    let (mut moving, mut closing) = (Vec::new(), Vec::new());
    for composer in host.dock().composers() {
        match (composer.writing(), composer.opened_for) {
            (Some(writing), _) if writing.draft.account == account => moving.push(composer.id),
            (None, Opened::Answer(message, _) | Opened::Edit(message))
                if store.message(message).is_some_and(|message| message.account == account) =>
            {
                closing.push(composer.id);
            }
            _ => {}
        }
    }
    for id in closing {
        close_pane(host, id);
    }
    let message = match &staying {
        Some(staying) => format!(
            "The account this message was from has been removed. It will be sent from {} instead.",
            staying.email
        ),
        None => "The account this message was from has been removed, and there’s no other to send it from or keep \
                 it in."
            .to_owned(),
    };
    for id in moving {
        if let Some(staying) = &staying {
            move_to(host, id, staying);
        }
        ask(host, id, Asking::alert("Account Removed", message.clone()));
    }
}

/// Moves each composer on from what the host's accounts no longer offer, keeping it at once where
/// it goes: an address its account no longer sends from gives way to the account's own, saying
/// so, and a message kept nowhere, its account removed with none left, goes to the first account
/// that can keep it now. Asked again with nothing gone, it changes nothing. True when a composer
/// changed.
pub(crate) fn follow_accounts<H: ComposerHost>(host: &mut H) -> bool {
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
        match gone {
            Gone::Address { address, account } => {
                let message = format!(
                    "{address} is no longer one of this account’s addresses. The message will be sent from {} \
                     instead.",
                    account.email
                );
                ask(host, id, Asking::alert("From Address Unavailable", message));
            }
            // Kept now, it no longer asks whether to close it unkept.
            Gone::Account(_) => {
                let asked = host.dock().composer(id).and_then(|composer| composer.asking.as_ref());
                if matches!(asked, Some(Asking::Close)) {
                    stop_asking(host, id);
                }
            }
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
