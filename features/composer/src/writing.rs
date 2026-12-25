//! A message being written in a composer: its draft, the fields the person edits it in, whether
//! it is kept, the files on their way into it, and its writing assistant. The draft is what the
//! composer saves and sends; each field's text goes into it as the person types.

use std::ops::Range;
use std::sync::Arc;

use ore_core::{
    Account, Address, Draft, Enclosed, Enclosure, LeftOut, MessageId, OutgoingAttachment, OutgoingMessage, Prefill,
    Timestamp, Typed, parse_typed,
};
use rune::machine::Attempt;
use rune::{RetainedRegion, TextEdit};

use crate::answering::Carrying;
use crate::assist::Assist;
use crate::autosave::{Effect, Event, Saving};
use crate::elsewhere::Elsewhere;
use crate::files::coming::{Come, Coming, Spot};
use crate::files::removed::{Removed, Says, Taken};
use crate::files::{Place, Unattached};
use crate::picked::Sizing;
use crate::suggestions::Suggesting;
use crate::{formatting, recipients};

mod pictures;

pub(crate) use pictures::Picked;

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

    /// Whether it takes addresses, and so suggests people.
    pub(crate) fn takes_people(self) -> bool {
        matches!(self, Self::To | Self::Cc | Self::Bcc)
    }
}

/// Whom a message goes to and what it is about, as its header fields hold them.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Heading {
    to: Vec<Typed>,
    cc: Vec<Typed>,
    bcc: Vec<Typed>,
    subject: String,
}

impl Heading {
    fn of(draft: &Draft) -> Self {
        Self {
            to: parse_typed(&draft.to),
            cc: parse_typed(&draft.cc),
            bcc: parse_typed(&draft.bcc),
            subject: draft.subject.trim().to_owned(),
        }
    }

    /// The entries of `typed` it doesn't go to by itself: those the person added.
    fn added(&self, typed: &[Typed]) -> Vec<Typed> {
        let named = |entry: &&Typed| match entry {
            Typed::Address(address) => names(&self.to, address) || names(&self.cc, address),
            Typed::Unreadable(_) => false,
        };
        typed.iter().filter(|entry| !named(entry)).cloned().collect()
    }
}

/// Whom the person added to an answer, beside those it goes to by itself.
#[derive(Clone, Debug, Default)]
struct Added {
    to: Vec<Typed>,
    cc: Vec<Typed>,
    bcc: Vec<Typed>,
}

impl Added {
    /// Those of them a message headed `heading` still goes to.
    fn still_in(self, heading: &Heading) -> Self {
        let lists = [&heading.to, &heading.cc, &heading.bcc];
        let still = |mut entries: Vec<Typed>| {
            entries.retain(|entry| lists.iter().any(|list| list.contains(entry)));
            entries
        };
        Self { to: still(self.to), cc: still(self.cc), bcc: still(self.bcc) }
    }
}

/// Whether `entries` name `address`.
fn names(entries: &[Typed], address: &Address) -> bool {
    entries.iter().any(|entry| matches!(entry, Typed::Address(named) if named.is(&address.email)))
}

#[derive(Debug)]
pub(crate) struct Writing {
    pub(crate) draft: Draft,
    /// Whom it went to and what it was about before the person changed any of it: for an answer,
    /// what its message and the way it answers make it ([`answer_as`](Self::answer_as)).
    started: Heading,
    /// The person chose the address it goes from: that stays, however it comes to answer.
    chose_from: bool,
    /// Whom the person had added to the reply this was before they made it a forward, for them to
    /// get the reply it may be made again.
    added_to_reply: Added,
    /// The message it is filed as in Drafts: the one it was last kept as, or, not kept yet, the
    /// draft written elsewhere it was taken up from, whose place its first save takes. None while it
    /// is in no Drafts.
    pub(crate) filed: Option<MessageId>,
    /// When it was to go, before the person took it back to change it: it goes then no more, unless they
    /// schedule it again.
    pub(crate) was_for: Option<Timestamp>,
    /// The draft written elsewhere it was taken up from, while its first save is to take that one's
    /// place and its server may have another version of it under the same name.
    pub(crate) elsewhere: Option<Box<Elsewhere>>,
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
    pub(crate) coming: Coming,
    /// The files the person took off, for ⌘Z to give back.
    removed: Removed,
    pub(crate) assist: Assist,
    /// The people the address field being typed in suggests, while it suggests any.
    pub(crate) suggesting: Option<Suggesting>,
    /// What the draft encloses shows under its text: a forward's at once, a reply's quote once the
    /// person asks.
    pub(crate) shows_enclosure: bool,
    /// A reply encloses what it answers, until the person takes that off.
    pub(crate) quotes: bool,
    /// The formatting bar shows under the message, as it does in Gmail until the person hides it.
    pub(crate) shows_formatting: bool,
    /// An answer written under its conversation shows its To, Cc and Bcc rows, rather than the
    /// names of who it goes to: once the person asks, or the keyboard goes to one, and from the
    /// start while it goes to no one yet.
    pub(crate) shows_recipients: bool,
    /// An answer written under its conversation comes up there: the page brings all of it into view
    /// ([`inline`](crate::inline)), so the field with the keyboard doesn't scroll to its caret, which
    /// would cut that short.
    pub(crate) comes_up: bool,
    /// How wide the message is, in points, as it was last laid out: no picture shows wider.
    pub(crate) column: Option<f32>,
    pub(crate) sizing: Sizing,
    /// Where what goes round the picture picked is drawn.
    pub(crate) round: RetainedRegion,
}

impl Writing {
    /// Writing `draft`, its fields as it holds them. The keyboard, once given to it, goes to To
    /// while that is empty, and else to the end of the person's own text.
    pub(crate) fn new(draft: Draft, filed: Option<MessageId>) -> Self {
        let mut body = formatting::edit(&draft.text, &draft.formatting);
        body.set_caret(draft.own_text_end());
        let resume = if draft.to.trim().is_empty() { Field::To } else { Field::Body };
        let shows_enclosure = draft.enclosure.as_ref().is_some_and(|enclosure| enclosure.kind == Enclosed::Forward);
        Self {
            started: Heading::of(&draft),
            chose_from: false,
            added_to_reply: Added::default(),
            quotes: true,
            to: recipients::edit(&draft.to),
            cc: recipients::edit(&draft.cc),
            bcc: recipients::edit(&draft.bcc),
            subject: TextEdit::new(draft.subject.clone()),
            body,
            draft,
            filed,
            was_for: None,
            elsewhere: None,
            resume,
            asked_for_bcc: false,
            saving: Saving::Saved,
            coming: Coming::default(),
            removed: Removed::default(),
            assist: Assist::default(),
            suggesting: None,
            shows_enclosure,
            shows_formatting: true,
            shows_recipients: resume == Field::To,
            comes_up: false,
            column: None,
            sizing: Sizing::default(),
            round: RetainedRegion::default(),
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
        self.blur();
        self.edit_mut(field).focused = true;
        self.resume = field;
        if field == Field::Bcc {
            self.asked_for_bcc = true;
        }
        if field.takes_people() {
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
    /// in Gmail, and whom it suggested for the one being typed goes.
    pub(crate) fn left(&mut self, field: Field, now: f64) {
        if !field.takes_people() {
            return;
        }
        self.suggesting.take_if(|suggesting| suggesting.field == field);
        if recipients::chip(self.edit_mut(field), true) {
            self.changed(field, now);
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

    /// Its fields let go of the keyboard, the assistant's among them.
    pub(crate) fn blur(&mut self) {
        for field in Field::ALL {
            self.edit_mut(field).focused = false;
        }
        self.assist.instructions.focused = false;
    }

    /// Takes what the person typed in `field` into the draft at `now`, each address they finished
    /// there a chip.
    pub(crate) fn typed(&mut self, field: Field, now: f64) {
        if field.takes_people() {
            recipients::chip(self.edit_mut(field), false);
        }
        self.changed(field, now);
    }

    /// Takes what `field` holds into the draft at `now`, as it is: what the person undid, or did
    /// again, stays so.
    pub(crate) fn changed(&mut self, field: Field, now: f64) {
        if self.take(field) {
            self.edited(now);
        }
    }

    /// Takes what `field` holds into the draft, and how the message is formatted. True when that
    /// changed it.
    fn take(&mut self, field: Field) -> bool {
        let typed =
            if field.takes_people() { recipients::field(self.edit(field)) } else { self.edit(field).text.clone() };
        let into = match field {
            Field::To => &mut self.draft.to,
            Field::Cc => &mut self.draft.cc,
            Field::Bcc => &mut self.draft.bcc,
            Field::Subject => &mut self.draft.subject,
            Field::Body => &mut self.draft.text,
        };
        let changed = *into != typed;
        if changed && field == Field::Body {
            self.coming.follow(into, &typed);
        }
        *into = typed;
        let reformatted = field == Field::Body && self.take_formatting();
        changed || reformatted
    }

    /// The clock reached `now`: whether to keep the draft, as the person paused.
    pub(crate) fn tick(&mut self, now: f64) -> Effect {
        if self.take_formatting() {
            self.edited(now);
        }
        self.saving.step(Event::Tick { now })
    }

    /// Takes all its fields show into the draft, for it to go as the person sees it, each address a
    /// chip. The person is done with them. True when that changed it.
    pub(crate) fn settle(&mut self) -> bool {
        let mut changed = self.take_unfinished();
        for field in Field::ALL.into_iter().filter(|field| field.takes_people()) {
            changed |= recipients::chip(self.edit_mut(field), true) && self.take(field);
        }
        changed
    }

    /// Takes into the draft what the person did that it has yet to hear of: the formatting they gave
    /// it, and a word an input method still composes, which is no field's text until it is finished.
    /// True when that changed it.
    fn take_unfinished(&mut self) -> bool {
        let mut changed = self.take_formatting();
        for field in Field::ALL {
            changed |= self.edit_mut(field).finish_composition() && self.take(field);
        }
        changed
    }

    /// Its composer is leaving it, closing or the window quitting: whether to keep the draft first.
    /// Files still on their way, and what the assistant writes, are waited for no longer: the draft says that
    /// it lacks those files. That, and an address settled as it is left, is worth keeping, but not putting
    /// back in Drafts what left.
    pub(crate) fn leave(&mut self) -> Effect {
        let lacks = self.awaits_files();
        self.draft = self.to_keep();
        self.coming.clear();
        self.assist = Assist::default();
        let effect = self.set_down();
        if (self.settle() || lacks) && !self.has_left() { Effect::Save } else { effect }
    }

    /// The person may leave it any moment, as the app is to quit: whether to keep the draft now.
    pub(crate) fn set_down(&mut self) -> Effect {
        // What they did last is their own, and here alone even where the draft has left Drafts.
        let did = if self.take_unfinished() { self.saving.step(Event::Changed) } else { Effect::None };
        let effect = self.saving.step(Event::Leave);
        if did == Effect::Save { did } else { effect }
    }

    /// The draft as it is kept, should it be opened again from there: it says that it lacks the files still on
    /// their way into it, a picture pasted among its words too, which would be no more than its name there.
    pub(crate) fn to_keep(&self) -> Draft {
        let mut draft = self.draft.clone();
        draft.left_out.files = draft.left_out.files.and(self.awaited().map(str::to_owned).collect());
        draft
    }

    /// Whether what was kept of it left Drafts by other hands, and the person is yet to say whether to
    /// go on with it.
    pub(crate) fn has_left(&self) -> bool {
        matches!(self.saving, Saving::Left { .. })
    }

    /// Whether another version of the draft it took up is being read, before it may take its place.
    pub(crate) fn awaits_version(&self) -> bool {
        self.elsewhere.as_ref().is_some_and(|elsewhere| elsewhere.is_awaited)
    }

    /// It left as `draft`, which was sent, and is back, in no Drafts: that names what it answers as it is known
    /// now.
    pub(crate) fn come_back(&mut self, draft: Draft) {
        (self.draft, self.filed, self.elsewhere, self.saving) = (draft, None, None, Saving::Saved);
    }

    /// It is a draft apart from the one it took up, whose place it takes no more.
    pub(crate) fn part(&mut self) {
        (self.filed, self.elsewhere) = (None, None);
    }

    /// Takes up what the person typed ahead of its start in `ahead`: it goes on in `field`, where they
    /// typed it, the caret where it was in it. A word they still compose there is finished, as in any
    /// field left. True when that changed it: it is kept nowhere yet.
    pub(crate) fn take_up(&mut self, field: Field, mut ahead: TextEdit) -> bool {
        ahead.finish_composition();
        if ahead.text.is_empty() {
            return false;
        }
        let edit = self.edit_mut(field);
        let (start, _) = edit.range();
        edit.insert(&ahead.text);
        edit.set_selection(start + ahead.anchor, start + ahead.focus);
        if field.takes_people() {
            recipients::chip(self.edit_mut(field), false);
        }
        self.resume = field;
        self.take(field)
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

    /// Puts `answer`, which the assistant wrote over `target` having read it as
    /// [`marked_up`](Self::marked_up) says it, in its place at `now`, with what it keeps of the formatting
    /// and the pictures there: one step ⌘Z takes back, and selected, as [`put`](Self::put) leaves it.
    pub(crate) fn write_over(&mut self, target: Range<usize>, answer: &str, now: f64) {
        let was = formatting::of(&self.body);
        let (text, formatted) = was.written_over(&self.body.text, target.clone(), answer);
        formatting::put_over(&mut self.body, target, &text, &formatted);
        self.typed(Field::Body, now);
    }

    /// What `range` of the message says, for the assistant to write over.
    pub(crate) fn marked_up(&self, range: Range<usize>) -> String {
        formatting::of(&self.body).marked_up(&self.body.text, range)
    }

    /// Puts `text`, written for the person outside the composer, in the message at `now`: over
    /// what is selected in it, or where the caret is, with the keyboard in the message after.
    pub(crate) fn insert(&mut self, text: &str, now: f64) {
        let (start, end) = self.body.range();
        self.put(start..end, text, now);
        self.focus(Field::Body);
    }

    /// Sends it from `email` of `account`, which the person chose. Another account's signature takes the
    /// place of the one Ore placed, and the caret stays where it was in the person's own text.
    pub(crate) fn send_from(&mut self, account: &Account, email: &str, now: f64) {
        self.chose_from = true;
        if self.go_from(account, email) {
            self.edited(now);
        }
    }

    /// Goes from `email` of `account` because the account it went from went: what changes is kept at
    /// once ([`Event::Changed`]).
    pub(crate) fn moved_to(&mut self, account: &Account, email: &str) -> Effect {
        if self.go_from(account, email) { self.saving.step(Event::Changed) } else { Effect::None }
    }

    /// Has the draft go from `email` of `account`, its signature following and the body showing it.
    /// True when that changed it.
    fn go_from(&mut self, account: &Account, email: &str) -> bool {
        let (account_before, from_before) = (self.draft.account, self.draft.from.clone());
        let own_end = self.draft.own_text_end();
        // With the pictures still to come, for them to stand where they do in the body it makes anew.
        self.draft.formatting = formatting::of(&self.body);
        self.draft.send_from(account, email);
        if self.draft.account == account_before && self.draft.from == from_before {
            self.take_formatting();
            return false;
        }
        if self.body.text != self.draft.text {
            self.coming.follow(&self.body.text, &self.draft.text);
            let (caret, _) = self.body.range();
            let focused = self.body.focused;
            self.body = formatting::edit(&self.draft.text, &self.draft.formatting);
            self.body.focused = focused;
            self.body.set_caret(if caret <= own_end { caret } else { self.draft.own_text_end() });
        }
        self.take_formatting();
        true
    }

    /// Whether the person changed whom it goes to, or what it is about.
    pub(crate) fn is_headed_anew(&self) -> bool {
        Heading::of(&self.draft) != self.started
    }

    /// Whether it forwards a message.
    fn forwards(&self) -> bool {
        self.draft.enclosure.as_ref().is_some_and(|enclosure| enclosure.kind == Enclosed::Forward)
    }

    /// Answers as `answer` does instead at `now`, leaving behind the files `carried` holds, those
    /// a forward carried ([`Draft::answer_as`](ore_core::Draft::answer_as)). Whom the person added to
    /// a reply gets this one too; whom they forwarded to, seen or not, don't get a reply, which goes
    /// to those in the conversation and whom they had added to it. The address it goes from and the
    /// subject stay as they are where the person chose the one or changed the other. Its fields show
    /// who it goes to and its subject anew, a forward shows what it carries at once, and the keyboard
    /// goes on in the message, or to To while it goes to no one: it is written anew where it shows, and
    /// the field the keyboard was in with it.
    pub(crate) fn answer_as(&mut self, answer: &Prefill, carried: &Carrying, now: f64) {
        let was = Heading::of(&self.draft);
        let added = if self.forwards() {
            std::mem::take(&mut self.added_to_reply).still_in(&was)
        } else {
            let (to, cc) = (self.started.added(&was.to), self.started.added(&was.cc));
            self.added_to_reply = Added { to, cc, bcc: was.bcc };
            self.added_to_reply.clone()
        };
        let from = self.chose_from.then(|| self.draft.from.clone());
        let subject = (was.subject != self.started.subject).then(|| self.draft.subject.clone());
        self.draft.answer_as(answer);
        self.started = Heading { bcc: std::mem::take(&mut self.started.bcc), ..Heading::of(&self.draft) };
        self.draft.to = recipients::joined(&self.started.to, &self.started.added(&added.to));
        self.draft.cc = recipients::joined(&self.started.cc, &self.started.added(&added.cc));
        self.draft.bcc = recipients::joined(&[], &added.bcc);
        if let Some(chosen) = from {
            self.draft.from = chosen;
        }
        self.draft.files.retain(|file| !carried.carries(file));
        self.to = recipients::edit(&self.draft.to);
        self.cc = recipients::edit(&self.draft.cc);
        self.bcc = recipients::edit(&self.draft.bcc);
        match subject {
            Some(theirs) => self.draft.subject = theirs,
            None => self.subject = TextEdit::new(self.draft.subject.clone()),
        }
        self.shows_enclosure = self.forwards();
        let nobody = self.draft.to.trim().is_empty();
        self.focus(if nobody { Field::To } else { Field::Body });
        self.edited(now);
    }

    /// Carries what the message it has come to forward holds: `files`, and `enclosure` once it was
    /// read in full; and goes without `left_out` of it. What changes is kept at once ([`Event::Changed`]).
    pub(crate) fn carry(
        &mut self,
        enclosure: Option<Enclosure>,
        files: Vec<OutgoingAttachment>,
        left_out: LeftOut,
    ) -> Effect {
        let changed = enclosure.is_some() || !files.is_empty() || self.draft.left_out != left_out;
        if enclosure.is_some() {
            self.draft.enclosure = enclosure;
        }
        self.draft.files.extend(files);
        self.draft.left_out = left_out;
        if changed { self.saving.step(Event::Changed) } else { Effect::None }
    }

    /// Attaches `files` at `now`.
    pub(crate) fn attach(&mut self, files: Vec<OutgoingAttachment>, now: f64) {
        if !files.is_empty() {
            files.into_iter().for_each(|file| self.put_file(file));
            self.edited(now);
        }
    }

    /// Puts `file` with those the message goes with: one it lacked by that name, it lacks no more.
    fn put_file(&mut self, file: OutgoingAttachment) {
        self.draft.left_out.files.supply(&file.name);
        self.draft.files.push(file);
    }

    /// Takes what the draft encloses off it at `now`: a reply that quotes nothing.
    pub(crate) fn unenclose(&mut self, now: f64) {
        self.quotes = false;
        self.draft.left_out.text = false;
        if self.draft.enclosure.take().is_some() {
            self.edited(now);
        }
    }

    /// Takes off the file holding `data` at `now`: ⌘Z gives it back.
    pub(crate) fn remove_file(&mut self, data: &Arc<[u8]>, now: f64) {
        if let Some(index) = self.draft.files.iter().position(|file| Arc::ptr_eq(&file.data, data)) {
            let file = self.draft.files.remove(index);
            self.removed.add(Taken { file, index, says: self.says() });
            self.edited(now);
        }
    }

    /// Gives back at `now` the file taken off last, where it was, when that is the last thing the person did
    /// here: false when it isn't, for ⌘Z to be the field's. A file there is no room for any more is why it
    /// can't come back.
    pub(crate) fn undo_removal(&mut self, now: f64) -> Result<bool, Unattached> {
        let says = self.says();
        let Some(Taken { file, index, .. }) = self.removed.undo(&says) else { return Ok(false) };
        if file.data.len() as u64 > self.room() {
            self.removed.redo(&says);
            return Err(Unattached::TooLarge(file.name));
        }
        self.draft.files.insert(index.min(self.draft.files.len()), file);
        self.edited(now);
        Ok(true)
    }

    /// Takes off again at `now` the file [`undo_removal`](Self::undo_removal) gave back last: false when
    /// that isn't the last thing the person did here.
    pub(crate) fn redo_removal(&mut self, now: f64) -> bool {
        let Some(taken) = self.removed.redo(&self.says()) else { return false };
        self.draft.files.retain(|file| !Arc::ptr_eq(&file.data, &taken.file.data));
        self.edited(now);
        true
    }

    /// What its fields hold now.
    fn says(&self) -> Says {
        Says { fields: Field::ALL.map(|field| self.edit(field).text.clone()), formatting: formatting::of(&self.body) }
    }

    /// Files named `names` are on their way in, `into` the message as that says: the attempt that
    /// brings them. Pictures set among the words go where the caret is now, after what is selected.
    pub(crate) fn expect(&mut self, names: Vec<String>, into: Place) -> Attempt {
        let at = match into {
            Place::Files => None,
            Place::Text => Some(self.body.range().1),
        };
        self.coming.expect(names, at)
    }

    /// How many more bytes of files it takes: what is left of the most any message carries.
    pub(crate) fn room(&self) -> u64 {
        OutgoingMessage::MOST_FILES.saturating_sub(self.draft.files_size() + self.coming.held())
    }

    /// File `index` of those `attempt` brings was `read` at `now`, or couldn't be: it goes in the message
    /// as soon as it can ([`take_in`](Self::take_in), which this gives what comes of), if there is still
    /// room for it. Nothing happens for a file the person stopped, nor one the composer doesn't expect.
    pub(crate) fn came(
        &mut self,
        attempt: Attempt,
        index: usize,
        read: Result<OutgoingAttachment, Unattached>,
        now: f64,
    ) -> Vec<Unattached> {
        let stand = self.coming.stand_of(attempt, index);
        let fits = |file: &OutgoingAttachment| file.data.len() as u64 <= self.room();
        let name = |file: OutgoingAttachment| stand.map_or(file.name, |stand| stand.name.clone());
        let read = read.and_then(|file| if fits(&file) { Ok(file) } else { Err(Unattached::TooLarge(name(file))) });
        // One lost that isn't among the words any more is nothing to tell the person of.
        if read.is_err() && stand.is_some_and(|stand| !self.sets(&stand.content_id)) {
            return self.stop(attempt, index, now);
        }
        self.coming.came(attempt, index, read);
        self.take_in(now)
    }

    /// The person stopped file `index` of those `attempt` brings at `now`: it is waited for no longer, and
    /// let go should it come. What was kept of the draft may say that it lacks it, so it is kept anew. Gives
    /// what comes of it, as [`take_in`](Self::take_in) does.
    pub(crate) fn stop(&mut self, attempt: Attempt, index: usize, now: f64) -> Vec<Unattached> {
        self.coming.stop(attempt, index);
        self.edited(now);
        self.take_in(now)
    }

    /// Puts what has come in the message at `now`: attached, or among its words, once those hold still
    /// ([`holds_still`](Self::holds_still)). Gives the files that couldn't be attached, once none picked
    /// with them is left to come: the person is told of them, and the draft kept without.
    pub(crate) fn take_in(&mut self, now: f64) -> Vec<Unattached> {
        let still = self.holds_still();
        while let Some(Come { attempt, file, into }) = self.coming.next(still) {
            match into {
                Spot::At(at) => self.set_picture_at(attempt, at, file, now),
                Spot::Standing(stand) => self.stand_in(stand, file, now),
                Spot::Attached => self.attach(vec![file], now),
            }
        }
        let unattached = self.coming.left_out();
        if !unattached.is_empty() {
            self.edited(now);
        }
        unattached
    }

    /// Whether its words hold still, for pictures to go among them. One put there while the assistant
    /// writes over them would have its answer thrown away, and one while an input method composes a
    /// word would break the word.
    pub(crate) fn holds_still(&self) -> bool {
        !self.assist.is_working() && !self.body.is_composing()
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

    fn edited(&mut self, now: f64) {
        let effect = self.saving.step(Event::Edited { now });
        debug_assert_eq!(effect, Effect::None, "an edit is kept once typing pauses, never at once");
    }
}

#[cfg(test)]
mod tests;
