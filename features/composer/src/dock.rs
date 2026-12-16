//! The composers open in the window, each written in a pane of its own that the host shows. One is
//! in front: the one the person writes in, or wrote in last, which the menu bar's commands and
//! what comes from elsewhere in the window go to.

use ore_core::{Answer, Enclosure, InlineImage, MessageId};
use rune::TextEdit;
use rune_kit::DateTimeFieldState;

use crate::asking::Asking;
use crate::writing::{Field, Writing};

/// One composer, for as long as it is open.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ComposerId(u64);

impl ComposerId {
    /// Its number, for the host to name its pane by; [`Dock::numbered`] finds it again.
    pub fn number(self) -> u64 {
        self.0
    }

    /// The key of the composer's element `part`.
    pub(crate) fn key(self, part: &str) -> String {
        format!("composer-{}-{part}", self.0)
    }
}

/// What a composer was opened for. An answer to a message, or a draft, opens one composer at
/// most: asking again brings that one forward.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Opened {
    /// A new message.
    New,
    Answer(MessageId, Answer),
    /// The draft `message` is filed as.
    Edit(MessageId),
}

/// How far a composer has come.
#[derive(Debug)]
pub(crate) enum Stage {
    /// Waiting for what it starts from to be read: the message it answers, or a draft written
    /// elsewhere. It will start out saying this, written for the person; nothing, mostly.
    Preparing(String),
    Writing(Box<Writing>),
}

#[derive(Debug)]
pub(crate) struct Composer {
    pub(crate) id: ComposerId,
    pub(crate) opened_for: Opened,
    pub(crate) stage: Stage,
    /// What it asks of the person, over the window while it is in front.
    pub(crate) asking: Option<Asking>,
    /// Whether files are being dragged over it.
    pub(crate) dropping: bool,
}

impl Composer {
    pub(crate) fn writing(&self) -> Option<&Writing> {
        match &self.stage {
            Stage::Writing(writing) => Some(writing),
            Stage::Preparing(_) => None,
        }
    }

    pub(crate) fn writing_mut(&mut self) -> Option<&mut Writing> {
        match &mut self.stage {
            Stage::Writing(writing) => Some(writing),
            Stage::Preparing(_) => None,
        }
    }

    /// What its pane goes by.
    pub(crate) fn title(&self) -> &str {
        self.writing().map_or("New Message", Writing::title)
    }
}

/// The composers open in a window.
#[derive(Debug, Default)]
pub struct Dock {
    /// Oldest first.
    composers: Vec<Composer>,
    /// The one the person writes in: none once they put its pane away.
    front: Option<ComposerId>,
    next: u64,
    /// Typing that reaches a field of a composer that has just closed lands here, and goes no
    /// further.
    nowhere: TextEdit,
    /// As does a time picked for one that has closed, or stopped asking for it.
    nowhen: DateTimeFieldState,
}

impl Dock {
    /// Whether no composer is open.
    pub fn is_empty(&self) -> bool {
        self.composers.is_empty()
    }

    /// The composer numbered `number`, if it is open ([`ComposerId::number`]).
    pub fn numbered(&self, number: u64) -> Option<ComposerId> {
        self.composers.iter().map(|composer| composer.id).find(|id| id.0 == number)
    }

    /// What composer `id`'s pane goes by: its subject, once it has one.
    pub fn title(&self, id: ComposerId) -> &str {
        self.composer(id).map_or("New Message", Composer::title)
    }

    /// When the next draft is due to be kept, for the window to wake then.
    pub fn next_due(&self) -> Option<f64> {
        self.composers.iter().filter_map(|c| c.writing()?.saving.due()).reduce(f64::min)
    }

    /// Whether no composer waits for what the host reads for it: a message to start from, or files
    /// to attach.
    pub fn is_settled(&self) -> bool {
        self.composers.iter().all(|composer| composer.writing().is_some_and(|writing| writing.coming.is_empty()))
    }

    /// Whether the composer in front asks the person something over the window: what nothing
    /// behind it moves for.
    pub fn is_asking(&self) -> bool {
        self.front.and_then(|id| self.composer(id)).is_some_and(|composer| composer.asking.is_some())
    }

    /// Whether composer `id` is open and waits for what it starts from: the message it answers,
    /// or a draft written elsewhere.
    pub fn is_preparing(&self, id: ComposerId) -> bool {
        self.composer(id).is_some_and(|composer| matches!(composer.stage, Stage::Preparing(_)))
    }

    /// Whether a composer is in front and written in: one that can take text put into its
    /// message from outside ([`insert`](crate::insert)).
    pub fn takes_text(&self) -> bool {
        self.front.is_some_and(|id| self.writing(id).is_some())
    }

    /// The messages the open composers' drafts enclose and show, for the host to read as pages
    /// ([`ComposerHost::enclosed_page`](crate::ComposerHost::enclosed_page)): a forward's, and a
    /// reply's while the person shows its quote. Only those written in HTML are read so.
    pub fn enclosures(&self) -> impl Iterator<Item = (ComposerId, &Enclosure)> {
        self.composers.iter().filter_map(|composer| {
            let writing = composer.writing()?;
            let enclosure = writing.draft.enclosure.as_ref()?;
            (writing.shows_enclosure && enclosure.html.is_some()).then_some((composer.id, enclosure))
        })
    }

    /// The pictures the person set in the open composers' messages, for the host to make ready to
    /// show ([`ComposerHost::picture`](crate::ComposerHost::picture)).
    pub fn pictures(&self) -> impl Iterator<Item = (ComposerId, &InlineImage)> {
        self.composers
            .iter()
            .filter_map(|composer| Some((composer.id, composer.writing()?)))
            .flat_map(|(id, writing)| writing.draft.pictures.iter().map(move |picture| (id, picture)))
    }

    pub(crate) fn composers(&self) -> &[Composer] {
        &self.composers
    }

    pub(crate) fn composers_mut(&mut self) -> impl Iterator<Item = &mut Composer> {
        self.composers.iter_mut()
    }

    pub(crate) fn composer(&self, id: ComposerId) -> Option<&Composer> {
        self.composers.iter().find(|composer| composer.id == id)
    }

    pub(crate) fn composer_mut(&mut self, id: ComposerId) -> Option<&mut Composer> {
        self.composers.iter_mut().find(|composer| composer.id == id)
    }

    pub(crate) fn writing(&self, id: ComposerId) -> Option<&Writing> {
        self.composer(id)?.writing()
    }

    pub(crate) fn writing_mut(&mut self, id: ComposerId) -> Option<&mut Writing> {
        self.composer_mut(id)?.writing_mut()
    }

    /// The composer opened for `opened_for`, if one is.
    pub(crate) fn opened_for(&self, opened_for: Opened) -> Option<ComposerId> {
        self.composers.iter().find(|composer| composer.opened_for == opened_for).map(|composer| composer.id)
    }

    /// The composers that answer `message`, or go on with the draft it is.
    pub fn answering(&self, message: MessageId) -> impl Iterator<Item = ComposerId> {
        let answers = move |composer: &&Composer| match composer.opened_for {
            Opened::New => false,
            Opened::Answer(of, _) | Opened::Edit(of) => of == message,
        };
        self.composers.iter().filter(answers).map(|composer| composer.id)
    }

    /// The composer writing the draft `id`, if one is.
    pub(crate) fn writing_draft(&self, id: &ore_core::DraftId) -> Option<ComposerId> {
        self.composers.iter().find(|c| c.writing().is_some_and(|w| w.draft.id == *id)).map(|c| c.id)
    }

    /// Opens a composer for `opened_for` at `stage`, in front.
    pub(crate) fn add(&mut self, opened_for: Opened, stage: Stage) -> ComposerId {
        self.next += 1;
        let id = ComposerId(self.next);
        self.composers.push(Composer { id, opened_for, stage, asking: None, dropping: false });
        self.bring_forward(id);
        id
    }

    /// Takes composer `id` out of the window, and gives it back.
    pub(crate) fn remove(&mut self, id: ComposerId) -> Option<Composer> {
        let at = self.composers.iter().position(|composer| composer.id == id)?;
        self.front = self.front.filter(|&front| front != id);
        Some(self.composers.remove(at))
    }

    /// The composer in front, if one is.
    pub fn front(&self) -> Option<ComposerId> {
        self.front
    }

    /// Brings composer `id` to the front, with the keyboard back where it was in it; the one that
    /// was in front lets go of it.
    pub fn bring_forward(&mut self, id: ComposerId) {
        if self.composer(id).is_none() {
            return;
        }
        if let Some(was) = self.front.filter(|&was| was != id)
            && let Some(writing) = self.writing_mut(was)
        {
            writing.blur();
        }
        self.front = Some(id);
        if let Some(writing) = self.writing_mut(id) {
            writing.refocus();
        }
    }

    /// The keyboard came into composer `id`'s pane, to a button of it say: the composer is in
    /// front, and the keyboard stays where it came.
    pub fn came_into(&mut self, id: ComposerId) {
        if self.composer(id).is_some() {
            self.front = Some(id);
        }
    }

    /// The keyboard came to `field` of composer `id`, however it did: the composer is in front,
    /// and that is where the keyboard goes back to in it.
    pub(crate) fn entered(&mut self, id: ComposerId, field: Field) {
        if let Some(writing) = self.writing_mut(id) {
            writing.entered(field);
            self.front = Some(id);
        }
    }

    /// Composer `id`, ready, starts writing `writing`: with the keyboard, if it is in front.
    pub(crate) fn start(&mut self, id: ComposerId, mut writing: Writing) {
        let in_front = self.front == Some(id);
        let Some(composer) = self.composer_mut(id) else { return };
        if in_front {
            writing.refocus();
        }
        composer.stage = Stage::Writing(Box::new(writing));
    }

    /// Composer `id`'s pane was put away: its fields let go of the keyboard, which goes back to
    /// the window.
    pub fn put_away(&mut self, id: ComposerId) {
        if self.front == Some(id) {
            self.front = None;
            if let Some(writing) = self.writing_mut(id) {
                writing.blur();
            }
        }
    }

    /// Composer `id`'s field `field`, for the field to edit; a field of no composer left edits
    /// nothing that stays.
    pub(crate) fn edit_mut(&mut self, id: ComposerId, field: Field) -> &mut TextEdit {
        self.editing(id, |writing| writing.edit_mut(field))
    }

    /// What composer `id`'s assistant is told to write, for its field to edit; one of no composer
    /// left edits nothing that stays.
    pub(crate) fn instructions_mut(&mut self, id: ComposerId) -> &mut TextEdit {
        self.editing(id, |writing| &mut writing.assist.instructions)
    }

    /// The time composer `id` asks for, to send it then, for its field to edit; one asked for by no
    /// composer edits nothing that stays.
    pub(crate) fn when_mut(&mut self, id: ComposerId) -> &mut DateTimeFieldState {
        match self.composers.iter_mut().find(|composer| composer.id == id).and_then(|c| c.asking.as_mut()) {
            Some(Asking::PickTime(when)) => when,
            _ => {
                self.nowhen = DateTimeFieldState::default();
                &mut self.nowhen
            }
        }
    }

    /// The address composer `id` asks a link to go to, for its field to edit; one asked for by no
    /// composer edits nothing that stays.
    pub(crate) fn address_mut(&mut self, id: ComposerId) -> &mut TextEdit {
        match self.composers.iter_mut().find(|composer| composer.id == id).and_then(|c| c.asking.as_mut()) {
            Some(Asking::Link(address)) => address,
            _ => {
                self.nowhere = TextEdit::default();
                &mut self.nowhere
            }
        }
    }

    fn editing(&mut self, id: ComposerId, pick: impl FnOnce(&mut Writing) -> &mut TextEdit) -> &mut TextEdit {
        match self.composers.iter_mut().find(|composer| composer.id == id).and_then(Composer::writing_mut) {
            Some(writing) => pick(writing),
            None => {
                self.nowhere = TextEdit::default();
                &mut self.nowhere
            }
        }
    }
}

#[cfg(test)]
mod tests;
