//! How a message leaves its composer: closed and kept as a draft, thrown away, sent, or scheduled
//! to be sent later.

use ore_core::{Draft, Timestamp, Typed, Unsendable, parse_typed};
use ore_ui::format;

use crate::asking::{Alert, Asking, ask, stop_asking};
use crate::autosave::Effect;
use crate::dock::{Composer, ComposerId, Stage};
use crate::writing::{Field, Writing};
use crate::{ComposerHost, following};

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

/// A file composer `id` waited for came, or is waited for no longer: one the person was closing
/// closes once it waits for none, what they were asked being settled. It stays when there is
/// something they have to know first, a file that couldn't be attached say.
pub(crate) fn go_on_closing<H: ComposerHost>(host: &mut H, id: ComposerId) {
    let Some(composer) = host.dock().composer(id) else { return };
    if !matches!(composer.questions.asked(), Some(Asking::CloseWithoutFiles)) || composer.awaits_files() {
        return;
    }
    if composer.is_telling() {
        stop_asking(host, id);
    } else {
        close_as_is(host, id);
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
    let Some(writing) = composer.writing_mut() else { return };
    // What left Drafts by other hands is dealt with: it isn't deleted for good from where it is.
    let left = writing.has_left();
    let effect = writing.leave();
    let (draft, filed) = (writing.draft.id.clone(), writing.filed);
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
    if let Some(writing) = take(host, id) {
        host.discard_draft(&writing.draft.id, writing.filed);
    }
}

/// Closes composer `id`, whose draft left Drafts by other hands, and leaves it at that.
pub(crate) fn let_go<H: ComposerHost>(host: &mut H, id: ComposerId) {
    take(host, id);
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

/// Sends composer `id`'s message as `going` says, once it can go and, unless `asked` already,
/// the person meant to send it as it is.
pub(crate) fn go<H: ComposerHost>(host: &mut H, id: ComposerId, going: Going, asked: Asked) {
    let Some(draft) = ready(host, id, going, asked) else { return };
    match going {
        Going::Now => host.send(draft),
        Going::At(at) => host.schedule(draft, at),
    }
}

/// Composer `id`'s message, out of its composer and kept in Drafts where its account has one, for
/// it to go as `going` says: or `None`, saying why it can't go as it is (no account left to send it
/// from, an address its account sends from no more, no one to send it to, or an entry in To, Cc or
/// Bcc that names no address), or, unless
/// `asked` already, asking whether to send it as it is: larger than its account's service takes, with
/// nothing in it, or with a file spoken of but none attached. A forward that left out some of its message
/// asks about that first. One whose draft left Drafts by other
/// hands asks about that first, however it is sent: it may have gone already, from the person's phone
/// say.
fn ready<H: ComposerHost>(host: &mut H, id: ComposerId, going: Going, asked: Asked) -> Option<Draft> {
    if !host.dock().can_send(id) {
        return None;
    }
    following::follow_drafts(host);
    if host.dock().writing(id)?.has_left() {
        ask(host, id, Asking::Left);
        return None;
    }
    if host.dock_mut().writing_mut(id)?.settle() {
        crate::save(host, id);
    }
    let writing = host.dock().writing(id)?;
    let Some(account) = host.store().account(writing.draft.account) else {
        let message = "There’s no account to send this message from. Add one in Settings, then send it.";
        ask(host, id, Asking::Alert(Alert::new("Couldn’t Send", message)));
        return None;
    };
    let problem = match writing.draft.outgoing(account) {
        Ok(_) => None,
        Err(Unsendable::NotFrom(address)) => Some(not_from(&address)),
        Err(Unsendable::NoRecipients) => {
            let then = Some(Field::To);
            Some(Alert { then, ..Alert::new("Couldn’t Send", "Add at least one recipient.") })
        }
        Err(Unsendable::Unreadable(entries)) => {
            let message = format!("Check the recipient addresses: {}.", format::quoted(&entries));
            Some(Alert { then: first_unreadable(&writing.draft), ..Alert::new("Couldn’t Send", message) })
        }
    };
    let doubt = match asked {
        Asked::Not => writing.draft.doubt(account),
        Asked::Anyway => None,
    };
    let left_out = host.dock().composer(id)?.carrying.left_out().is_some_and(|left_out| !left_out.is_nothing());
    let problem = problem
        .map(Asking::Alert)
        .or_else(|| left_out.then_some(Asking::SendIncomplete { going }))
        .or_else(|| doubt.map(|doubt| Asking::SendAnyway { doubt, going }));
    if let Some(problem) = problem {
        ask(host, id, problem);
        return None;
    }
    let kept = following::is_kept_somewhere(host, id);
    let Writing { draft, filed, .. } = *take(host, id)?;
    if kept {
        host.save_draft(draft.clone(), filed);
    } else {
        // Nowhere to keep it: what it was taken up from goes all the same, as this is that draft.
        host.discard_draft(&draft.id, filed);
    }
    Some(draft)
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

/// Takes composer `id` out of the dock, and gives back what it was writing, if it had started.
fn take<H: ComposerHost>(host: &mut H, id: ComposerId) -> Option<Box<Writing>> {
    match host.dock_mut().remove(id)?.stage {
        Stage::Writing(writing) => Some(writing),
        Stage::Preparing(_) => None,
    }
}
