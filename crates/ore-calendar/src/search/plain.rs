//! An event's details as words to search: calendars write them in HTML (Google Calendar's
//! `<b>`, `<br>`, `<a>`, lists), which a search must read as the person does.

/// The words of `html` as a person reads them: its tags and comments gone, a block (a paragraph, a
/// line break, a list item) apart from the next, and its character references as the characters
/// they stand for. Text with no tags in it comes back as it was, but for references; a `<` that
/// starts no tag, as in `a < b`, stays.
pub(super) fn text(html: &str) -> String {
    let mut text = String::with_capacity(html.len());
    let mut rest = html;
    while let Some(at) = rest.find(['<', '&']) {
        text.push_str(&rest[..at]);
        rest = &rest[at..];
        let read = if rest.starts_with('&') { reference(rest, &mut text) } else { tag(rest, &mut text) };
        rest = &rest[read..];
    }
    text.push_str(rest);
    text
}

/// Reads the tag `rest` starts with into `text`, and says how long it is: nothing for one that sits
/// inside a line, a space for one that breaks it. A `<` that starts no tag reads as itself.
fn tag(rest: &str, text: &mut String) -> usize {
    if let Some(comment) = rest.strip_prefix("<!--") {
        return comment.find("-->").map_or(rest.len(), |end| "<!--".len() + end + "-->".len());
    }
    let starts_tag = rest[1..].starts_with(|c: char| c.is_ascii_alphabetic() || c == '/' || c == '!');
    let Some(end) = rest.find('>').filter(|_| starts_tag) else {
        text.push('<');
        return 1;
    };
    let name: String = rest[1..end]
        .trim_start_matches('/')
        .chars()
        .take_while(char::is_ascii_alphanumeric)
        .map(|c| c.to_ascii_lowercase())
        .collect();
    if !INLINE.contains(&name.as_str()) {
        text.push(' ');
    }
    end + 1
}

/// Tags that sit inside a line of text, which may fall inside a word (`<b>Ore</b>s`): what they
/// hold runs on with what is around it.
const INLINE: &[&str] = &[
    "a", "abbr", "b", "big", "cite", "code", "em", "font", "i", "mark", "s", "small", "span", "strong", "sub", "sup",
    "u",
];

/// Reads the character reference `rest` starts with into `text` as the character it stands for,
/// and says how long it is. An `&` that starts none reads as itself.
fn reference(rest: &str, text: &mut String) -> usize {
    // The longest reference read here, `&#x10FFFF;`, is ten bytes.
    let end = rest.bytes().take(10).position(|b| b == b';');
    let stands_for = end.and_then(|end| Some((named(&rest[1..end]).or_else(|| numbered(&rest[1..end]))?, end)));
    match stands_for {
        Some((c, end)) => {
            text.push(c);
            end + 1
        }
        None => {
            text.push('&');
            1
        }
    }
}

/// The character a named reference stands for: the few calendars write.
fn named(name: &str) -> Option<char> {
    Some(match name {
        "amp" => '&',
        "lt" => '<',
        "gt" => '>',
        "quot" => '"',
        "apos" => '\'',
        "nbsp" => ' ',
        _ => return None,
    })
}

/// The character a numbered reference's `code` (`#233`, `#xE9`) stands for. A control character
/// stands for nothing a person reads.
fn numbered(code: &str) -> Option<char> {
    let number = match code.strip_prefix("#x").or_else(|| code.strip_prefix("#X")) {
        Some(hex) => u32::from_str_radix(hex, 16).ok()?,
        None => code.strip_prefix('#')?.parse().ok()?,
    };
    char::from_u32(number).filter(|c| !c.is_control())
}
