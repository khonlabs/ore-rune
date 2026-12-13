//! The pictures set among a message's words, as the composer shows them: each at its own size, as
//! the person will see it sent, but no wider or taller than a composer shows at once.

use std::collections::HashMap;
use std::sync::Arc;

use ore_core::OutgoingAttachment;
use ore_page::Picture;
use ore_ui::space;
use rune::{ClipboardContent, InlineImage};

use crate::dock::ComposerId;
use crate::writing::{Place, Writing};
use crate::{ComposerHost, files};

/// What a picture pasted on its own is called, as Gmail calls one.
const PASTED: &str = "image.png";

/// The widest and tallest a picture shows in a composer, in points; a larger one is shown smaller,
/// as it was drawn, and goes at its own size.
const LARGEST: f32 = 60.0 * space::SM;

/// The pictures of composer `id` the host has ready, by Content-ID, each at the size it shows.
pub(crate) fn shown<H: ComposerHost>(host: &H, id: ComposerId, writing: &Writing) -> HashMap<String, InlineImage> {
    writing
        .draft
        .pictures
        .iter()
        .filter_map(|picture| {
            let Picture::Loaded(image) = host.picture(id, &picture.content_id) else { return None };
            let [width, height] = fitted(image.size()?)?;
            let shown =
                InlineImage::new(image.pixels().clone(), width, height, 0.0).label(name(writing, &picture.content_id));
            Some((picture.content_id.clone(), shown))
        })
        .collect()
}

/// Takes what the person pasted into composer `id`'s message at `now`, where it is more than
/// words, as Gmail does: a picture alone (a screenshot, say) is set where the caret is, and files
/// copied are set there when pictures and attached when not. False for anything else, which the
/// message takes as words, a picture that comes with words (a copied table, say) included.
pub(crate) fn pasted<H: ComposerHost>(host: &mut H, id: ComposerId, content: &ClipboardContent, now: f64) -> bool {
    if !content.files().is_empty() {
        files::expect(host, id, content.files().to_vec(), Place::Text);
        return true;
    }
    let Some(image) = content.image().filter(|_| content.text().trim().is_empty()) else { return false };
    let Some(writing) = host.dock_mut().writing_mut(id) else { return false };
    let picture =
        OutgoingAttachment { name: PASTED.to_owned(), mime_type: "image/png".to_owned(), data: Arc::from(image.png()) };
    writing.set_picture(picture, now);
    true
}

/// A picture `size` pixels wide and tall, in points, within [`LARGEST`] each way: `None` for one
/// with no size to show.
pub(crate) fn fitted([width, height]: [u32; 2]) -> Option<[f32; 2]> {
    let (width, height) = (width as f32, height as f32);
    if width < 1.0 || height < 1.0 {
        return None;
    }
    let scale = (LARGEST / width).min(LARGEST / height).min(1.0);
    Some([width * scale, height * scale])
}

/// What the picture `content_id` is called, for those who hear the message read out: its name in
/// the text it is set over.
fn name(writing: &Writing, content_id: &str) -> String {
    let mark = ore_core::formatting::Mark::Picture(content_id.to_owned());
    let named = writing.draft.formatting.marks.iter().find(|marked| marked.mark == mark);
    let label = named.and_then(|marked| writing.draft.text.get(marked.range.clone())).unwrap_or_default();
    label.strip_prefix("[image: ").and_then(|rest| rest.strip_suffix(']')).unwrap_or("Picture").to_owned()
}

#[cfg(test)]
mod tests;
