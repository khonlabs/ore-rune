//! A formatted text written over in other words, as the writing assistant writes it over: what a
//! model reads of it ([`Formatting::marked_up`]), and what of its formatting the words that come in
//! its place keep ([`Formatting::written_over`]).
//!
//! A model reads and writes plain text, so what its words are marked with is found again in them: a
//! link by its address, written beside its words both ways; a picture by its name, and one the model
//! left out stands after the text, as a picture is never lost by what is said around it; other marks
//! by the words they were over, where those are still there.

use std::ops::Range;

use super::{Formatting, Line, Mark, Marked, leads_to};

impl Formatting {
    /// `range` of `text`, which it formats, for a model to write over: the words of each link in
    /// brackets with its address after them, `[the plan](https://…)`, unless they say it themselves.
    pub fn marked_up(&self, text: &str, range: Range<usize>) -> String {
        let mut out = String::new();
        let mut written = range.start;
        for (words, address) in self.links() {
            let words = words.start.max(range.start)..words.end.min(range.end);
            let Some(said) = text.get(words.clone()).filter(|said| !leads_to(said, address)) else { continue };
            out.push_str(&text[written..words.start]);
            out.push_str(&format!("[{said}]({address})"));
            written = words.end;
        }
        out.push_str(&text[written..range.end]);
        out
    }

    /// `answer`, what a model wrote over `range` of `text` having read it [`marked_up`](Self::marked_up),
    /// as it goes in its place, and how it is formatted there. Its lines are what they were where as many
    /// came back, or where all were alike; else they are paragraphs.
    pub fn written_over(&self, text: &str, range: Range<usize>, answer: &str) -> (String, Self) {
        let before = &text[range.clone()];
        let inside = |at: &Range<usize>| at.start.max(range.start) - range.start..at.end.min(range.end) - range.start;
        let mut marked: Vec<(Range<usize>, &Mark)> =
            self.marks_over(range.clone()).map(|marked| (inside(&marked.range), &marked.mark)).collect();
        // Words put among those of a mark, in place of none, are marked by nothing.
        marked.retain(|(at, _)| !at.is_empty());
        marked.sort_by_key(|(at, _)| at.start);

        let addresses: Vec<&str> = marked.iter().filter_map(|(_, mark)| link(mark)).collect();
        let (mut after, mut marks) = without_addresses(answer, &addresses);
        let first = text[..range.start].matches('\n').count();
        let lines = self.lines_written_over(first, before, &after);

        for (at, mark) in &marked {
            match mark {
                Mark::Picture { .. } => {
                    let name = &before[at.clone()];
                    let place = nth(&after, name, count(&before[..at.start], name)).unwrap_or_else(|| {
                        after.push('\n');
                        after.push_str(name);
                        after.len() - name.len()..after.len()
                    });
                    marks.push(Marked { range: place, mark: (*mark).clone() });
                }
                Mark::Link(address) if !leads_to(&before[at.clone()], address) => {}
                _ => marks.extend(
                    places(before, at.clone(), &after).into_iter().map(|range| Marked { range, mark: (*mark).clone() }),
                ),
            }
        }
        let mut formatting = Self { marks, lines };
        formatting.tidy();
        (after, formatting)
    }

    /// What the lines of `after` are, which came in place of `before`, the lines from `first` on.
    fn lines_written_over(&self, first: usize, before: &str, after: &str) -> Vec<Line> {
        let was: Vec<Line> = (0..before.split('\n').count()).map(|index| self.line(first + index)).collect();
        if was.len() == after.split('\n').count() {
            return was;
        }
        let mut said =
            before.split('\n').zip(&was).filter(|(words, _)| !words.trim().is_empty()).map(|(_, line)| *line);
        let alike = said.next().filter(|line| *line != Line::Continued && said.all(|next| next == *line));
        let line = |words: &str| if words.trim().is_empty() { Line::Paragraph } else { alike.unwrap_or_default() };
        after.split('\n').map(line).collect()
    }
}

/// Where `mark` leads, if it is a link.
fn link(mark: &Mark) -> Option<&str> {
    match mark {
        Mark::Link(address) => Some(address),
        _ => None,
    }
}

/// `answer` with the links to any of `addresses` it holds, written `[words](address)`, reading as
/// their words, and those marked.
fn without_addresses(answer: &str, addresses: &[&str]) -> (String, Vec<Marked>) {
    let (mut out, mut marks) = (String::new(), Vec::new());
    let mut rest = answer;
    loop {
        let next = addresses
            .iter()
            .filter_map(|address| Some((rest.find(&format!("]({address})"))?, *address)))
            .min_by_key(|(at, address)| (*at, std::cmp::Reverse(address.len())));
        let Some((end, address)) = next else { break };
        let (said, after) = (&rest[..end], &rest[end + "](".len() + address.len() + ")".len()..]);
        let Some(open) = opening(said) else {
            out.push_str(&rest[..rest.len() - after.len()]);
            rest = after;
            continue;
        };
        out.push_str(&said[..open]);
        let start = out.len();
        out.push_str(&said[open + 1..]);
        if start < out.len() {
            marks.push(Marked { range: start..out.len(), mark: Mark::Link(address.to_owned()) });
        }
        rest = after;
    }
    out.push_str(rest);
    (out, marks)
}

/// Where in `said`, up to a closing bracket, the bracket it closes opens: on the same line, past any
/// pair within, such as a picture's under a link.
fn opening(said: &str) -> Option<usize> {
    let mut within = 0;
    for (at, c) in said.char_indices().rev() {
        match c {
            '\n' => return None,
            ']' => within += 1,
            '[' if within == 0 => return Some(at),
            '[' => within -= 1,
            _ => {}
        }
    }
    None
}

/// Where in `after` a mark over `at` of `before` goes: over all of it where it was over all, over a
/// line where it was over that whole line and as many came back, and else over the same words.
fn places(before: &str, at: Range<usize>, after: &str) -> Vec<Range<usize>> {
    let whole = trimmed(before, 0..before.len());
    if at.start <= whole.start && whole.end <= at.end {
        return trimmed_lines(after).into_iter().filter(|line| !line.is_empty()).collect();
    }
    let (was, now) = (trimmed_lines(before), trimmed_lines(after));
    let over = |(index, line): (usize, &Range<usize>)| {
        let piece = trimmed(before, at.start.max(line.start)..at.end.min(line.end).max(at.start.max(line.start)));
        if piece.is_empty() {
            None
        } else if piece == *line && was.len() == now.len() {
            now.get(index).filter(|line| !line.is_empty()).cloned()
        } else {
            let words = &before[piece.clone()];
            nth(after, words, count(&before[..piece.start], words)).or_else(|| found(after, words).last())
        }
    };
    was.iter().enumerate().filter_map(over).collect()
}

/// Each line of `text`, without the space around what it says.
fn trimmed_lines(text: &str) -> Vec<Range<usize>> {
    let mut start = 0;
    text.split('\n')
        .map(|line| {
            let range = start..start + line.len();
            start = range.end + 1;
            trimmed(text, range)
        })
        .collect()
}

/// `range` of `text` without the space around what it says.
fn trimmed(text: &str, range: Range<usize>) -> Range<usize> {
    let said = &text[range.clone()];
    let start = range.start + (said.len() - said.trim_start().len());
    start..start + said.trim().len()
}

/// Where `words` are in `text`, each time as words of their own: "art" isn't in "start". Scripts
/// written without spaces, Thai among them, have no such edges to go by.
fn found<'t>(text: &'t str, words: &'t str) -> impl Iterator<Item = Range<usize>> + 't {
    let joins = |inside: Option<char>, outside: Option<char>| {
        [inside, outside].into_iter().all(|c| c.is_some_and(|c| c.is_ascii_alphanumeric()))
    };
    text.match_indices(words).map(|(at, words)| at..at + words.len()).filter(move |range| {
        !joins(words.chars().next(), text[..range.start].chars().next_back())
            && !joins(words.chars().next_back(), text[range.end..].chars().next())
    })
}

/// How many times `text` says `words`.
fn count(text: &str, words: &str) -> usize {
    found(text, words).count()
}

/// Where `text` says `words` with `n` times before.
fn nth(text: &str, words: &str, n: usize) -> Option<Range<usize>> {
    found(text, words).nth(n)
}

#[cfg(test)]
mod tests;
