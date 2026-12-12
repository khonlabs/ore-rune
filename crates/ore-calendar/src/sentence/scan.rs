//! A place in the words of a sentence, read in lower case, and the small steps reading it takes:
//! a word, one of a list of words, the spaces after it, a number in Arabic or Thai digits.

/// A place in `text`, the sentence in lower case (ASCII letters lowered alone, so every place in it
/// is the same place in the words as typed).
#[derive(Clone, Copy, Debug)]
pub(super) struct At<'a> {
    text: &'a str,
    pub(super) i: usize,
}

impl<'a> At<'a> {
    pub(super) fn new(text: &'a str, i: usize) -> Self {
        Self { text, i }
    }

    /// What is left of the words from here.
    pub(super) fn rest(self) -> &'a str {
        &self.text[self.i..]
    }

    /// Past `word`, when the words go on with it here.
    pub(super) fn word(self, word: &str) -> Option<Self> {
        self.rest().starts_with(word).then(|| self.past(word.len()))
    }

    /// Past the first of `words` the words go on with here, and what it stands for. A word that
    /// begins another comes after it in `words`.
    pub(super) fn one_of<T: Copy>(self, words: &[(&str, T)]) -> Option<(Self, T)> {
        words.iter().find_map(|&(word, value)| Some((self.word(word)?, value)))
    }

    /// Past the spaces here, if any.
    pub(super) fn spaced(self) -> Self {
        let rest = self.rest();
        self.past(rest.len() - rest.trim_start().len())
    }

    /// Past one space or more: none here, none.
    pub(super) fn space(self) -> Option<Self> {
        let past = self.spaced();
        (past.i > self.i).then_some(past)
    }

    /// Past `word` when it stands here, else here: a word that may be left out.
    pub(super) fn maybe(self, word: &str) -> Self {
        self.word(word).unwrap_or(self)
    }

    /// Past a number of one to four digits here, Arabic or Thai, and its value.
    pub(super) fn number(self) -> Option<(Self, u32)> {
        let mut value = 0;
        let mut length = 0;
        for (count, c) in self.rest().chars().enumerate() {
            let Some(digit) = digit(c) else { break };
            if count == 4 {
                return None;
            }
            value = value * 10 + digit;
            length += c.len_utf8();
        }
        (length > 0).then(|| (self.past(length), value))
    }

    /// Whether a word starts here: nothing of a Latin word or number comes just before.
    pub(super) fn starts_word(self) -> bool {
        self.text[..self.i].chars().next_back().is_none_or(|c| !c.is_ascii_alphanumeric())
    }

    /// Whether a word ends here: nothing of a Latin word or number comes just after.
    pub(super) fn ends_word(self) -> bool {
        self.rest().chars().next().is_none_or(|c| !c.is_ascii_alphanumeric())
    }

    /// Here, when a word ends here.
    pub(super) fn whole(self) -> Option<Self> {
        self.ends_word().then_some(self)
    }

    /// Whether the words have ended.
    pub(super) fn is_end(self) -> bool {
        self.i == self.text.len()
    }

    /// The next place, one letter on.
    pub(super) fn next(self) -> Self {
        self.past(self.rest().chars().next().map_or(0, char::len_utf8))
    }

    fn past(self, bytes: usize) -> Self {
        Self { text: self.text, i: self.i + bytes }
    }
}

/// What digit `c` is, Arabic or Thai.
fn digit(c: char) -> Option<u32> {
    match c {
        '0'..='9' => c.to_digit(10),
        '๐'..='๙' => Some(c as u32 - '๐' as u32),
        _ => None,
    }
}
