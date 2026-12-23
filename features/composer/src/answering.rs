//! How an answer answers, switched as it is written, as Gmail switches it from the menu beside who
//! an answer goes to: Reply, Reply All or Forward. Who it goes to, its subject, the conversation it
//! continues and what it encloses follow the new way ([`compose::answer`]); what the person wrote
//! stays, and whom they added to a reply ([`Writing::answer_as`](crate::writing::Writing::answer_as)).
//! A forward carries the files of the message it forwards, read anew when an answer becomes one;
//! they go again when it becomes a reply.

use std::sync::Arc;

use ore_core::{Answer, OutgoingAttachment, compose};
use ore_ui::format;

use crate::ComposerHost;
use crate::asking::{stop_asking, tell};
use crate::autosave::Effect;
use crate::dock::{ComposerId, Opened};
use crate::leaving::go_on_closing;
use crate::start::{Original, forward_incomplete};

/// The files of the message a composer forwards, as far as it carries them.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) enum Carrying {
    /// None: it doesn't forward.
    #[default]
    Nothing,
    /// Asked of the host, for an answer the person made a forward of: it goes once they have
    /// come.
    Asked,
    /// These, among its files.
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
/// of its message, and for all it says.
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
    let Some(composer) = host.dock_mut().composer_mut(id) else { return };
    composer.opened_for = Opened::Answer(message, answer);
    let carried = std::mem::replace(&mut composer.carrying, if forwards { Carrying::Asked } else { Carrying::Nothing });
    if let Some(writing) = composer.writing_mut() {
        writing.answer_as(&switched, &carried, now);
        writing.comes_up = true;
    }
    if forwards {
        host.read_message(id, message, true);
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
    let enclosure = match (store.message(message), original.text.as_deref()) {
        (Some(found), Some(text)) => {
            compose::answer(store, found, text, original.html.as_deref(), Answer::Forward, &format::zone())
                .and_then(|forward| forward.enclosure)
                .map(|enclosure| ore_core::Enclosure { images: original.images, ..enclosure })
        }
        _ => None,
    };
    let alert = forward_incomplete(original.text.is_none(), &original.missing);
    let Some(composer) = host.dock_mut().composer_mut(id) else { return };
    composer.carrying = Carrying::Carried(original.files.clone());
    let carried = composer.writing_mut().map(|writing| writing.carry(enclosure, original.files));
    if carried == Some(Effect::Save) {
        crate::save(host, id);
    }
    if let Some(alert) = alert {
        tell(host, id, alert);
    }
    go_on_closing(host, id);
}

/// The person waits no longer for the files composer `id` came to carry: it forwards its message without
/// them, and goes on closing, if that waited for them.
pub(crate) fn carry_none<H: ComposerHost>(host: &mut H, id: ComposerId) {
    let Some(composer) = host.dock_mut().composer_mut(id) else { return };
    if composer.carrying == Carrying::Asked {
        composer.carrying = Carrying::Carried(Vec::new());
        go_on_closing(host, id);
    }
}

#[cfg(test)]
mod tests;
