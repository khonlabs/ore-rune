//! What home's field offers as the person types: to ask the assistant, to search the mail, the
//! mailboxes the words name and the conversations they find. The arrows move through them and
//! Return takes the one highlighted, the first to begin with: asking, where the assistant is
//! ready or something was added to ask about, else searching.

use ore_ai::Offer;
use ore_core::{MailStore, MessageId, Scope, SearchQuery};
use ore_ui::format;
use rune::{Key, KeyEvent};

use crate::{HomeHost, Open};

/// The most conversations the field offers, and the most mailboxes.
const CONVERSATIONS: usize = 4;
const MAILBOXES: usize = 2;

/// Something the field offers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Suggestion {
    /// Asks the assistant what is typed.
    Ask,
    /// Searches the mail for what is typed.
    Search,
    Mailbox(Scope),
    Conversation(MessageId),
}

/// Where the field stands.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) enum Asking {
    /// Nothing is typed.
    #[default]
    Idle,
    /// What is typed could mean each of `offered`, never none; Return takes the one at `active`.
    Offering { offered: Vec<Suggestion>, active: usize },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Event {
    /// What is typed now could mean these: none while nothing is.
    Typed(Vec<Suggestion>),
    /// The person moves the highlight on, or back; past either end, round to the other.
    Move { forward: bool },
    /// The pointer is over the suggestion at this place.
    Highlight(usize),
    /// The person chose the suggestion at this place, or the one highlighted.
    Choose(Option<usize>),
}

/// Moves `asking` on by `event`. The suggestion to take, once the person chose one.
pub(crate) fn step(asking: &mut Asking, event: Event) -> Option<Suggestion> {
    match (&mut *asking, event) {
        (_, Event::Typed(offered)) if offered.is_empty() => *asking = Asking::Idle,
        (_, Event::Typed(offered)) => *asking = Asking::Offering { offered, active: 0 },
        (Asking::Offering { offered, active }, Event::Move { forward }) => {
            let count = offered.len();
            *active = if forward { (*active + 1) % count } else { (*active + count - 1) % count };
        }
        (Asking::Offering { offered, active }, Event::Highlight(at)) if at < offered.len() => *active = at,
        (Asking::Offering { offered, active }, Event::Choose(chosen)) => {
            return offered.get(chosen.unwrap_or(*active)).copied();
        }
        (Asking::Offering { .. }, Event::Highlight(_))
        | (Asking::Idle, Event::Move { .. } | Event::Highlight(_) | Event::Choose(_)) => {}
    }
    None
}

impl Asking {
    pub(crate) fn is_idle(&self) -> bool {
        matches!(self, Self::Idle)
    }

    /// The messages of the conversations offered.
    pub(crate) fn messages(&self) -> impl Iterator<Item = MessageId> + '_ {
        let offered = match self {
            Self::Idle => &[][..],
            Self::Offering { offered, .. } => offered,
        };
        offered.iter().filter_map(|suggestion| match suggestion {
            Suggestion::Conversation(message) => Some(*message),
            Suggestion::Ask | Suggestion::Search | Suggestion::Mailbox(_) => None,
        })
    }
}

/// What `typed` could mean, the likeliest first; none for nothing typed.
fn suggestions<H: HomeHost>(host: &H, typed: &str) -> Vec<Suggestion> {
    let typed = typed.trim();
    if typed.is_empty() {
        return Vec::new();
    }
    let store = host.store();
    let asks_first = host.offer() == Offer::Ready || !host.home().attached.is_empty();
    let mut offered = match (host.offer(), asks_first) {
        (Offer::Off, _) => vec![Suggestion::Search],
        (Offer::Ready | Offer::Unready, true) => vec![Suggestion::Ask, Suggestion::Search],
        (Offer::Ready | Offer::Unready, false) => vec![Suggestion::Search, Suggestion::Ask],
    };
    offered.extend(mailboxes(store, typed).into_iter().map(Suggestion::Mailbox));
    offered.extend(conversations(store, typed).into_iter().map(Suggestion::Conversation));
    offered
}

/// The views across accounts and the mailboxes `typed` starts the name of, or a word in it.
fn mailboxes(store: &MailStore, typed: &str) -> Vec<Scope> {
    let typed = typed.to_lowercase();
    let named = |scope: &Scope| {
        let title = store.title(*scope).to_lowercase();
        title.starts_with(&typed) || title.split_whitespace().any(|word| word.starts_with(&typed))
    };
    let views = [Scope::AllInboxes, Scope::Flagged, Scope::Snoozed, Scope::AllSent, Scope::AllMail];
    let mailboxes = store.accounts().iter().flat_map(|account| store.mailboxes_of(account.id));
    let mailboxes = mailboxes.map(|mailbox| Scope::Mailbox(mailbox.id));
    views.into_iter().chain(mailboxes).filter(named).take(MAILBOXES).collect()
}

/// The conversations the words of `typed` find in senders, recipients, subjects and previews, each
/// by the newest of its messages they find, the newest first.
fn conversations(store: &MailStore, typed: &str) -> Vec<MessageId> {
    let query = SearchQuery::parse(typed);
    if query.is_empty() {
        return Vec::new();
    }
    store.search_conversations(&query, format::now(), &format::zone(), CONVERSATIONS)
}

/// Offers what the field now could mean.
pub(crate) fn typed<H: HomeHost>(host: &mut H) {
    let offered = suggestions(host, &host.home().field.text);
    step(&mut host.home_mut().asking, Event::Typed(offered));
}

/// The field's keys: the arrows move the highlight while anything is offered, but among the lines
/// of a question of several, and Escape empties the field, or else leaves it. The rest are the field's, as are all while a word is still being
/// composed.
pub(crate) fn key<H: HomeHost>(host: &mut H, event: &KeyEvent) -> bool {
    let home = host.home_mut();
    let mods = event.mods;
    if home.field.preedit().is_some() || mods.cmd || mods.ctrl || mods.alt || mods.shift {
        return false;
    }
    match event.key {
        Key::Down | Key::Up if !home.asking.is_idle() && !home.field.text.contains('\n') => {
            step(&mut home.asking, Event::Move { forward: event.key == Key::Down });
        }
        Key::Escape if !home.field.text.is_empty() => {
            home.field.replace_text(String::new());
            home.asking = Asking::Idle;
        }
        Key::Escape => home.field.focused = false,
        _ => return false,
    }
    true
}

/// Takes the suggestion at `chosen`, or the one highlighted: what was typed goes on with it.
pub(crate) fn choose<H: HomeHost>(host: &mut H, chosen: Option<usize>) {
    let Some(taken) = step(&mut host.home_mut().asking, Event::Choose(chosen)) else { return };
    take(host, taken);
}

/// Asks what is typed, about what was added: the button at the field's end. Searches for it
/// instead, with no assistant to ask.
pub(crate) fn send<H: HomeHost>(host: &mut H) {
    let asks = host.offer() != Offer::Off;
    take(host, if asks { Suggestion::Ask } else { Suggestion::Search });
}

fn take<H: HomeHost>(host: &mut H, taken: Suggestion) {
    // What was typed stays for when the assistant is set up, which is what asking it asks for.
    if taken == Suggestion::Ask && host.offer() == Offer::Unready {
        let typed = host.home().field.text.clone();
        host.ask(&typed, Vec::new());
        return;
    }
    let (typed, about) = host.home_mut().take();
    host.home_mut().open = Open::Nothing;
    match taken {
        Suggestion::Ask => host.ask(&typed, about),
        Suggestion::Search => host.search(&typed),
        Suggestion::Mailbox(scope) => host.show(scope),
        Suggestion::Conversation(message) => host.open(message),
    }
}

#[cfg(test)]
mod tests;
