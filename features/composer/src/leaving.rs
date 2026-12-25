//! How a message leaves its composer: closed and kept as a draft, thrown away, sent, or scheduled
//! to be sent later. Closed or sent while files are still on their way into it, it goes once they have
//! come ([`go_on_leaving`]).

use ore_core::{Draft, Timestamp, Typed, Unsendable, parse_typed};
use ore_ui::format;

use crate::asking::{Alert, Asking, ask, stop_asking};
use crate::autosave::Effect;
use crate::dock::{Composer, ComposerId};
use crate::ready::NotYet;
use crate::writing::{Field, Writing};
use crate::{ComposerHost, following, inline};

/// Closes composer `id`, keeping its draft as it now stands: saved if it changed since it was last
/// kept, and thrown away if nothing of the person's own is left in it, so neither an empty draft
/// nor an answer that says nothing stays in Drafts. A message
/// kept nowhere asks first, as closing loses it, and so does one with files still on their way, which
/// its draft would be kept without ([`loses`]).
pub(crate) fn close<H: ComposerHost>(host: &mut H, id: ComposerId) {
    match host.dock().composer(id).and_then(|composer| loses(host, composer)) {
        Some(question) => {
            // It shows over the composer expanded: that may be closed from the foot of the window.
            host.dock_mut().bring_forward(id);
            ask(host, id, question);
        }
        None => close_as_is(host, id),
    }
}

/// What `composer` asks before it closes, for something of its message to be lost by it: all of a
/// message kept nowhere, or the files still on their way into it. None where nothing is.
pub(crate) fn loses<H: ComposerHost>(host: &H, composer: &Composer) -> Option<Asking> {
    if !composer.holds_theirs() {
        None
    } else if !following::is_kept_somewhere(host, composer.id) {
        Some(Asking::Close)
    } else {
        composer.awaits_files().then_some(Asking::CloseWithoutFiles)
    }
}

/// Composer `id` waits for fewer files than it did, or has begun to write: once it waits for none, one
/// the person was closing closes, what they were asked being settled, and one they sent goes. It stays
/// when there is something they have to know first, a file that couldn't be attached say.
pub(crate) fn go_on_leaving<H: ComposerHost>(host: &mut H, id: ComposerId) {
    let Some(composer) = host.dock().composer(id).filter(|composer| !composer.awaits_files()) else { return };
    let sent = match composer.questions.asked() {
        Some(&Asking::OnceAttached { going }) => Some(going),
        Some(Asking::CloseWithoutFiles) => None,
        _ => return,
    };
    if composer.is_telling() {
        return stop_asking(host, id);
    }
    let Some(going) = sent else { return close_as_is(host, id) };
    stop_asking(host, id);
    go(host, id, going, Asked::Not);
    if host.dock().composer(id).is_some() {
        // It asks something first.
        inline::bring_in_sight(host, id);
    }
}

/// Closes composer `id`, keeping what has come of its draft.
pub(crate) fn close_as_is<H: ComposerHost>(host: &mut H, id: ComposerId) {
    leave(host, id);
    host.dock_mut().remove(id);
}

/// Composer `id` is left, closing or the window going: what has come of its draft is kept as it now
/// stands, if it changed since it was last kept, and goes to its server; and it is thrown away if
/// nothing of the person's own is left in it, for what they emptied not to come back.
pub(crate) fn leave<H: ComposerHost>(host: &mut H, id: ComposerId) {
    let Some(composer) = host.dock_mut().composer_mut(id) else { return };
    // What left Drafts by other hands is dealt with: it isn't deleted for good from where it is.
    let left = composer.writing().is_some_and(Writing::has_left);
    let effect = composer.leave();
    let (draft, filed) = (composer.draft().clone(), composer.filed());
    if !composer.holds_theirs() {
        if !left {
            host.discard_draft(&draft, filed);
        }
        return;
    }
    if effect == Effect::Save {
        crate::save(host, id);
    }
    host.finish_draft(&draft);
}

/// Throws composer `id`'s draft away after asking, when there is anything of the person's own in it
/// to lose.
pub(crate) fn ask_to_discard<H: ComposerHost>(host: &mut H, id: ComposerId) {
    if host.dock().composer(id).is_some_and(Composer::holds_theirs) {
        ask(host, id, Asking::Discard);
    } else {
        discard(host, id);
    }
}

/// Closes composer `id` and throws its draft away, here and wherever it was kept.
pub(crate) fn discard<H: ComposerHost>(host: &mut H, id: ComposerId) {
    if let Some(composer) = host.dock_mut().remove(id) {
        host.discard_draft(composer.draft(), composer.filed());
    }
}

/// Closes composer `id`, whose draft left Drafts by other hands, and leaves it at that.
pub(crate) fn let_go<H: ComposerHost>(host: &mut H, id: ComposerId) {
    host.dock_mut().remove(id);
}

/// When a message is to go.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Going {
    /// Now: Send.
    Now,
    /// At a time to come: Schedule Send.
    At(Timestamp),
}

impl Going {
    /// It as it stands at `now`: a time that passed as the person was asked something first, or while files
    /// were on their way, is now.
    pub(crate) fn as_of(self, now: Timestamp) -> Self {
        match self {
            Self::At(at) if at <= now => Self::Now,
            still => still,
        }
    }

    /// What the button that has a message go so says, for one there is something to ask about.
    pub(crate) fn anyway(self) -> &'static str {
        match self {
            Self::Now => "Send Anyway",
            Self::At(_) => "Schedule Anyway",
        }
    }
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

/// Sends composer `id`'s forward as it was going without what it left out of its message, which the
/// person said it may: anything else there is to ask of it is asked still.
pub(crate) fn go_incomplete<H: ComposerHost>(host: &mut H, id: ComposerId) {
    let Some(composer) = host.dock_mut().composer_mut(id) else { return };
    let Some(&Asking::SendIncomplete { going }) = composer.questions.asked() else { return };
    composer.carrying.accept();
    stop_asking(host, id);
    go(host, id, going, Asked::Not);
}

/// Sends composer `id`'s message as `going` says, if it can go and, unless `asked` already, the person
/// meant to send it as it is; or asks, or says why it can't. All its fields show counts, an address yet to
/// become a chip and a word an input method composes with the rest.
pub(crate) fn go<H: ComposerHost>(host: &mut H, id: ComposerId, going: Going, asked: Asked) {
    following::follow_drafts(host);
    let Some(composer) = host.dock_mut().composer_mut(id) else { return };
    if let Some(writing) = composer.writing_mut().filter(|writing| !writing.has_left())
        && writing.settle()
    {
        crate::save(host, id);
    }
    let going = going.as_of(format::now());
    if let Some(first) = comes_first(host, id, going, asked) {
        return ask(host, id, first);
    }
    let Some(draft) = depart(host, id) else { return };
    match going {
        Going::Now => host.send(draft),
        Going::At(at) => host.schedule(draft, at),
    }
}

/// What there is to say or to ask before composer `id`'s message goes as `going` says: that its draft left
/// Drafts by other hands, as it may have gone already, from the person's phone say; why it can't go as it
/// is ([`NotYet`], no account left to send it from, an address its account sends from no more, or an entry
/// in To, Cc or Bcc that names no address); that it goes once its files have come; what a forward left out
/// of its message; and, unless `asked` already, whether to send it as it is: larger than its account's
/// service takes, with nothing in it, or with a file spoken of but none attached.
fn comes_first<H: ComposerHost>(host: &H, id: ComposerId, going: Going, asked: Asked) -> Option<Asking> {
    let composer = host.dock().composer(id)?;
    if composer.writing().is_some_and(Writing::has_left) {
        return Some(Asking::Left);
    }
    let not_yet = composer.ready().err();
    if let Some(alert) = not_yet.and_then(NotYet::alert) {
        return Some(Asking::Alert(alert));
    }
    let draft = &composer.writing()?.draft;
    let Some(account) = host.store().account(draft.account) else {
        let message = "There’s no account to send this message from. Add one in Settings, then send it.";
        return Some(Asking::Alert(Alert::new("Couldn’t Send", message)));
    };
    match draft.outgoing(account) {
        Ok(_) => {}
        Err(Unsendable::NotFrom(address)) => return Some(Asking::Alert(not_from(&address))),
        Err(Unsendable::NoRecipients) => return NotYet::NoRecipients.alert().map(Asking::Alert),
        Err(Unsendable::Unreadable(entries)) => return Some(Asking::Alert(unreadable(draft, &entries))),
    }
    if not_yet.is_some_and(NotYet::is_waited_for) {
        return Some(Asking::OnceAttached { going });
    }
    if composer.carrying.left_out().is_some_and(|left_out| !left_out.is_nothing()) {
        return Some(Asking::SendIncomplete { going });
    }
    let doubt = draft.doubt(account).filter(|_| asked == Asked::Not)?;
    Some(Asking::SendAnyway { doubt, going })
}

/// Takes composer `id`'s message, ready to go, out of the dock, and gives it, kept in Drafts just before
/// where its account has one.
fn depart<H: ComposerHost>(host: &mut H, id: ComposerId) -> Option<Draft> {
    let kept = following::is_kept_somewhere(host, id);
    let filed = host.dock().composer(id)?.filed();
    let draft = host.dock_mut().send_off(id)?;
    if kept {
        host.save_draft(draft.clone(), filed);
    } else {
        // Nowhere to keep it: what it was taken up from goes all the same, as this is that draft.
        host.discard_draft(&draft.id, filed);
    }
    Some(draft)
}

/// What says that nothing goes to `entries`, those of To, Cc and Bcc of `draft` that name no address.
fn unreadable(draft: &Draft, entries: &[String]) -> Alert {
    let message = format!("Check the recipient addresses: {}.", format::quoted(entries));
    Alert { then: first_unreadable(draft), ..Alert::new("Couldn’t Send", message) }
}

/// What says that nothing goes from `address`, the one the person chose.
fn not_from(address: &str) -> Alert {
    let message = format!("{address} isn’t one of this account’s addresses. Choose another in From, then send it.");
    Alert::new("From Address Unavailable", message)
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

#[cfg(test)]
mod tests;
