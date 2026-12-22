//! Web addresses written out in text ("see https://x.example/a."), found as a person reads them:
//! from `http://` or `https://` to the space after, without the sentence's punctuation.

use std::ops::Range;

use crate::filename::is_hidden;

/// Where the web addresses in `text` are, in order, without the punctuation of the sentence
/// around them. Linear however the text is crafted.
pub fn web_addresses(text: &str) -> impl Iterator<Item = Range<usize>> + '_ {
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

/// Whether `c` ends a web address in text: whitespace, `<`, `>`, a quotation mark, the punctuation
/// of Chinese and Japanese, which no space parts from the words it follows, or a mark no one sees,
/// such as the zero-width space Thai parts its words with. A browser writes none of them in an
/// address as they are.
fn ends_web_address(c: char) -> bool {
    c.is_whitespace()
        || is_hidden(c)
        || matches!(c, '<' | '>' | '"' | '“' | '”' | '‘' | '’' | '«' | '»' | '…')
        || matches!(c, '、' | '。' | '〈'..='】' | '〔'..='〛' | '，' | '；' | '：' | '！' | '？' | '（' | '）' | '｡' | '､')
}

/// Where `url` ends without the punctuation of the sentence around it: a trailing `.`, `,`, `;`,
/// `:`, `!`, `?` or `'`, and a closing bracket it didn't open ("(see https://x.example/a)."). Every
/// character trimmed is ASCII. Linear: brackets are counted once, then kept count of.
fn trimmed_end(url: &str) -> usize {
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

#[cfg(test)]
mod tests;
