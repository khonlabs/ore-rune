//! Internationalized domain names in the ASCII form every mail server takes (IDNA2008, RFC 5890 and
//! RFC 5891 §5): each label that holds more than ASCII written as an A-label, `xn--` and its
//! Punycode (RFC 3492).
//!
//! A typed name is mapped as browsers map one (UTS #46): compatibility forms such as full-width
//! letters folded (NFKC), every letter in lower case, ideographic full stops read as dots. The
//! structural rules of RFC 5891 §4.2.3 hold. Whether each remaining code point is one IDNA2008
//! permits is for the name's registry and DNS to say: a name holding one that isn't is refused where
//! it is looked up, visibly, like any other name that doesn't exist.

use std::borrow::Cow;

use icu_normalizer::ComposingNormalizerBorrowed;

/// What starts every A-label (RFC 5890 §2.3.2.1).
const ACE_PREFIX: &str = "xn--";

/// Longest label, in octets (RFC 1035 §2.3.4).
const MAX_LABEL_LEN: usize = 63;

/// Longest domain name written out, dots included (RFC 1035 §2.3.4, less its length octets).
const MAX_DOMAIN_LEN: usize = 253;

/// `email` with its domain in ASCII, so it needs no SMTPUTF8 unless its local part does. The local
/// part is the mailbox's own and stays as it is; so does a domain already ASCII, or one that can't
/// be written as A-labels, for the server to refuse as it would have.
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

/// `domain` as A-labels, or `None` when it can't be written as a domain name: an empty label, a
/// label that breaks RFC 5891 §4.2.3, or a label or name too long once in ASCII.
pub fn to_ascii(domain: &str) -> Option<String> {
    let mapped = mapped(domain);
    let labels = mapped.split('.').map(ascii_label).collect::<Option<Vec<_>>>()?;
    let written = labels.join(".");
    (written.len() <= MAX_DOMAIN_LEN).then_some(written)
}

/// `domain` as UTS #46 maps it: compatibility forms folded, lower case, in NFC, its dots ASCII.
fn mapped(domain: &str) -> String {
    let folded = ComposingNormalizerBorrowed::new_nfkc().normalize(domain);
    // Letter by letter: a final capital sigma is σ, as case folding has it, never the final form ς.
    let lower: String = folded.chars().flat_map(char::to_lowercase).collect();
    let composed = ComposingNormalizerBorrowed::new_nfc().normalize(&lower).into_owned();
    // NFKC has already turned the full-width and half-width full stops into these two.
    composed.replace('\u{3002}', ".")
}

/// One mapped label in ASCII: as it is when it already is, else as an A-label.
fn ascii_label(label: &str) -> Option<String> {
    if label.is_empty() || label.starts_with('-') || label.ends_with('-') {
        return None;
    }
    let written = if label.is_ascii() {
        label.to_owned()
    } else if is_u_label(label) {
        format!("{ACE_PREFIX}{}", punycode(label)?)
    } else {
        return None;
    };
    (written.len() <= MAX_LABEL_LEN).then_some(written)
}

/// Whether a label holding more than ASCII may be a U-label: its ASCII is letters, digits and
/// hyphens alone, and it has no hyphens in its third and fourth places, which mark a label already
/// encoded in some way (RFC 5891 §4.2.3.1, RFC 5892 §2.6).
fn is_u_label(label: &str) -> bool {
    let ldh = label.chars().filter(char::is_ascii).all(|c| c.is_ascii_alphanumeric() || c == '-');
    ldh && label.chars().skip(2).take(2).ne(['-', '-'])
}

/// RFC 3492's parameters for Punycode.
const BASE: u32 = 36;
const T_MIN: u32 = 1;
const T_MAX: u32 = 26;
const SKEW: u32 = 38;
const DAMP: u32 = 700;
const INITIAL_BIAS: u32 = 72;
const INITIAL_N: u32 = 0x80;

/// `label` in Punycode (RFC 3492 §6.3): its ASCII as it is, then the rest as the deltas between
/// insertions. `None` when the label is too long to fit in a domain name once encoded, which also
/// bounds the work.
fn punycode(label: &str) -> Option<String> {
    let code_points: Vec<u32> = label.chars().map(u32::from).collect();
    // Every code point takes at least one character, and "xn--" four more.
    if code_points.len() > MAX_LABEL_LEN - ACE_PREFIX.len() {
        return None;
    }
    let mut output: String = label.chars().filter(char::is_ascii).collect();
    let basic = u32::try_from(output.len()).ok()?;
    if basic > 0 {
        output.push('-');
    }
    let total = u32::try_from(code_points.len()).ok()?;
    let (mut n, mut delta, mut bias, mut handled) = (INITIAL_N, 0u32, INITIAL_BIAS, basic);
    while handled < total {
        let next = code_points.iter().copied().filter(|&c| c >= n).min()?;
        delta = delta.checked_add((next - n).checked_mul(handled + 1)?)?;
        n = next;
        for &c in &code_points {
            if c < n {
                delta = delta.checked_add(1)?;
            }
            if c == n {
                let mut q = delta;
                let mut k = BASE;
                loop {
                    let t = k.saturating_sub(bias).clamp(T_MIN, T_MAX);
                    if q < t {
                        break;
                    }
                    output.push(digit(t + (q - t) % (BASE - t)));
                    q = (q - t) / (BASE - t);
                    k += BASE;
                }
                output.push(digit(q));
                bias = adapt(delta, handled + 1, handled == basic);
                delta = 0;
                handled += 1;
            }
        }
        delta = delta.checked_add(1)?;
        n += 1;
    }
    Some(output)
}

/// The bias for the next delta (RFC 3492 §6.1).
fn adapt(delta: u32, points: u32, first: bool) -> u32 {
    let mut delta = if first { delta / DAMP } else { delta / 2 };
    delta += delta / points;
    let mut k = 0;
    while delta > ((BASE - T_MIN) * T_MAX) / 2 {
        delta /= BASE - T_MIN;
        k += BASE;
    }
    k + (BASE - T_MIN + 1) * delta / (delta + SKEW)
}

/// The Punycode digit for `value`, below [`BASE`]: `a` to `z`, then `0` to `9`.
fn digit(value: u32) -> char {
    const DIGITS: &[u8; BASE as usize] = b"abcdefghijklmnopqrstuvwxyz0123456789";
    char::from(DIGITS[value as usize])
}

#[cfg(test)]
mod tests;
