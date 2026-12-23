//! Translate: what a message says, in the language the person reads in, in place of its own
//! words.
//!
//! The person asks for one message, by its menu in a thread or its button and menu in a chat, or
//! for the whole conversation, by the toolbar: every message someone else wrote that isn't plainly in
//! their language already ([`Language::of`]). A translation reads what the message says itself,
//! as a transcript does, so it waits for the body ([`poll`]), then goes to the model by the host
//! ([`ReaderHost::translate`]); the answer comes back by its request ([`translated`]).
//!
//! It shows where the message's own words did, under a line that says so and gives the original
//! back; the two switch without asking again. Translations are kept while Ore runs, the newest
//! [`MOST`] of them, so coming back to a conversation finds it as it was read. One still waiting
//! for its body when the person leaves the conversation is let go.

use std::fmt;
use std::rc::Rc;

use ore_ai::{AskId, Failure, Language, Offer, Text};
use ore_core::document::{fresh, plain};
use ore_core::{Message, MessageId};
use ore_ui::prose::{self, TextScale};
use ore_ui::{icons, space};
use rune::{El, Selector, col, icon, row, text};
use rune_kit::{Button, ButtonVariant, ControlSize, IconButton, IconButtonVariant, Kit, Loader, MenuItem};

use crate::{ReaderHost, Reading, conversation, words};

/// The most translations kept: a few long conversations' worth.
const MOST: usize = 200;

/// Where the translation of one message stands.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) enum Translation {
    /// None asked.
    #[default]
    None,
    /// Asked for, into this language: the message's body is on its way.
    Gathering(Language),
    /// What it says went to the model as this request.
    Asking { ask: AskId, to: Language },
    /// What the model made of it shows in place of the message's own words.
    Translated(Said),
    /// The person reads the message's own words again; the translation is kept.
    Original(Said),
    /// Why there is none.
    Failed { why: Failure, to: Language },
}

/// What a model made of a message, and the language it is in.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Said {
    pub(crate) text: Text,
    pub(crate) to: Language,
}

/// What happens to a translation.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Event {
    /// The person asked for it, into this language.
    Asked(Language),
    /// Its body came, or is not to be had.
    Settled,
    /// The person left its conversation.
    Left,
    /// What it says went to the model as this request.
    Sent(AskId),
    /// The model's answer to this request came.
    Came(AskId, Result<String, Failure>),
    /// The person switches between the translation and the message's own words.
    Turned,
    /// The person stopped waiting for it, or put away why there is none.
    Closed,
}

/// What the caller does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Effect {
    None,
    /// Ask the model to say what the message says in this language.
    Ask(Language),
}

/// Moves `state` on by `event`: the effect for the caller, and whether what shows changed.
pub(crate) fn step(state: &mut Translation, event: Event) -> (Effect, bool) {
    let was = state.clone();
    let next = match (std::mem::take(state), event) {
        // Asked for again in the language it is kept in, it shows at once.
        (Translation::Translated(said) | Translation::Original(said), Event::Asked(to)) if said.to == to => {
            Translation::Translated(said)
        }
        (now @ (Translation::Gathering(_) | Translation::Asking { .. }), Event::Asked(_)) => now,
        (_, Event::Asked(to)) => Translation::Gathering(to),
        (Translation::Gathering(to), Event::Settled) => {
            *state = Translation::Gathering(to);
            return (Effect::Ask(to), false);
        }
        (Translation::Gathering(to), Event::Sent(ask)) => Translation::Asking { ask, to },
        (Translation::Gathering(_), Event::Left) => Translation::None,
        (Translation::Asking { ask: awaited, to }, Event::Came(ask, answer)) if awaited == ask => match answer {
            Ok(answer) => match Text::parse_mail(&answer) {
                text if text.is_empty() => Translation::Failed { why: Failure::Empty, to },
                text => Translation::Translated(Said { text, to }),
            },
            Err(why) => Translation::Failed { why, to },
        },
        (Translation::Translated(said), Event::Turned) => Translation::Original(said),
        (Translation::Original(said), Event::Turned) => Translation::Translated(said),
        (_, Event::Closed) => Translation::None,
        (now, Event::Settled | Event::Left | Event::Sent(_) | Event::Came(..) | Event::Turned) => now,
    };
    *state = next;
    (Effect::None, *state != was)
}

impl Translation {
    /// Whether the model is being asked, or is about to be.
    fn is_coming(&self) -> bool {
        matches!(self, Self::Gathering(_) | Self::Asking { .. })
    }
}

/// The translations of the messages read this run.
#[derive(Default)]
pub(crate) struct Translations {
    /// Each message's, in the order they were first asked for.
    of: Vec<(MessageId, Translation)>,
    /// The messages of the open conversation worth translating, kept until it, the mail or the
    /// language the person reads in changes.
    foreign: Selector<Vec<MessageId>>,
}

impl Clone for Translations {
    /// The same translations; which messages are worth translating is worked out again.
    fn clone(&self) -> Self {
        Self { of: self.of.clone(), foreign: Selector::new() }
    }
}

impl fmt::Debug for Translations {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Translations").field("of", &self.of).finish_non_exhaustive()
    }
}

impl Translations {
    /// Calls each message as `now` calls it.
    pub(crate) fn rename(&mut self, now: impl Fn(MessageId) -> MessageId) {
        for (message, _) in &mut self.of {
            *message = now(*message);
        }
    }

    /// Where `message`'s translation stands.
    pub(crate) fn of(&self, message: MessageId) -> &Translation {
        static NONE: Translation = Translation::None;
        self.of.iter().find(|(of, _)| *of == message).map_or(&NONE, |(_, translation)| translation)
    }

    /// Moves `message`'s translation on by `event`.
    fn step(&mut self, message: MessageId, event: Event) -> (Effect, bool) {
        let at = self.of.iter().position(|(of, _)| *of == message);
        let mut translation = at.map(|at| std::mem::take(&mut self.of[at].1)).unwrap_or_default();
        let done = step(&mut translation, event);
        match (at, translation) {
            (Some(at), Translation::None) => {
                self.of.remove(at);
            }
            (Some(at), translation) => self.of[at].1 = translation,
            (None, Translation::None) => {}
            (None, translation) => {
                self.of.push((message, translation));
                self.forget_oldest();
            }
        }
        done
    }

    /// Lets the oldest translation that came go, once more than [`MOST`] are kept.
    fn forget_oldest(&mut self) {
        if self.of.len() > MOST
            && let Some(oldest) = self.of.iter().position(|(_, translation)| !translation.is_coming())
        {
            self.of.remove(oldest);
        }
    }

    /// The message whose translation went to the model as `ask`.
    fn awaiting(&self, ask: AskId) -> Option<MessageId> {
        let awaits =
            |standing: &Translation| matches!(standing, Translation::Asking { ask: awaited, .. } if *awaited == ask);
        self.of.iter().find(|(_, standing)| awaits(standing)).map(|(message, _)| *message)
    }

    /// The messages whose translations wait for their bodies.
    pub(crate) fn gathering(&self) -> impl Iterator<Item = MessageId> + '_ {
        self.of.iter().filter(|(_, standing)| matches!(standing, Translation::Gathering(_))).map(|(of, _)| *of)
    }

    /// Lets go of the translations still waiting for their bodies: the person left their
    /// conversation, whose bodies no longer come.
    pub(crate) fn leave(&mut self) {
        let waiting: Vec<MessageId> = self.gathering().collect();
        for message in waiting {
            self.step(message, Event::Left);
        }
    }
}

/// Asks for `message` in the language the person reads in, or shows the translation kept; while
/// the assistant isn't set up, sends the person to finish setting it up. False when it does
/// nothing: the person chose no provider.
pub(crate) fn ask<H: ReaderHost>(host: &mut H, message: MessageId) -> bool {
    match host.assistant().offer() {
        Offer::Off => false,
        Offer::Unready => {
            host.set_up_assistant();
            true
        }
        Offer::Ready => {
            let to = host.reads_in();
            host.reader_mut().translations.step(message, Event::Asked(to));
            poll(host);
            true
        }
    }
}

/// Switches `message` between its translation and its own words.
pub(crate) fn turn<H: ReaderHost>(host: &mut H, message: MessageId) {
    host.reader_mut().translations.step(message, Event::Turned);
}

/// Stops waiting for `message`'s translation, or puts away why there is none.
pub(crate) fn close<H: ReaderHost>(host: &mut H, message: MessageId) {
    host.reader_mut().translations.step(message, Event::Closed);
}

/// What pressing the button of a message whose translation stands as `translation` does.
fn press<H: ReaderHost>(host: &mut H, message: MessageId) {
    match host.reader().translations.of(message) {
        Translation::None | Translation::Original(_) | Translation::Failed { .. } => {
            ask(host, message);
        }
        Translation::Translated(_) => turn(host, message),
        Translation::Gathering(_) | Translation::Asking { .. } => close(host, message),
    }
}

/// Where translating the whole open conversation stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Whole {
    /// Nothing in it needs translating: all of it is the person's own, or in their language.
    Nothing,
    /// Some of it could be translated, or shown translated again.
    Offered,
    /// Some of it is on its way.
    Coming,
    /// All of it that needed translating shows translated.
    Translated,
}

/// The messages of the conversation of `open` worth translating into the language the person
/// reads in: those someone else wrote, whose first lines aren't plainly in it already.
fn foreign<H: ReaderHost>(host: &H, open: MessageId) -> Rc<Vec<MessageId>> {
    let store = host.store();
    let to = host.reads_in();
    host.reader().translations.foreign.get_or_compute((open, store.revision(), to), || {
        let own = |message: &Message| store.accounts().iter().any(|account| account.owns(&message.from.email));
        store
            .conversation(open)
            .into_iter()
            .filter_map(|id| store.message(id))
            .filter(|message| !own(message) && !store.is_draft(message.id))
            .filter(|message| Language::of(&message.preview) != Some(to))
            .map(|message| message.id)
            .collect()
    })
}

/// Where translating the conversation of `open` stands.
pub(crate) fn whole<H: ReaderHost>(host: &H, open: MessageId) -> Whole {
    let translations = &host.reader().translations;
    let foreign = foreign(host, open);
    let standing = |message: &MessageId| translations.of(*message);
    if foreign.is_empty() {
        Whole::Nothing
    } else if foreign.iter().any(|message| standing(message).is_coming()) {
        Whole::Coming
    } else if foreign.iter().all(|message| matches!(standing(message), Translation::Translated(_))) {
        Whole::Translated
    } else {
        Whole::Offered
    }
}

/// What the menu bar calls translating the open conversation, and whether it would do anything
/// now: nothing while the person chose no provider, nothing there needs it, or it is on its way.
pub(crate) fn offer<H: ReaderHost>(host: &H) -> (&'static str, bool) {
    let whole = match host.selection().open() {
        Some(open) if host.assistant().offer() != Offer::Off => whole(host, open),
        _ => Whole::Nothing,
    };
    match whole {
        Whole::Translated => ("Show Original", true),
        Whole::Offered => ("Translate Conversation", true),
        Whole::Nothing | Whole::Coming => ("Translate Conversation", false),
    }
}

/// Translates the open conversation into the language the person reads in, every message that
/// needs it; once all of them show translated, shows their own words again. False when it does
/// nothing: no message is open, the person chose no provider, or nothing there needs it.
pub fn translate_conversation<H: ReaderHost>(host: &mut H) -> bool {
    let Some(open) = host.selection().open() else { return false };
    if host.store().message(open).is_none() {
        return false;
    }
    let to = host.reads_in();
    let foreign = foreign(host, open);
    match (host.assistant().offer(), whole(host, open)) {
        (Offer::Off, _) | (_, Whole::Nothing | Whole::Coming) => false,
        (_, Whole::Translated) => {
            for &message in foreign.iter() {
                turn(host, message);
            }
            true
        }
        (Offer::Unready, Whole::Offered) => {
            host.set_up_assistant();
            true
        }
        (Offer::Ready, Whole::Offered) => {
            for &message in foreign.iter() {
                host.reader_mut().translations.step(message, Event::Asked(to));
            }
            poll(host);
            true
        }
    }
}

/// Asks the model for each translation whose body has come, and lets go of those whose
/// conversation the person left. The app calls it each time it polls. True when what the reader
/// shows changed.
pub fn poll<H: ReaderHost>(host: &mut H) -> bool {
    let waiting: Vec<MessageId> = host.reader().translations.gathering().collect();
    if waiting.is_empty() {
        return false;
    }
    let conversation = host.selection().open().map(|open| conversation::messages(host, open)).unwrap_or_default();
    let mut changed = false;
    for id in waiting {
        let event = match host.store().message(id) {
            Some(_) if !conversation.contains(&id) => Event::Left,
            Some(_) if matches!(host.reading(id), Reading::Pending) => continue,
            Some(_) => Event::Settled,
            None => Event::Left,
        };
        let (effect, moved) = host.reader_mut().translations.step(id, event);
        changed |= moved;
        if let (Effect::Ask(to), Some(message)) = (effect, host.store().message(id)) {
            let ask = host.translate(said(host, message), to);
            changed |= host.reader_mut().translations.step(id, Event::Sent(ask)).1;
        }
    }
    changed
}

/// What `message` says itself, as plain text for a model to put into another language: without
/// the history it quotes, its lines as it has them, its preview while its body can't be had.
fn said<H: ReaderHost>(host: &H, message: &Message) -> String {
    match host.reading(message.id).document() {
        Some(document) => plain(fresh(document).blocks()),
        None => message.preview.clone(),
    }
}

/// The model's answer to `ask`, a translation asked for. True when what the reader shows
/// changed: an answer to one no longer awaited changes nothing.
pub fn translated<H: ReaderHost>(host: &mut H, ask: AskId, answer: Result<String, Failure>) -> bool {
    let Some(message) = host.reader().translations.awaiting(ask) else { return false };
    host.reader_mut().translations.step(message, Event::Came(ask, answer)).1
}

/// The translation of `message` that shows in place of its own words, if one does.
pub(crate) fn shown<H: ReaderHost>(host: &H, message: MessageId) -> Option<&Said> {
    match host.reader().translations.of(message) {
        Translation::Translated(said) => Some(said),
        _ => None,
    }
}

/// How many words of a translation a closed message says of itself.
const FIRST_WORDS: usize = 40;

/// The start of what `message` says in the person's language, on one line, where its translation
/// shows: what a closed message says of itself in place of its own first words.
pub(crate) fn first_words<H: ReaderHost>(host: &H, message: MessageId) -> Option<String> {
    let said = shown(host, message)?;
    Some(said.text.plain().split_whitespace().take(FIRST_WORDS).collect::<Vec<_>>().join(" "))
}

/// What the button and the menu of a message whose translation stands as `translation` say they
/// do, into `to`.
fn does(translation: &Translation, to: Language) -> String {
    match translation {
        Translation::None | Translation::Failed { .. } => format!("Translate to {}", to.name()),
        Translation::Original(said) if said.to != to => format!("Translate to {}", to.name()),
        Translation::Original(_) => "Show Translation".to_owned(),
        Translation::Translated(_) => "Show Original".to_owned(),
        Translation::Gathering(_) | Translation::Asking { .. } => "Stop Translating".to_owned(),
    }
}

/// The button of a chat's bubble that translates `message`, shows its own words again, or stops
/// waiting; none while the person chose no provider. `from` names its sender to assistive technology.
pub(crate) fn button<H: ReaderHost>(host: &H, message: MessageId, from: &str, k: &Kit) -> Option<El> {
    if host.assistant().offer() == Offer::Off {
        return None;
    }
    let translation = host.reader().translations.of(message);
    let does = does(translation, host.reads_in());
    let glyph = if translation.is_coming() {
        IconButton::from_el(Loader::new().size(space::MD).color(k.c.icon_muted).build(k))
    } else {
        IconButton::new(&icons::GLOBE)
    };
    let button = glyph
        .variant(IconButtonVariant::GhostMuted)
        .control_size(ControlSize::Small)
        .pressed(matches!(translation, Translation::Translated(_)))
        .label(format!("{does}, message from {from}"))
        .help(does)
        .on_press(move |host: &mut H| press(host, message))
        .build(k)
        .key(format!("reader-message-{}-translate", message.0));
    Some(button)
}

/// The item of a bubble's menu that does the same; `dismiss` closes the menu first.
pub(crate) fn menu_item<H: ReaderHost>(host: &H, message: MessageId, dismiss: fn(&mut H)) -> Option<MenuItem> {
    if host.assistant().offer() == Offer::Off {
        return None;
    }
    let does = does(host.reader().translations.of(message), host.reads_in());
    let item = MenuItem::new(does).key("reader-menu-translate").icon(&icons::GLOBE).on_select(move |host: &mut H| {
        dismiss(host);
        press(host, message);
    });
    Some(item)
}

/// The toolbar's button that translates the whole conversation of `open`, or shows it as it was
/// written again; none while the person chose no provider, or nothing there needs translating.
pub(crate) fn conversation_button<H: ReaderHost>(host: &H, open: MessageId, k: &Kit) -> Option<El> {
    if host.assistant().offer() == Offer::Off {
        return None;
    }
    let to = host.reads_in().name();
    let (glyph, label, help) = match whole(host, open) {
        Whole::Nothing => return None,
        Whole::Offered => (IconButton::new(&icons::GLOBE), "Translate", format!("Translate this conversation to {to}")),
        Whole::Coming => {
            let loader = Loader::new().size(space::MD).color(k.c.icon_muted).build(k);
            (IconButton::from_el(loader), "Translating", format!("Translating this conversation to {to}…"))
        }
        Whole::Translated => (
            IconButton::new(&icons::GLOBE).pressed(true),
            "Show Original",
            "Show the conversation as it was written".to_owned(),
        ),
    };
    let button = glyph
        .variant(IconButtonVariant::GhostMuted)
        .label(label)
        .help(help)
        .on_press(|host: &mut H| {
            translate_conversation(host);
        })
        .build(k)
        .key("reader-translate");
    Some(button)
}

/// The line over what `message` says while its translation is asked for, shows, or came to
/// nothing; none while none is asked. It says which of the two shows, and switches.
pub(crate) fn line<H: ReaderHost>(host: &H, message: MessageId, k: &Kit) -> Option<El> {
    let id = message.0;
    let quiet = |words: String| text(words).font(k.ty.small).color(k.c.text_muted).truncate().shrink().min_w(0.0);
    let act = |label: &str, key: &str, does: fn(&mut H, MessageId)| {
        Button::new(label)
            .variant(ButtonVariant::GhostMuted)
            .control_size(ControlSize::Mini)
            .on_press(move |host: &mut H| does(host, message))
            .build(k)
            .key(format!("reader-translation-{id}-{key}"))
    };
    let globe = || icon(&icons::GLOBE, 12.0).color(k.c.icon_muted);
    let line = row().key(format!("reader-translation-{id}")).w_full().gap(space::XS).center_y();
    let line = match host.reader().translations.of(message) {
        Translation::None => return None,
        Translation::Gathering(to) | Translation::Asking { to, .. } => line
            .child(Loader::new().size(12.0).color(k.c.icon_faint).build(k))
            .child(quiet(format!("Translating to {}…", to.name())))
            .child(act("Stop", "stop", close::<H>)),
        Translation::Translated(said) => line
            .child(globe())
            .child(quiet(format!("Translated to {}", said.to.name())))
            .child(act("Show Original", "original", turn::<H>)),
        Translation::Original(said) => line
            .child(globe())
            .child(quiet(format!("Translation to {} hidden", said.to.name())))
            .child(act("Show Translation", "translation", turn::<H>)),
        Translation::Failed { why, .. } => {
            let mut line = line
                .child(icon(&icons::WARNING, 12.0).color(k.c.icon_muted))
                .child(quiet(format!("Couldn’t translate. {why}")).key(format!("reader-translation-{id}-failed")));
            if why.needs_setup() {
                line = line.child(act("Open Settings", "settings", |host: &mut H, _| host.set_up_assistant()));
            }
            line.child(act("Try Again", "again", |host: &mut H, message| {
                ask(host, message);
            }))
            .child(act("Dismiss", "dismiss", close::<H>))
        }
    };
    Some(line.role("status"))
}

/// `said`, a message in the person's language, where its own words were: as large as they read
/// them.
pub(crate) fn view(message: MessageId, said: &Said, scale: TextScale, k: &Kit) -> El {
    let shown = words::blocks(&said.text, prose::body(k, scale), prose::heading(k, 4, scale), k);
    col().key(format!("reader-translated-{}", message.0)).w_full().gap(space::SM).children(shown)
}

#[cfg(test)]
mod tests;
