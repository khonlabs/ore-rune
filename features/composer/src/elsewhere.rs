//! A draft written elsewhere that a composer took up, until its first save takes that one's place.
//! Written on there meanwhile, on the person's phone say, it mostly leaves Drafts for another, which
//! the composer asks about ([`following`](crate::following)). Where its server changes drafts in place
//! it is there still, in another version, and saving would put what the person wrote there last out
//! of the way unseen. So another version is read before anything takes its place: one that says the
//! same, only its server having touched it, changes nothing; what it says otherwise shows in the
//! composer while the person did nothing there; and after they did both stay, the composer asking
//! whether to go on with its own.

use ore_core::{Draft, DraftVersion, MessageId};

use crate::autosave::{Effect, Event, Saving};
use crate::dock::{Composer, ComposerId, Opened};
use crate::start::{self, Original, Reads};
use crate::writing::Field;
use crate::{ComposerHost, asking, save};

/// The draft a composer took up, as it was then.
#[derive(Debug)]
pub(crate) struct Elsewhere {
    /// The message it is, in Drafts.
    message: MessageId,
    /// The version of it taken up, or read since.
    version: DraftVersion,
    /// What was taken up of it, for what is written there since to be told from it.
    draft: Draft,
    /// Whether `version` is yet to be read.
    pub(crate) is_awaited: bool,
}

impl Elsewhere {
    pub(crate) fn new(message: MessageId, version: DraftVersion, draft: Draft) -> Self {
        Self { message, version, draft, is_awaited: false }
    }

    /// The version its server has now, where that is another.
    fn moved_on<H: ComposerHost>(&self, host: &H) -> Option<DraftVersion> {
        host.store().draft_version(self.message).filter(|now| **now != self.version).cloned()
    }
}

/// Has the draft each composer took up read anew where its server has another version of it. Until
/// that came, the composer's own takes the place of neither.
pub(crate) fn follow<H: ComposerHost>(host: &mut H) {
    let moved = |composer: &Composer| {
        let elsewhere = composer.writing()?.elsewhere.as_ref().filter(|elsewhere| !elsewhere.is_awaited)?;
        Some((composer.id, elsewhere.message, elsewhere.moved_on(host)?))
    };
    let moved: Vec<(ComposerId, MessageId, DraftVersion)> = host.dock().composers().iter().filter_map(moved).collect();
    for (id, message, version) in moved {
        let Some(writing) = host.dock_mut().writing_mut(id) else { continue };
        let Some(elsewhere) = &mut writing.elsewhere else { continue };
        (elsewhere.version, elsewhere.is_awaited) = (version, true);
        writing.filed = None;
        let effect = writing.saving.step(Event::Left);
        debug_assert_eq!(effect, Effect::None, "what left is put back by no one unasked");
        host.read_message(id, message, Reads::Draft);
    }
}

/// Goes on with composer `id`'s message now that the version of the draft it awaited was read, as
/// `original` has it.
pub(crate) fn read<H: ComposerHost>(host: &mut H, id: ComposerId, original: Original) {
    let Some(writing) = host.dock_mut().writing_mut(id) else { return };
    let Some(elsewhere) = &mut writing.elsewhere else { return };
    elsewhere.is_awaited = false;
    let (message, version, draft) = (elsewhere.message, elsewhere.version.clone(), elsewhere.draft.clone());
    // Written on again while it was read: that is read in turn.
    follow(host);
    let Some(composer) = host.dock().composer(id).filter(|composer| !composer.awaits_version()) else { return };
    let Some(writing) = composer.writing() else { return };
    let is_untouched =
        writing.saving == Saving::Left { changed: false } && !composer.awaits_files() && !writing.assist.holds_theirs();
    let focused = Field::ALL.into_iter().find(|&field| writing.edit(field).focused);
    // Read in part, it is no measure of what is there, nor anything to go on with.
    let again = start::taken_up(host.store(), message, draft.id.clone(), Some(version), original)
        .filter(|(again, ..)| again.filed.is_some());
    match again {
        Some((again, ..)) if again.draft == draft => goes_on(host, id, message),
        Some((mut again, _, alert)) if is_untouched => {
            if let Some(field) = focused {
                again.focus(field);
            }
            host.dock_mut().start(id, again);
            if let Some(alert) = alert {
                asking::tell(host, id, alert);
            }
        }
        _ => part(host, id),
    }
}

/// The draft says what it said: composer `id`'s takes its place still.
fn goes_on<H: ComposerHost>(host: &mut H, id: ComposerId, message: MessageId) {
    let Some(writing) = host.dock_mut().writing_mut(id) else { return };
    writing.filed = Some(message);
    if writing.saving.step(Event::Back) == Effect::Save {
        save(host, id);
    }
}

/// Composer `id`'s message is a draft apart from the one it took up, which stays as it was written
/// there: opening that opens it.
fn part<H: ComposerHost>(host: &mut H, id: ComposerId) {
    let Some(composer) = host.dock_mut().composer_mut(id) else { return };
    composer.opened_for = Opened::New;
    if let Some(writing) = composer.writing_mut() {
        writing.part();
    }
}

/// Whether the draft composer `id` took up was written on, not heard of there yet: what is saved
/// now takes no one's place.
pub(crate) fn part_if_moved_on<H: ComposerHost>(host: &mut H, id: ComposerId) {
    let elsewhere = host.dock().writing(id).and_then(|writing| writing.elsewhere.as_ref());
    if elsewhere.is_some_and(|elsewhere| elsewhere.moved_on(host).is_some()) {
        part(host, id);
    }
}

#[cfg(test)]
mod tests;
