//! A place in the words of a sentence, read in lower case, and the small steps reading it takes:
//! a word, one of a list of words, the spaces after it, a number in Arabic or Thai digits.

/// A place in `text`, the sentence in lower case (ASCII letters lowered alone, so every place in it
/// is the same place in the words as typed).
#[derive(Clone, Copy, Debug)]
pub(super) struct At<'a> {
    text: &'a str,
    pub(super) i: usize,
    /// Whether the words are in Thai, some of them at least.
    pub(super) is_in_thai: bool,
}

impl<'a> At<'a> {
    /// The start of `text`.
    pub(super) fn new(text: &'a str) -> Self {
        Self { text, i: 0, is_in_thai: text.contains(is_thai) }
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

    /// Past the first of `words` here, when one stands here, else here: words that may be left out.
    pub(super) fn maybe(self, words: &[&str]) -> Self {
        words.iter().find_map(|word| self.word(word)).unwrap_or(self)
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

    /// Past the two digits of minutes here ("09:30", never "1:1"), and their value.
    pub(super) fn minutes(self) -> Option<(Self, u32)> {
        let digits = self.rest().chars().map_while(digit).take(3).count();
        self.number().filter(|_| digits == 2)
    }

    /// Past a date in numbers here, "15/12" or "15/12/2026", and its numbers.
    pub(super) fn slashed(self) -> Option<(Self, u32, u32, Option<u32>)> {
        let (past, first) = self.number().filter(|_| self.starts_word())?;
        let (past, second) = past.word("/")?.number()?;
        let year = past.word("/").and_then(Self::number);
        let (past, year) = year.map_or((past, None), |(past, year)| (past, Some(year)));
        Some((past.whole()?.ends_number()?, first, second, year))
    }

    /// Whether a number starts here: no digit comes just before, nor the point or colon of one
    /// under way.
    pub(super) fn starts_number(self) -> bool {
        let mut before = self.text[..self.i].chars().rev();
        match before.next() {
            Some('.' | ':') => before.next().and_then(digit).is_none(),
            before => before.and_then(digit).is_none(),
        }
    }

    /// Here, when the number just read ends here: no other goes on from it, as in "24/7", "3.5" and
    /// "10:30".
    pub(super) fn ends_number(self) -> Option<Self> {
        let mut after = self.rest().chars();
        let goes_on = matches!(after.next(), Some('.' | ':' | '/' | ',')) && after.next().and_then(digit).is_some();
        (!goes_on).then_some(self)
    }

    /// Whether a word starts here: no letter or digit of one comes just before. Thai runs its words
    /// together, so any may start after a Thai letter.
    pub(super) fn starts_word(self) -> bool {
        self.starts_number() && self.text[..self.i].chars().next_back().is_none_or(|c| !is_of_a_word(c))
    }

    /// Whether a word ends here: no letter or digit of it comes just after, nor what makes it
    /// someone's ("Friday’s").
    pub(super) fn ends_word(self) -> bool {
        let ends = |rest: &str| rest.chars().next().is_none_or(|c| !is_of_a_word(c));
        let possessive = self.rest().strip_prefix(['\'', '’']).and_then(|rest| rest.strip_prefix('s'));
        ends(self.rest()) && !possessive.is_some_and(ends)
    }

    /// Here, when a word ends here.
    pub(super) fn whole(self) -> Option<Self> {
        self.ends_word().then_some(self)
    }

    /// Whether a run of Thai starts here: no Thai letter comes just before.
    pub(super) fn starts_thai(self) -> bool {
        self.text[..self.i].chars().next_back().is_none_or(|c| !is_thai(c))
    }

    /// Whether a run of Thai ends here: no Thai letter comes just after.
    pub(super) fn ends_thai(self) -> bool {
        self.rest().chars().next().is_none_or(|c| !is_thai(c))
    }

    /// The letter here.
    pub(super) fn letter(self) -> Option<char> {
        self.rest().chars().next()
    }

    /// The next place, one letter on.
    pub(super) fn next(self) -> Self {
        self.past(self.letter().map_or(0, char::len_utf8))
    }

    /// Past the web or mail address that starts here, however much of it looks like a time.
    pub(super) fn address(self) -> Option<Self> {
        if !self.text[..self.i].chars().next_back().is_none_or(char::is_whitespace) {
            return None;
        }
        let rest = self.rest();
        let word = &rest[..rest.find(char::is_whitespace).unwrap_or(rest.len())];
        let mail = || {
            let (name, host) = word.split_once('@')?;
            Some(!name.is_empty() && host.starts_with(|c: char| c.is_alphabetic()) && host.contains('.'))
        };
        let is_address = word.contains("://") || word.starts_with("www.") || mail().unwrap_or(false);
        is_address.then(|| self.past(word.len()))
    }

    /// The place `i` further on in the words, one read from here.
    pub(super) fn on_to(self, i: usize) -> Self {
        Self { i, ..self }
    }

    fn past(self, bytes: usize) -> Self {
        Self { i: self.i + bytes, ..self }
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

/// Whether `c` is a letter or digit of a word written apart from others by spaces, as Thai's
/// aren't.
fn is_of_a_word(c: char) -> bool {
    c.is_alphanumeric() && !is_thai(c)
}

/// Whether `c` is a letter or mark of Thai, its digits aside.
fn is_thai(c: char) -> bool {
    matches!(c, '\u{0E01}'..='\u{0E4E}')
}
