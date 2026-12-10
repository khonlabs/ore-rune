//! Mail the person adds to a chat as they type. An `@` that starts a word in the field begins a
//! mention, and what follows it is looked for in their mail: the people they exchange mail with,
//! the files that came with the mail the chat reads, conversations, and everything the words
//! find. With nothing after the `@` yet, the people of the mail the chat is about are offered,
//! and its files.
//!
//! The list hangs over the field, which keeps the keyboard: the arrows move its highlight and
//! Return adds the one highlighted, in place of the mention, as a chip among the mail the chat
//! reads. Escape sends the list away, and the mention stays as words of the question.

use std::cmp::Reverse;

use ore_ai::{GivenFile, Source};
use ore_core::search::BodyHits;
use ore_core::{Address, MailStore, Message, MessageId, Scope, SearchQuery, ServerHits, ThreadId, TimeZone, Timestamp};
use ore_ui::{format, icons, space};
use rune::{El, Icon, Key, KeyEvent, Tx, icon};
use rune_kit::{Kit, Placement, PopupItem, PopupList};

use crate::chat::Chat;
use crate::{AssistantHost, panel};

/// The most people a mention offers, the most files and the most conversations.
const PEOPLE: usize = 4;
const FILES: usize = 4;
const CONVERSATIONS: usize = 4;

/// The longest a mention runs, in characters: past it, the `@` is the question's own.
const LONGEST: usize = 48;

/// The list's key; each pick's row is keyed by its place under it.
pub(crate) const LIST: &str = "assistant-adding";

/// Mail a mention could add.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Pick {
    pub(crate) source: Source,
    /// What it is, as its row says, over what tells it from the others.
    title: String,
    detail: String,
}

/// Where adding mail by a mention stands.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) enum Adding {
    /// No mention is being typed, or none that finds anything.
    #[default]
    Idle,
    /// The mention whose `@` is at `at` in the field could mean `picks`; Return adds the one at
    /// `active`. There are none only while nothing follows the `@` yet.
    Offering { at: usize, picks: Vec<Pick>, active: usize },
    /// The person sent the list away for the mention at `at`: it stays away while that mention
    /// is the one being typed.
    Dismissed { at: usize },
}

/// A mention as the field reads now.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Mention {
    /// Where its `@` is in the field.
    pub(crate) at: usize,
    /// Whether nothing follows the `@` yet.
    pub(crate) bare: bool,
    pub(crate) picks: Vec<Pick>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Event {
    /// The field reads differently: this mention is being typed, or none is.
    Typed(Option<Mention>),
    /// The person moves the highlight on, or back; past either end, round to the other.
    Move { forward: bool },
    /// The pointer is over the pick at this place.
    Highlight(usize),
    /// The person chose the pick at this place, or the one highlighted.
    Choose(Option<usize>),
    /// The person sent the list away.
    Dismiss,
}

/// Moves `adding` on by `event`. The source to add in place of the mention at the place given,
/// once the person chose one.
pub(crate) fn step(adding: &mut Adding, event: Event) -> Option<(usize, Source)> {
    match (&mut *adding, event) {
        (Adding::Dismissed { at }, Event::Typed(Some(mention))) if *at == mention.at => {}
        (_, Event::Typed(Some(mention))) if mention.bare || !mention.picks.is_empty() => {
            *adding = Adding::Offering { at: mention.at, picks: mention.picks, active: 0 };
        }
        (_, Event::Typed(_)) => *adding = Adding::Idle,
        (Adding::Offering { picks, active, .. }, Event::Move { forward }) if !picks.is_empty() => {
            let count = picks.len();
            *active = if forward { (*active + 1) % count } else { (*active + count - 1) % count };
        }
        (Adding::Offering { picks, active, .. }, Event::Highlight(at)) if at < picks.len() => *active = at,
        (Adding::Offering { at, picks, active }, Event::Choose(chosen)) => {
            let pick = picks.get(chosen.unwrap_or(*active))?;
            let added = (*at, pick.source.clone());
            *adding = Adding::Idle;
            return Some(added);
        }
        (Adding::Offering { at, .. }, Event::Dismiss) => *adding = Adding::Dismissed { at: *at },
        (_, Event::Move { .. } | Event::Highlight(_) | Event::Choose(_) | Event::Dismiss) => {}
    }
    None
}

/// The mention being typed in `text` with the caret at `caret`: where its `@` is, and the words
/// after it. An `@` begins one where it starts a word; the mention runs to the caret on its line,
/// while it isn't longer than a name or a few words.
pub(crate) fn mention(text: &str, caret: usize) -> Option<(usize, &str)> {
    let before = text.get(..caret)?;
    let line = before.rfind('\n').map_or(0, |at| at + 1);
    let at = before[line..]
        .char_indices()
        .rev()
        .map(|(at, c)| (line + at, c))
        .find(|&(at, c)| c == '@' && before[..at].chars().next_back().is_none_or(char::is_whitespace))
        .map(|(at, _)| at)?;
    let typed = &before[at + 1..];
    let runs = !typed.starts_with(char::is_whitespace) && typed.chars().count() <= LONGEST;
    runs.then_some((at, typed))
}

/// The people of the mail `about` is, whom the person exchanges it with, the most often met
/// first; never the person, at any address they send from.
pub(crate) fn people_of(store: &MailStore, about: Option<&Source>) -> Vec<Address> {
    let messages: Vec<MessageId> = match about {
        Some(Source::Conversation(open)) => store.conversation(*open),
        Some(Source::Messages { messages, .. }) => messages.clone(),
        Some(Source::Person(_) | Source::Search(_) | Source::File { .. }) | None => Vec::new(),
    };
    let own = |email: &str| store.accounts().iter().any(|account| account.owns(email));
    let mut met: Vec<(Address, usize)> = Vec::new();
    for message in messages.iter().filter_map(|&id| store.message(id)) {
        for address in std::iter::once(&message.from).chain(&message.to).chain(&message.cc) {
            if own(&address.email) {
                continue;
            }
            match met.iter_mut().find(|(known, _)| known.is(&address.email)) {
                Some((known, times)) => {
                    *times += 1;
                    // The name they go by, where an earlier message gave none.
                    if known.name.trim().is_empty() {
                        known.name.clone_from(&address.name);
                    }
                }
                None => met.push((address.clone(), 1)),
            }
        }
    }
    // Stable: of those met as often, the first met comes first.
    met.sort_by_key(|&(_, times)| Reverse(times));
    met.into_iter().map(|(person, _)| person).collect()
}

/// What `typed`, the words of a mention, could add to `chat`: nothing it reads already.
fn picks<H: AssistantHost>(host: &H, chat: &Chat, typed: &str) -> Vec<Pick> {
    let store = host.store();
    let reads = chat.sources();
    let is_new = |source: &Source| !reads.iter().any(|read| read.is_same(source, store));
    let typed = typed.trim();
    let people = match typed.is_empty() {
        true => people_of(store, chat.about()),
        // Asked for more than shown, as the chat may read some already.
        false => host.people_matching(typed, PEOPLE + reads.len()),
    };
    let (now, zone) = (format::now(), format::zone());
    // Someone met on an event alone has no mail to read.
    let mut picks: Vec<Pick> = people
        .into_iter()
        .map(Source::Person)
        .filter(|person| is_new(person))
        .filter_map(|person| Pick::person(store, person, now, &zone))
        .take(PEOPLE)
        .collect();
    // A file is found by any part of its name.
    let named = typed.to_lowercase();
    picks.extend(
        (chat.files_to_add(store).into_iter())
            .filter(|file| file.name.to_lowercase().contains(&named))
            .take(FILES)
            .map(|file| Pick::file(&file)),
    );
    let query = SearchQuery::parse(typed);
    if query.is_empty() {
        return picks;
    }
    let found = store.search(&query, Scope::AllMail, now, &zone, &BodyHits::default(), ServerHits::default());
    let mut found: Vec<&Message> =
        found.into_iter().filter(|&id| !store.is_draft(id)).filter_map(|id| store.message(id)).collect();
    found.sort_by_key(|message| Reverse((message.received, message.id)));
    // A conversation is offered once, by the newest of its messages the words find.
    let mut threads: Vec<ThreadId> = Vec::new();
    for message in &found {
        if threads.contains(&message.thread) {
            continue;
        }
        threads.push(message.thread);
        let pick = Pick::conversation(message, now);
        if threads.len() <= CONVERSATIONS && is_new(&pick.source) {
            picks.push(pick);
        }
    }
    // All of it at once says more than one conversation does only where there are several.
    let all = Source::Search(typed.to_owned());
    if threads.len() > 1 && is_new(&all) {
        picks.push(Pick {
            source: all, title: format!("All mail matching “{typed}”"), detail: counted(found.len())
        });
    }
    picks
}

/// "1 message", "3 messages".
fn counted(count: usize) -> String {
    if count == 1 { "1 message".to_owned() } else { format!("{count} messages") }
}

impl Pick {
    /// The mail with `person`, a [`Source::Person`], at `now` in `zone`; none where there is none.
    fn person(store: &MailStore, person: Source, now: Timestamp, zone: &TimeZone) -> Option<Self> {
        let Source::Person(who) = &person else { return None };
        let found = person.found(store, now, zone).of;
        // How much comes first: a long address is what a narrow row cuts short.
        let detail = format!("{} · {}", counted(found), who.email);
        (found > 0).then(|| Self { title: person.title(store), detail, source: person })
    }

    /// A file that came with the mail the chat reads: what it is, and how large.
    fn file(file: &GivenFile) -> Self {
        let detail = format!("{} · {}", file.kind.name(), format::file_size(file.size));
        Self { source: file.source(), title: file.name.clone(), detail }
    }

    fn conversation(message: &Message, now: Timestamp) -> Self {
        let detail = format!("{} · {}", message.from.display_name(), format::short_date(message.received, now));
        Self { source: Source::Conversation(message.id), title: message.display_subject().to_owned(), detail }
    }
}

/// The sign of what `source` is, on its row here and on its chip once added.
pub(crate) fn glyph(source: &Source) -> &'static Icon {
    match source {
        Source::Person(_) => &icons::GUESTS,
        Source::Search(_) => &icons::SEARCH,
        Source::Conversation(_) | Source::Messages { .. } => &icons::MAIL,
        Source::File { .. } => &icons::PAPERCLIP,
    }
}

/// Looks for what the mention being typed in the shown chat's field could add, as the field now
/// reads.
pub(crate) fn suggest<H: AssistantHost>(host: &mut H) {
    let Some(chat) = host.panel().shown_chat() else { return };
    let field = &chat.field;
    // A mention is typed at a caret: with text selected, none is.
    let typed = (field.anchor == field.focus).then(|| mention(&field.text, field.focus)).flatten();
    let mention =
        typed.map(|(at, typed)| Mention { at, bare: typed.trim().is_empty(), picks: picks(host, chat, typed) });
    if let Some(chat) = host.panel_mut().shown_chat_mut() {
        step(&mut chat.adding, Event::Typed(mention));
    }
}

/// Begins a mention saying `typed` where the caret is in the shown chat's field, the keyboard in
/// it: the button beside the chips begins one saying nothing yet, for whoever doesn't know the `@`.
pub(crate) fn begin<H: AssistantHost>(host: &mut H, typed: &str) {
    let Some(chat) = host.panel_mut().shown_chat_mut() else { return };
    let field = &mut chat.field;
    let (start, _) = field.range();
    let starts_word = field.text[..start].chars().next_back().is_none_or(char::is_whitespace);
    field.insert(&format!("{}@{typed}", if starts_word { "" } else { " " }));
    field.focused = true;
    chat.adding = Adding::Idle;
    suggest(host);
}

/// The field's keys while a mention offers mail: the arrows move the highlight, Return adds the
/// one highlighted, Escape sends the list away, and Tab leaves the field with it gone. The rest
/// are the field's, as are all while a word is still being composed.
pub(crate) fn key<H: AssistantHost>(host: &mut H, event: &KeyEvent) -> bool {
    let Some(chat) = host.panel_mut().shown_chat_mut() else { return false };
    let Adding::Offering { picks, .. } = &chat.adding else { return false };
    if chat.field.preedit().is_some() || event.mods.cmd || event.mods.ctrl || event.mods.alt || event.mods.shift {
        return false;
    }
    match event.key {
        Key::Down | Key::Up => {
            step(&mut chat.adding, Event::Move { forward: event.key == Key::Down });
        }
        // With nothing to add yet, Return asks, as it does without a mention.
        Key::Enter if picks.is_empty() => return false,
        Key::Enter => choose(host, None),
        Key::Escape => {
            step(&mut chat.adding, Event::Dismiss);
        }
        Key::Tab => {
            step(&mut chat.adding, Event::Dismiss);
            return false;
        }
        _ => return false,
    }
    true
}

/// Adds the pick at `chosen`, or the one highlighted, to what the shown chat reads, in place of
/// the mention.
fn choose<H: AssistantHost>(host: &mut H, chosen: Option<usize>) {
    let Some(chat) = host.panel_mut().shown_chat_mut() else { return };
    let Some((at, source)) = step(&mut chat.adding, Event::Choose(chosen)) else { return };
    // The mention goes: its mail is a chip now.
    let caret = chat.field.focus.max(at);
    chat.field.set_selection(at, caret);
    chat.field.insert("");
    chat.field.focused = true;
    crate::add_source(host, source);
}

/// The list over the field, while a mention offers mail.
pub(crate) fn view<H: AssistantHost>(chat: &Chat, k: &Kit, layer: &mut Vec<El>) {
    let Adding::Offering { picks, active, .. } = &chat.adding else { return };
    let rows = picks.iter().enumerate().map(|(at, pick)| {
        PopupItem::new(at.to_string(), &pick.title)
            .description(&pick.detail)
            .leading(icon(glyph(&pick.source), 16.0).color(k.c.icon_muted))
    });
    PopupList::new(LIST, panel::FIELD)
        .placement(Placement::TopStart)
        .gutter(space::XS)
        .width(panel::WIDTH - 2.0 * space::MD)
        .label("Mail and files to add")
        .empty_message("Type a name, a subject or a few words")
        .items(rows)
        .active((!picks.is_empty()).then_some(*active))
        .on_active(|host: &mut H, row| {
            if let Some(chat) = host.panel_mut().shown_chat_mut() {
                step(&mut chat.adding, Event::Highlight(row));
            }
        })
        .on_choose(|host: &mut H, row: &str, _: &mut Tx| choose(host, row.parse().ok()))
        .on_close(|host: &mut H| {
            if let Some(chat) = host.panel_mut().shown_chat_mut() {
                step(&mut chat.adding, Event::Dismiss);
            }
        })
        .non_blocking_dismiss(true)
        .build(k, layer);
}

#[cfg(test)]
mod tests;
