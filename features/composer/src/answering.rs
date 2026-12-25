//! How an answer answers, switched as it is written, as Gmail switches it from the menu beside who
//! an answer goes to: Reply, Reply All or Forward. Who it goes to, its subject, the conversation it
//! continues and what it encloses follow the new way ([`compose::answer`]); what the person wrote
//! stays, and whom they added to a reply ([`Writing::answer_as`](crate::writing::Writing::answer_as)).
//! A forward carries the files of the message it forwards, read anew when an answer becomes one;
//! they go again when it becomes a reply.

use std::sync::Arc;

use ore_core::{Answer, Attachments, Enclosure, LeftOut, Message, Missing, OutgoingAttachment, compose};
use ore_ui::format;

use crate::asking::{stop_asking, tell};
use crate::autosave::Effect;
use crate::dock::{ComposerId, Opened};
use crate::leaving::go_on_leaving;
use crate::start::{Enclosing, Original, Reads};
use crate::{ComposerHost, left_out};

/// The files of the message a composer forwards, as far as it carries them.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) enum Carrying {
    /// None: it doesn't forward.
    #[default]
    Nothing,
    /// Asked of the host, for an answer the person made a forward of: it goes once they have
    /// come.
    Asked,
    /// These, among its own.
    Carried(Vec<OutgoingAttachment>),
}

impl Carrying {
    /// Whether `file` is one of those carried.
    pub(crate) fn carries(&self, file: &OutgoingAttachment) -> bool {
        match self {
            Self::Carried(files) => files.iter().any(|carried| Arc::ptr_eq(&carried.data, &file.data)),
            Self::Nothing | Self::Asked => false,
        }
    }
}

/// Whether composer `id` can be switched to answer as `answer`: it answers some other way, is
/// written in, and no other composer answers its message that way already, which asking for that
/// brings forward instead.
pub(crate) fn can_switch<H: ComposerHost>(host: &H, id: ComposerId, answer: Answer) -> bool {
    let dock = host.dock();
    let Some(composer) = dock.composer(id).filter(|composer| composer.writing().is_some()) else { return false };
    match composer.opened_for {
        Opened::Answer(message, answering) => {
            answering != answer && dock.opened_for(Opened::Answer(message, answer)).is_none()
        }
        Opened::New | Opened::Edit(_) => false,
    }
}

/// Has composer `id` answer as `answer` instead, at `now`, as far as it can ([`can_switch`]). A
/// reply the person took the quote off stays without one; a forward asks the host for the files
/// of its message, and for all it says, and lacks them until then: closed meanwhile, its draft says so.
pub(crate) fn switch<H: ComposerHost>(host: &mut H, id: ComposerId, answer: Answer, now: f64) {
    stop_asking(host, id);
    if !can_switch(host, id, answer) {
        return;
    }
    let Some(composer) = host.dock().composer(id) else { return };
    let (Opened::Answer(message, _), Some(writing)) = (composer.opened_for, composer.writing()) else { return };
    let store = host.store();
    let Some(original) = store.message(message) else { return };
    let enclosure = writing.draft.enclosure.as_ref();
    let said = enclosure.map_or(original.preview.as_str(), |enclosure| enclosure.said.as_str());
    let html = enclosure.and_then(|enclosure| enclosure.html.as_deref());
    let Some(mut switched) = compose::answer(store, original, said, html, answer, &format::zone()) else { return };
    if let (Some(switched), Some(enclosure)) = (switched.enclosure.as_mut(), enclosure) {
        switched.images.clone_from(&enclosure.images);
    }
    if answer != Answer::Forward && !writing.quotes {
        switched.enclosure = None;
    }
    let forwards = answer == Answer::Forward;
    let left_out = LeftOut {
        text: switched.enclosure.is_some() && (enclosure.is_none() || writing.draft.left_out.text),
        files: if forwards { files_of(original) } else { Missing::Nothing },
    };
    let Some(composer) = host.dock_mut().composer_mut(id) else { return };
    composer.opened_for = Opened::Answer(message, answer);
    let carried = std::mem::replace(&mut composer.carrying, if forwards { Carrying::Asked } else { Carrying::Nothing });
    if let Some(writing) = composer.writing_mut() {
        writing.answer_as(&switched, &carried, now);
        writing.draft.left_out = left_out;
        writing.comes_up = true;
    }
    if forwards {
        host.read_message(id, message, Reads::Forwarded);
    }
}

/// Carries `original`, what the host read of the message composer `id` has come to forward: its
/// files, and all it says once read in full. What couldn't be read, it says. Nothing happens once
/// it no longer waits for that: the person switched it back to a reply meanwhile.
pub(crate) fn carry<H: ComposerHost>(host: &mut H, id: ComposerId, original: Original) {
    let Some(composer) = host.dock().composer(id).filter(|composer| composer.carrying == Carrying::Asked) else {
        return;
    };
    let Opened::Answer(message, Answer::Forward) = composer.opened_for else { return };
    let store = host.store();
    let enclosing = original.enclosing();
    let enclosure = store.message(message).zip(enclosing).and_then(|(found, Enclosing { text, html, images })| {
        let forward = compose::answer(store, found, text, html.as_deref(), Answer::Forward, &format::zone())?;
        Some(Enclosure { images: images.clone(), ..forward.enclosure? })
    });
    let left_out = LeftOut { text: enclosing.is_none(), files: original.missing };
    let alert = left_out::forward_alert(&left_out);
    carries(host, id, enclosure, original.files, left_out);
    if let Some(alert) = alert {
        tell(host, id, alert);
    }
    go_on_leaving(host, id);
}

/// The person waits no longer for the files composer `id` came to carry: it forwards its message without
/// them, and goes on closing or being sent, if that waited for them.
pub(crate) fn carry_none<H: ComposerHost>(host: &mut H, id: ComposerId) {
    let Some(composer) = host.dock().composer(id).filter(|composer| composer.carrying == Carrying::Asked) else {
        return;
    };
    let text = composer.writing().is_some_and(|writing| writing.draft.left_out.text);
    carries(host, id, None, Vec::new(), LeftOut { text, files: Missing::Nothing });
    go_on_leaving(host, id);
}

/// Composer `id` carries `files` of the message it forwards, and `enclosure` once that was read in full, and
/// goes without `left_out` of it: kept at once.
fn carries<H: ComposerHost>(
    host: &mut H,
    id: ComposerId,
    enclosure: Option<Enclosure>,
    files: Vec<OutgoingAttachment>,
    left_out: LeftOut,
) {
    let Some(composer) = host.dock_mut().composer_mut(id) else { return };
    composer.carrying = Carrying::Carried(files.clone());
    if composer.writing_mut().map(|writing| writing.carry(enclosure, files, left_out)) == Some(Effect::Save) {
        crate::save(host, id);
    }
}

/// The files of `message`, which a forward of it is to carry: by no name where its server is yet to list them.
fn files_of(message: &Message) -> Missing {
    match &message.attachments {
        Attachments::Unlisted { files: true } => Missing::Unnamed,
        attachments => {
            let files = attachments.listed().iter().filter(|file| !file.inline);
            Missing::named(files.map(|file| file.name.clone()).collect())
        }
    }
}

#[cfg(test)]
mod tests;
