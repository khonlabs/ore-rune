//! Plain text as HTML: escaped, with its web addresses made links.

/// `text` escaped for HTML, with every `http://` and `https://` address a link. Addresses are found
/// in the text as written, then escaped: found after escaping, `<https://x.example>` would link to
/// `https://x.example&gt;`. Linear however the text is crafted.
pub fn to_html(text: &str) -> String {
    let mut html = String::with_capacity(text.len());
    let mut copied = 0;
    for link in links(text) {
        escape_into(&text[copied..link.start], &mut html);
        let url = &text[link.clone()];
        html.push_str("<a href=\"");
        escape_into(url, &mut html);
        html.push_str("\">");
        escape_into(url, &mut html);
        html.push_str("</a>");
        copied = link.end;
    }
    escape_into(&text[copied..], &mut html);
    html
}

/// Where the web addresses in `text` are, in order, without the punctuation of the sentence
/// around them.
pub fn links(text: &str) -> impl Iterator<Item = std::ops::Range<usize>> + '_ {
    let mut from = 0;
    std::iter::from_fn(move || {
        loop {
            let start = from + text[from..].find("http")?;
            let rest = &text[start..];
            let scheme = ["https://", "http://"].into_iter().find(|scheme| rest.starts_with(scheme));
            let Some(scheme) = scheme else {
                from = start + "http".len();
                continue;
            };
            let length = rest.find(ends_web_address).unwrap_or(rest.len());
            let end = start + trimmed_end(&rest[..length]);
            from = start + length.max(scheme.len());
            if end > start + scheme.len() {
                return Some(start..end);
            }
        }
    })
}

/// Whether `c` ends a web address in text: whitespace, `<`, `>` or `"`.
pub fn ends_web_address(c: char) -> bool {
    c.is_whitespace() || matches!(c, '<' | '>' | '"')
}

/// Where `url` ends without the punctuation of the sentence around it: a trailing `.`, `,`, `;`,
/// `:`, `!`, `?` or `'`, and a closing bracket it didn't open ("(see https://x.example/a)."). Every
/// character trimmed is ASCII. Linear: brackets are counted once, then kept count of.
pub fn trimmed_end(url: &str) -> usize {
    let bytes = url.as_bytes();
    let (mut parentheses, mut brackets) = (0_isize, 0_isize);
    for &byte in bytes {
        match byte {
            b'(' => parentheses += 1,
            b')' => parentheses -= 1,
            b'[' => brackets += 1,
            b']' => brackets -= 1,
            _ => {}
        }
    }
    let mut end = bytes.len();
    while end > 0 {
        match bytes[end - 1] {
            b'.' | b',' | b';' | b':' | b'!' | b'?' | b'\'' => {}
            // More closed than opened: this one closes a bracket the address didn't open.
            b')' if parentheses < 0 => parentheses += 1,
            b']' if brackets < 0 => brackets += 1,
            _ => return end,
        }
        end -= 1;
    }
    end
}

/// Appends `text` escaped for an element's content or a quoted attribute value.
pub fn escape_into(text: &str, html: &mut String) {
    for c in text.chars() {
        match c {
            '&' => html.push_str("&amp;"),
            '<' => html.push_str("&lt;"),
            '>' => html.push_str("&gt;"),
            '"' => html.push_str("&quot;"),
            _ => html.push(c),
        }
    }
}

#[cfg(test)]
mod tests;
