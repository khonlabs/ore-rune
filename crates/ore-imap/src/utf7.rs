//! Mailbox names as IMAP4rev1 writes them: modified UTF-7 (RFC 3501 §5.1.3), where printable
//! ASCII stands for itself, `&` is written `&-`, and anything else is UTF-16 in a base64 run
//! between `&` and `-`. A server that took `UTF8=ACCEPT` writes names in UTF-8 instead, which
//! reads back as itself.

use base64::Engine;
use base64::alphabet::IMAP_MUTF7;
use base64::engine::{DecodePaddingMode, GeneralPurpose, GeneralPurposeConfig};

/// The base64 of a modified UTF-7 run: `,` for `/`, and no padding.
const RUN: GeneralPurpose = GeneralPurpose::new(
    &IMAP_MUTF7,
    GeneralPurposeConfig::new().with_encode_padding(false).with_decode_padding_mode(DecodePaddingMode::RequireNone),
);

/// The name a server wrote as `raw`, to show: decoded from modified UTF-7, or read as UTF-8 when
/// it isn't modified UTF-7 (a server writing UTF-8). A run that doesn't decode is shown as written.
pub fn decode(raw: &[u8]) -> String {
    let Ok(text) = std::str::from_utf8(raw) else { return String::from_utf8_lossy(raw).into_owned() };
    let mut name = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(start) = rest.find('&') {
        name.push_str(&rest[..start]);
        let after = &rest[start + 1..];
        let Some(end) = after.find('-') else {
            name.push_str(&rest[start..]);
            return name;
        };
        match &after[..end] {
            "" => name.push('&'),
            run => match decode_run(run) {
                Some(decoded) => name.push_str(&decoded),
                None => name.push_str(&rest[start..start + end + 2]),
            },
        }
        rest = &after[end + 1..];
    }
    name.push_str(rest);
    name
}

/// The text a base64 run of UTF-16 stands for, if it is one.
fn decode_run(run: &str) -> Option<String> {
    let bytes = RUN.decode(run).ok()?;
    let (pairs, []) = bytes.as_chunks::<2>() else { return None };
    let units: Vec<u16> = pairs.iter().map(|&pair| u16::from_be_bytes(pair)).collect();
    String::from_utf16(&units).ok()
}

#[cfg(test)]
mod tests;
