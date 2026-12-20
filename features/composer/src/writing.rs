//! A message being written in a composer: its draft, the fields the person edits it in, whether
//! it is kept, the files on their way into it, and its writing assistant. The draft is what the
//! composer saves and sends; each field's text goes into it as the person types.

use std::ops::Range;
use std::sync::Arc;

use ore_core::{Account, Draft, Enclosed, Enclosure, MessageId, OutgoingAttachment, Prefill};
use rune::TextEdit;
use rune::machine::{Attempt, Seq};

use crate::answering::Carrying;
use crate::assist::Assist;
use crate::autosave::{Effect, Event, Saving};
use crate::files::Unattached;
use crate::suggestions::Suggesting;
use crate::{formatting, recipients};

/// One of a composer's fields the person types in.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Field {
    To,
    Cc,
    Bcc,
    Subject,
    Body,
}

impl Field {
    pub(crate) const ALL: [Self; 5] = [Self::To, Self::Cc, Self::Bcc, Self::Subject, Self::Body];

    /// What it is called, as its label shows it.
    pub(crate) fn name(self) -> &'static str {
        match self {
            Self::To => "To",
            Self::Cc => "Cc",
            Self::Bcc => "Bcc",
            Self::Subject => "Subject",
            Self::Body => "Message",
        }
    }
}

/// Files picked or dropped on a composer together, being read one after the other: their names
/// show in their place until each comes, and sending waits for them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Coming {
    pub(crate) attempt: Attempt,
    /// The files still to come, by their place among those picked, with their names: one comes, or
    /// the person stops it, and it leaves.
    pub(crate) files: Vec<(usize, String)>,
    /// Those that came but couldn't be attached: said together once the last has come, rather than
    /// one alert after another.
    unattached: Vec<Unattached>,
    /// Where they go.
    pub(crate) into: Place,
}

/// Where files on their way into a composer go.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Place {
    /// Attached to the message.
    Files,
    /// Set among its words where the caret is, as Gmail's Insert Photo sets them: those that are
    /// pictures mail shows; anything else is attached.
    Text,
}

/// The kinds of picture every mail program shows among a message's words.
const PICTURES: [&str; 4] = ["image/png", "image/jpeg", "image/gif", "image/webp"];

/// Whether a file of `mime_type` can be set among a message's words.
pub(crate) fn is_picture(mime_type: &str) -> bool {
    PICTURES.iter().any(|kind| mime_type.eq_ignore_ascii_case(kind))
}

#[derive(Debug)]
pub(crate) struct Writing {
    pub(crate) draft: Draft,
    /// The draft written elsewhere this one was taken up from: its first save takes its place, and
    /// throwing this one away deletes it.
    pub(crate) taken_from: Option<MessageId>,
    to: TextEdit,
    cc: TextEdit,
    bcc: TextEdit,
    subject: TextEdit,
    body: TextEdit,
    /// The field the keyboard goes back to when the composer is expanded: the one it was in last.
    resume: Field,
    /// The person asked for the Bcc row. It shows anyway while it holds anyone.
    pub(crate) asked_for_bcc: bool,
    pub(crate) saving: Saving,
    pub(crate) coming: Vec<Coming>,
    attempts: Seq,
    pub(crate) assist: Assist,
    /// The people the address field being typed in suggests.
    pub(crate) suggesting: Suggesting,
    /// What the draft encloses shows under its text: a forward's at once, a reply's quote once the
    /// person asks.
    pub(crate) shows_enclosure: bool,
    /// The formatting bar shows under the message, as it does in Gmail until the person hides it.
    pub(crate) shows_formatting: bool,
    /// An answer written under its conversation shows its To, Cc and Bcc rows, rather than the
    /// names of who it goes to: once the person asks, or the keyboard goes to one, and from the
    /// start while it goes to no one yet.
    pub(crate) shows_recipients: bool,
}

impl Writing {
    /// Writing `draft`, its fields as it holds them. The keyboard, once given to it, goes to To
    /// while that is empty, and else to the end of the person's own text.
    pub(crate) fn new(draft: Draft, taken_from: Option<MessageId>) -> Self {
        let mut body = formatting::edit(&draft.text, &draft.formatting);
        body.set_caret(draft.own_text_end());
        let resume = if draft.to.trim().is_empty() { Field::To } else { Field::Body };
        let shows_enclosure = draft.enclosure.as_ref().is_some_and(|enclosure| enclosure.kind == Enclosed::Forward);
        Self {
            to: recipients::edit(&draft.to),
            cc: recipients::edit(&draft.cc),
            bcc: recipients::edit(&draft.bcc),
            subject: TextEdit::new(draft.subject.clone()),
            body,
            draft,
            taken_from,
            resume,
            asked_for_bcc: false,
            saving: Saving::Saved,
            coming: Vec::new(),
            attempts: Seq::default(),
            assist: Assist::default(),
            suggesting: Suggesting::default(),
            shows_enclosure,
            shows_formatting: true,
            shows_recipients: resume == Field::To,
        }
    }

    pub(crate) fn edit(&self, field: Field) -> &TextEdit {
        match field {
            Field::To => &self.to,
            Field::Cc => &self.cc,
            Field::Bcc => &self.bcc,
            Field::Subject => &self.subject,
            Field::Body => &self.body,
        }
    }

    pub(crate) fn edit_mut(&mut self, field: Field) -> &mut TextEdit {
        match field {
            Field::To => &mut self.to,
            Field::Cc => &mut self.cc,
            Field::Bcc => &mut self.bcc,
            Field::Subject => &mut self.subject,
            Field::Body => &mut self.body,
        }
    }

    /// Gives `field` the keyboard, and takes it from the others. Bcc shows to take it, and so do
    /// the rows of who it goes to.
    pub(crate) fn focus(&mut self, field: Field) {
        for each in Field::ALL {
            self.edit_mut(each).focused = each == field;
        }
        self.resume = field;
        if field == Field::Bcc {
            self.asked_for_bcc = true;
        }
        if matches!(field, Field::To | Field::Cc | Field::Bcc) {
            self.shows_recipients = true;
        }
    }

    /// Gives the keyboard back to the field it was in last.
    pub(crate) fn refocus(&mut self) {
        self.focus(self.resume);
    }

    /// The keyboard came to `field`, however it did: that is where it goes back to.
    pub(crate) fn entered(&mut self, field: Field) {
        self.resume = field;
    }

    /// The keyboard left `field` at `now`: each entry there that names an address is a chip now, as
    /// in Gmail.
    pub(crate) fn left(&mut self, field: Field, now: f64) {
        if matches!(field, Field::To | Field::Cc | Field::Bcc) && recipients::chip(self.edit_mut(field), true) {
            self.typed(field, now);
        }
    }

    /// Hides the Bcc row, unless it holds anyone. Keyboard that was in it goes to To.
    pub(crate) fn hide_bcc(&mut self) {
        if self.has_bcc() {
            return;
        }
        self.asked_for_bcc = false;
        if self.bcc.focused {
            self.focus(Field::To);
        } else if self.resume == Field::Bcc {
            self.resume = Field::To;
        }
    }

    /// Its fields let go of the keyboard.
    pub(crate) fn blur(&mut self) {
        for field in Field::ALL {
            self.edit_mut(field).focused = false;
        }
    }

    /// Takes what the person typed in `field` into the draft at `now`, and how they formatted the
    /// message.
    pub(crate) fn typed(&mut self, field: Field, now: f64) {
        let typed = match field {
            Field::To | Field::Cc | Field::Bcc => {
                recipients::chip(self.edit_mut(field), false);
                recipients::field(self.edit(field))
            }
            Field::Subject | Field::Body => self.edit(field).text.clone(),
        };
        let into = match field {
            Field::To => &mut self.draft.to,
            Field::Cc => &mut self.draft.cc,
            Field::Bcc => &mut self.draft.bcc,
            Field::Subject => &mut self.draft.subject,
            Field::Body => &mut self.draft.text,
        };
        let mut changed = *into != typed;
        *into = typed;
        if field == Field::Body {
            let formatted = formatting::of(&self.body);
            changed |= formatted != self.draft.formatting;
            self.draft.formatting = formatted;
        }
        if changed {
            self.edited(now);
        }
    }

    /// Puts `text` in the message over `target` at `now`, as one step ⌘Z takes back, and selects
    /// it, for the person to see what came and work on it again.
    pub(crate) fn put(&mut self, target: Range<usize>, text: &str, now: f64) {
        self.body.undo_group(|body| {
            body.set_selection(target.start, target.end);
            body.insert(text);
        });
        self.body.set_selection(target.start, target.start + text.len());
        self.typed(Field::Body, now);
    }

    /// Puts `text`, written for the person outside the composer, in the message at `now`: over
    /// what is selected in it, or where the caret is, with the keyboard in the message after.
    pub(crate) fn insert(&mut self, text: &str, now: f64) {
        let (start, end) = self.body.range();
        self.put(start..end, text, now);
        self.focus(Field::Body);
    }

    /// Sends it from `email` of `account`. Another account's signature takes the place of the one
    /// Ore placed, and the caret stays where it was in the person's own text.
    pub(crate) fn send_from(&mut self, account: &Account, email: &str, now: f64) {
        if self.go_from(account, email) {
            self.edited(now);
        }
    }

    /// Goes from `email` of `account` because the account or address it went from went: what
    /// changes is kept at once ([`Event::Changed`]).
    pub(crate) fn moved_to(&mut self, account: &Account, email: &str) -> Effect {
        if self.go_from(account, email) { self.saving.step(Event::Changed) } else { Effect::None }
    }

    /// Has the draft go from `email` of `account`, its signature following and the body showing it.
    /// True when that changed it.
    fn go_from(&mut self, account: &Account, email: &str) -> bool {
        let (account_before, from_before) = (self.draft.account, self.draft.from.clone());
        let own_end = self.draft.own_text_end();
        self.draft.send_from(account, email);
        if self.draft.account == account_before && self.draft.from == from_before {
            return false;
        }
        if self.body.text != self.draft.text {
            let (caret, _) = self.body.range();
            let focused = self.body.focused;
            self.body = formatting::edit(&self.draft.text, &self.draft.formatting);
            self.body.focused = focused;
            self.body.set_caret(if caret <= own_end { caret } else { self.draft.own_text_end() });
        }
        true
    }

    /// Answers as `answer` does instead at `now`, leaving behind the files `carried` holds, those
    /// a forward carried ([`Draft::answer_as`](ore_core::Draft::answer_as)). Its fields show who it
    /// goes to and its subject anew, a forward shows what it carries at once, and the keyboard goes
    /// to To while it goes to no one.
    pub(crate) fn answer_as(&mut self, answer: &Prefill, carried: &Carrying, now: f64) {
        self.draft.answer_as(answer);
        self.draft.files.retain(|file| !carried.carries(file));
        self.to = recipients::edit(&self.draft.to);
        self.cc = recipients::edit(&self.draft.cc);
        self.subject = TextEdit::new(self.draft.subject.clone());
        self.shows_enclosure =
            self.draft.enclosure.as_ref().is_some_and(|enclosure| enclosure.kind == Enclosed::Forward);
        if self.draft.to.trim().is_empty() {
            self.focus(Field::To);
        }
        self.edited(now);
    }

    /// Carries what the message it has come to forward holds: `files`, and `enclosure` once it was
    /// read in full. What changes is kept at once ([`Event::Changed`]).
    pub(crate) fn carry(&mut self, enclosure: Option<Enclosure>, files: Vec<OutgoingAttachment>) -> Effect {
        let changed = enclosure.is_some() || !files.is_empty();
        if enclosure.is_some() {
            self.draft.enclosure = enclosure;
        }
        self.draft.files.extend(files);
        if changed { self.saving.step(Event::Changed) } else { Effect::None }
    }

    /// Attaches `files` at `now`.
    pub(crate) fn attach(&mut self, files: Vec<OutgoingAttachment>, now: f64) {
        if !files.is_empty() {
            self.draft.files.extend(files);
            self.edited(now);
        }
    }

    /// Takes what the draft encloses off it at `now`: a reply that quotes nothing.
    pub(crate) fn unenclose(&mut self, now: f64) {
        if self.draft.enclosure.take().is_some() {
            self.edited(now);
        }
    }

    /// Takes off the file holding `data` at `now`.
    pub(crate) fn remove_file(&mut self, data: &Arc<[u8]>, now: f64) {
        if let Some(at) = self.draft.files.iter().position(|file| Arc::ptr_eq(&file.data, data)) {
            self.draft.files.remove(at);
            self.edited(now);
        }
    }

    /// Files named `names` are on their way in, `into` the message as that says: the attempt that
    /// brings them.
    pub(crate) fn expect(&mut self, names: Vec<String>, into: Place) -> Attempt {
        let attempt = self.attempts.next();
        let files = names.into_iter().enumerate().collect();
        self.coming.push(Coming { attempt, files, unattached: Vec::new(), into });
        attempt
    }

    /// Sets `picture`, a file read, among the message's words at `now`: where the caret is, in
    /// place of what is selected, as one step ⌘Z takes back. It goes as a picture of its own,
    /// named in plain text as Gmail names one (`[image: name]`).
    pub(crate) fn set_picture(&mut self, picture: OutgoingAttachment, now: f64) {
        let content_id = self.draft.new_picture_id();
        let label = ore_core::picture_label(&picture.name);
        self.body.insert_pill(formatting::picture_pill(&content_id), &label);
        let OutgoingAttachment { mime_type, data, .. } = picture;
        self.draft.pictures.push(ore_core::InlineImage { content_id, mime_type, data });
        self.typed(Field::Body, now);
    }

    /// File `index` of those `attempt` brings came at `now`: attached when it was read, kept to be
    /// said when it couldn't be. Nothing happens for a file the person stopped, nor one the
    /// composer doesn't expect. Gives the files that couldn't be attached once the last has come.
    pub(crate) fn came(
        &mut self,
        attempt: Attempt,
        index: usize,
        read: Result<OutgoingAttachment, Unattached>,
        now: f64,
    ) -> Vec<Unattached> {
        let Some(at) = self.awaited(attempt, index) else { return Vec::new() };
        self.coming[at].files.retain(|(file, _)| *file != index);
        match read {
            Ok(file) if self.coming[at].into == Place::Text && is_picture(&file.mime_type) => {
                self.set_picture(file, now);
            }
            Ok(file) => self.attach(vec![file], now),
            Err(unattached) => self.coming[at].unattached.push(unattached),
        }
        self.left_out(at)
    }

    /// The person stopped file `index` of those `attempt` brings: it is waited for no longer, and
    /// let go when it comes. Gives the files that couldn't be attached when it was the last to come.
    pub(crate) fn stop(&mut self, attempt: Attempt, index: usize) -> Vec<Unattached> {
        let Some(at) = self.awaited(attempt, index) else { return Vec::new() };
        self.coming[at].files.retain(|(file, _)| *file != index);
        self.left_out(at)
    }

    /// Where among the batches on their way is the one `attempt` brings, while it still brings file
    /// `index`.
    fn awaited(&self, attempt: Attempt, index: usize) -> Option<usize> {
        self.coming
            .iter()
            .position(|coming| coming.attempt == attempt && coming.files.iter().any(|(file, _)| *file == index))
    }

    /// The files of batch `at` that couldn't be attached, once none is left to come: the batch is
    /// done with. Nothing while some are.
    fn left_out(&mut self, at: usize) -> Vec<Unattached> {
        if self.coming[at].files.is_empty() { self.coming.remove(at).unattached } else { Vec::new() }
    }

    /// The title bar's words: the subject, once there is one.
    pub(crate) fn title(&self) -> &str {
        let subject = self.draft.subject.trim();
        if subject.is_empty() { "New Message" } else { subject }
    }

    /// Whether the Bcc row shows: once asked for, and always while it holds anyone, who would
    /// otherwise get the message without the person seeing they will.
    pub(crate) fn shows_bcc(&self) -> bool {
        self.asked_for_bcc || self.has_bcc()
    }

    /// Whether anyone is typed in Bcc, so the row can't be hidden.
    pub(crate) fn has_bcc(&self) -> bool {
        !self.draft.bcc.trim().is_empty()
    }

    /// Whether Send is offered: something is typed in To, Cc or Bcc, and no file is on its way.
    /// Sending says what is wrong with what is typed rather than staying off without a reason.
    pub(crate) fn can_send(&self) -> bool {
        let typed = [&self.draft.to, &self.draft.cc, &self.draft.bcc].into_iter().any(|field| !field.trim().is_empty());
        typed && self.coming.is_empty()
    }

    fn edited(&mut self, now: f64) {
        let effect = self.saving.step(Event::Edited { now });
        debug_assert_eq!(effect, Effect::None, "an edit is kept once typing pauses, never at once");
    }
}

#[cfg(test)]
mod tests;
