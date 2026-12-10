//! How the person writes, for a model to write as they do.
//!
//! Ore learns it when the person asks: a model reads messages they sent and describes how they
//! sound, never what they said ([`Task::LearnStyle`]). The description is theirs to read and to
//! change, and goes with what the assistant writes for them from then on.
//!
//! [`Task::LearnStyle`]: crate::Task::LearnStyle

use crate::prompt::{GROUND_RULES, MOST_READ, Prompt, fenced, fit};
use crate::text::tidy;

/// The most messages a style is learned from: the person's newest.
pub const MOST_SAMPLES: usize = 30;

/// The fewest messages a style is worth learning from.
pub const FEWEST_SAMPLES: usize = 3;

/// The most characters of one message a style is learned from: its tone shows well before.
const MOST_OF_A_SAMPLE: usize = 1_500;

/// The most characters of a style guide Ore keeps.
pub const MOST_GUIDE: usize = 1_200;

/// What stands between two messages written out for a model.
const BETWEEN: &str = "\n\n---\n\n";

/// `texts`, what messages the person sent say in their own words, written out for a model to
/// learn their style from: the first [`MOST_SAMPLES`] that say anything, each cut short. With it,
/// how many went in.
pub fn samples<'a>(texts: impl IntoIterator<Item = &'a str>) -> (String, usize) {
    let kept: Vec<String> = texts
        .into_iter()
        .map(str::trim)
        .filter(|text| !text.is_empty())
        .take(MOST_SAMPLES)
        .map(|text| text.chars().take(MOST_OF_A_SAMPLE).collect::<String>().replace("\n---\n", "\n\n"))
        .collect();
    (kept.join(BETWEEN), kept.len())
}

/// The style guide a model answered with, as Ore keeps it: plain lines, within [`MOST_GUIDE`].
pub fn guide(answer: &str) -> String {
    let lines: Vec<String> = tidy(answer)
        .lines()
        .map(|line| line.trim().replace("**", "").trim_start_matches('#').trim().to_owned())
        .filter(|line| !line.is_empty())
        .collect();
    let guide = lines.join("\n");
    if guide.chars().count() <= MOST_GUIDE {
        return guide;
    }
    let cut: String = guide.chars().take(MOST_GUIDE).collect();
    // Whole lines only.
    cut.rsplit_once('\n').map_or(cut.clone(), |(whole, _)| whole.to_owned())
}

/// The words to ask a model in to describe how the person writes, from `samples`.
pub(crate) fn prompt(samples: &str) -> Prompt {
    Prompt::once(
        format!(
            "{GROUND_RULES}\n\nThe emails inside <emails> tags, set apart by lines of ---, were all written \
             by one person. Describe how this person writes, as a guide another writer could follow to \
             sound like them: how they greet and sign off, how formal or casual they are, how long their \
             messages and sentences run, how direct they are, words and phrases they favour, how they use \
             punctuation and emoji, and which languages they write in and when. Describe the style only: \
             never what the emails are about, and no names, addresses, numbers or anything else from \
             them. Write the guide in English, as at most ten short lines starting with \"- \", about \
             150 words in all."
        ),
        fenced("emails", &fit(samples, MOST_READ)),
    )
}

#[cfg(test)]
mod tests;
