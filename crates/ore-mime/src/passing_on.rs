//! A message's source as it is handed to someone it wasn't sent to (Forward as Attachment).
//!
//! The copy its sender keeps names those it went to unseen, and one of a draft carries Ore's own mark:
//! neither is for anyone else to read. All the rest stays byte for byte, so a signature over it holds.

use std::borrow::Cow;

use crate::part::header_boundary;

/// `source`, a whole message, without the fields that are its owner's alone to read; as it is when it
/// has none. What is attached to it is as its own sender sent it, and stays.
pub fn for_others(source: &[u8]) -> Cow<'_, [u8]> {
    let (_, body) = header_boundary(source);
    let (header, body) = source.split_at(body);
    let mut private = false;
    let mut kept: Vec<&[u8]> = header
        .split_inclusive(|&byte| byte == b'\n')
        .filter(|line| {
            // A line folded onto the one before is of the same field.
            if !line.starts_with(b" ") && !line.starts_with(b"\t") {
                private = is_private(line);
            }
            !private
        })
        .collect();
    if kept.iter().map(|line| line.len()).sum::<usize>() == header.len() {
        return Cow::Borrowed(source);
    }
    kept.push(body);
    Cow::Owned(kept.concat())
}

/// Whether the field that starts with `line` is for the message's owner alone: who it went to unseen,
/// or a mark of Ore's own (`X-Ore-Draft-ID`).
fn is_private(line: &[u8]) -> bool {
    let name = line.split(|&byte| byte == b':').next().unwrap_or(line);
    let name = name.trim_ascii().to_ascii_lowercase();
    name == b"bcc" || name == b"resent-bcc" || name.starts_with(b"x-ore-")
}

#[cfg(test)]
mod tests;
