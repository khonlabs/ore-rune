//! What the assistant reads to answer the person: the conversation they have open, and what
//! they add to it from the rest of their mail, a file that came with it among that ([`Source`]).
//!
//! Sources are looked up in the store when the person asks ([`read`]): each of mail gives its
//! messages, the newest of them where there are too many, and each message a number it keeps for
//! the whole chat ([`Numbers`]), which the model cites it by; each file gives itself, where a
//! model can be given it ([`crate::files`]). Once what those messages say is in hand, they are
//! written out for the model ([`brief`]), within what a model reads at once.

use ore_core::search::BodyHits;
use ore_core::{Address, MailStore, Message, MessageId, Scope, SearchQuery, ServerHits, TimeZone, Timestamp};

use crate::files::{self, GivenFile};
use crate::prompt::{fit, single_line};

/// The most messages one source gives: the newest of the mail with someone, or of what a search
/// finds.
pub const MOST_OF_A_SOURCE: usize = 30;

/// The most messages a conversation gives: the newest of a very long one.
pub const MOST_OF_A_CONVERSATION: usize = 60;

/// The most characters of one message a model reads: a long message's worth. A longer one keeps
/// its start and its end.
const MOST_OF_ONE: usize = 8_000;

/// The most characters of mail a model reads for one question, all sources together.
pub const MOST_MAIL: usize = 96_000;

/// What the person has the assistant read: mail, or a file that came with it.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Source {
    /// A whole conversation, by one of its messages.
    Conversation(MessageId),
    /// Messages picked together, under what the person knows them by: those chosen in the list,
    /// or what the list's search found.
    Messages { title: String, messages: Vec<MessageId> },
    /// The mail to and from someone.
    Person(Address),
    /// What a search of senders, recipients, subjects and previews finds, as the search field
    /// reads it.
    Search(String),
    /// A file that came with `message`: the part of it the file is.
    File { message: MessageId, part: String },
}

/// The mail a source gives when it is looked up.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Found {
    /// The messages it gives, oldest first.
    pub messages: Vec<MessageId>,
    /// How many it has in all: more than it gives when the newest alone are read.
    pub of: usize,
}

/// The numbers a chat's messages are cited by. A message keeps the number it first got, so an
/// answer's citations stay true as mail is added to the chat and taken out of it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Numbers(Vec<MessageId>);

/// What the model reads for one question: each source's messages, numbered, and the files.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Reading {
    /// The messages of each source of mail, in the sources' order.
    pub groups: Vec<Group>,
    /// The files the sources that are files give, in their order: those a model can be given.
    pub files: Vec<GivenFile>,
}

/// One source's messages, as the model reads them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Group {
    /// What the source is, as its chip says.
    pub title: String,
    /// Its messages and their numbers, oldest first; none that an earlier group gave already.
    pub messages: Vec<(u32, MessageId)>,
    /// How many the source gives, those an earlier group gave already among them: fewer than
    /// it has when the newest alone are read.
    pub given: usize,
    /// How many the source has in all.
    pub of: usize,
}

/// Mail written out for a model.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Brief {
    pub text: String,
    /// How many messages were left out, the oldest of their sources, to stay within what a model
    /// reads at once.
    pub left_out: usize,
}

impl Source {
    /// The newest conversations `scope` shows, each by its newest message there, as many as a
    /// source gives; none where it shows none.
    pub fn newest(store: &MailStore, scope: Scope) -> Option<Self> {
        let rows = store.gather(&store.messages_in(scope));
        let mut messages: Vec<MessageId> = rows.iter().copied().take(MOST_OF_A_SOURCE).collect();
        // Oldest first, as a source gives them.
        messages.reverse();
        (!messages.is_empty()).then(|| Self::Messages { title: format!("Newest in {}", store.title(scope)), messages })
    }

    /// What the source is, as its chip says.
    pub fn title(&self, store: &MailStore) -> String {
        match self {
            Self::Conversation(message) => {
                store.message(*message).map_or("Conversation", Message::display_subject).to_owned()
            }
            Self::Messages { title, .. } => title.clone(),
            Self::Person(person) => format!("Mail with {}", person.display_name()),
            Self::Search(query) => format!("“{}”", query.trim()),
            Self::File { .. } => self.file(store).map_or_else(|| "File".to_owned(), |file| file.name),
        }
    }

    /// The file it is, as `store` lists it; none for mail, for a file whose message is gone, and
    /// for one no model can be given.
    pub fn file(&self, store: &MailStore) -> Option<GivenFile> {
        let Self::File { message, part } = self else { return None };
        let attachment = store.message(*message)?.files().find(|file| file.part == *part)?;
        GivenFile::of(*message, attachment)
    }

    /// The messages the source gives at `now` in `tz`, the newest where it has more than a model
    /// is given, and how many it has. Mail in Trash and Junk, and drafts, are no part of the mail
    /// with someone or of what a search finds. A file gives none.
    pub fn found(&self, store: &MailStore, now: Timestamp, tz: &TimeZone) -> Found {
        let (mut messages, most) = match self {
            Self::File { .. } => return Found::default(),
            Self::Conversation(message) => (store.conversation(*message), MOST_OF_A_CONVERSATION),
            Self::Messages { messages, .. } => {
                (messages.iter().copied().filter(|&id| store.message(id).is_some()).collect(), MOST_OF_A_SOURCE)
            }
            Self::Person(person) => {
                let with = |message: &Message| {
                    message.from.is(&person.email)
                        || message.to.iter().chain(&message.cc).any(|address| address.is(&person.email))
                };
                (kept(store, |message| with(message)), MOST_OF_A_SOURCE)
            }
            Self::Search(query) => {
                let query = SearchQuery::parse(query);
                if query.is_empty() {
                    return Found::default();
                }
                let hits = store.search(&query, Scope::AllMail, now, tz, &BodyHits::default(), ServerHits::default());
                (hits.into_iter().filter(|&id| !store.is_draft(id)).collect(), MOST_OF_A_SOURCE)
            }
        };
        messages.sort_by_key(|&id| store.message(id).map(|message| (message.received, message.id)));
        messages.dedup();
        let of = messages.len();
        let messages = messages.split_off(of.saturating_sub(most));
        Found { messages, of }
    }

    /// Whether this and `other` give the same mail: one conversation by two of its messages, one
    /// person by two spellings of their address.
    pub fn is_same(&self, other: &Self, store: &MailStore) -> bool {
        let thread = |message: &MessageId| store.message(*message).map(|message| message.thread);
        match (self, other) {
            (Self::Conversation(a), Self::Conversation(b)) => a == b || (thread(a).is_some() && thread(a) == thread(b)),
            (Self::Messages { messages: a, .. }, Self::Messages { messages: b, .. }) => a == b,
            (Self::Person(a), Self::Person(b)) => a.is(&b.email),
            (Self::Search(a), Self::Search(b)) => a.trim().eq_ignore_ascii_case(b.trim()),
            (Self::File { message: a, part: of_a }, Self::File { message: b, part: of_b }) => a == b && of_a == of_b,
            _ => false,
        }
    }
}

/// The messages outside Trash, Junk and Drafts that `wanted` picks.
fn kept(store: &MailStore, wanted: impl Fn(&Message) -> bool) -> Vec<MessageId> {
    store
        .messages_in(Scope::AllMail)
        .iter()
        .copied()
        .filter(|&id| store.message(id).is_some_and(&wanted) && !store.is_draft(id))
        .collect()
}

impl Numbers {
    /// The number `message` is cited by: the one it has, or the next.
    pub fn of(&mut self, message: MessageId) -> u32 {
        let at = self.0.iter().position(|&numbered| numbered == message).unwrap_or_else(|| {
            self.0.push(message);
            self.0.len() - 1
        });
        u32::try_from(at + 1).unwrap_or(u32::MAX)
    }

    /// The message cited as `number`.
    pub fn message(&self, number: u32) -> Option<MessageId> {
        self.0.get(usize::try_from(number).ok()?.checked_sub(1)?).copied()
    }

    /// The messages numbered so far, by their numbers: the first is 1.
    pub fn messages(&self) -> &[MessageId] {
        &self.0
    }
}

impl FromIterator<MessageId> for Numbers {
    /// Numbers kept from an earlier run: each message by its place, the first 1.
    fn from_iter<I: IntoIterator<Item = MessageId>>(messages: I) -> Self {
        Self(messages.into_iter().collect())
    }
}

/// What the model reads for `sources`, in their order, at `now` in `tz`: each source's messages,
/// numbered by `numbers`, and the files among them. A message two sources give is read once,
/// with the first.
pub fn read(store: &MailStore, sources: &[Source], numbers: &mut Numbers, now: Timestamp, tz: &TimeZone) -> Reading {
    let mut seen: Vec<MessageId> = Vec::new();
    let groups = sources
        .iter()
        .filter(|source| !matches!(source, Source::File { .. }))
        .map(|source| {
            let Found { messages, of } = source.found(store, now, tz);
            let given = messages.len();
            let messages: Vec<(u32, MessageId)> = messages
                .into_iter()
                .filter(|message| !seen.contains(message))
                .map(|message| (numbers.of(message), message))
                .collect();
            seen.extend(messages.iter().map(|&(_, message)| message));
            Group { title: source.title(store), messages, given, of }
        })
        .collect();
    Reading { groups, files: files::given(store, sources) }
}

impl Reading {
    /// Every message read, in the order the model reads them.
    pub fn messages(&self) -> impl Iterator<Item = MessageId> + '_ {
        self.groups.iter().flat_map(|group| group.messages.iter().map(|&(_, message)| message))
    }

    /// Whether there is nothing to read: no message, and no file.
    pub fn is_empty(&self) -> bool {
        self.groups.iter().all(|group| group.messages.is_empty()) && self.files.is_empty()
    }
}

/// `reading` written out for a model: each source under its title, each of its messages under
/// its number, who it is from and to, when it came (`when`) and its subject, saying what it says
/// (`said`, Markdown) and naming the files it came with. The person's own messages say so.
///
/// Within [`MOST_MAIL`] characters, shared out among the sources in their order, what one leaves
/// passing to the next: a long message keeps its start and its end, and a source that holds more
/// than its share gives its newest, the older ones left out and counted. A source whose mail an
/// earlier one gave in part says how much of it is above.
pub fn brief(
    store: &MailStore,
    reading: &Reading,
    when: impl Fn(Timestamp) -> String,
    said: impl Fn(&Message) -> String,
) -> Brief {
    let mut room = MOST_MAIL;
    let mut left_out = 0;
    let mut parts: Vec<String> = Vec::new();
    let mut waiting = reading.groups.iter().filter(|group| !group.messages.is_empty()).count();
    for group in reading.groups.iter().filter(|group| !group.messages.is_empty()) {
        let mut share = room / waiting;
        waiting -= 1;
        // The newest first, while the share lasts; written out oldest first. A source's newest
        // message always goes, however long.
        let mut written: Vec<String> = Vec::new();
        let mut full = false;
        for &(number, id) in group.messages.iter().rev() {
            let Some(message) = store.message(id) else { continue };
            let entry = entry(store, number, message, &when(message.received), &said(message));
            let length = entry.chars().count();
            full |= length > share && !written.is_empty();
            if full {
                left_out += 1;
                continue;
            }
            share = share.saturating_sub(length);
            room = room.saturating_sub(length);
            written.push(entry);
        }
        written.reverse();
        let count = written.len();
        // What an earlier source gave of this one's mail is written under that one.
        let above = group.given - group.messages.len();
        let here = if above == 0 { counted(count) } else { format!("{} here, {above} above", counted(count)) };
        let title = single_line(&group.title);
        parts.push(match (count + above == group.of, above) {
            (true, _) => format!("## {title} ({here})"),
            (false, 0) => format!("## {title} (the newest {count} of {} messages)", group.of),
            (false, _) => format!("## {title} (the newest {} of {} messages: {here})", count + above, group.of),
        });
        parts.extend(written);
    }
    Brief { text: parts.join("\n\n"), left_out }
}

/// One message as the model reads it.
fn entry(store: &MailStore, number: u32, message: &Message, when: &str, said: &str) -> String {
    let own = store.account(message.account).is_some_and(|account| account.owns(&message.from.email));
    let from = if own { format!("{} (the person you are helping)", message.from) } else { message.from.to_string() };
    let mut lines = vec![format!("[{number}] From: {}", single_line(&from))];
    let to: Vec<String> = message.to.iter().chain(&message.cc).map(ToString::to_string).collect();
    if !to.is_empty() {
        lines.push(format!("To: {}", single_line(&to.join(", "))));
    }
    lines.push(format!("Date: {when}"));
    lines.push(format!("Subject: {}", single_line(message.display_subject())));
    let files: Vec<&str> = message.files().map(|file| file.name.as_str()).filter(|name| !name.is_empty()).collect();
    if !files.is_empty() {
        lines.push(format!("Attached: {}", single_line(&files.join(", "))));
    }
    let said = said.trim();
    if !said.is_empty() {
        lines.push(String::new());
        lines.push(fit(said, MOST_OF_ONE));
    }
    lines.join("\n")
}

/// "1 message", "3 messages".
fn counted(count: usize) -> String {
    if count == 1 { "1 message".to_owned() } else { format!("{count} messages") }
}

#[cfg(test)]
mod tests;
