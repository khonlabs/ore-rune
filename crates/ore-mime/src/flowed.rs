//! Plain text sent as `format=flowed` (RFC 3676), as Apple Mail, Thunderbird and others send it:
//! its paragraphs are cut into short lines, each but a paragraph's last ending in a space.
//! [`paragraphs`] puts them back together, so a paragraph fills the width it is read in, and one
//! quoted in an answer isn't cut again wherever its sender's program had cut it.

use crate::headers::Params;

/// How a flowed part cuts its paragraphs into lines.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Cut {
    /// After a space of the text's own.
    AfterSpace,
    /// Anywhere, a space added at the cut (`delsp=yes`), as text without spaces between words is
    /// (Chinese, Japanese, Thai).
    Anywhere,
}

impl Cut {
    /// How a part of `content_type` is cut: `None` for one whose lines are as they were written.
    pub(crate) fn of(content_type: &Params) -> Option<Self> {
        let is = |name: &str, value: &str| content_type.get(name).is_some_and(|said| said.eq_ignore_ascii_case(value));
        (content_type.value == "text/plain" && is("format", "flowed"))
            .then(|| if is("delsp", "yes") { Self::Anywhere } else { Self::AfterSpace })
    }
}

/// The paragraphs of `text`, cut as `cut` says, each on one line, behind the marks it was quoted
/// behind.
pub(crate) fn paragraphs(text: &str, cut: Cut) -> String {
    let mut out = String::with_capacity(text.len());
    // How deep the paragraph goes on is quoted, when the last line leaves one open.
    let mut open: Option<usize> = None;
    for (index, line) in text.split('\n').enumerate() {
        let line = line.strip_suffix('\r').unwrap_or(line);
        let said = line.trim_start_matches('>');
        let depth = line.len() - said.len();
        // A line that would start with a space, a quote mark or "From " has a space before it.
        let said = said.strip_prefix(' ').unwrap_or(said);
        // A signature's mark ends in a space and stands on its own.
        let is_mark = said == "-- ";
        if open != Some(depth) || is_mark {
            if index > 0 {
                out.push('\n');
            }
            out.extend(std::iter::repeat_n('>', depth));
            if depth > 0 && !said.is_empty() {
                out.push(' ');
            }
        }
        let goes_on = !is_mark && said.ends_with(' ');
        out.push_str(match cut {
            Cut::Anywhere if goes_on => &said[..said.len() - 1],
            _ => said,
        });
        open = goes_on.then_some(depth);
    }
    out
}

#[cfg(test)]
mod tests;
