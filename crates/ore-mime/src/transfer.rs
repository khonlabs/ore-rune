//! Content-Transfer-Encodings (RFC 2045 §6): how a part's bytes travel as 7-bit text.
//!
//! Decoding is lenient, as mail in the wild is sloppy; encoding is strict, so what Ore sends
//! survives every relay.

use std::borrow::Cow;

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;

/// How a part's body is encoded for transport.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TransferEncoding {
    /// `7bit`, `8bit`, `binary`, or no header: the bytes as they are.
    Identity,
    Base64,
    QuotedPrintable,
}

impl TransferEncoding {
    /// The encoding a `Content-Transfer-Encoding` value names; unknown ones are read as identity.
    pub fn from_header(value: Option<&str>) -> Self {
        // One word (RFC 2045 §6.1), whatever some mailers write around it: quotes, a `;`, a comment.
        let is_around = |c| matches!(c, ' ' | '\t' | '"' | ';' | '(');
        match value.and_then(|value| value.trim_start_matches(is_around).split(is_around).next()) {
            Some(name) if name.eq_ignore_ascii_case("base64") => Self::Base64,
            Some(name) if name.eq_ignore_ascii_case("quoted-printable") => Self::QuotedPrintable,
            _ => Self::Identity,
        }
    }

    /// `bytes` with this encoding undone.
    pub fn decode(self, bytes: &[u8]) -> Cow<'_, [u8]> {
        match self {
            Self::Identity => Cow::Borrowed(bytes),
            Self::Base64 => Cow::Owned(decode_base64(bytes)),
            Self::QuotedPrintable => Cow::Owned(decode_quoted_printable(bytes, QpMode::Body)),
        }
    }

    /// How many bytes [`decode`](Self::decode) makes of `bytes`, counted without making them where
    /// that is possible: a message can carry tens of megabytes of files.
    pub fn decoded_len(self, bytes: &[u8]) -> usize {
        match self {
            Self::Identity => bytes.len(),
            Self::Base64 => Base64Decoder::new(&STANDARD_SEXTETS).count(bytes),
            Self::QuotedPrintable => decode_quoted_printable(bytes, QpMode::Body).len(),
        }
    }
}

// MARK: - Base64

/// Lenient base64 (RFC 2045 §6.8), in one pass:
/// - characters outside the alphabet (line breaks, junk) are skipped;
/// - `=` closes the current quantum, so chunks padded separately and glued together ("QQ==QQ==")
///   decode as written instead of shifting every later sextet;
/// - past the first `=`, a line that isn't base64 ends it: words a list or a virus scanner added
///   below the file;
/// - a cut-off tail keeps every whole byte it holds. Only a lone sextet, less than a byte, is lost.
///
/// Well-formed input decodes exactly as a strict decoder decodes it.
pub fn decode_base64(bytes: &[u8]) -> Vec<u8> {
    Base64Decoder::new(&STANDARD_SEXTETS).decode(bytes)
}

/// base64url (RFC 4648 §5), padded or not, as Gmail hands over message parts: [`decode_base64`]
/// with `-` and `_` in place of `+` and `/`.
pub fn decode_base64_url(bytes: &[u8]) -> Vec<u8> {
    Base64Decoder::new(&URL_SEXTETS).decode(bytes)
}

/// How many bytes a line of base64 carries: 76 characters, the most a line may have.
const LINE_BYTES: usize = 57;

/// Base64 in lines of 76 characters joined by CRLF, as a MIME body carries it.
pub fn encode_base64_lines(bytes: &[u8]) -> String {
    let mut lines = String::with_capacity(base64_lines_len(bytes.len()));
    each_base64_line(bytes, |piece| lines.push_str(piece));
    lines
}

/// Writes [`encode_base64_lines`] of `bytes` at the end of `out`, with no copy of it on the way.
pub(crate) fn write_base64_lines(bytes: &[u8], out: &mut Vec<u8>) {
    each_base64_line(bytes, |piece| out.extend_from_slice(piece.as_bytes()));
}

/// How long [`encode_base64_lines`] of `len` bytes is.
pub(crate) fn base64_lines_len(len: usize) -> usize {
    len.div_ceil(3) * 4 + len.div_ceil(LINE_BYTES).saturating_sub(1) * 2
}

/// Hands `put` the lines of `bytes` as base64, and the breaks between them.
fn each_base64_line(bytes: &[u8], mut put: impl FnMut(&str)) {
    let mut line = String::new();
    for (index, chunk) in bytes.chunks(LINE_BYTES).enumerate() {
        if index > 0 {
            put("\r\n");
        }
        line.clear();
        STANDARD.encode_string(chunk, &mut line);
        put(&line);
    }
}

/// Plain base64 on one line, for encoded-words.
pub(crate) fn encode_base64(bytes: &[u8]) -> String {
    STANDARD.encode(bytes)
}

const PADDING: u8 = 0xFE;
const SKIPPED: u8 = 0xFF;

/// The 6-bit value of each byte of a base64 alphabet, [`PADDING`] for `=` and [`SKIPPED`] for the
/// rest.
const fn sextets(alphabet: &[u8; 64]) -> [u8; 256] {
    let mut table = [SKIPPED; 256];
    let mut value = 0;
    while value < 64 {
        table[alphabet[value] as usize] = value as u8;
        value += 1;
    }
    table[b'=' as usize] = PADDING;
    table
}

static STANDARD_SEXTETS: [u8; 256] = sextets(b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/");
static URL_SEXTETS: [u8; 256] = sextets(b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_");

/// Reads sextets into quanta of four, writing three bytes for each.
struct Base64Decoder<'t> {
    table: &'t [u8; 256],
    quantum: u32,
    filled: u8,
}

impl<'t> Base64Decoder<'t> {
    fn new(table: &'t [u8; 256]) -> Self {
        Self { table, quantum: 0, filled: 0 }
    }

    fn decode(mut self, bytes: &[u8]) -> Vec<u8> {
        let mut out = Vec::with_capacity(bytes.len() / 4 * 3 + 2);
        for &byte in self.without_footer(bytes) {
            match self.table[usize::from(byte)] {
                SKIPPED => {}
                PADDING => self.flush(&mut out),
                sextet => {
                    self.quantum = self.quantum << 6 | u32::from(sextet);
                    self.filled += 1;
                    if self.filled == 4 {
                        out.extend_from_slice(&self.quantum.to_be_bytes()[1..]);
                        self.quantum = 0;
                        self.filled = 0;
                    }
                }
            }
        }
        self.flush(&mut out);
        out
    }

    /// `decode(bytes).len()`, counted in the same pass without writing a byte.
    fn count(mut self, bytes: &[u8]) -> usize {
        let mut count = 0;
        for &byte in self.without_footer(bytes) {
            match self.table[usize::from(byte)] {
                SKIPPED => {}
                PADDING => count += self.take_partial(),
                _ => {
                    self.filled += 1;
                    if self.filled == 4 {
                        count += 3;
                        self.filled = 0;
                    }
                }
            }
        }
        count + self.take_partial()
    }

    /// `bytes` up to the first line past a `=` that isn't base64.
    fn without_footer<'b>(&self, bytes: &'b [u8]) -> &'b [u8] {
        let Some(padding) = memchr::memchr(b'=', bytes) else { return bytes };
        let is_base64 = |line: &&[u8]| line.trim_ascii().iter().all(|&byte| self.table[usize::from(byte)] != SKIPPED);
        let lines = bytes[padding..].split_inclusive(|&byte| byte == b'\n');
        &bytes[..padding + lines.take_while(is_base64).map(<[u8]>::len).sum::<usize>()]
    }

    /// Writes the whole bytes of a partial quantum: two sextets hold one byte, three hold two.
    fn flush(&mut self, out: &mut Vec<u8>) {
        let [_, high, middle, low] = (self.quantum << (6 * (4 - u32::from(self.filled)))).to_be_bytes();
        out.extend_from_slice(&[high, middle, low][..self.take_partial()]);
        self.quantum = 0;
    }

    /// How many whole bytes the partial quantum holds; starts a new quantum.
    fn take_partial(&mut self) -> usize {
        let whole = usize::from(self.filled.saturating_sub(1));
        self.filled = 0;
        whole
    }
}

// MARK: - Quoted-printable

/// Where quoted-printable text comes from.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum QpMode {
    /// A body (RFC 2045 §6.7).
    Body,
    /// An encoded-word's "Q" text (RFC 2047 §4.2), where `_` stands for a space.
    Header,
}

/// Quoted-printable decoding. Soft line breaks (`=` at a line's end) join lines, past any spaces or
/// tabs a gateway added after the `=`; a `=` that escapes nothing is kept as written.
pub fn decode_quoted_printable(bytes: &[u8], mode: QpMode) -> Vec<u8> {
    let mut out = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        let byte = bytes[index];
        index += 1;
        match byte {
            b'=' => {
                let line_end = index + bytes[index..].iter().take_while(|&&b| b == b' ' || b == b'\t').count();
                match &bytes[line_end..] {
                    // A soft break, or one at the very end after whitespace.
                    [b'\n', ..] => index = line_end + 1,
                    [b'\r', b'\n', ..] => index = line_end + 2,
                    [] if line_end > index => index = line_end,
                    _ => match bytes.get(index..index + 2).and_then(hex_pair) {
                        Some(decoded) => {
                            out.push(decoded);
                            index += 2;
                        }
                        None => out.push(b'='),
                    },
                }
            }
            b'_' if mode == QpMode::Header => out.push(b' '),
            _ => out.push(byte),
        }
    }
    out
}

/// Quoted-printable encoding with CRLF line breaks and lines of at most 76 characters. LF and CRLF
/// are line breaks; a lone CR is data. Whitespace that ends a line is escaped, as relays may strip
/// it (RFC 2045 §6.7 rule 3).
pub fn encode_quoted_printable(text: &str) -> String {
    const HEX: &[u8; 16] = b"0123456789ABCDEF";
    let source = text.as_bytes();
    let breaks_at = |position: usize| match source.get(position) {
        Some(b'\n') => Some(1),
        Some(b'\r') if source.get(position + 1) == Some(&b'\n') => Some(2),
        _ => None,
    };
    // Every byte escaped, plus a soft break per 25 escapes.
    let mut out = String::with_capacity(source.len() * 3 + source.len() / 8 + 3);
    let mut line = 0;
    let mut index = 0;
    while index < source.len() {
        if let Some(length) = breaks_at(index) {
            out.push_str("\r\n");
            line = 0;
            index += length;
            continue;
        }
        let byte = source[index];
        let literal = match byte {
            b' ' | b'\t' => index + 1 < source.len() && breaks_at(index + 1).is_none(),
            33..=60 | 62..=126 => true,
            _ => false,
        };
        let width = if literal { 1 } else { 3 };
        if line + width > 75 {
            out.push_str("=\r\n");
            line = 0;
        }
        if literal {
            out.push(char::from(byte));
        } else {
            out.push('=');
            out.push(char::from(HEX[usize::from(byte >> 4)]));
            out.push(char::from(HEX[usize::from(byte & 0x0F)]));
        }
        line += width;
        index += 1;
    }
    out
}

/// The byte two hex digits spell.
pub(crate) fn hex_pair(pair: &[u8]) -> Option<u8> {
    match pair {
        [high, low] => Some(hex_digit(*high)? << 4 | hex_digit(*low)?),
        _ => None,
    }
}

fn hex_digit(byte: u8) -> Option<u8> {
    char::from(byte).to_digit(16).and_then(|digit| u8::try_from(digit).ok())
}

#[cfg(test)]
mod tests;
