/// A person or mailbox as a header names them: `Ploy Srisuk <ploy@example.com>`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct Address {
    /// The display name, empty when the sender gave none.
    pub name: String,
    pub email: String,
}

impl Address {
    pub fn new(name: impl Into<String>, email: impl Into<String>) -> Self {
        Self { name: name.into(), email: email.into() }
    }

    /// An address without a display name.
    pub fn email(email: impl Into<String>) -> Self {
        Self { name: String::new(), email: email.into() }
    }

    /// The name people recognise: the display name, or the address when there is none.
    pub fn display_name(&self) -> &str {
        let name = self.name.trim();
        if name.is_empty() { &self.email } else { name }
    }

    /// Whether this is `email`, whatever its case and surrounding space.
    pub fn is(&self, email: &str) -> bool {
        same_email(&self.email, email)
    }

    /// Up to two letters that stand for them where their name doesn't fit, as on an avatar: the
    /// first letters of their name's first and last words ("Ploy Srisuk": "PS"), or, without a
    /// name, of the address's words before the `@` ("mika.lindqvist@…": "ML", "billing@…":
    /// "B"). Capitals where the script has them; empty when there is nothing to take one from.
    pub fn initials(&self) -> String {
        let named = initials(self.name.split_whitespace());
        if !named.is_empty() {
            return named;
        }
        let local = self.email.rsplit_once('@').map_or(self.email.as_str(), |(local, _)| local);
        // What follows a `+` tags the address, and is no part of whose it is.
        let local = local.split('+').next().unwrap_or_default();
        initials(local.split(['.', '_', '-']))
    }
}

/// The first letters of the first and last of `words` that have one.
fn initials<'a>(words: impl Iterator<Item = &'a str>) -> String {
    let mut letters = words.filter_map(first_letter);
    let first = letters.next();
    let last = letters.last();
    first.into_iter().chain(last).flat_map(char::to_uppercase).collect()
}

/// The letter a word starts with to a reader: past quotes, brackets and emoji, and past the
/// vowels Thai and Lao write before the consonant they follow ("เมษา" starts with "ม").
fn first_letter(word: &str) -> Option<char> {
    const LEADING_VOWELS: [std::ops::RangeInclusive<char>; 2] = ['\u{0E40}'..='\u{0E44}', '\u{0EC0}'..='\u{0EC4}'];
    word.chars().find(|c| c.is_alphanumeric() && !LEADING_VOWELS.iter().any(|vowels| vowels.contains(c)))
}

/// Whether two addresses name the same mailbox. Domains are case-insensitive, and in practice so is
/// every local part a person types, so the whole address is compared without case.
pub fn same_email(a: &str, b: &str) -> bool {
    a.trim().eq_ignore_ascii_case(b.trim())
}

/// Whether `email` can go verbatim into an SMTP forward- or reverse-path (`<email>`) and a header:
/// a local part, one last `@` and a domain, at most 254 bytes, and none of what would end the
/// command or the brackets early — whitespace, controls, `<` or `>` (the rest of the line would
/// turn into ESMTP parameters such as `NOTIFY=`). Not a full RFC 5322 grammar: anything else odd is
/// left for the server to refuse visibly.
pub fn is_envelope_path(email: &str) -> bool {
    let Some(at) = email.rfind('@') else { return false };
    email.len() <= 254
        && at > 0
        && at + 1 < email.len()
        && !email.chars().any(|c| c.is_whitespace() || c.is_control() || c == '<' || c == '>')
}

#[cfg(test)]
mod tests;
