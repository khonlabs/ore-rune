//! The pictures set among a message's words, as the composer shows them: each as wide as it will be
//! sent, but no wider than the message is there. One goes in at the size Gmail's Best fit gives it,
//! for the person to change ([`picked`](crate::picked)).

use std::collections::HashMap;
use std::sync::Arc;

use ore_core::OutgoingAttachment;
use ore_page::Picture;
use ore_ui::{Scheme, space};
use rune::{ClipboardContent, Color, ImageLimits, InlineImage, Pixels, probe_raster};

use crate::dock::{ComposerId, Stage};
use crate::files::{FileBatch, Place};
use crate::formatting::pictured;
use crate::writing::{Field, Writing};
use crate::{ComposerHost, files};

/// What a picture is called that comes with no name, as Gmail calls one.
pub(crate) const PASTED: &str = "image.png";

/// How wide and tall a picture is at the most as it goes in, in points: what a composer in the corner
/// shows at once.
const BEST_FIT: u32 = 480;

/// How wide a message is taken to be until it is laid out, in points.
const COLUMN: f32 = 60.0 * space::SM;

/// How far a picture goes under the line its words stand on, in points: no less than the tails of their
/// letters and the room under those, in any system's font, so that where its line ends is where it does.
const HANGS: f32 = 6.0;

/// The largest picture whose size is read: any a camera takes.
const LARGEST: ImageLimits = ImageLimits::new().with_max_source_side(16_384).with_max_source_pixels(120_000_000);

/// How wide and tall the picture `bytes` hold is, in pixels, the way up it is seen: none where they hold
/// none to show. It reads no more than where they say so.
pub(crate) fn own_size(bytes: &[u8]) -> Option<[u32; 2]> {
    let picture = probe_raster(bytes, LARGEST).ok()?;
    Some(picture.upright_size.unwrap_or(picture.encoded_size)).filter(|[width, height]| *width > 0 && *height > 0)
}

/// How wide a picture `own` pixels wide and tall goes in the words: none where it does at its own size.
pub(crate) fn best_fit(own: [u32; 2]) -> Option<u32> {
    within(own, BEST_FIT)
}

/// How wide a picture `own` pixels wide and tall is once it is no wider or taller than `most` points: none
/// where it is no larger as it is.
pub(crate) fn within([width, height]: [u32; 2], most: u32) -> Option<u32> {
    let larger = width.max(height);
    (larger > most).then(|| {
        let (width, most, larger) = (u64::from(width), u64::from(most), u64::from(larger));
        u32::try_from((width * most).div_ceil(larger)).unwrap_or(u32::MAX)
    })
}

/// How large a picture `own` pixels wide and tall shows, in points, `width` wide or at its own size, in a
/// message `column` wide.
pub(crate) fn shown_size(own: [u32; 2], width: Option<f32>, column: f32) -> [f32; 2] {
    let [own_width, own_height] = own.map(|side| side.max(1) as f32);
    let width = width.unwrap_or(own_width).min(column).max(1.0);
    [width, width * own_height / own_width]
}

/// What shows for each picture among the words composer `id` writes, by its pill: the picture itself once
/// the host has it ready, and until then the room it will take, where that is known. One that is neither
/// is its name.
pub(crate) fn shown<H: ComposerHost>(
    host: &H,
    id: ComposerId,
    writing: &Writing,
    scheme: &Scheme,
) -> HashMap<String, InlineImage> {
    let body = writing.edit(Field::Body);
    let picked = writing.picked();
    let shown = body.pills().filter_map(|(range, pill)| {
        let (content_id, width) = pictured(pill)?;
        let (pixels, own) = drawn(host, id, writing, content_id, scheme)?;
        let resized = picked.as_ref().filter(|picked| picked.range == range).and_then(|_| writing.sizing.width());
        let width = resized.or(width.map(|width| width as f32));
        let [width, height] = shown_size(own, width, writing.column.unwrap_or(COLUMN));
        let hangs = HANGS.min(height);
        let label = name(body.text.get(range).unwrap_or_default()).to_owned();
        Some((pill.to_owned(), InlineImage::new(pixels, width, height - hangs, hangs).label(label)))
    });
    shown.collect()
}

/// What picture `content_id` of composer `id` is drawn with, and how wide and tall it is: a plain quiet
/// field while it is on its way or being made ready.
fn drawn<H: ComposerHost>(
    host: &H,
    id: ComposerId,
    writing: &Writing,
    content_id: &str,
    scheme: &Scheme,
) -> Option<(Pixels, [u32; 2])> {
    let waiting = || Pixels::from_rgba(1, 1, rgba(scheme.kit.c.layer_02).to_vec());
    if let Some(stand) = writing.coming.standing(content_id) {
        return Some((waiting(), [stand.width?, stand.height?]));
    }
    let held = writing.draft.pictures.iter().find(|picture| picture.content_id == content_id)?;
    let own = own_size(&held.data);
    match host.picture(id, content_id) {
        Picture::Loaded(image) if image.error().is_some() => None,
        Picture::Loaded(image) => match image.size() {
            Some(size) => Some((image.pixels().clone(), own.unwrap_or(size))),
            None => Some((waiting(), own?)),
        },
        Picture::Pending => Some((waiting(), own?)),
        Picture::Unavailable => None,
    }
}

/// `colour` as a pixel of it is.
fn rgba(colour: Color) -> [u8; 4] {
    u32::from_str_radix(colour.hex().trim_start_matches('#'), 16).unwrap_or_default().to_be_bytes()
}

/// Takes what the person pasted in composer `id` at `now`, where it is more than words, as Gmail does:
/// files copied, or a picture alone (a screenshot, say), to go where `into` says; and in the message,
/// words with pictures among them, each to stand where it did. In the message a picture is set where the
/// caret is; in a header field, which holds only words, it is attached. False for anything else, which
/// the field takes as words.
pub(crate) fn pasted<H: ComposerHost>(
    host: &mut H,
    id: ComposerId,
    content: &ClipboardContent,
    into: Place,
    now: f64,
) -> bool {
    if !content.files().is_empty() {
        files::expect(host, id, content.files().to_vec(), into);
        return true;
    }
    if let Some(image) = content.image().filter(|_| is_picture_alone(content)) {
        let picture = OutgoingAttachment {
            name: PASTED.to_owned(),
            mime_type: "image/png".to_owned(),
            data: Arc::from(image.png()),
        };
        files::take(host, id, picture, into, now);
        return true;
    }
    into == Place::Text && pasted_with_words(host, id, content, now)
}

/// Takes the words the person pasted in composer `id`'s message at `now` with the pictures among them:
/// false where there are none, for the field to take them as it takes any. Words out of one of Ore's own
/// messages name their pictures otherwise ([`bring_along`]).
fn pasted_with_words<H: ComposerHost>(host: &mut H, id: ComposerId, content: &ClipboardContent, now: f64) -> bool {
    let is_writing = matches!(host.dock().composer(id).map(|composer| &composer.stage), Some(Stage::Writing(_)));
    let Some(html) = content.html().filter(|html| is_writing && !content.has_own_pills() && has_pictures(html)) else {
        return false;
    };
    let copied = host.copied_pictures(html);
    if copied.is_empty() {
        return false;
    }
    let Some(writing) = host.dock_mut().writing_mut(id) else { return false };
    if let Some((attempt, addresses)) = writing.paste_pictured(html, content.text(), copied, now) {
        host.fetch_pictures(FileBatch { composer: id, attempt }, addresses);
    }
    true
}

/// Whether what was copied is its picture, rather than words a picture of came with them, a copied table
/// say. A browser puts the picture's address beside it, as words: Safari does for Copy Image, and it is
/// no more than where the picture is. A cell that holds an address comes with the table it is in.
fn is_picture_alone(content: &ClipboardContent) -> bool {
    let words = content.text().trim();
    let is_address = || {
        let is_one = ["https://", "http://", "data:image/"]
            .iter()
            .any(|scheme| words.get(..scheme.len()).is_some_and(|start| start.eq_ignore_ascii_case(scheme)));
        is_one && !words.contains(char::is_whitespace)
    };
    let is_written = || content.html().is_some_and(|html| !has_pictures(html));
    words.is_empty() || (is_address() && !is_written())
}

/// Whether `html` has pictures in it.
fn has_pictures(html: &str) -> bool {
    html.as_bytes().windows(4).any(|tag| tag.eq_ignore_ascii_case(b"<img"))
}

/// Brings along the pictures set among words copied out of another message and pasted into composer
/// `id`'s: from the composer that message is open in, or from Drafts. One in neither any more can't
/// come, and is its name in words, as is one that was lost on its way. It waits while the words don't
/// hold still. Whether any came along or was given up.
pub(crate) fn bring_along<H: ComposerHost>(host: &mut H, id: ComposerId, now: f64) -> bool {
    let Some(writing) = host.dock().writing(id).filter(|writing| writing.holds_still()) else { return false };
    let lacking = writing.lacking_pictures();
    if lacking.is_empty() {
        return false;
    }
    let copied = |content_id: &str| {
        let open = host.dock().pictures().map(|(_, picture)| picture).find(|picture| picture.content_id == content_id);
        open.or_else(|| host.store().drafted_picture(content_id)).cloned()
    };
    let (found, lost): (Vec<_>, Vec<_>) =
        lacking.into_iter().map(|content_id| copied(&content_id).ok_or(content_id)).partition(Result::is_ok);
    let Some(writing) = host.dock_mut().writing_mut(id) else { return false };
    let lost: Vec<String> = lost.into_iter().filter_map(Result::err).collect();
    writing.settle_pictures(found.into_iter().filter_map(Result::ok), &lost, now);
    true
}

/// What the picture set over `label` is called, for those who hear the message read out.
fn name(label: &str) -> &str {
    label.strip_prefix("[image: ").and_then(|rest| rest.strip_suffix(']')).unwrap_or("Picture")
}

#[cfg(test)]
mod tests;
