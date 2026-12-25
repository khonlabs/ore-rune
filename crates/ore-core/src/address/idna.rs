//! Internationalized domain names in the ASCII form every mail server takes: each label that holds
//! more than ASCII as an A-label, `xn--` and its Punycode (RFC 3492).
//!
//! A name goes through Unicode's IDNA compatibility processing (UTS #46) as browsers and URL
//! parsers do, non-transitional, with every check on: mapped (case folded, compatibility forms
//! such as full-width letters and ideographic full stops read as theirs) and normalized, then each
//! label held to the validity criteria — every code point's status in the IDNA mapping table, the
//! STD3 rules for host names, hyphens, no leading combining mark, the joiner rules of RFC 5892
//! Appendix A and the bidi rule of RFC 5893 — and, in ASCII, to DNS's lengths. An A-label typed as
//! one is decoded and held to the same criteria. A name that fails any is no domain mail can go to.

use std::borrow::Cow;
use std::net::{Ipv4Addr, Ipv6Addr};

use icu_normalizer::uts46::Uts46MapperBorrowed;
use icu_properties::CodePointMapData;
use icu_properties::props::{BidiClass, GeneralCategory, GeneralCategoryGroup, JoiningType};

mod punycode;

/// What starts every A-label (RFC 5890 §2.3.2.1).
const ACE_PREFIX: &str = "xn--";

/// Longest label, in octets (RFC 1035 §2.3.4).
const MAX_LABEL_LEN: usize = 63;

/// Longest domain name written out, dots included (RFC 1035 §2.3.4, less its length octets).
const MAX_DOMAIN_LEN: usize = 253;

/// `email` with its domain in ASCII, so it needs no SMTPUTF8 unless its local part does. The local
/// part is the mailbox's own and stays as it is; so does a domain already ASCII, or one that is no
/// domain ([`is_domain`]).
pub fn ascii_domain(email: &str) -> Cow<'_, str> {
    let Some((local, domain)) = email.rsplit_once('@') else { return Cow::Borrowed(email) };
    if domain.is_ascii() {
        return Cow::Borrowed(email);
    }
    match to_ascii(domain) {
        Some(domain) => Cow::Owned(format!("{local}@{domain}")),
        None => Cow::Borrowed(email),
    }
}

/// Whether mail can go to `domain`: a host name, one IDNA writes as one, or an address literal
/// (`[192.0.2.1]`, `[IPv6:2001:db8::1]`, RFC 5321 §4.1.3).
pub fn is_domain(domain: &str) -> bool {
    if !domain.is_ascii() {
        return to_ascii(domain).is_some();
    }
    match domain.strip_prefix('[').and_then(|rest| rest.strip_suffix(']')) {
        Some(literal) => match literal.split_at_checked(5) {
            Some((tag, address)) if tag.eq_ignore_ascii_case("IPv6:") => address.parse::<Ipv6Addr>().is_ok(),
            _ => literal.parse::<Ipv4Addr>().is_ok(),
        },
        None => is_host_name(domain),
    }
}

/// Whether `domain`, in ASCII, is a name DNS holds: labels within its lengths, of letters, digits and
/// hyphens inside them. An underscore, which no host's name should have and mail servers take, may be
/// there too, and what an A-label stands for is the server's to judge.
fn is_host_name(domain: &str) -> bool {
    let is_label = |label: &str| {
        (1..=MAX_LABEL_LEN).contains(&label.len())
            && !label.starts_with('-')
            && !label.ends_with('-')
            && label.bytes().all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_'))
    };
    domain.len() <= MAX_DOMAIN_LEN && domain.split('.').all(is_label)
}

/// `domain` processed and written in ASCII (UTS #46 §4 and §4.2, with `CheckHyphens`, `CheckBidi`,
/// `CheckJoiners`, `UseSTD3ASCIIRules` and `VerifyDnsLength`), or `None` when it is no domain name.
/// A trailing dot, the root's, is one too: an address names no root (RFC 5321 §4.1.2).
pub fn to_ascii(domain: &str) -> Option<String> {
    let mapper = Uts46MapperBorrowed::new();
    let mapped: String = mapper.map_normalize(domain.chars()).collect();
    let labels = mapped.split('.').map(|label| Label::read(label, &mapper)).collect::<Option<Vec<_>>>()?;
    // A bidi domain name holds a right-to-left character anywhere (RFC 5893 §1.4); each of its
    // labels must then keep the bidi rule.
    let bidi = labels.iter().any(|label| label.unicode.chars().any(is_right_to_left));
    if !labels.iter().all(|label| label.is_valid(&mapper, bidi)) {
        return None;
    }
    let written = labels.into_iter().map(Label::into_ascii).collect::<Option<Vec<_>>>()?.join(".");
    (written.len() <= MAX_DOMAIN_LEN).then_some(written)
}

/// One label of a mapped domain name: its code points, and the A-label it was typed as, if it was.
struct Label<'a> {
    unicode: Cow<'a, str>,
    typed_ascii: Option<&'a str>,
}

impl<'a> Label<'a> {
    /// `label` as UTS #46 §4 step 4 reads it: an A-label decoded, else as it is. `None` for an
    /// A-label that is none: beyond ASCII, no Punycode, empty or ASCII alone once decoded, or not
    /// what processing its code points gives (a code point mapped, ignored or disallowed, or not
    /// in NFC).
    fn read(label: &'a str, mapper: &Uts46MapperBorrowed<'_>) -> Option<Self> {
        let Some(encoded) = label.strip_prefix(ACE_PREFIX) else {
            return Some(Self { unicode: Cow::Borrowed(label), typed_ascii: None });
        };
        if !label.is_ascii() || label.len() > MAX_LABEL_LEN {
            return None;
        }
        let unicode = punycode::decode(encoded)?;
        let processed = !unicode.is_ascii() && mapper.normalize_validate(unicode.chars()).eq(unicode.chars());
        processed.then_some(Self { unicode: Cow::Owned(unicode), typed_ascii: Some(label) })
    }

    /// Whether the label keeps UTS #46's validity criteria (§4.1) for a non-transitional lookup.
    /// Processing has put it in NFC, and turned a disallowed code point into U+FFFD, itself one.
    fn is_valid(&self, mapper: &Uts46MapperBorrowed<'_>, bidi: bool) -> bool {
        let label = self.unicode.as_ref();
        let Some(first) = label.chars().next() else { return false };
        !label.starts_with('-')
            && !label.ends_with('-')
            && label.chars().skip(2).take(2).ne(['-', '-'])
            && !GeneralCategoryGroup::Mark.contains(CodePointMapData::<GeneralCategory>::new().get(first))
            && label.chars().all(|c| c != '\u{FFFD}' && (!c.is_ascii() || is_ldh(c)))
            && keeps_joiner_rules(label, mapper)
            && (!bidi || keeps_bidi_rule(label))
    }

    /// The label in ASCII, within DNS's length: as typed when it was an A-label, as it is when it
    /// is ASCII, else as an A-label of its own.
    fn into_ascii(self) -> Option<String> {
        let ascii = match self.typed_ascii {
            Some(typed) => typed.to_owned(),
            None if self.unicode.is_ascii() => self.unicode.into_owned(),
            None => {
                let encoded = punycode::encode(&self.unicode, MAX_LABEL_LEN - ACE_PREFIX.len())?;
                format!("{ACE_PREFIX}{encoded}")
            }
        };
        (ascii.len() <= MAX_LABEL_LEN).then_some(ascii)
    }
}

/// The ASCII a host name's labels may hold under STD3: lower-case letters, digits and hyphens.
fn is_ldh(c: char) -> bool {
    c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-'
}

const ZERO_WIDTH_NON_JOINER: char = '\u{200C}';
const ZERO_WIDTH_JOINER: char = '\u{200D}';

/// Whether each joiner in `label` stands where RFC 5892 Appendix A lets it: either after a virama,
/// or, for a non-joiner, between letters that would otherwise join, past any transparent ones.
fn keeps_joiner_rules(label: &str, mapper: &Uts46MapperBorrowed<'_>) -> bool {
    let chars: Vec<char> = label.chars().collect();
    chars.iter().enumerate().all(|(at, &c)| {
        let after_virama = at > 0 && mapper.is_virama(chars[at - 1]);
        match c {
            ZERO_WIDTH_JOINER => after_virama,
            ZERO_WIDTH_NON_JOINER => after_virama || joins_across(&chars[..at], &chars[at + 1..]),
            _ => true,
        }
    })
}

/// Whether a non-joining point between `before` and `after` keeps two letters from joining: the
/// nearest that isn't transparent before it joins to the left or both ways, and after it, to the
/// right or both ways.
fn joins_across(before: &[char], after: &[char]) -> bool {
    let joining = CodePointMapData::<JoiningType>::new();
    let nearest = |side: &mut dyn Iterator<Item = &char>| {
        side.map(|&c| joining.get(c)).find(|&kind| kind != JoiningType::Transparent)
    };
    let left = nearest(&mut before.iter().rev());
    let right = nearest(&mut after.iter());
    matches!(left, Some(JoiningType::LeftJoining | JoiningType::DualJoining))
        && matches!(right, Some(JoiningType::RightJoining | JoiningType::DualJoining))
}

/// Whether `c` reads right to left, or is an Arabic digit, which makes a name a bidi domain name.
fn is_right_to_left(c: char) -> bool {
    matches!(
        CodePointMapData::<BidiClass>::new().get(c),
        BidiClass::RightToLeft | BidiClass::ArabicLetter | BidiClass::ArabicNumber
    )
}

/// Whether `label` keeps the six conditions of the bidi rule (RFC 5893 §2): it starts with a
/// strong character, which makes it left to right or right to left; holds only what that
/// direction allows; ends, past any non-spacing marks, on what reads in that direction or a
/// digit; and, right to left, doesn't mix European and Arabic digits.
fn keeps_bidi_rule(label: &str) -> bool {
    use BidiClass as B;
    let bidi = CodePointMapData::<BidiClass>::new();
    let classes: Vec<BidiClass> = label.chars().map(|c| bidi.get(c)).collect();
    let last = classes.iter().rev().copied().find(|&class| class != B::NonspacingMark);
    let only = |allowed: &[BidiClass]| classes.iter().all(|class| allowed.contains(class));
    match classes.first() {
        Some(&B::LeftToRight) => {
            only(&[
                B::LeftToRight,
                B::EuropeanNumber,
                B::EuropeanSeparator,
                B::CommonSeparator,
                B::EuropeanTerminator,
                B::OtherNeutral,
                B::BoundaryNeutral,
                B::NonspacingMark,
            ]) && matches!(last, Some(B::LeftToRight | B::EuropeanNumber))
        }
        Some(&(B::RightToLeft | B::ArabicLetter)) => {
            only(&[
                B::RightToLeft,
                B::ArabicLetter,
                B::ArabicNumber,
                B::EuropeanNumber,
                B::EuropeanSeparator,
                B::CommonSeparator,
                B::EuropeanTerminator,
                B::OtherNeutral,
                B::BoundaryNeutral,
                B::NonspacingMark,
            ]) && matches!(last, Some(B::RightToLeft | B::ArabicLetter | B::EuropeanNumber | B::ArabicNumber))
                && !(classes.contains(&B::EuropeanNumber) && classes.contains(&B::ArabicNumber))
        }
        _ => false,
    }
}

#[cfg(test)]
mod tests;
