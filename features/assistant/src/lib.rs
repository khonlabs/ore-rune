//! The assistant: a chat beside the mail. The person asks about the conversation open in the
//! reader, or about the messages they chose, and the model answers from what those messages say,
//! citing them by number; an email it writes shows as a draft to reply with, to start a new
//! message from, or to put in the message being written. Nothing is sent from here: a draft goes
//! to a composer, where the person sends it.
//!
//! A chat belongs to what it is about. Choosing other mail shows the chat about that, a new one
//! where there is none yet, and coming back shows the first again, as it was left ([`follow`]).
//! One nothing was asked in is let go of once the person leaves it. The others are kept from one
//! run to the next: the panel says which to keep and which to forget as they change
//! ([`Panel::take_changes`]), the app hands them back as the mail opens ([`restore`]), and the
//! panel's header lists them, to go back to one or delete it ([`history`]). A chat goes with the
//! mail it is about, and with an account whose mail it read.
//!
//! Other mail joins what a chat reads from the messages' menu ([`add`]), by a mention typed in
//! its field ([`mention`]), or let go on the panel where the pointer carried it out of the list
//! ([`taking`]). A file that came with the mail joins it too, a PDF, a picture or text: offered
//! beside the chips with one press, found by a mention, or sent from its own menu in the reader
//! ([`add_file`]). Only the files the person adds go to the model.
//!
//! A question goes to the host with the mail it is asked about ([`AssistantHost::ask`]). The
//! host reads what the messages say and the files, off the UI thread, asks the model, and hands
//! back how that goes by the request it gave ([`sent`], [`wrote`], [`answered`]).
//!
//! The panel fills the pane the host gives it ([`view`]), under the bar its tools go in
//! ([`tools`]). It opens and closes from its button beside the mail and with ⌘J ([`toggle`]); an
//! assistant not yet set up sends the person to Settings instead, and with no provider chosen
//! there is no button beside the mail at all.

#![forbid(unsafe_code)]

mod adding;
mod chat;
mod draft;
mod history;
mod panel;
mod taking;
mod turns;

use std::collections::HashMap;

use ore_ai::{AskId, ChatChange, Failure, KeptChat, Language, Offer, Question, Reading, Setup, Source, Starter};
use ore_core::{Account, Address, MailStore, MessageId, Selection};
use ore_ui::{Scheme, format, icons};
use rune::El;
use rune_kit::{IconButton, IconButtonVariant};

use chat::{Chat, ChatId, Event};
use draft::DraftAt;

/// The most chats kept: the ones the person was in last.
const MOST_CHATS: usize = 100;

/// What the assistant needs from the app that embeds it.
pub trait AssistantHost: 'static {
    fn store(&self) -> &MailStore;
    /// The messages chosen in the list: what a chat is about.
    fn selection(&self) -> &Selection;
    fn panel(&self) -> &Panel;
    fn panel_mut(&mut self) -> &mut Panel;
    /// Whether the window shows the panel.
    fn shows_panel(&self) -> bool;
    /// Shows the panel beside the mail, where it doesn't show yet.
    fn show_panel(&mut self);
    /// Takes the panel away.
    fn hide_panel(&mut self);
    /// The assistant as the person set it up: whether it is ready, the language they read in and
    /// how they write.
    fn assistant(&self) -> &Setup;
    /// The language the person reads in, which mail is translated into: the one they named in
    /// Settings, else their system's.
    fn reads_in(&self) -> Language;
    /// Opens Settings on AI, for the person to finish setting the assistant up.
    fn set_up_assistant(&mut self);
    /// Up to `limit` people `typed` could mean, of those the person exchanges mail with: whose
    /// mail a mention adds to a chat.
    fn people_matching(&self, typed: &str, limit: usize) -> Vec<Address>;
    /// Asks the model `asked` off the UI thread, as the request it gives back: reads what the
    /// messages say, says the question has gone with [`sent`], hands over the answer as it is
    /// written with [`wrote`], and whole with [`answered`].
    fn ask(&mut self, asked: Asked) -> AskId;
    /// Stops working on `ask`: the person no longer waits for it, and nothing more of it is
    /// handed back.
    fn stop(&mut self, ask: AskId);
    /// Shows `message` in the reader: the person pressed where an answer cites it.
    fn show(&mut self, message: MessageId);
    /// Whether a message is being written that a draft can go into ([`Drafted::Insert`]).
    fn can_insert(&self) -> bool;
    /// Has a composer take `text`, an email the model wrote, as `how` says, at `now` on the
    /// window's clock.
    fn write(&mut self, how: Drafted, text: String, now: f64);
}

/// A question for the model, and the mail it answers from.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Asked {
    /// The messages the model reads, numbered, and the files. The host writes the messages out
    /// once it has read what each says, and reads the files.
    pub reading: Reading,
    /// What is asked, all but the mail written out and the files read.
    pub question: Question,
}

/// Where an email the model wrote goes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Drafted {
    /// A reply to this message's sender.
    Reply(MessageId),
    /// A reply to everyone this message went to.
    ReplyAll(MessageId),
    /// A new message.
    New,
    /// The message being written, where the person is in it.
    Insert,
}

/// The assistant's panel: its chats, and the one that shows.
#[derive(Debug, Default)]
pub struct Panel {
    /// The chats, the one the person was in last at the end.
    chats: Vec<Chat>,
    /// The chat that shows: none before the panel first opens.
    shown: Option<ChatId>,
    /// The last chat's number.
    made: u64,
    /// What shows over the chat, or asks about it.
    aside: Aside,
    /// Why the chat that shows stays, though it isn't about what is chosen.
    staying: Option<Staying>,
    /// The chats the disk keeps, each by how many times it had changed when it was last handed
    /// over ([`Panel::take_changes`]).
    saved: HashMap<ChatId, u64>,
    /// How many times the mail had changed when the chats were last looked over for ones whose
    /// mail is gone.
    looked: Option<u64>,
    /// Whether the pointer holds mail over the panel, for it to take ([`taking`]).
    taking: bool,
}

/// Why the chat that shows stays beside mail it isn't about: the person went to see a message
/// one of its answers cited, or went back to it from the chats kept.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Staying {
    /// Beside this message, which the person had opened from the chat: while it is the one open.
    Beside(MessageId),
    /// Beside what was chosen when the person went back to it, a chat about no one conversation:
    /// while that is still what is chosen.
    Since(Selection),
}

/// What shows over the chat, or asks about it: one thing at a time.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Aside {
    #[default]
    Nothing,
    /// The other ways to use this draft, in a menu.
    Ways(DraftAt),
    /// The chats kept, in a menu.
    History,
    /// The question whether to delete every chat kept.
    DeletingAll,
}

impl Panel {
    /// Whether no chat waits for the host: every question asked has come back, or was stopped.
    pub fn is_settled(&self) -> bool {
        !self.chats.iter().any(Chat::is_asking)
    }

    fn shown_chat(&self) -> Option<&Chat> {
        self.chats.iter().find(|chat| Some(chat.id) == self.shown)
    }

    fn shown_chat_mut(&mut self) -> Option<&mut Chat> {
        let shown = self.shown;
        self.chats.iter_mut().find(|chat| Some(chat.id) == shown)
    }

    fn chat_mut(&mut self, id: ChatId) -> Option<&mut Chat> {
        self.chats.iter_mut().find(|chat| chat.id == id)
    }

    /// The chat waiting for the answer to `ask`, shown or not.
    fn waiting_mut(&mut self, ask: AskId) -> Option<&mut Chat> {
        self.chats.iter_mut().find(|chat| chat.waits_for(ask))
    }

    /// A number for a new chat.
    fn next(&mut self) -> ChatId {
        self.made += 1;
        ChatId(self.made)
    }

    /// What the disk is to do for the chats to be kept as they now are: keep each that something
    /// was answered in and that changed since this was last asked, and forget each that is gone,
    /// or was begun again. The app asks each time it polls.
    pub fn take_changes(&mut self) -> Vec<ChatChange> {
        let mut changes = Vec::new();
        for chat in self.chats.iter().filter(|chat| !chat.exchanges().is_empty()) {
            if self.saved.insert(chat.id, chat.revision()) != Some(chat.revision()) {
                changes.push(ChatChange::Keep(chat.kept()));
            }
        }
        let chats = &self.chats;
        self.saved.retain(|&id, _| {
            let kept = chats.iter().any(|chat| chat.id == id && !chat.exchanges().is_empty());
            if !kept {
                changes.push(ChatChange::Forget(id.0));
            }
            kept
        });
        changes
    }

    /// Shows the chat at `known` among the chats, or a new one, as the chat about `about` and the
    /// one the person was in last, and lets go of the chats nothing was asked in.
    fn show(&mut self, known: Option<usize>, about: Option<Source>) {
        let mut chat = match known {
            Some(at) => self.chats.remove(at),
            None => Chat::new(self.next(), None),
        };
        chat.be_about(about);
        self.shown = Some(chat.id);
        self.aside = Aside::Nothing;
        self.staying = None;
        self.chats.retain(|chat| !chat.is_untouched());
        for left in &mut self.chats {
            left.field.focused = false;
        }
        self.chats.push(chat);
        // The oldest go, but never one still waiting for its answer.
        while self.chats.len() > MOST_CHATS {
            let Some(oldest) = self.chats.iter().position(|chat| !chat.is_asking()) else { break };
            self.chats.remove(oldest);
        }
    }
}

/// Whether `a` and `b` are about the same mail.
fn same(a: Option<&Source>, b: Option<&Source>, store: &MailStore) -> bool {
    match (a, b) {
        (None, None) => true,
        (Some(a), Some(b)) => a.is_same(b, store),
        _ => false,
    }
}

/// What a chat is about while `selection` is chosen: the open message's conversation, or the
/// several chosen, the newest of them where they are many.
fn about(selection: &Selection) -> Option<Source> {
    match selection {
        Selection::None | Selection::Closed(_) => None,
        Selection::One(open) => Some(Source::Conversation(*open)),
        Selection::Several(_) => {
            let messages: Vec<MessageId> = selection.messages().collect();
            Some(Source::Messages { title: format!("{} selected messages", messages.len()), messages })
        }
    }
}

/// Whether `chat` is about just what `selection` chooses: the same message open, the same
/// messages chosen, or none.
fn is_about(chat: &Chat, selection: &Selection) -> bool {
    match (chat.about(), selection) {
        (None, Selection::None | Selection::Closed(_)) => true,
        (Some(Source::Conversation(open)), Selection::One(now)) => open == now,
        (Some(Source::Messages { messages, .. }), Selection::Several(_)) => {
            messages.iter().copied().eq(selection.messages())
        }
        _ => false,
    }
}

/// Whether the assistant is offered at all: the person chose a provider.
pub fn offered<H: AssistantHost>(host: &H) -> bool {
    host.assistant().offer() != Offer::Off
}

/// Opens the panel, the keyboard in its field, or closes it: its button's press, and ⌘J. An
/// assistant not yet set up sends the person to Settings instead.
pub fn toggle<H: AssistantHost>(host: &mut H) {
    if host.shows_panel() {
        close(host);
    } else {
        open(host);
    }
}

/// Opens the panel on the chat about what is chosen, the keyboard in its field. False when the
/// assistant isn't set up, and the person is sent to Settings to do that first.
pub fn open<H: AssistantHost>(host: &mut H) -> bool {
    if host.assistant().offer() != Offer::Ready {
        host.set_up_assistant();
        return false;
    }
    host.show_panel();
    follow(host);
    if let Some(chat) = host.panel_mut().shown_chat_mut() {
        chat.field.focused = true;
    }
    true
}

/// Closes the panel. Its chats stay as they are, and a question on its way still gets its answer.
pub fn close<H: AssistantHost>(host: &mut H) {
    let panel = host.panel_mut();
    panel.aside = Aside::Nothing;
    for chat in &mut panel.chats {
        chat.field.focused = false;
    }
    host.hide_panel();
}

/// Puts the chats an earlier run kept in place of the panel's, the one last asked in at the end:
/// the app hands them over as the mail they are about opens.
pub fn restore<H: AssistantHost>(host: &mut H, mut kept: Vec<KeptChat>) {
    kept.sort_by_key(|chat| (chat.used(), chat.id));
    let panel = host.panel_mut();
    // A question on its way was about the mail that was there before.
    let asking: Vec<AskId> = panel.chats.iter().filter_map(Chat::waiting).collect();
    panel.made = kept.iter().map(|chat| chat.id).max().unwrap_or(0);
    panel.saved = kept.iter().map(|chat| (ChatId(chat.id), 0)).collect();
    panel.chats = kept.into_iter().map(Chat::restored).collect();
    panel.shown = None;
    panel.aside = Aside::Nothing;
    panel.staying = None;
    panel.looked = None;
    for ask in asking {
        host.stop(ask);
    }
}

/// Lets go of the chats whose mail is gone: the message one is about deleted for good, or an
/// account whose mail one read removed. Looked for only once the mail has changed. True when
/// any went.
fn let_go<H: AssistantHost>(host: &mut H) -> bool {
    let (panel, store) = (host.panel(), host.store());
    let revision = store.revision();
    if panel.looked == Some(revision) {
        return false;
    }
    let gone: Vec<(ChatId, Option<AskId>)> =
        panel.chats.iter().filter(|chat| chat.is_orphaned(store)).map(|chat| (chat.id, chat.waiting())).collect();
    let panel = host.panel_mut();
    panel.looked = Some(revision);
    panel.chats.retain(|chat| !gone.iter().any(|&(id, _)| id == chat.id));
    for ask in gone.iter().filter_map(|&(_, ask)| ask) {
        host.stop(ask);
    }
    !gone.is_empty()
}

/// Has the panel show the chat about what is chosen now: the one the person was last in, another
/// message of its conversation open or not, or a new one; chats whose mail is gone are let go of
/// first. The app asks each time it polls. True when what the panel shows changed.
pub fn follow<H: AssistantHost>(host: &mut H) -> bool {
    let let_go = let_go(host);
    let (panel, selection) = (host.panel(), host.selection());
    if !host.shows_panel() {
        return false;
    }
    // A chat the person had stay is beside mail it isn't about until they choose other mail.
    let staying = match &panel.staying {
        Some(Staying::Beside(message)) => selection.open() == Some(*message),
        Some(Staying::Since(chosen)) => chosen == selection,
        None => false,
    };
    if panel.shown_chat().is_some_and(|chat| staying || is_about(chat, selection)) {
        return let_go;
    }
    let about = about(selection);
    let store = host.store();
    let known = panel.chats.iter().rposition(|chat| same(chat.about(), about.as_ref(), store));
    // The keyboard stays in the field as the chats change under it.
    let focused = panel.shown_chat().is_some_and(|chat| chat.field.focused);
    let panel = host.panel_mut();
    panel.show(known, about);
    if let Some(chat) = panel.shown_chat_mut() {
        chat.field.focused = focused;
    }
    true
}

/// The question the host was asked as `ask` has gone to the model, `left_out` messages not given
/// it. True when what the panel shows changed.
pub fn sent<H: AssistantHost>(host: &mut H, ask: AskId, left_out: usize) -> bool {
    step(host, ask, Event::Sent { ask, left_out })
}

/// The model wrote `more` of its answer to `ask`. True when what the panel shows changed.
pub fn wrote<H: AssistantHost>(host: &mut H, ask: AskId, more: &str) -> bool {
    step(host, ask, Event::Wrote { ask, more: more.to_owned() })
}

/// The model's whole answer to `ask`, or why there is none. True when what the panel shows
/// changed: an answer no chat waits for, its question stopped, changes nothing.
pub fn answered<H: AssistantHost>(host: &mut H, ask: AskId, answer: Result<String, Failure>) -> bool {
    step(host, ask, Event::Came { ask, answer })
}

fn step<H: AssistantHost>(host: &mut H, ask: AskId, event: Event) -> bool {
    let open = host.shows_panel();
    let panel = host.panel_mut();
    let shown = panel.shown;
    let Some(chat) = panel.waiting_mut(ask) else { return false };
    let (_, changed) = chat.step(event, format::now());
    changed && open && Some(chat.id) == shown
}

/// Opens the panel on the chat about what is chosen with `question` asked and `answer` given
/// already, for the person to go on from: the summary over the conversation, asked about further.
/// A chat that was gone on with already stays as it is.
pub fn follow_up<H: AssistantHost>(host: &mut H, question: &str, answer: &str) {
    if !open(host) {
        return;
    }
    if let Some(chat) = host.panel_mut().shown_chat_mut()
        && chat.exchanges().is_empty()
        && !chat.is_asking()
    {
        chat.keep(chat::Exchange::new(question.to_owned(), answer.to_owned(), 0, format::now()));
    }
}

/// Opens the panel on a chat of its own, about `about` and nothing else, and asks `question` in it,
/// where there is one: the person asked from a page that is about no mail. It stays beside what is
/// chosen until they choose other mail.
pub fn ask_afresh<H: AssistantHost>(host: &mut H, question: &str, about: Vec<Source>) {
    if !open(host) {
        return;
    }
    let chosen = host.selection().clone();
    let panel = host.panel_mut();
    panel.show(None, None);
    panel.staying = Some(Staying::Since(chosen));
    if let Some(chat) = panel.shown_chat_mut() {
        chat.field.focused = true;
    }
    for source in about {
        add_source(host, source);
    }
    ask(host, question);
}

/// Opens the panel on the chat about what is chosen and has it read `messages` too: one message
/// brings its whole conversation, several come as they are. The person asked from the messages'
/// menu.
pub fn add<H: AssistantHost>(host: &mut H, messages: &[MessageId]) {
    let source = match messages {
        [] => return,
        [one] => Source::Conversation(*one),
        several => Source::Messages { title: format!("{} messages", several.len()), messages: several.to_vec() },
    };
    if open(host) {
        add_source(host, source);
    }
}

/// Whether the file `part` of `message` is one a chat can read: the assistant is ready, and the
/// file is of a kind a model is given.
pub fn reads_file<H: AssistantHost>(host: &H, message: MessageId, part: &str) -> bool {
    host.assistant().offer() == Offer::Ready
        && Source::File { message, part: part.to_owned() }.file(host.store()).is_some()
}

/// Opens the panel on the chat about what is chosen and has it read the file `part` of `message`
/// too. The person asked from the file's menu.
pub fn add_file<H: AssistantHost>(host: &mut H, message: MessageId, part: &str) {
    if reads_file(host, message, part) && open(host) {
        add_source(host, Source::File { message, part: part.to_owned() });
    }
}

/// Opens the panel with a mention saying `typed` begun in its field, the mail that could mean
/// offered over it.
pub fn mention<H: AssistantHost>(host: &mut H, typed: &str) {
    if open(host) {
        adding::begin(host, typed);
    }
}

/// Opens the panel with the chats kept listed, to go back to one. Where none is kept, it opens
/// as ever.
pub fn show_history<H: AssistantHost>(host: &mut H) {
    if open(host) && host.panel().chats.iter().any(|chat| !chat.exchanges().is_empty()) {
        host.panel_mut().aside = Aside::History;
    }
}

/// Holds mail over the panel, as the pointer carrying it there does: the panel says it takes
/// what is let go on it. False when the panel isn't open on a chat.
pub fn hold_mail_over<H: AssistantHost>(host: &mut H) -> bool {
    let chatting = host.shows_panel() && host.panel().shown_chat().is_some();
    host.panel_mut().taking = chatting;
    chatting
}

/// Has the chat that shows read `source` too, unless it reads that mail already.
pub(crate) fn add_source<H: AssistantHost>(host: &mut H, source: Source) {
    let Some(id) = host.panel().shown else { return };
    // The chat is taken out to change it beside the store it reads.
    let Some(at) = host.panel().chats.iter().position(|chat| chat.id == id) else { return };
    let mut chat = host.panel_mut().chats.remove(at);
    chat.add(source, host.store());
    host.panel_mut().chats.insert(at, chat);
}

/// Takes the source at `at` out of what the chat that shows reads.
pub(crate) fn take_out<H: AssistantHost>(host: &mut H, at: usize) {
    if let Some(chat) = host.panel_mut().shown_chat_mut() {
        chat.take_out(at);
    }
}

/// Shows `message`, which an answer of the chat that shows cited, in the reader; the chat stays
/// beside it.
pub(crate) fn visit<H: AssistantHost>(host: &mut H, message: MessageId) {
    host.show(message);
    host.panel_mut().staying = Some(Staying::Beside(message));
}

/// Asks `question` in the chat that shows, about the mail it is about.
pub(crate) fn ask<H: AssistantHost>(host: &mut H, question: &str) {
    let question = question.trim();
    if question.is_empty() || host.assistant().offer() != Offer::Ready {
        return;
    }
    let Some(chat) = host.panel().shown_chat().filter(|chat| !chat.is_asking()) else { return };
    let (id, mut numbers) = (chat.id, chat.numbers().clone());
    let (store, setup, now) = (host.store(), host.assistant(), format::now());
    let reading = ore_ai::read(store, &chat.sources(), &mut numbers, now, &format::zone());
    let read: Vec<_> = (reading.messages().chain(reading.files.iter().map(|file| file.message)))
        .filter_map(|id| store.message(id))
        .map(|message| message.account)
        .collect();
    let writer = writer(store, chat.about());
    let asked = Asked {
        reading,
        question: Question {
            mail: String::new(),
            files: Vec::new(),
            said: chat.turns(question),
            style: writer
                .as_ref()
                .map(|writer| setup.style(ore_ai::style::kept_under(store, &writer.email)).to_owned())
                .unwrap_or_default(),
            writer: writer.map(|writer| writer.name).unwrap_or_default(),
            answer_in: setup.language,
            today: format::long_date(now),
        },
    };
    let ask = host.ask(asked);
    if let Some(chat) = host.panel_mut().chat_mut(id) {
        chat.numbered(numbers, read);
        chat.field.replace_text(String::new());
        chat.adding = adding::Adding::Idle;
        chat.step(Event::Asked { ask, question: question.to_owned() }, now);
    }
}

/// Asks what the person typed in the chat that shows.
pub(crate) fn ask_typed<H: AssistantHost>(host: &mut H) {
    let Some(typed) = host.panel().shown_chat().map(|chat| chat.field.text.clone()) else { return };
    ask(host, &typed);
}

/// Asks what `starter` asks in the chat that shows, in the language the person reads in: its
/// button's press.
pub fn start<H: AssistantHost>(host: &mut H, starter: Starter) {
    let question = starter.question(host.reads_in());
    ask(host, &question);
}

/// Stops waiting for the answer on its way in the chat that shows.
pub(crate) fn stop<H: AssistantHost>(host: &mut H) {
    let Some(chat) = host.panel_mut().shown_chat_mut() else { return };
    let (stop, _) = chat.step(Event::Stop, format::now());
    chat.field.focused = true;
    if let Some(ask) = stop {
        host.stop(ask);
    }
}

/// Asks the question that came to nothing again.
pub(crate) fn ask_again<H: AssistantHost>(host: &mut H) {
    let Some(chat::Phase::Failed { question, .. }) = host.panel().shown_chat().map(|chat| chat.phase.clone()) else {
        return;
    };
    ask(host, &question);
}

/// Begins a new chat about the mail the one that shows is about, a question on its way stopped.
/// The one that shows stays among the chats kept, where something was answered in it.
pub(crate) fn begin_again<H: AssistantHost>(host: &mut H) {
    stop(host);
    let panel = host.panel_mut();
    let Some(at) = panel.chats.iter().position(|chat| Some(chat.id) == panel.shown) else { return };
    let new = panel.next();
    let mut chat = panel.chats[at].begun_again(new);
    chat.field.focused = true;
    if panel.chats[at].exchanges().is_empty() {
        panel.chats.remove(at);
    } else {
        panel.chats[at].field.focused = false;
    }
    panel.chats.push(chat);
    panel.shown = Some(new);
    panel.aside = Aside::Nothing;
}

/// Who the person is in the chat about `about`: who they would answer its message as, or, with no
/// message to go by, who their first account sends as.
fn writer(store: &MailStore, about: Option<&Source>) -> Option<Address> {
    let anchor = match about {
        Some(Source::Conversation(open)) => store.message(*open),
        Some(Source::Messages { messages, .. }) => messages.iter().rev().find_map(|&id| store.message(id)),
        Some(Source::Person(_) | Source::Search(_) | Source::File { .. }) | None => None,
    };
    match anchor.and_then(|message| Some((message, store.account(message.account)?))) {
        Some((message, account)) => {
            let recipients: Vec<Address> = message.to.iter().chain(&message.cc).cloned().collect();
            Some(account.reply_sender(&recipients))
        }
        None => store.accounts().first().map(Account::address),
    }
}

/// The button beside the mail that opens the panel and closes it; none while the person chose no
/// provider. `shortcut` is how its key reads, where it has one.
pub fn button<H: AssistantHost>(host: &H, scheme: &Scheme, shortcut: Option<String>) -> Option<El> {
    let help = match host.assistant().offer() {
        Offer::Off => return None,
        Offer::Unready => "Finish setting up AI in Settings to ask about your mail",
        Offer::Ready => "Ask about this mail",
    };
    let mut button = IconButton::new(&icons::CHAT)
        .variant(IconButtonVariant::GhostMuted)
        .label("Ask in Chat")
        .help(help)
        .pressed(host.shows_panel())
        .on_press(|host: &mut H| toggle(host));
    if let Some(shortcut) = shortcut {
        button = button.shortcut(shortcut);
    }
    Some(button.build(&scheme.kit).key("assistant-button"))
}

/// What the panel puts in the bar over it: the list of the chats kept, and the button that begins
/// another, each once there is something for it to do. Their menus go into `layer`.
pub fn tools<H: AssistantHost>(host: &H, scheme: &Scheme, layer: &mut Vec<El>) -> El {
    panel::tools(host, &scheme.kit, layer)
}

/// The panel, filling the pane it shows in. Its menus go into `layer`.
pub fn view<H: AssistantHost>(host: &H, scheme: &Scheme, layer: &mut Vec<El>) -> El {
    panel::view(host, scheme, layer)
}

#[cfg(test)]
mod tests;
