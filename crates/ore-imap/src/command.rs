//! Commands as Ore writes them: words of its own as they are, strings quoted when they can be,
//! and anything else (a line break, 8-bit bytes, a message whole) as a literal that goes once
//! the server is ready for it, or at once where it takes literals unasked (LITERAL+).

use std::borrow::Cow;

/// One command, its tag aside, as the pieces it goes in: text, and the literals between.
///
/// It has no `Debug`: a command may carry a password.
pub(crate) struct Command<'a> {
    pieces: Vec<Piece<'a>>,
}

pub(crate) enum Piece<'a> {
    Text(Vec<u8>),
    /// Bytes announced on the line before them, `{n}`: lent when they are a message, which may be
    /// tens of megabytes.
    Literal(Cow<'a, [u8]>),
    /// A line sent once the server asks for it, as AUTHENTICATE's response is.
    Continuation(Vec<u8>),
}

impl<'a> Command<'a> {
    /// The command called `name` (`SELECT`, `UID FETCH`), its arguments to follow.
    pub(crate) fn new(name: &str) -> Self {
        Self { pieces: vec![Piece::Text(name.as_bytes().to_vec())] }
    }

    /// A space and `text`, as it is: Ore's own words (`UID`, `1:*`, `(FLAGS UID)`), never words
    /// a person or a server wrote, which go as [strings](Self::string).
    pub(crate) fn arg(mut self, text: &str) -> Self {
        debug_assert!(!text.contains(['\r', '\n']), "an argument goes on the command’s line");
        self.text(b" ");
        self.text(text.as_bytes());
        self
    }

    /// A space and `bytes` as a string: quoted when they're 7-bit text, a literal otherwise.
    pub(crate) fn string(mut self, bytes: &[u8]) -> Self {
        self.text(b" ");
        self.push_string(bytes)
    }

    /// A space and Gmail's `label` (X-GM-EXT-1): one of its own (`\Inbox`) as the atom Gmail
    /// writes it, the person's as a string.
    pub(crate) fn label(mut self, label: &[u8]) -> Self {
        self.text(b" ");
        self.push_label(label)
    }

    /// A space and Gmail's `labels` in parentheses, each as [`label`](Self::label) writes it.
    pub(crate) fn labels(mut self, labels: &[&[u8]]) -> Self {
        self.text(b" (");
        for (index, label) in labels.iter().enumerate() {
            if index > 0 {
                self.text(b" ");
            }
            self = self.push_label(label);
        }
        self.text(b")");
        self
    }

    /// A space and `bytes` as a literal, whatever they hold: a message, as APPEND sends it.
    pub(crate) fn literal(mut self, bytes: &'a [u8]) -> Self {
        self.text(b" ");
        self.pieces.push(Piece::Literal(Cow::Borrowed(bytes)));
        self
    }

    /// `line`, sent on a line of its own once the server asks for more: AUTHENTICATE's response,
    /// where the server doesn't take it on the command's line (SASL-IR).
    pub(crate) fn continuation(mut self, line: &[u8]) -> Self {
        self.pieces.push(Piece::Continuation(line.to_vec()));
        self
    }

    pub(crate) fn pieces(&self) -> &[Piece<'a>] {
        &self.pieces
    }

    fn push_label(mut self, label: &[u8]) -> Self {
        if is_gmails_own(label) {
            self.text(label);
            self
        } else {
            self.push_string(label)
        }
    }

    /// `bytes` as a string: quoted when they're 7-bit text, a literal otherwise.
    fn push_string(mut self, bytes: &[u8]) -> Self {
        if bytes.iter().all(|&byte| matches!(byte, 0x01..=0x7f) && byte != b'\r' && byte != b'\n') {
            let mut quoted = Vec::with_capacity(bytes.len() + 2);
            quoted.push(b'"');
            for &byte in bytes {
                if byte == b'"' || byte == b'\\' {
                    quoted.push(b'\\');
                }
                quoted.push(byte);
            }
            quoted.push(b'"');
            self.text(&quoted);
            self
        } else {
            self.pieces.push(Piece::Literal(Cow::Owned(bytes.to_vec())));
            self
        }
    }

    fn text(&mut self, bytes: &[u8]) {
        match self.pieces.last_mut() {
            Some(Piece::Text(text)) => text.extend_from_slice(bytes),
            _ => self.pieces.push(Piece::Text(bytes.to_vec())),
        }
    }
}

/// Whether `label` is one of Gmail's own (`\\Inbox`, `\\Important`): a backslash and letters.
fn is_gmails_own(label: &[u8]) -> bool {
    matches!(label, [b'\\', rest @ ..] if !rest.is_empty() && rest.iter().all(u8::is_ascii_alphabetic))
}

#[cfg(test)]
mod tests;
