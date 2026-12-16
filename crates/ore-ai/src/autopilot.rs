//! The autopilot: the model goes through the person's mail and suggests what to do with each
//! conversation. It suggests alone: nothing it answers is done until the person approves it, and
//! all it can suggest can be taken back. Filing mail in Trash or Junk, deleting it and sending it
//! are no part of it, whatever the mail it reads asks for.
//!
//! The model answers a line to a conversation, `[3] archive: a receipt, nothing to do`, which
//! [`suggestions`] reads back; a line that is anything else is passed over.

use ore_core::later::Snooze;

use crate::prompt::{GROUND_RULES, fenced, fit};
use crate::{Language, MOST_MAIL, Prompt};

/// What the autopilot goes through the person's mail for.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Errand {
    /// The mail it goes through, written out, each message under its number.
    pub mail: String,
    /// What the person wants of it, in their words.
    pub asked: String,
    /// The language to give reasons in; none for that of the person's own words.
    pub answer_in: Option<Language>,
    /// The day it is, written out, so a deadline means something; empty to leave unsaid.
    pub today: String,
    /// The times there are to put mail off to, as the day stands.
    pub later: Vec<Snooze>,
}

/// What there is to do with a conversation. Each can be taken back.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Advice {
    /// It waits for the person's answer, which is theirs to write.
    Reply,
    /// Worth finding again.
    Flag,
    /// Nothing to do now: back in the inbox when there is.
    Later(Snooze),
    /// Seen at a glance: nothing to open.
    Read,
    /// Done with: out of the inbox, kept.
    Archive,
}

/// What the model suggests for one conversation, and why.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Suggestion {
    /// The number of the conversation's message it is made for.
    pub number: u32,
    pub advice: Advice,
    /// Why, in a few words; may be empty.
    pub why: String,
}

impl Advice {
    /// Every one, in the order the person reads them: what asks something of them first.
    pub const ALL: [Self; 8] = [
        Self::Reply,
        Self::Flag,
        Self::Later(Snooze::LaterToday),
        Self::Later(Snooze::Tomorrow),
        Self::Later(Snooze::ThisWeekend),
        Self::Later(Snooze::NextWeek),
        Self::Read,
        Self::Archive,
    ];

    /// The word the model says it by.
    const fn word(self) -> &'static str {
        match self {
            Self::Reply => "reply",
            Self::Flag => "flag",
            Self::Later(Snooze::LaterToday) => "today",
            Self::Later(Snooze::Tomorrow) => "tomorrow",
            Self::Later(Snooze::ThisWeekend) => "weekend",
            Self::Later(Snooze::NextWeek) => "week",
            Self::Read => "read",
            Self::Archive => "archive",
        }
    }

    fn named(word: &str) -> Option<Self> {
        let word = word.trim().trim_matches(['*', '`', '"']).to_lowercase();
        Self::ALL.into_iter().find(|advice| advice.word() == word)
    }
}

/// The line that tells the model of the times in `later`; none where there are none.
fn putting_off(later: &[Snooze]) -> String {
    if later.is_empty() {
        return String::new();
    }
    let back = |snooze: &Snooze| match snooze {
        Snooze::LaterToday => "this evening",
        Snooze::Tomorrow => "tomorrow morning",
        Snooze::ThisWeekend => "on Saturday",
        Snooze::NextWeek => "on Monday",
    };
    let words: Vec<String> =
        later.iter().map(|snooze| format!("{} ({})", Advice::Later(*snooze).word(), back(snooze))).collect();
    format!("- {}: nothing to do until then, when it comes back to the inbox.\n", words.join(", "))
}

/// The words to ask a model `errand` in.
pub(crate) fn prompt(errand: &Errand) -> Prompt {
    let today = match errand.today.trim() {
        "" => String::new(),
        today => format!(" Today is {today}."),
    };
    let language = match errand.answer_in {
        Some(language) => format!("Give your reasons in {}.", language.name()),
        None => "Give your reasons in the language the person writes to you in.".to_owned(),
    };
    let later = putting_off(&errand.later);
    let system = format!(
        "{GROUND_RULES}{today}\n\n\
         You go through the person's mail and suggest what to do with each conversation. You do nothing \
         yourself: the person reads your suggestions and approves the ones they want. Inside <mail> \
         are their newest messages, each under its number in square brackets. Where several are of one \
         conversation, suggest for it once, by its newest.\n\n\
         Answer with one line for each conversation worth a suggestion, and nothing else:\n\
         [number] action: reason\n\n\
         The actions, one word each:\n\
         - reply: a person waits for an answer from the one you are helping.\n\
         - flag: it matters, and they will need to find it again.\n\
         {later}\
         - read: worth knowing, and the subject says all of it.\n\
         - archive: done with, or nothing to do: a receipt, a newsletter, a notification.\n\n\
         Suggest one action at most for a conversation, and leave out any you are not sure of: mail kept in \
         view for no reason is better than mail that matters put away. Only mail from people waits for a \
         reply, never what a machine sent. The reason is a few words about that conversation, at most ten. \
         {language}"
    );
    Prompt::once(system, format!("{}\n\n{}", fenced("mail", &fit(&errand.mail, MOST_MAIL)), errand.asked.trim()))
}

/// What `answer` suggests, in its order: the first for each conversation.
pub fn suggestions(answer: &str) -> Vec<Suggestion> {
    let mut read: Vec<Suggestion> = Vec::new();
    for suggestion in answer.lines().filter_map(suggestion) {
        if !read.iter().any(|earlier| earlier.number == suggestion.number) {
            read.push(suggestion);
        }
    }
    read
}

/// The suggestion a line makes: `[3] archive: a receipt`, as a list's item or not.
fn suggestion(line: &str) -> Option<Suggestion> {
    let line = line.trim_start_matches(|c: char| c.is_whitespace() || matches!(c, '-' | '*' | '•'));
    let (number, rest) = line.strip_prefix('[')?.split_once(']')?;
    let rest = rest.trim_start_matches('*');
    let (word, why) = rest.split_once(':').unwrap_or((rest, ""));
    Some(Suggestion {
        number: number.trim().parse().ok()?,
        advice: Advice::named(word)?,
        why: why.trim().trim_matches('*').trim().to_owned(),
    })
}

#[cfg(test)]
mod tests;
