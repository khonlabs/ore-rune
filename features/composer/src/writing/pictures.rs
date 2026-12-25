//! The pictures among a message's words: pasted or dropped there, brought along with words copied
//! elsewhere, and given another size. Each is a pill of the editor's ([`formatting::picture_pill`]) over
//! its name, its bytes beside the words in the draft. One pasted along with words stands there before it
//! has come ([`Stand`]); until it does the draft names no picture there, only its words, so that nothing
//! kept or sent names one it doesn't hold.

use std::ops::Range;

use ore_core::copied::{CopiedPicture, Shows};
use ore_core::{InlineImage, OutgoingAttachment, picture_label};
use rune::machine::Attempt;
use rune::{HtmlPill, MarkRange, TextEdit};

use super::{Field, Writing};
use crate::files::Place;
use crate::files::coming::Stand;
use crate::formatting::{self, picture_pill, pictured};
use crate::pictures::{PASTED, best_fit, own_size};

/// What the pill of an emoji a page drew as a picture is called, until it is the word it is.
const EMOJI: &str = "emoji";

/// The picture the person picked: what is selected in the message is that alone.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Picked {
    pub(crate) range: Range<usize>,
    pub(crate) content_id: String,
    /// How wide it shows, in points: none for its own size.
    pub(crate) width: Option<u32>,
    /// How wide and tall it is, in pixels.
    pub(crate) own: [u32; 2],
}

impl Writing {
    /// Takes `picture`, which the person pasted at `now`, as `into` says ([`give`](Self::give)).
    pub(crate) fn take_pasted(&mut self, picture: OutgoingAttachment, into: Place, now: f64) {
        self.give(picture, into);
        self.edited(now);
    }

    /// Takes `picture` as `into` says: a file of its own, or set among the words where the caret is, in
    /// place of what is selected, as one step ⌘Z takes back.
    pub(crate) fn give(&mut self, picture: OutgoingAttachment, into: Place) {
        match into {
            Place::Files => self.put_file(picture),
            Place::Text => {
                let (start, end) = self.body.range();
                self.put_picture(start..end, picture);
                self.take(Field::Body);
            }
        }
    }

    /// Puts what the person pasted at `now` where the caret is, `words` in plain text and `html` as they
    /// were copied, as one step ⌘Z takes back. Its pictures, which `copied` lists in the order they come,
    /// stand where they were from the start, each as wide as it was there, but no wider than one goes
    /// in at ([`best_fit`]). Gives the attempt to bring them and where each is; none where there are none.
    pub(crate) fn paste_pictured(
        &mut self,
        html: &str,
        words: &str,
        mut copied: Vec<CopiedPicture>,
        now: f64,
    ) -> Option<(Attempt, Vec<String>)> {
        let Self { body, draft, coming, .. } = self;
        let mut content_ids = draft.new_picture_ids().filter(|id| !coming.has_stood(id));
        let mut standing: Vec<(String, Stand)> = Vec::new();
        let mut pill = |address: &str| {
            let at = copied.iter().position(|picture| picture.address == address.trim())?;
            let CopiedPicture { address, shows } = copied.remove(at);
            let (name, width, height) = match shows {
                Shows::Nothing => return None,
                Shows::Emoji(emoji) => return Some(HtmlPill::new(EMOJI, emoji)),
                Shows::Picture { name, width, height } => (name.unwrap_or_else(|| PASTED.to_owned()), width, height),
            };
            // One that is there more than once is brought once.
            let content_id = match standing.iter().find(|(brought, _)| *brought == address) {
                Some((_, stand)) => stand.content_id.clone(),
                None => {
                    let content_id = content_ids.next()?;
                    let stand = Stand { content_id: content_id.clone(), name: name.clone(), width, height };
                    standing.push((address, stand));
                    content_id
                }
            };
            Some(HtmlPill::new(picture_pill(&content_id, width_said(width, height)), picture_label(&name)))
        };
        body.undo_group(|body| {
            body.paste_html_with_images(html, words, |address, _| pill(address));
            let marks = body.marks().iter().filter(|marked| marked.mark.pill_id() != Some(EMOJI));
            body.set_marks(marks.cloned().collect());
        });
        drop(content_ids);
        let (addresses, standing): (Vec<_>, Vec<_>) = standing.into_iter().unzip();
        let attempt = (!standing.is_empty()).then(|| self.coming.expect_standing(standing));
        self.changed(Field::Body, now);
        attempt.map(|attempt| (attempt, addresses))
    }

    /// `picture` came at `now` for the one `stand` stands for among the words, which shows as wide as it
    /// was said to be tall, or as one goes in at, where its width wasn't said.
    pub(super) fn stand_in(&mut self, stand: Stand, picture: OutgoingAttachment, now: f64) {
        let width = own_size(&picture.data).and_then(|own| width_come(own, stand.height));
        if width.is_some() {
            let (without, with) = (picture_pill(&stand.content_id, None), picture_pill(&stand.content_id, width));
            self.rename_pills(|pill| (pill == without).then(|| with.clone()));
        }
        self.draft.left_out.files.supply(&stand.name);
        self.hold(stand.content_id, picture);
        self.take_formatting();
        self.edited(now);
    }

    /// Sets `picture`, which `attempt` brought, at `at` among the message's words at `now`, as one step
    /// ⌘Z takes back. The person is elsewhere in them by now: what they selected stays selected, and
    /// the caret where it was between the words, or after the picture where they went nowhere.
    pub(super) fn set_picture_at(&mut self, attempt: Attempt, at: usize, picture: OutgoingAttachment, now: f64) {
        // Not in the name of a picture that has come to stand there since, which it would replace.
        let at = self.body.pills().find(|(pill, _)| pill.start < at && at < pill.end).map_or(at, |(pill, _)| pill.end);
        let (start, end) = self.body.range();
        let (backwards, was) = (self.body.focus < self.body.anchor, self.body.text.len());
        self.put_picture(at..at, picture);
        let len = self.body.text.len() - was;
        let start = if start >= at { start + len } else { start };
        let end = if end > at { end + len } else { end.max(start) };
        let (anchor, focus) = if backwards { (end, start) } else { (start, end) };
        self.body.set_selection(anchor, focus);
        self.coming.set(attempt, at, len);
        self.draft.text.clone_from(&self.body.text);
        self.take_formatting();
        self.edited(now);
    }

    /// Puts `picture` in the message over `target`, as wide as one goes in at. It goes as a picture of its
    /// own, named in plain text as Gmail names one (`[image: name]`).
    fn put_picture(&mut self, target: Range<usize>, picture: OutgoingAttachment) {
        let Some(content_id) = self.draft.new_picture_ids().find(|id| !self.coming.has_stood(id)) else { return };
        let width = own_size(&picture.data).and_then(best_fit);
        let label = picture_label(&picture.name);
        self.body.replace_with_pill(target, picture_pill(&content_id, width), &label);
        self.draft.left_out.files.supply(&picture.name);
        self.hold(content_id, picture);
    }

    /// The draft holds `picture` from now on, for its words to be set with as `content_id`.
    fn hold(&mut self, content_id: String, picture: OutgoingAttachment) {
        let OutgoingAttachment { mime_type, data, .. } = picture;
        self.draft.pictures.push(InlineImage { content_id, mime_type, data });
    }

    /// Whether picture `content_id` is among the words now, held or still to come.
    pub(crate) fn sets(&self, content_id: &str) -> bool {
        self.body.pills().any(|(_, pill)| pictured(pill).is_some_and(|(id, _)| id == content_id))
    }

    /// The pictures among the words the draft neither holds nor waits for: copied out of another message,
    /// or lost on their way.
    pub(crate) fn lacking_pictures(&self) -> Vec<String> {
        let mut lacking: Vec<String> = Vec::new();
        for (content_id, _) in self.body.pills().filter_map(|(_, pill)| pictured(pill)) {
            let has = self.draft.holds_picture(content_id) || self.coming.standing(content_id).is_some();
            if !has && !lacking.iter().any(|id| id == content_id) {
                lacking.push(content_id.to_owned());
            }
        }
        lacking
    }

    /// Whether files are on their way into it: a picture the person has taken out of the words again is
    /// none of them.
    pub(crate) fn awaits_files(&self) -> bool {
        self.awaited().next().is_some()
    }

    /// The names of the files on their way into it ([`awaits_files`](Self::awaits_files)).
    pub(crate) fn awaited(&self) -> impl Iterator<Item = &str> {
        self.coming.awaited(|content_id| self.sets(content_id))
    }

    /// Settles at `now` what becomes of the pictures it lacked
    /// ([`lacking_pictures`](Self::lacking_pictures)): it holds those `found`, and leaves of those `lost` the
    /// names they are set over, as words, there being no picture to show.
    pub(crate) fn settle_pictures(&mut self, found: impl IntoIterator<Item = InlineImage>, lost: &[String], now: f64) {
        self.draft.pictures.extend(found);
        if !lost.is_empty() {
            let is_lost = |mark: &rune::Mark| {
                mark.pill_id().and_then(pictured).is_some_and(|(id, _)| lost.iter().any(|lost| lost == id))
            };
            let kept = self.body.marks().iter().filter(|marked| !is_lost(&marked.mark)).cloned().collect();
            self.body.set_marks(kept);
        }
        if self.take_formatting() {
            self.edited(now);
        }
    }

    /// Calls each pill of the message what `now` calls it, where it does.
    fn rename_pills(&mut self, now: impl Fn(&str) -> Option<String>) {
        let renamed = |marked: &MarkRange| {
            let pill = marked.mark.pill_id().and_then(&now)?;
            Some(MarkRange::new(marked.range(), rune::Mark::Pill(pill)))
        };
        let marks = self.body.marks().iter().map(|marked| renamed(marked).unwrap_or_else(|| marked.clone())).collect();
        self.body.set_marks(marks);
    }

    /// The picture the person picked, if what is selected is one that has come.
    pub(crate) fn picked(&self) -> Option<Picked> {
        let (start, end) = self.body.range();
        let (range, pill) = self.body.pills().find(|(range, _)| *range == (start..end))?;
        let (content_id, width) = pictured(pill)?;
        let picture = self.draft.pictures.iter().find(|picture| picture.content_id == content_id)?;
        let own = own_size(&picture.data)?;
        Some(Picked { range, content_id: content_id.to_owned(), width, own })
    }

    /// Picks the picture at byte `at` of the message, the keyboard going there: false where there is none.
    pub(crate) fn pick(&mut self, at: usize) -> bool {
        let is_there = |(range, pill): &(Range<usize>, &str)| range.contains(&at) && pictured(pill).is_some();
        let Some((range, _)) = self.body.pills().find(is_there) else { return false };
        self.body.set_selection(range.start, range.end);
        self.focus(Field::Body);
        true
    }

    /// Shows the picture picked `width` points wide from `now` on, or at its own size for none, as one step
    /// ⌘Z takes back; it stays picked.
    pub(crate) fn resize_picked(&mut self, width: Option<u32>, now: f64) {
        let Some(picked) = self.picked().filter(|picked| picked.width != width) else { return };
        let Some(label) = self.body.text.get(picked.range.clone()).map(str::to_owned) else { return };
        self.body.replace_with_pill(picked.range.clone(), picture_pill(&picked.content_id, width), &label);
        self.body.set_selection(picked.range.start, picked.range.end);
        self.changed(Field::Body, now);
    }

    /// Takes the picture picked out of the words at `now`, as one step ⌘Z takes back.
    pub(crate) fn remove_picked(&mut self, now: f64) {
        if self.picked().is_some() {
            self.body.undo_group(|body: &mut TextEdit| body.insert(""));
            self.changed(Field::Body, now);
        }
    }

    /// Takes how the message is formatted into the draft: true when that changed it. A picture it doesn't
    /// hold, still to come or lost, is its name in words there until it does.
    ///
    /// A field tells of a change to its words alone: bold undone, or Return ending a list on an
    /// empty item, changes none, and is found by asking. So it is asked before the draft is sent or
    /// left ([`settle`](Self::settle)), and as the clock passes ([`tick`](Self::tick)).
    pub(super) fn take_formatting(&mut self) -> bool {
        let mut formatted = formatting::of(&self.body);
        formatted.marks.retain(|marked| match &marked.mark {
            ore_core::formatting::Mark::Picture { id, .. } => self.draft.holds_picture(id),
            _ => true,
        });
        let changed = formatted != self.draft.formatting;
        self.draft.formatting = formatted;
        changed
    }
}

/// How wide a picture goes in that showed `width` points wide and `height` tall where it was copied, as
/// far as that was said: none where its width wasn't, to be told once it comes ([`width_come`]).
fn width_said(width: Option<u32>, height: Option<u32>) -> Option<u32> {
    let width = width?;
    // One said to be only so wide is taken for no taller than that.
    Some(best_fit([width, height.unwrap_or(width)]).unwrap_or(width))
}

/// How wide a picture `own` pixels wide and tall goes in that showed `height` points tall where it was
/// copied, as far as that was said: none for its own size.
fn width_come(own: [u32; 2], height: Option<u32>) -> Option<u32> {
    let Some(height) = height else { return best_fit(own) };
    let width = (f64::from(own[0]) * f64::from(height) / f64::from(own[1].max(1))).round().max(1.0) as u32;
    Some(best_fit([width, height]).unwrap_or(width))
}

#[cfg(test)]
mod tests;
