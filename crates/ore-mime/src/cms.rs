//! The message inside an opaque S/MIME signature (`smime.p7m`), which holds what it signs rather
//! than standing beside it (RFC 8551 §3.5.2): a `ContentInfo` around `SignedData` around the bytes
//! signed (RFC 5652 §5). They are read, not checked: what comes of them is as good as mail nobody
//! signed.
//!
//! Only the way to those bytes is read, in one pass, in BER: Outlook writes every length, OpenSSL
//! leaves out those it doesn't know yet as it writes.

const OBJECT_ID: u8 = 0x06;
const OCTETS: u8 = 0x04;
/// Octets in pieces, each octets of its own.
const PIECES: u8 = 0x24;
const SEQUENCE: u8 = 0x30;
const TAGGED: u8 = 0xA0;
const END: u8 = 0x00;

/// 1.2.840.113549.1.7.1.
const DATA: &[u8] = &[0x2A, 0x86, 0x48, 0x86, 0xF7, 0x0D, 0x01, 0x07, 0x01];
/// 1.2.840.113549.1.7.2.
const SIGNED_DATA: &[u8] = &[0x2A, 0x86, 0x48, 0x86, 0xF7, 0x0D, 0x01, 0x07, 0x02];

/// The message `signature` holds; `None` when it holds none (it stands beside what it signs) or is
/// no signature: what is encrypted, only a key opens.
pub fn signed_message(signature: &[u8]) -> Option<Vec<u8>> {
    let mut rest = Elements(signature);
    rest.enter(SEQUENCE)?;
    rest.object_id(SIGNED_DATA)?;
    rest.enter(TAGGED)?;
    rest.enter(SEQUENCE)?;
    // Its version and its digest algorithms.
    rest.skip()?;
    rest.skip()?;
    rest.enter(SEQUENCE)?;
    rest.object_id(DATA)?;
    rest.enter(TAGGED)?;
    rest.octets()
}

/// The elements still to be read, those inside one entered and those after it alike.
struct Elements<'a>(&'a [u8]);

impl<'a> Elements<'a> {
    /// The next one's tag, and how many bytes it holds: `None` where only its end says so.
    fn header(&mut self) -> Option<(u8, Option<usize>)> {
        let (&[tag, first], mut rest) = self.0.split_first_chunk()?;
        let length = match first {
            0x80 => None,
            0..0x80 => Some(usize::from(first)),
            _ => {
                let digits;
                (digits, rest) = rest.split_at_checked(usize::from(first & 0x7F))?;
                let value =
                    digits.iter().try_fold(0_u32, |value, &digit| Some(value.checked_mul(256)? + u32::from(digit)))?;
                Some(usize::try_from(value).ok()?)
            }
        };
        self.0 = rest;
        Some((tag, length))
    }

    fn take(&mut self, count: usize) -> Option<&'a [u8]> {
        let (taken, rest) = self.0.split_at_checked(count)?;
        self.0 = rest;
        Some(taken)
    }

    /// Goes into the next one, which must be a `tag`.
    fn enter(&mut self, tag: u8) -> Option<()> {
        (self.header()?.0 == tag).then_some(())
    }

    /// Passes over the next one.
    fn skip(&mut self) -> Option<()> {
        let (_, length) = self.header()?;
        self.take(length?).map(|_| ())
    }

    fn object_id(&mut self, id: &[u8]) -> Option<()> {
        let (OBJECT_ID, Some(length)) = self.header()? else { return None };
        (self.take(length)? == id).then_some(())
    }

    /// The bytes of the next one, whole or in pieces.
    fn octets(&mut self) -> Option<Vec<u8>> {
        let (tag, length) = self.header()?;
        if tag == OCTETS {
            return self.take(length?).map(<[u8]>::to_vec);
        }
        if tag != PIECES {
            return None;
        }
        let mut pieces = Self(match length {
            Some(length) => self.take(length)?,
            None => self.0,
        });
        let mut octets = Vec::new();
        while !pieces.0.is_empty() {
            match pieces.header()? {
                (OCTETS, Some(length)) => octets.extend_from_slice(pieces.take(length)?),
                (END, Some(0)) if length.is_none() => return Some(octets),
                _ => return None,
            }
        }
        length.is_some().then_some(octets)
    }
}

#[cfg(test)]
mod tests;
