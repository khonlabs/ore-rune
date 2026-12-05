//! HTML character references (`&amp;`, `&#x21;`), decoded in one pass.

use std::borrow::Cow;

/// Longest name in [`named`], in bytes.
const LONGEST_NAME: usize = 8;

/// `text` with its character references decoded: numeric ones (`&#33;`, `&#x21;`) and the named
/// ones of HTML 4 and XML (`&eacute;`, `&apos;`). A reference is decoded only when written in full,
/// with its `;`; one that names no character is dropped. Every `&` is looked at once.
pub fn decode(text: &str) -> Cow<'_, str> {
    match decode_bytes(text.as_bytes()) {
        Cow::Borrowed(_) => Cow::Borrowed(text),
        // Only whole UTF-8 sequences are written: what is copied is cut at ASCII bytes.
        Cow::Owned(bytes) => Cow::Owned(
            String::from_utf8(bytes).unwrap_or_else(|error| String::from_utf8_lossy(error.as_bytes()).into_owned()),
        ),
    }
}

/// [`decode`] over UTF-8 bytes; borrowed when there is nothing to decode.
pub(crate) fn decode_bytes(bytes: &[u8]) -> Cow<'_, [u8]> {
    let mut out: Option<Vec<u8>> = None;
    let mut copied = 0;
    let mut from = 0;
    while let Some(offset) = memchr::memchr(b'&', &bytes[from..]) {
        let ampersand = from + offset;
        from = ampersand + 1;
        let Some((replacement, end)) = reference_at(bytes, ampersand) else { continue };
        let out = out.get_or_insert_with(|| Vec::with_capacity(bytes.len()));
        out.extend_from_slice(&bytes[copied..ampersand]);
        out.extend_from_slice(replacement.as_bytes());
        copied = end;
        from = end;
    }
    match out {
        Some(mut out) => {
            out.extend_from_slice(&bytes[copied..]);
            Cow::Owned(out)
        }
        None => Cow::Borrowed(bytes),
    }
}

/// The text the reference starting with the `&` at `start` stands for (empty for one that names
/// no character), and the index just past its `;`. `None` when no whole reference starts there.
pub(crate) fn reference_at(bytes: &[u8], start: usize) -> Option<(Cow<'static, str>, usize)> {
    let mut index = start + 1;
    if bytes.get(index) == Some(&b'#') {
        index += 1;
        let hex = bytes.get(index).is_some_and(|b| b.eq_ignore_ascii_case(&b'x'));
        if hex {
            index += 1;
        }
        let radix = if hex { 16 } else { 10 };
        let digits_start = index;
        let mut value: u32 = 0;
        while let Some(digit) = bytes.get(index).and_then(|&b| char::from(b).to_digit(radix)) {
            // Past U+10FFFF is no character: stop growing, so the value can't overflow.
            if value <= 0x10_FFFF {
                value = value * radix + digit;
            }
            index += 1;
        }
        if index == digits_start || bytes.get(index) != Some(&b';') {
            return None;
        }
        let character = char::from_u32(value).filter(|&c| c != '\0');
        return Some((character.map_or(Cow::Borrowed(""), |c| Cow::Owned(c.to_string())), index + 1));
    }
    let name_start = index;
    if !bytes.get(index).is_some_and(u8::is_ascii_alphabetic) {
        return None;
    }
    while index - name_start <= LONGEST_NAME && bytes.get(index).is_some_and(u8::is_ascii_alphanumeric) {
        index += 1;
    }
    if bytes.get(index) != Some(&b';') {
        return None;
    }
    // ASCII letters and digits only, so always UTF-8.
    let name = std::str::from_utf8(&bytes[name_start..index]).ok()?;
    // Names are case-sensitive (`&Eacute;` is É, `&eacute;` é); ones written in capitals besides
    // (`&NBSP;`) read as their lowercase.
    let text = named(name).or_else(|| named(&name.to_ascii_lowercase()))?;
    Some((Cow::Borrowed(text), index + 1))
}

/// HTML 4's named character references, and XML's `&apos;`. Invisible ones that only shape text
/// (`&zwnj;`, `&shy;`) read as nothing and `&nbsp;` as a space, so previews and search see words as
/// the page shows them.
fn named(name: &str) -> Option<&'static str> {
    Some(match name {
        "AElig" => "\u{C6}",
        "Aacute" => "\u{C1}",
        "Acirc" => "\u{C2}",
        "Agrave" => "\u{C0}",
        "Alpha" => "\u{391}",
        "Aring" => "\u{C5}",
        "Atilde" => "\u{C3}",
        "Auml" => "\u{C4}",
        "Beta" => "\u{392}",
        "Ccedil" => "\u{C7}",
        "Chi" => "\u{3A7}",
        "Dagger" => "\u{2021}",
        "Delta" => "\u{394}",
        "ETH" => "\u{D0}",
        "Eacute" => "\u{C9}",
        "Ecirc" => "\u{CA}",
        "Egrave" => "\u{C8}",
        "Epsilon" => "\u{395}",
        "Eta" => "\u{397}",
        "Euml" => "\u{CB}",
        "Gamma" => "\u{393}",
        "Iacute" => "\u{CD}",
        "Icirc" => "\u{CE}",
        "Igrave" => "\u{CC}",
        "Iota" => "\u{399}",
        "Iuml" => "\u{CF}",
        "Kappa" => "\u{39A}",
        "Lambda" => "\u{39B}",
        "Mu" => "\u{39C}",
        "Ntilde" => "\u{D1}",
        "Nu" => "\u{39D}",
        "OElig" => "\u{152}",
        "Oacute" => "\u{D3}",
        "Ocirc" => "\u{D4}",
        "Ograve" => "\u{D2}",
        "Omega" => "\u{3A9}",
        "Omicron" => "\u{39F}",
        "Oslash" => "\u{D8}",
        "Otilde" => "\u{D5}",
        "Ouml" => "\u{D6}",
        "Phi" => "\u{3A6}",
        "Pi" => "\u{3A0}",
        "Prime" => "\u{2033}",
        "Psi" => "\u{3A8}",
        "Rho" => "\u{3A1}",
        "Scaron" => "\u{160}",
        "Sigma" => "\u{3A3}",
        "THORN" => "\u{DE}",
        "Tau" => "\u{3A4}",
        "Theta" => "\u{398}",
        "Uacute" => "\u{DA}",
        "Ucirc" => "\u{DB}",
        "Ugrave" => "\u{D9}",
        "Upsilon" => "\u{3A5}",
        "Uuml" => "\u{DC}",
        "Xi" => "\u{39E}",
        "Yacute" => "\u{DD}",
        "Yuml" => "\u{178}",
        "Zeta" => "\u{396}",
        "aacute" => "\u{E1}",
        "acirc" => "\u{E2}",
        "acute" => "\u{B4}",
        "aelig" => "\u{E6}",
        "agrave" => "\u{E0}",
        "alefsym" => "\u{2135}",
        "alpha" => "\u{3B1}",
        "amp" => "&",
        "and" => "\u{2227}",
        "ang" => "\u{2220}",
        "apos" => "'",
        "aring" => "\u{E5}",
        "asymp" => "\u{2248}",
        "atilde" => "\u{E3}",
        "auml" => "\u{E4}",
        "bdquo" => "\u{201E}",
        "beta" => "\u{3B2}",
        "brvbar" => "\u{A6}",
        "bull" => "\u{2022}",
        "cap" => "\u{2229}",
        "ccedil" => "\u{E7}",
        "cedil" => "\u{B8}",
        "cent" => "\u{A2}",
        "chi" => "\u{3C7}",
        "circ" => "\u{2C6}",
        "clubs" => "\u{2663}",
        "cong" => "\u{2245}",
        "copy" => "\u{A9}",
        "crarr" => "\u{21B5}",
        "cup" => "\u{222A}",
        "curren" => "\u{A4}",
        "dArr" => "\u{21D3}",
        "dagger" => "\u{2020}",
        "darr" => "\u{2193}",
        "deg" => "\u{B0}",
        "delta" => "\u{3B4}",
        "diams" => "\u{2666}",
        "divide" => "\u{F7}",
        "eacute" => "\u{E9}",
        "ecirc" => "\u{EA}",
        "egrave" => "\u{E8}",
        "empty" => "\u{2205}",
        "emsp" => "\u{2003}",
        "ensp" => "\u{2002}",
        "epsilon" => "\u{3B5}",
        "equiv" => "\u{2261}",
        "eta" => "\u{3B7}",
        "eth" => "\u{F0}",
        "euml" => "\u{EB}",
        "euro" => "\u{20AC}",
        "exist" => "\u{2203}",
        "fnof" => "\u{192}",
        "forall" => "\u{2200}",
        "frac12" => "\u{BD}",
        "frac14" => "\u{BC}",
        "frac34" => "\u{BE}",
        "frasl" => "\u{2044}",
        "gamma" => "\u{3B3}",
        "ge" => "\u{2265}",
        "gt" => ">",
        "hArr" => "\u{21D4}",
        "harr" => "\u{2194}",
        "hearts" => "\u{2665}",
        "hellip" => "\u{2026}",
        "iacute" => "\u{ED}",
        "icirc" => "\u{EE}",
        "iexcl" => "\u{A1}",
        "igrave" => "\u{EC}",
        "image" => "\u{2111}",
        "infin" => "\u{221E}",
        "int" => "\u{222B}",
        "iota" => "\u{3B9}",
        "iquest" => "\u{BF}",
        "isin" => "\u{2208}",
        "iuml" => "\u{EF}",
        "kappa" => "\u{3BA}",
        "lArr" => "\u{21D0}",
        "lambda" => "\u{3BB}",
        "lang" => "\u{2329}",
        "laquo" => "\u{AB}",
        "larr" => "\u{2190}",
        "lceil" => "\u{2308}",
        "ldquo" => "\u{201C}",
        "le" => "\u{2264}",
        "lfloor" => "\u{230A}",
        "lowast" => "\u{2217}",
        "loz" => "\u{25CA}",
        "lrm" => "\u{200E}",
        "lsaquo" => "\u{2039}",
        "lsquo" => "\u{2018}",
        "lt" => "<",
        "macr" => "\u{AF}",
        "mdash" => "\u{2014}",
        "micro" => "\u{B5}",
        "middot" => "\u{B7}",
        "minus" => "\u{2212}",
        "mu" => "\u{3BC}",
        "nabla" => "\u{2207}",
        "nbsp" => " ",
        "ndash" => "\u{2013}",
        "ne" => "\u{2260}",
        "ni" => "\u{220B}",
        "not" => "\u{AC}",
        "notin" => "\u{2209}",
        "nsub" => "\u{2284}",
        "ntilde" => "\u{F1}",
        "nu" => "\u{3BD}",
        "oacute" => "\u{F3}",
        "ocirc" => "\u{F4}",
        "oelig" => "\u{153}",
        "ograve" => "\u{F2}",
        "oline" => "\u{203E}",
        "omega" => "\u{3C9}",
        "omicron" => "\u{3BF}",
        "oplus" => "\u{2295}",
        "or" => "\u{2228}",
        "ordf" => "\u{AA}",
        "ordm" => "\u{BA}",
        "oslash" => "\u{F8}",
        "otilde" => "\u{F5}",
        "otimes" => "\u{2297}",
        "ouml" => "\u{F6}",
        "para" => "\u{B6}",
        "part" => "\u{2202}",
        "permil" => "\u{2030}",
        "perp" => "\u{22A5}",
        "phi" => "\u{3C6}",
        "pi" => "\u{3C0}",
        "piv" => "\u{3D6}",
        "plusmn" => "\u{B1}",
        "pound" => "\u{A3}",
        "prime" => "\u{2032}",
        "prod" => "\u{220F}",
        "prop" => "\u{221D}",
        "psi" => "\u{3C8}",
        "quot" => "\"",
        "rArr" => "\u{21D2}",
        "radic" => "\u{221A}",
        "rang" => "\u{232A}",
        "raquo" => "\u{BB}",
        "rarr" => "\u{2192}",
        "rceil" => "\u{2309}",
        "rdquo" => "\u{201D}",
        "real" => "\u{211C}",
        "reg" => "\u{AE}",
        "rfloor" => "\u{230B}",
        "rho" => "\u{3C1}",
        "rlm" => "\u{200F}",
        "rsaquo" => "\u{203A}",
        "rsquo" => "\u{2019}",
        "sbquo" => "\u{201A}",
        "scaron" => "\u{161}",
        "sdot" => "\u{22C5}",
        "sect" => "\u{A7}",
        "shy" => "",
        "sigma" => "\u{3C3}",
        "sigmaf" => "\u{3C2}",
        "sim" => "\u{223C}",
        "spades" => "\u{2660}",
        "sub" => "\u{2282}",
        "sube" => "\u{2286}",
        "sum" => "\u{2211}",
        "sup" => "\u{2283}",
        "sup1" => "\u{B9}",
        "sup2" => "\u{B2}",
        "sup3" => "\u{B3}",
        "supe" => "\u{2287}",
        "szlig" => "\u{DF}",
        "tau" => "\u{3C4}",
        "there4" => "\u{2234}",
        "theta" => "\u{3B8}",
        "thetasym" => "\u{3D1}",
        "thinsp" => "\u{2009}",
        "thorn" => "\u{FE}",
        "tilde" => "\u{2DC}",
        "times" => "\u{D7}",
        "trade" => "\u{2122}",
        "uArr" => "\u{21D1}",
        "uacute" => "\u{FA}",
        "uarr" => "\u{2191}",
        "ucirc" => "\u{FB}",
        "ugrave" => "\u{F9}",
        "uml" => "\u{A8}",
        "upsih" => "\u{3D2}",
        "upsilon" => "\u{3C5}",
        "uuml" => "\u{FC}",
        "weierp" => "\u{2118}",
        "xi" => "\u{3BE}",
        "yacute" => "\u{FD}",
        "yen" => "\u{A5}",
        "yuml" => "\u{FF}",
        "zeta" => "\u{3B6}",
        "zwj" => "\u{200D}",
        "zwnj" => "",
        _ => return None,
    })
}
