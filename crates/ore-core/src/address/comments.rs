//! Comments (RFC 5322 §3.2.2): words in parentheses, which a header may have wherever it may have a
//! space, one in another too.

use std::borrow::Cow;

/// `text` with a space for each of its comments, and what each comment says. Parentheses in quotes
/// are no comment's, and neither is one that never closes.
pub fn without_comments(text: &str) -> (Cow<'_, str>, Vec<&str>) {
    let (mut left, mut comments) = (String::new(), Vec::new());
    let (mut kept, mut open, mut depth) = (0, 0, 0_usize);
    let (mut quoted, mut escaped) = (false, false);
    for (index, c) in text.char_indices() {
        match c {
            _ if escaped => escaped = false,
            '\\' if quoted || depth > 0 => escaped = true,
            '"' if depth == 0 => quoted = !quoted,
            '(' if !quoted => {
                if depth == 0 {
                    open = index;
                }
                depth += 1;
            }
            ')' if depth > 0 => {
                depth -= 1;
                if depth == 0 {
                    left.push_str(&text[kept..open]);
                    left.push(' ');
                    comments.push(&text[open + 1..index]);
                    kept = index + 1;
                }
            }
            _ => {}
        }
    }
    if comments.is_empty() {
        return (Cow::Borrowed(text), comments);
    }
    left.push_str(&text[kept..]);
    (Cow::Owned(left), comments)
}

#[cfg(test)]
mod tests;
