//! The composers open in the window. Most are docked to its bottom-trailing corner as large mail
//! clients dock them: one expanded at a time, the rest minimized to their title bars beside it,
//! oldest first; the expanded one can fill the window instead. An answer can be written under the
//! conversation it answers instead, as Gmail writes one ([`Seat`]). One composer at a time is in
//! front: the one being written, which the keys and the menu bar act on ([`Dock::front`]).

use ore_core::{Answer, DraftId, Enclosure, InlineImage, MessageId};
use rune::TextEdit;
use rune_kit::DateTimeFieldState;

use crate::answering::Carrying;
use crate::asking::{Asking, InMenu, Questions};
use crate::autosave::{Effect, Event, Saving};
use crate::dropping::Held;
use crate::files::FileBatch;
use crate::preparing::Preparing;
use crate::quitting::Quitting;
use crate::ready::NotYet;
use crate::writing::{Field, Writing};

mod sent;

use sent::Sent;

/// One composer in the dock, for as long as it is open.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ComposerId(u64);

impl ComposerId {
    /// The key of the composer's element `part`.
    pub(crate) fn key(self, part: &str) -> String {
        format!("composer-{}-{part}", self.0)
    }
}

/// What a composer was opened for. An answer to a message, or a draft, opens one composer: asking again
/// brings that one forward.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Opened {
    /// A new message.
    New,
    Answer(MessageId, Answer),
    /// The draft `message` is filed as.
    Edit(MessageId),
}

impl Opened {
    /// The field the person can type in while it waits to start, having the keyboard: who a forward
    /// goes to, as it goes to no one yet, and what a reply says. None in a draft, whose own words
    /// aren't there yet to write among.
    pub(crate) fn ahead_field(self) -> Option<Field> {
        match self {
            Self::Answer(_, Answer::Forward) => Some(Field::To),
            Self::Answer(_, Answer::Reply | Answer::ReplyAll) => Some(Field::Body),
            Self::New | Self::Edit(_) => None,
        }
    }
}

/// Where a composer is written.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Seat {
    /// Docked in the window's corner.
    Corner,
    /// Under the conversation of the message it answers, where the reader shows that.
    Inline,
}

/// How far a composer has come.
#[derive(Debug)]
pub(crate) enum Stage {
    /// Waiting for what it starts from to be read: the message it answers, or a draft written
    /// elsewhere.
    Preparing(Box<Preparing>),
    Writing(Box<Writing>),
}

#[derive(Debug)]
pub(crate) struct Composer {
    pub(crate) id: ComposerId,
    pub(crate) opened_for: Opened,
    pub(crate) seat: Seat,
    pub(crate) stage: Stage,
    /// What it asks of the person, over the window while it is expanded.
    pub(crate) questions: Questions,
    /// Whether files are held over it, and where they would go.
    pub(crate) held: Held,
    /// The files of the message it forwards it carries, or waits for.
    pub(crate) carrying: Carrying,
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

    /// The draft it writes.
    pub(crate) fn draft(&self) -> &DraftId {
        match &self.stage {
            Stage::Writing(writing) => &writing.draft.id,
            Stage::Preparing(preparing) => &preparing.draft,
        }
    }

    /// The message that is filed as in Drafts, while it is in one.
    pub(crate) fn filed(&self) -> Option<MessageId> {
        match &self.stage {
            Stage::Writing(writing) => writing.filed,
            Stage::Preparing(preparing) => preparing.filed,
        }
    }

    /// What it holds is kept, filed as `filed` in Drafts.
    pub(crate) fn kept_as(&mut self, filed: Option<MessageId>) {
        match &mut self.stage {
            Stage::Writing(writing) => (writing.filed, writing.elsewhere) = (filed, None),
            Stage::Preparing(preparing) => preparing.filed = filed,
        }
    }

    /// Whether what it holds is kept.
    pub(crate) fn saving(&self) -> &Saving {
        match &self.stage {
            Stage::Writing(writing) => &writing.saving,
            Stage::Preparing(preparing) => &preparing.saving,
        }
    }

    pub(crate) fn saving_mut(&mut self) -> &mut Saving {
        match &mut self.stage {
            Stage::Writing(writing) => &mut writing.saving,
            Stage::Preparing(preparing) => &mut preparing.saving,
        }
    }

    /// The clock reached `now`: whether to keep what it holds, as the person paused.
    pub(crate) fn tick(&mut self, now: f64) -> Effect {
        match &mut self.stage {
            Stage::Writing(writing) => writing.tick(now),
            Stage::Preparing(preparing) => preparing.saving.step(Event::Tick { now }),
        }
    }

    /// It closes, or the window quits: whether to keep what it holds first.
    pub(crate) fn leave(&mut self) -> Effect {
        match &mut self.stage {
            Stage::Writing(writing) => writing.leave(),
            Stage::Preparing(preparing) => preparing.set_down(),
        }
    }

    /// The person may leave it any moment, as the app is to quit: whether to keep what it holds now.
    pub(crate) fn set_down(&mut self) -> Effect {
        match &mut self.stage {
            Stage::Writing(writing) => writing.set_down(),
            Stage::Preparing(preparing) => preparing.set_down(),
        }
    }

    /// The message it answers, if it answers one.
    pub(crate) fn answers(&self) -> Option<MessageId> {
        match self.opened_for {
            Opened::Answer(message, _) => Some(message),
            Opened::New | Opened::Edit(_) => None,
        }
    }

    /// Whether files are on their way into it: ones the person attached, or those of the message
    /// they made it a forward of.
    pub(crate) fn awaits_files(&self) -> bool {
        let given = match &self.stage {
            Stage::Writing(writing) => writing.awaits_files(),
            Stage::Preparing(preparing) => !preparing.given.is_empty(),
        };
        given || self.carrying == Carrying::Asked
    }

    /// Whether the person sent its message, which goes once what it waits for has come.
    pub(crate) fn is_going(&self) -> bool {
        matches!(self.questions.asked(), Some(Asking::OnceReady { .. }))
    }

    /// Whether it tells the person something they are yet to read: a file that couldn't be attached,
    /// or what it started without.
    pub(crate) fn is_telling(&self) -> bool {
        self.questions.is_telling()
    }

    /// Whether another version of the draft it took up is being read ([`elsewhere`](crate::elsewhere)).
    pub(crate) fn awaits_version(&self) -> bool {
        self.writing().is_some_and(Writing::awaits_version)
    }

    /// Whether it holds anything of the person's own, that closing or leaving it would lose. An
    /// answer starts with who it goes to, its subject and what it encloses filled in, and with the
    /// files a forward carries, none of them theirs: what they wrote is, and whom they added or took
    /// off, and the files they attached, come or on their way, and so is what they have the assistant
    /// write.
    pub(crate) fn holds_theirs(&self) -> bool {
        let writing = match &self.stage {
            Stage::Preparing(preparing) => return preparing.holds_theirs(),
            Stage::Writing(writing) => writing,
        };
        let draft = &writing.draft;
        let holds = match self.opened_for {
            Opened::Answer(..) => {
                draft.says_anything()
                    || writing.is_headed_anew()
                    || draft.files.iter().any(|file| !self.carrying.carries(file))
            }
            Opened::New | Opened::Edit(_) => draft.has_content(),
        };
        holds || writing.awaits_files() || writing.assist.holds_theirs()
    }

    /// Gives the keyboard back to the field it was in last.
    fn refocus(&mut self) {
        match &mut self.stage {
            Stage::Writing(writing) => writing.refocus(),
            Stage::Preparing(preparing) => preparing.ahead.focused = true,
        }
    }

    /// Its fields let go of the keyboard.
    fn blur(&mut self) {
        match &mut self.stage {
            Stage::Writing(writing) => writing.blur(),
            Stage::Preparing(preparing) => preparing.ahead.focused = false,
        }
    }

    /// Whether the keyboard is where it is typed in ahead of its start.
    fn is_typed_ahead_in(&self) -> bool {
        matches!(&self.stage, Stage::Preparing(preparing) if preparing.ahead.focused)
    }

    /// The title bar's words.
    pub(crate) fn title(&self) -> &str {
        self.writing().map_or("New Message", Writing::title)
    }
}

/// Which composer is in front, and how it shows.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Shown {
    /// None: every composer in the corner is minimized to its title bar, and none written under a
    /// conversation is being written.
    #[default]
    Minimized,
    /// One, expanded in the corner.
    Corner(ComposerId),
    /// One, filling the window.
    FullSize(ComposerId),
    /// One written under a conversation; those in the corner are minimized, so none covers it.
    Inline(ComposerId),
}

/// The composers open in a window.
#[derive(Debug, Default)]
pub struct Dock {
    /// Oldest first: a new one opens at the trailing end.
    composers: Vec<Composer>,
    /// Those whose messages were sent and may yet come back.
    sent: Vec<Sent>,
    shown: Shown,
    /// How wide the corner is, in points, as it was last laid out: none before it first was.
    pub(crate) room: Option<f32>,
    /// Whether the menu of the minimized composers that don't fit in the corner is open.
    pub(crate) listing_more: bool,
    /// What of the composers quitting waits for.
    pub(crate) quitting: Quitting,
    next: u64,
    /// A time picked for a composer that has just closed, or stopped asking for it, lands here,
    /// and goes no further: the kit's field always has one to edit.
    nowhen: DateTimeFieldState,
}

impl Dock {
    /// Whether no composer is open.
    pub fn is_empty(&self) -> bool {
        self.composers.is_empty()
    }

    /// When the next draft is due to be kept, for the window to wake then.
    pub fn next_due(&self) -> Option<f64> {
        self.composers.iter().filter_map(|composer| composer.saving().due()).reduce(f64::min)
    }

    /// Whether no composer waits for what the host reads for it: a message to start from, or files
    /// to attach.
    pub fn is_settled(&self) -> bool {
        let settled = |composer: &Composer| {
            composer.writing().is_some() && !composer.awaits_files() && !composer.awaits_version()
        };
        self.composers.iter().all(settled)
    }

    /// Whether a composer is in front, being written in or getting ready to be: the keyboard is its own,
    /// where it goes back to the window once none is.
    pub fn is_in_front(&self) -> bool {
        self.front().is_some()
    }

    /// Whether the composer in front asks the person something over the window: what nothing
    /// behind it moves for.
    pub fn is_asking(&self) -> bool {
        self.front().and_then(|id| self.composer(id)).is_some_and(|composer| composer.questions.asked().is_some())
    }

    /// Whether a composer in the corner covers the foot of the window, expanded or minimized to its
    /// title bar.
    pub fn covers_foot(&self) -> bool {
        self.composers.iter().any(|composer| composer.seat == Seat::Corner)
    }

    /// Whether composer `id` is open and waits for what the host reads of a message for it: the
    /// message it answers, a draft written elsewhere or another version of it, or the files of the one
    /// it now forwards.
    pub fn is_preparing(&self, id: ComposerId) -> bool {
        self.composer(id).is_some_and(|composer| {
            matches!(composer.stage, Stage::Preparing(_))
                || composer.carrying == Carrying::Asked
                || composer.awaits_version()
        })
    }

    /// Whether the composer in front is written in: one that can take text put into its message
    /// from outside ([`insert`](crate::insert)).
    pub fn takes_text(&self) -> bool {
        self.front().is_some_and(|id| self.writing(id).is_some())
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

    /// The message composer `composer` answers or forwards, if it does.
    pub fn answered(&self, composer: ComposerId) -> Option<MessageId> {
        self.composers.iter().find(|open| open.id == composer)?.answers()
    }

    /// The pictures the person set in the open composers' messages, for the host to make ready to
    /// show ([`ComposerHost::picture`](crate::ComposerHost::picture)).
    pub fn pictures(&self) -> impl Iterator<Item = (ComposerId, &InlineImage)> {
        self.composers
            .iter()
            .filter_map(|composer| Some((composer.id, composer.writing()?)))
            .flat_map(|(id, writing)| writing.draft.pictures.iter().map(move |picture| (id, picture)))
    }

    /// Calls the message each composer was opened for as `now` calls it: one that gave way to another
    /// is that one from then on (`MailStore::goes_on_as`), and its answer is written under it still.
    pub fn rename(&mut self, now: impl Fn(MessageId) -> MessageId) {
        let sent = self.sent.iter_mut().map(|sent| &mut sent.composer);
        for composer in self.composers.iter_mut().chain(sent) {
            composer.opened_for = match composer.opened_for {
                Opened::New => Opened::New,
                Opened::Answer(message, answer) => Opened::Answer(now(message), answer),
                Opened::Edit(message) => Opened::Edit(now(message)),
            };
        }
    }

    /// The most bytes file `index` of `batch` may have to go in its message, for the host to read it no
    /// further ([`ComposerHost::read_files`](crate::ComposerHost::read_files)): what is left of what any
    /// message carries. None once it isn't waited for: the person stopped it, or its composer closed.
    pub fn takes(&self, batch: FileBatch, index: usize) -> Option<u64> {
        let writing = self.writing(batch.composer)?;
        writing.coming.awaits(batch.attempt, index).then(|| writing.room())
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

    /// Whether composer `id`'s message can go, and why where it can't yet ([`Composer::ready`]).
    pub(crate) fn ready(&self, id: ComposerId) -> Result<(), NotYet> {
        self.composer(id).map_or(Err(NotYet::Opening), Composer::ready)
    }

    /// The composer opened for `opened_for`, if one is.
    pub(crate) fn opened_for(&self, opened_for: Opened) -> Option<ComposerId> {
        self.composers.iter().find(|composer| composer.opened_for == opened_for).map(|composer| composer.id)
    }

    /// The composer writing the draft `id`, if one is.
    pub(crate) fn writing_draft(&self, id: &DraftId) -> Option<ComposerId> {
        self.composers.iter().find(|composer| composer.draft() == id).map(|composer| composer.id)
    }

    /// Opens a composer for `opened_for` at `stage`, written at `seat`, in front.
    pub(crate) fn add(&mut self, opened_for: Opened, seat: Seat, stage: Stage) -> ComposerId {
        self.next += 1;
        let id = ComposerId(self.next);
        let carrying = Carrying::Nothing;
        let questions = Questions::default();
        self.composers.push(Composer { id, opened_for, seat, stage, questions, held: Held::default(), carrying });
        self.bring_forward(id);
        id
    }

    /// Takes composer `id` out of the dock, and gives it back.
    pub(crate) fn remove(&mut self, id: ComposerId) -> Option<Composer> {
        let at = self.composers.iter().position(|composer| composer.id == id)?;
        if self.front() == Some(id) {
            self.shown = Shown::Minimized;
        }
        Some(self.composers.remove(at))
    }

    /// The composer in front, if one is: the one being written, expanded in the corner or under
    /// its conversation.
    pub(crate) fn front(&self) -> Option<ComposerId> {
        match self.shown {
            Shown::Minimized => None,
            Shown::Corner(id) | Shown::FullSize(id) | Shown::Inline(id) => Some(id),
        }
    }

    /// The composer expanded in the corner, if one is.
    pub(crate) fn expanded(&self) -> Option<ComposerId> {
        match self.shown {
            Shown::Minimized | Shown::Inline(_) => None,
            Shown::Corner(id) | Shown::FullSize(id) => Some(id),
        }
    }

    /// Whether the expanded composer fills the window.
    pub(crate) fn is_full_size(&self) -> bool {
        matches!(self.shown, Shown::FullSize(_))
    }

    /// Brings composer `id` in front, taking whichever was there back, and gives it the keyboard
    /// back where it was: expanded in the corner, filling the window if the one in front did, or
    /// under its conversation.
    pub(crate) fn bring_forward(&mut self, id: ComposerId) {
        let Some(seat) = self.composer(id).map(|composer| composer.seat) else { return };
        // What shows in the corner changes: the menu of those that don't fit lists others now.
        self.listing_more = false;
        if let Some(was) = self.front().filter(|&was| was != id)
            && let Some(composer) = self.composer_mut(was)
        {
            composer.blur();
        }
        self.shown = match seat {
            Seat::Inline => Shown::Inline(id),
            Seat::Corner if self.is_full_size() => Shown::FullSize(id),
            Seat::Corner => Shown::Corner(id),
        };
        if let Some(composer) = self.composer_mut(id) {
            composer.refocus();
        }
    }

    /// Composer `id`, ready, starts writing `writing`: with the keyboard, if it waited with it, or what it
    /// asks over the window has it meanwhile. The person may have gone on elsewhere, to search say, and
    /// types there.
    pub(crate) fn start(&mut self, id: ComposerId, mut writing: Writing) {
        let is_asking = self.front() == Some(id) && self.is_asking();
        let Some(composer) = self.composer_mut(id) else { return };
        if composer.is_typed_ahead_in() || is_asking {
            writing.refocus();
        }
        writing.comes_up = composer.seat == Seat::Inline;
        composer.stage = Stage::Writing(Box::new(writing));
    }

    /// Takes composer `id` back from the front, if it is there: minimized to its title bar in the
    /// corner, or left as it is under its conversation. Its fields let go of the keyboard, which
    /// goes back to the window.
    pub(crate) fn minimize(&mut self, id: ComposerId) {
        if self.front() == Some(id) {
            self.shown = Shown::Minimized;
            if let Some(composer) = self.composer_mut(id) {
                composer.blur();
            }
        }
    }

    /// The expanded composer fills the window, or goes back to the corner.
    pub(crate) fn toggle_full_size(&mut self) {
        self.shown = match self.shown {
            Shown::Corner(id) => Shown::FullSize(id),
            Shown::FullSize(id) => Shown::Corner(id),
            shown @ (Shown::Minimized | Shown::Inline(_)) => shown,
        };
    }

    /// Composer `id`, written under its conversation, moves to the corner: expanded there if it
    /// was in front, minimized otherwise. The keyboard stays where it is, in one of its fields or
    /// elsewhere in the window. The menu of how it answers closes, as the corner has none.
    pub(crate) fn pop_out(&mut self, id: ComposerId) {
        let Some(composer) = self.composer_mut(id) else { return };
        composer.seat = Seat::Corner;
        if let Some(writing) = composer.writing_mut() {
            writing.comes_up = false;
        }
        if matches!(composer.questions.asked(), Some(Asking::InMenu(InMenu::Answering))) {
            composer.questions.settle();
        }
        if self.shown == Shown::Inline(id) {
            self.listing_more = false;
            self.shown = Shown::Corner(id);
        }
    }

    /// The expanded composer goes back to the corner, if it fills the window.
    pub(crate) fn exit_full_size(&mut self) {
        if let Shown::FullSize(id) = self.shown {
            self.shown = Shown::Corner(id);
        }
    }

    /// Composer `id`'s field `field`, for the field to edit; none once the composer closed.
    pub(crate) fn edit_mut(&mut self, id: ComposerId, field: Field) -> Option<&mut TextEdit> {
        Some(self.writing_mut(id)?.edit_mut(field))
    }

    /// What the person types in composer `id` ahead of its start, for its field to edit; none once
    /// it started or closed.
    pub(crate) fn ahead_mut(&mut self, id: ComposerId) -> Option<&mut TextEdit> {
        match &mut self.composer_mut(id)?.stage {
            Stage::Preparing(preparing) => Some(&mut preparing.ahead),
            Stage::Writing(_) => None,
        }
    }

    /// The person typed in composer `id` ahead of its start, at `now`.
    pub(crate) fn typed_ahead(&mut self, id: ComposerId, now: f64) {
        if let Some(composer) = self.composer_mut(id).filter(|composer| composer.writing().is_none()) {
            let effect = composer.saving_mut().step(Event::Edited { now });
            debug_assert_eq!(effect, Effect::None, "an edit is kept once typing pauses, never at once");
        }
    }

    /// The time composer `id` asks for, to send it then, for its field to edit; one asked for by no
    /// composer edits nothing that stays.
    pub(crate) fn when_mut(&mut self, id: ComposerId) -> &mut DateTimeFieldState {
        match self.composers.iter_mut().find(|composer| composer.id == id).and_then(|c| c.questions.asked_mut()) {
            Some(Asking::PickTime(when)) => when,
            _ => {
                self.nowhen = DateTimeFieldState::default();
                &mut self.nowhen
            }
        }
    }

    /// The address composer `id` asks a link to go to, for its field to edit; none once it stopped
    /// asking.
    pub(crate) fn address_mut(&mut self, id: ComposerId) -> Option<&mut TextEdit> {
        match self.composer_mut(id)?.questions.asked_mut()? {
            Asking::Link(address) => Some(address),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests;
