//! A message's MIME tree as BODYSTRUCTURE describes it, in ore-mime's terms: the same
//! [`Outline`] the message read whole gives, so it lists the same files under the same part ids
//! before its body is read. And IMAP's flags in the store's terms.

use ore_core::Flags;
use ore_core::charset::decode_unlabeled;
use ore_imap::{Fetch, Selected, Single, Structure};
use ore_mime::content_id;
use ore_mime::headers::Params;
use ore_mime::layout::{Leaf, Outline};
use ore_mime::part::sent_filename;
use ore_mime::transfer::TransferEncoding;

/// The IMAP flag each of the store's flags is kept as.
const FLAGS: [(Flags, &str); 5] = [
    (Flags::SEEN, "\\Seen"),
    (Flags::FLAGGED, "\\Flagged"),
    (Flags::ANSWERED, "\\Answered"),
    (Flags::FORWARDED, "$Forwarded"),
    (Flags::DRAFT, "\\Draft"),
];

/// The store's flags among `names`, as a server writes them, any case. Others (`$Junk`, a
/// person's own keywords) say nothing the store keeps.
pub(super) fn flags(names: &[String]) -> Flags {
    FLAGS
        .iter()
        .filter(|(_, name)| names.iter().any(|written| written.eq_ignore_ascii_case(name)))
        .fold(Flags::empty(), |flags, &(flag, _)| flags.union(flag))
}

/// Whether the message `fetch` tells of is marked to be deleted: gone, but for its mailbox being
/// expunged.
pub(super) fn is_deleted(fetch: &Fetch) -> bool {
    fetch.flags().is_some_and(|flags| flags.iter().any(|flag| flag.eq_ignore_ascii_case("\\Deleted")))
}

/// Those of `flags` the mailbox `selected` keeps: a keyword (`$Forwarded`) it doesn't is refused,
/// and the rest of what is asked with it.
pub(super) fn kept(flags: Flags, selected: &Selected) -> Flags {
    let is_kept = |name: &str| name.starts_with('\\') || selected.keeps(name);
    let kept = FLAGS.iter().filter(|(_, name)| is_kept(name)).fold(Flags::empty(), |kept, &(flag, _)| kept.union(flag));
    flags.intersection(kept)
}

/// The IMAP flags `flags` are kept as.
pub(super) fn flag_names(flags: Flags) -> Vec<&'static str> {
    FLAGS.iter().filter(|(flag, _)| flags.contains(*flag)).map(|&(_, name)| name).collect()
}

/// `structure` as ore-mime outlines a message.
pub(super) fn outline(structure: &Structure) -> Outline {
    node(structure, "")
}

/// The part of `structure` IMAP numbers `part_id`: `1` for a message of one part.
pub(super) fn part<'s>(structure: &'s Structure, part_id: &str) -> Option<&'s Single> {
    let mut node = structure;
    for index in part_id.split('.') {
        let index: usize = index.parse().ok()?;
        node = match node {
            Structure::Multipart { parts, .. } => parts.get(index.checked_sub(1)?)?,
            Structure::Single(_) if index == 1 && part_id == "1" => node,
            Structure::Single(_) => return None,
        };
    }
    match node {
        Structure::Single(single) => Some(single),
        Structure::Multipart { .. } => None,
    }
}

/// `single`'s Content-Type.
pub(super) fn content_type(single: &Single) -> Params {
    field(&single.mime_type, &single.params)
}

/// The header field `value` with the parameters a server lists of it. Older Thai mail names its
/// files in raw TIS-620: each value is text in no charset it says.
fn field(value: &str, parameters: &[(String, Vec<u8>)]) -> Params {
    let attributes = parameters.iter().map(|(name, value)| (name.clone(), decode_unlabeled(value)));
    Params::from_attributes(value.to_owned(), attributes)
}

/// How `single`'s body is encoded as sent.
pub(super) fn encoding(single: &Single) -> TransferEncoding {
    TransferEncoding::from_header(Some(&single.encoding))
}

fn node(structure: &Structure, id: &str) -> Outline {
    match structure {
        Structure::Multipart { subtype, params, parts } => Outline::Multipart {
            subtype: subtype.clone(),
            start: field(subtype, params).get("start").map(str::to_owned),
            parts: parts
                .iter()
                .enumerate()
                .map(|(index, part)| {
                    let child = if id.is_empty() { (index + 1).to_string() } else { format!("{id}.{}", index + 1) };
                    node(part, &child)
                })
                .collect(),
        },
        Structure::Single(single) => Outline::Leaf(leaf(single, if id.is_empty() { "1" } else { id })),
    }
}

fn leaf(single: &Single, part_id: &str) -> Leaf {
    let disposition = single.disposition.as_ref().map(|disposition| field(&disposition.value, &disposition.params));
    let content_type = content_type(single);
    let filename = sent_filename(disposition.as_ref(), &content_type);
    let content_id = single.id.as_deref().map(content_id::bare);
    let disposition = disposition.as_ref().map(|d| d.value.as_str());
    Leaf::new(part_id, &single.mime_type, disposition, filename, content_id, decoded_size(single))
}

/// About how many bytes `single`'s body takes decoded: base64 sends 57 bytes as a line of 76
/// characters and its line break; the other encodings take about what they send.
fn decoded_size(single: &Single) -> usize {
    let size = usize::try_from(single.size).unwrap_or(usize::MAX);
    match encoding(single) {
        TransferEncoding::Base64 => size / 78 * 57 + (size % 78).min(76) * 3 / 4,
        TransferEncoding::QuotedPrintable | TransferEncoding::Identity => size,
    }
}

#[cfg(test)]
mod tests;
