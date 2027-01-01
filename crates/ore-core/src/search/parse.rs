use jiff::civil::Date;

use super::{DateBound, Field, Location, SearchQuery, Term, Unit};
use crate::{Categories, Category, MailboxRole};

/// The first year read as the Buddhist Era's (2400 BE is 1857 CE), and how far ahead it counts:
/// `2569/10/01` is the first of October 2026. No mail is dated that far in the Gregorian future.
const FIRST_BUDDHIST_ERA_YEAR: i16 = 2400;
const BUDDHIST_ERA_OFFSET: i16 = 543;

pub(super) fn parse(input: &str) -> SearchQuery {
    read(tokenize(input))
}

/// Each word, phrase and operator of `input` read on its own, `OR` and an operator still missing its
/// value left out.
pub(super) fn parse_each(input: &str) -> Vec<SearchQuery> {
    let tokens = tokenize(input).into_iter().filter(|token| !token.is_or());
    tokens.map(|token| read([token])).filter(|query| !query.is_empty()).collect()
}

fn read(tokens: impl IntoIterator<Item = Token>) -> SearchQuery {
    let mut query = SearchQuery::default();
    let mut pending_or = false;
    // Whether the token before was a category, which `OR` may put another beside.
    let mut after_category = false;
    for token in tokens {
        if token.is_or() {
            pending_or = after_category || !query.clauses.is_empty();
            continue;
        }
        if let Some(named) = category(&token) {
            let named = if token.negated { named.others() } else { named };
            query.categories = Some(match query.categories {
                Some(wanted) if pending_or && after_category => wanted.or(named),
                Some(wanted) => wanted.and(named),
                None => named,
            });
            after_category = true;
            pending_or = false;
            continue;
        }
        after_category = false;
        let Some(term) = apply(&mut query, &token) else {
            pending_or = false;
            continue;
        };
        // `a OR b` puts b in a's group; an excluded term never joins one, nor does a term follow
        // one into it.
        let joins =
            pending_or && !term.negated && query.clauses.last().and_then(|c| c.last()).is_some_and(|t| !t.negated);
        match query.clauses.last_mut() {
            Some(group) if joins => group.push(term),
            _ => query.clauses.push(vec![term]),
        }
        pending_or = false;
    }
    query
}

/// Applies an operator token to the query's filters, or returns the term it stands for. `None`
/// for a filter, and for an operator still missing its value (`from:` while it is being typed).
fn apply(query: &mut SearchQuery, token: &Token) -> Option<Term> {
    let word = |text: &str| Term { field: Field::Any, value: text.to_owned(), phrase: false, negated: token.negated };
    let Some(colon) = token.text.find(':').filter(|_| !token.quoted) else {
        return (!token.text.is_empty()).then(|| Term {
            field: Field::Any,
            value: token.text.clone(),
            phrase: token.quoted,
            negated: token.negated,
        });
    };
    let key = token.text[..colon].to_lowercase();
    let raw = &token.text[colon + 1..];
    let value = token.quoted_value.as_deref().unwrap_or(raw);
    let phrase = token.quoted_value.is_some();

    if let Some(field) = field(&key) {
        return (!value.is_empty()).then(|| Term { field, value: value.to_owned(), phrase, negated: token.negated });
    }
    let positive = !token.negated;
    match key.as_str() {
        "has" if value.eq_ignore_ascii_case("attachment") => query.attachment = Some(positive),
        "is" => match value.to_lowercase().as_str() {
            "unread" => query.unread = Some(positive),
            "read" => query.unread = Some(!positive),
            "flagged" | "starred" => query.flagged = Some(positive),
            "unflagged" | "unstarred" => query.flagged = Some(!positive),
            "important" => query.important = Some(positive),
            "muted" => query.muted = Some(positive),
            "" => {}
            _ => return Some(word(&token.text)),
        },
        "in" | "label" | "category" if value.is_empty() => {}
        // Gmail reads the two alike: a place of its own (`label:inbox`), else a label's name (`in:receipts`).
        "in" | "label" => {
            let place = location(value).unwrap_or_else(|| Location::Label(value.to_owned()));
            if positive { query.location = Some(place) } else { query.outside.push(place) }
        }
        "after" | "since" => query.after = Some(day(value)?),
        "before" => query.before = Some(day(value)?),
        "newer_than" | "newer" => query.after = Some(span(value)?),
        "older_than" | "older" => query.before = Some(span(value)?),
        // Left out, more than n bytes is at most n: fewer than n + 1.
        "larger" | "size" if positive => query.larger = Some(bytes(value)?),
        "larger" | "size" => query.smaller = Some(bytes(value)?.saturating_add(1)),
        "smaller" if positive => query.smaller = Some(bytes(value)?),
        // At least n bytes; at least none is no bound at all.
        "smaller" => query.larger = bytes(value)?.checked_sub(1),
        // Not an operator search knows (`re:`, a time like 10:30): the words themselves.
        _ => return Some(word(&token.text)),
    }
    None
}

/// The category `category:` names, `None` for any other token and for a name that is no category.
fn category(token: &Token) -> Option<Categories> {
    let (key, name) = token.text.split_once(':').filter(|_| !token.quoted)?;
    let named = Category::named(&name.to_lowercase()).filter(|_| key.eq_ignore_ascii_case("category"))?;
    Some(Categories::only(named))
}

/// The field `key` names, as typed before a colon.
fn field(key: &str) -> Option<Field> {
    Field::NAMED.into_iter().find(|field| field.operator().strip_suffix(':') == Some(key))
}

impl Field {
    /// Those a search names.
    const NAMED: [Self; 7] = [Self::From, Self::To, Self::Cc, Self::Bcc, Self::Subject, Self::Filename, Self::List];

    /// What names it before a value, as a person types it and as Gmail reads it: nothing for anywhere.
    pub fn operator(self) -> &'static str {
        match self {
            Self::Any => "",
            Self::From => "from:",
            Self::To => "to:",
            Self::Cc => "cc:",
            Self::Bcc => "bcc:",
            Self::Subject => "subject:",
            Self::Filename => "filename:",
            Self::List => "list:",
        }
    }
}

fn location(value: &str) -> Option<Location> {
    let role = match value.to_lowercase().as_str() {
        "inbox" => MailboxRole::Inbox,
        "sent" => MailboxRole::Sent,
        "drafts" | "draft" => MailboxRole::Drafts,
        "archive" => MailboxRole::Archive,
        "trash" | "bin" => MailboxRole::Trash,
        "spam" | "junk" => MailboxRole::Junk,
        "important" => MailboxRole::Important,
        "snoozed" => return Some(Location::Snoozed),
        "anywhere" | "all" => return Some(Location::Anywhere),
        _ => return None,
    };
    Some(Location::Role(role))
}

/// `2026/01/31` or `2026-1-31`; a year from 2400 is the Buddhist Era's.
fn day(value: &str) -> Option<DateBound> {
    let parts: Vec<&str> = value.split(['/', '-']).collect();
    let [year, month, day] = parts.as_slice() else { return None };
    let (year, month, day): (i16, i8, i8) = (year.parse().ok()?, month.parse().ok()?, day.parse().ok()?);
    if !(1..=9999).contains(&year) {
        return None;
    }
    let year = if year >= FIRST_BUDDHIST_ERA_YEAR { year - BUDDHIST_ERA_OFFSET } else { year };
    Date::new(year, month, day).ok().map(DateBound::Day)
}

/// `5M`, `200K`, `1G` (`5MB` too) or bytes: a K is 1,024 bytes, and an M 1,024 K.
fn bytes(value: &str) -> Option<u64> {
    let lower = value.to_ascii_lowercase();
    let number = lower.strip_suffix('b').filter(|n| n.ends_with(['k', 'm', 'g'])).unwrap_or(&lower);
    let (digits, scale) = match number.chars().last()? {
        'k' => (&number[..number.len() - 1], 1 << 10),
        'm' => (&number[..number.len() - 1], 1 << 20),
        'g' => (&number[..number.len() - 1], 1 << 30),
        _ => (number, 1),
    };
    digits.parse::<u64>().ok()?.checked_mul(scale)
}

/// `3d`, `2m`, `1y`.
fn span(value: &str) -> Option<DateBound> {
    let unit = match value.chars().last()?.to_ascii_lowercase() {
        'd' => Unit::Day,
        'm' => Unit::Month,
        'y' => Unit::Year,
        _ => return None,
    };
    let count: i32 = value[..value.len() - 1].parse().ok()?;
    (count >= 0).then_some(DateBound::Ago(count, unit))
}

#[derive(Debug, Default)]
struct Token {
    /// As typed, without a leading `-`; a quoted phrase without its quotes.
    text: String,
    negated: bool,
    /// The whole token was a `"quoted phrase"`.
    quoted: bool,
    /// The quoted value of `field:"two words"`.
    quoted_value: Option<String>,
}

impl Token {
    fn is_or(&self) -> bool {
        self.text == "OR" && !self.quoted && !self.negated
    }
}

/// Splits on whitespace outside quotes. `-` before a token excludes it; `"…"` keeps a phrase
/// together, alone or as an operator's value. An unclosed quote runs to the end, as while typing.
fn tokenize(input: &str) -> Vec<Token> {
    #[derive(Default)]
    struct Partial {
        current: String,
        quoted: Option<String>,
        negated: bool,
        started_quoted: bool,
    }

    fn finish(partial: &mut Partial, tokens: &mut Vec<Token>) {
        let p = std::mem::take(partial);
        if p.started_quoted {
            let phrase = p.quoted.unwrap_or_default().trim().to_owned();
            if !phrase.is_empty() {
                tokens.push(Token { text: phrase, negated: p.negated, quoted: true, quoted_value: None });
            }
        } else if !p.current.is_empty() || p.quoted.is_some() {
            let quoted_value = p.quoted.map(|q| q.trim().to_owned());
            tokens.push(Token { text: p.current, negated: p.negated, quoted: false, quoted_value });
        }
    }

    let mut tokens = Vec::new();
    let mut p = Partial::default();
    let mut in_quotes = false;
    for c in input.chars() {
        if c == '"' {
            if in_quotes {
                in_quotes = false;
            } else {
                in_quotes = true;
                if p.current.is_empty() && p.quoted.is_none() {
                    p.started_quoted = true;
                }
                p.quoted.get_or_insert_with(String::new);
            }
        } else if in_quotes {
            if let Some(q) = p.quoted.as_mut() {
                q.push(c);
            }
        } else if c.is_whitespace() {
            finish(&mut p, &mut tokens);
        } else if c == '-' && p.current.is_empty() && p.quoted.is_none() && !p.negated {
            p.negated = true;
        } else {
            p.current.push(c);
        }
    }
    finish(&mut p, &mut tokens);
    tokens
}
