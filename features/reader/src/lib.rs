//! The reader: the open message's conversation, oldest first, or, with several messages chosen, how
//! many there are; nothing, while none is, for the list to take the room. What can be done with the
//! chosen messages, one or several: file them (Archive, Junk, Trash, Move to…, back to the Inbox),
//! label them (Label as…, where mail has labels), snooze them until later (Snooze…), mark them, or
//! delete them for good once they are thrown away. Each is a [`MailIntent`] handed to
//! [`ReaderHost::apply`]; the reader never changes mail itself. The toolbar's buttons ([`actions`])
//! and the keys run the same [`Command`]s on the chosen messages, and a row's context menu runs
//! them on its messages ([`open_menu`]); `;` and `:` open up and close the whole conversation
//! ([`on_key`]). The toolbar ends with what is done with the open conversation as a whole.
//! Settings lists every key ([`shortcuts`]), and the menu bar offers what the keys do ([`offers`]).
//! A message is answered, or a draft gone on with, by a composer the app opens for it
//! ([`ReaderHost::compose_answer`], [`ReaderHost::edit_draft`]).
//!
//! The person reads a conversation as a thread, each message in full, or as a chat
//! ([`ConversationView::Chat`]): a bubble of what each message says itself, under the day it was
//! sent, theirs on one side and everyone else's on the other. They switch between the two over
//! the conversation, and the choice holds for every conversation after
//! ([`ReaderHost::choose_conversation_view`]), from the toolbar. Either copies as a Markdown transcript
//! ([`copy_as_markdown`]), either prints whole ([`print_all`]), and either is summed up by the assistant, once the person has set one
//! up, in a card above it ([`summarize`]).
//!
//! Each message's header leads with its sender's face: the logo of the company they write from
//! where the host has one ([`ReaderHost::logo`], for the faces shown: [`faces`]), else their
//! initials.
//!
//! Each message the reader opens comes in from the side the list holds it on, beside the one it
//! showed before ([`Arrival`]): a step up from below for one further down, down from above for one
//! further up, so stepping through mail reads as scrolling one long page of it. The toolbar's
//! actions stay put. Under Reduce Motion it only fades in.
//!
//! A body shows as its [`Document`], which the app reads from it off the UI thread, its text as
//! large as the person reads it ([`ReaderHost::text_scale`]). In either view, what a reply quotes
//! of the conversation and its sender's signature are trimmed, as Gmail trims them: three dots
//! stand in their place, and show them there. Pictures on the web wait for the
//! person to load them, a message at a time, unless they chose in Settings to load them (never in
//! Junk: [`RemoteContent`]), and a link that could mislead about where it goes is shown to them
//! before it opens.

#![forbid(unsafe_code)]

mod answer;
mod blocking;
mod body;
mod bubble;
mod card;
mod chat;
mod conversation;
mod files;
mod invitation;
mod labeling;
mod links;
mod menu;
mod offers;
mod scheduled;
mod several;
mod snoozing;
mod sorting;
mod summary;
mod toolbar;
mod transcript;
mod translation;
mod triage;
mod unsubscribing;
mod words;

use std::cmp::Reverse;
use std::collections::{HashMap, HashSet};

use jiff::tz::TimeZone;
use ore_ai::{AskId, Language, Setup};
use ore_calendar::Invitation;
use ore_calendar::event::{EventId, Response};
use ore_calendar::invitation::Standing;
use ore_core::chat::{ChatOrder, ConversationView};
use ore_core::document::{Color, ColorScheme, Href, LinkCheck, RemoteContent, SourceId};
use ore_core::open_conversation::{self, Effect, Event};
use ore_core::selection::Rows;
use ore_core::{
    AccountId, Address, Answer, Document, MailIntent, MailStore, Message, MessageId, OpenConversation, Scope,
    Selection, ServerError, Tabs, Unsubscribe,
};
use ore_ui::face::Face;
use ore_ui::keys::{Press, ShortcutGroup};
use ore_ui::prose::TextScale;
use ore_ui::{Scheme, motion, widgets};
use rune::{Edge, El, Image, NativeView, PointerPress, Tx, col};

pub use ore_page::Picture;

use chat::Chat;
use files::{FileCheck, FileMenu};
use menu::MessagesMenu;
use summary::Summary;
use transcript::Transcript;
use translation::Translations;

pub use answer::answer;
pub use conversation::expand_all;
pub use files::{FileState, ask_before_opening};
pub use links::press as follow_link;
pub use menu::open_menu;
pub use offers::{Act, act, offers};
pub use snoozing::open_at as open_snooze_menu;
pub use summary::{poll as poll_summary, summarize, summarize_message, summarized};
pub use toolbar::actions;
pub use transcript::{copy_as_markdown, poll as poll_transcript, print_all};
pub use translation::{poll as poll_translations, translate_conversation, translated};
pub use triage::{Command, ask, run, run_on};

/// What the reader needs from the app that embeds it.
pub trait ReaderHost: 'static {
    fn store(&self) -> &MailStore;
    /// What the list beside the reader shows: a message moved out of the mailbox open there
    /// leaves it, labels and all.
    fn scope(&self) -> Scope;
    /// The rows chosen in the list: the one open, or several.
    fn selection(&self) -> &Selection;
    /// Whether a row of the list is a conversation rather than a message.
    fn conversations(&self) -> bool;
    /// Which categories have tabs of their own over an inbox's rows: mail in an Inbox moves
    /// among them (Move to Tab).
    fn tabs(&self) -> Tabs;
    /// The messages what is chosen in the list, `chosen`, stands for, each once: each message
    /// alone, or, while the list is by conversation, every message the list shows of the
    /// conversation each is of. What is done to them is done to all of these.
    fn stood_for(&self, chosen: &[MessageId]) -> Vec<MessageId>;
    /// What the rows of `chosen` show, each whole, each message once: each message alone, or, while
    /// the list is by conversation, the whole conversation each lies in. A row reads unread, flagged
    /// or important while any message it shows is.
    fn whole_rows(&self, chosen: &[MessageId]) -> Vec<Vec<MessageId>>;
    /// Whether pictures on the web load before the person asks, as they chose in Settings.
    fn remote_content(&self) -> RemoteContent;
    /// Whether single keys act, as the person chose in Settings: tooltips name them only then.
    fn single_keys(&self) -> bool;
    /// How large the person reads what messages say.
    fn text_scale(&self) -> TextScale;
    /// How the person reads a conversation: as a thread, or as a chat.
    fn conversation_view(&self) -> ConversationView;
    /// Which end of a chat the newest message is at, as the person chose in Settings.
    fn chat_order(&self) -> ChatOrder;
    /// Reads every conversation as `view` from now on, the person having switched to it: the host
    /// keeps the choice between launches.
    fn choose_conversation_view(&mut self, view: ConversationView);
    /// Carries out `intent` on the messages it names and no others.
    fn apply(&mut self, intent: MailIntent, tx: &mut Tx);
    /// Carries out `intent` on the rows its messages stand for: on them, and as far into the
    /// conversation each lies in as what it does goes ([`MailStore::reach`]).
    fn apply_to_rows(&mut self, intent: MailIntent, tx: &mut Tx);
    fn reader(&self) -> &Reader;
    fn reader_mut(&mut self) -> &mut Reader;
    /// How far `message`'s body has come, for the reader to show.
    fn reading(&self, message: MessageId) -> Reading<'_>;
    /// How far picture `source` of `message`'s document has come.
    fn picture(&self, message: MessageId, source: SourceId) -> Picture<'_>;
    /// How `message`'s page shows as its sender laid it out, once the reader has placed it
    /// ([`ReaderHost::place_original`]).
    fn original(&self, message: MessageId) -> OriginalView<'_>;
    /// The reader placed `message`'s page as its sender laid it out, as `place` says: the app
    /// makes it ready there, and keeps it while the message shows.
    fn place_original(&mut self, message: MessageId, place: OriginalPlace);
    /// Opens `href`, a link the person chose to follow.
    fn open_link(&mut self, href: &Href, tx: &mut Tx);
    /// How to leave the list `message` came from, once its body came and names one.
    fn unsubscribe(&self, message: MessageId) -> Option<&Unsubscribe>;
    /// Leaves the list `message` came from, the way it names: the person said to.
    fn unsubscribe_from(&mut self, message: MessageId, tx: &mut Tx);
    /// Opens `message`'s file `part` in the app the system opens its kind with: the person chose
    /// to, and was asked first where it could harm them.
    fn open_file(&mut self, message: MessageId, part: &str, tx: &mut Tx);
    /// Asks the person where to save `message`'s file `part`, and saves it there.
    fn save_file(&mut self, message: MessageId, part: &str, tx: &mut Tx);
    /// What is under way with `message`'s file `part`.
    fn file_state(&self, message: MessageId, part: &str) -> FileState;
    /// Prints `messages`, a conversation oldest first, whose bodies are here or not to be had.
    fn print(&mut self, messages: Vec<MessageId>, tx: &mut Tx);
    /// Asks the person where to save `message`, and saves its source there, as its server keeps
    /// it.
    fn download_message(&mut self, message: MessageId, tx: &mut Tx);
    /// Starts a message carrying `messages` as files, their sources as their servers keep them.
    fn forward_as_attachment(&mut self, messages: Vec<MessageId>, tx: &mut Tx);
    /// Blocks `email` for `account`, so mail from it to the account goes to Junk as it comes, or
    /// unblocks it; and tells the person so.
    fn block_sender(&mut self, account: AccountId, email: &str, blocked: bool);
    /// Opens the way to make a filter for mail like `message`: from its sender, to start with.
    fn filter_like(&mut self, message: MessageId);
    /// Opens a composer answering `message` as `answer` says: to its sender, to everyone it went
    /// to, or on to someone else.
    fn compose_answer(&mut self, message: MessageId, answer: Answer);
    /// Opens a composer going on with `message`, a draft.
    fn edit_draft(&mut self, message: MessageId);
    /// Whether a message is being written where the window docks what is written, over the foot
    /// of the reader: the bar that offers to start one stands aside for it.
    fn covers_foot(&self) -> bool;
    /// What is being written under the conversation the reader shows, oldest first: an answer to
    /// one of its messages, which the reader lays under the last of them, as Gmail does. None
    /// while none is.
    fn answer_here(&self, scheme: &Scheme, layer: &mut Vec<El>) -> Option<El>;
    /// Where `message`, a draft, is being written for the person to see: none while it isn't. The
    /// reader shows such a draft once, where it is written.
    fn written_in(&self, message: MessageId) -> Option<WrittenIn>;
    /// Tries again for `message`'s body, which its server couldn't give.
    fn download_again(&mut self, message: MessageId);
    /// Opens the way to sign `account` in again, whose server no longer lets Ore download its
    /// mail: its password, or its service's page. Once it signs in, the bodies its server
    /// couldn't give come on their own.
    fn reconnect(&mut self, account: AccountId);
    /// The logo of the company `email` writes from, where one is to be had and the person shows
    /// them: a message from it shows it in place of the sender's initials.
    fn logo(&self, email: &str) -> Option<&Image>;
    /// The invitation `message` carries, read, and where it stands on the person's calendars:
    /// none while it is being read, or when the message carries none Ore can read.
    fn invitation(&self, message: MessageId) -> Option<Invited<'_>>;
    /// Answers an invitation with `response` on the person's calendar, on event `target`.
    fn answer_invitation(&mut self, target: EventId, response: Response);
    /// The assistant as the person set it up: what the reader offers of it, and the language
    /// they read in.
    fn assistant(&self) -> &Setup;
    /// Asks the assistant to sum up `mail`, the open conversation written out, off the UI thread,
    /// as the request it gives back; hands the answer back with [`summarized`].
    fn summarize(&mut self, mail: String) -> AskId;
    /// The language the person reads in, which mail is translated into: the one they named in
    /// Settings, else their system's.
    fn reads_in(&self) -> Language;
    /// Asks the assistant to say `text`, what a message says, in `to`, off the UI thread, as the
    /// request it gives back; hands the answer back with [`translated`].
    fn translate(&mut self, text: String, to: Language) -> AskId;
    /// Goes on from `summary`, the open conversation summed up, in the assistant's chat beside the
    /// mail: it is the first thing said there, for the person to ask further.
    fn follow_up(&mut self, summary: String);
    /// Whether the window works in tabs: a conversation is offered one of its own only then.
    fn has_tabs(&self) -> bool;
    /// Opens `message` in a tab of its own.
    fn open_in_tab(&mut self, message: MessageId);
    /// Has the assistant's chat beside the mail read `messages` too, opening it: the person
    /// asked from the messages' menu.
    fn add_to_assistant(&mut self, messages: &[MessageId]);
    /// Has the assistant's chat beside the mail read `message`'s file `part` too, opening it: the
    /// person asked from the file's menu.
    fn add_file_to_assistant(&mut self, message: MessageId, part: &str);
    /// Opens Settings on AI, for the person to finish setting the assistant up.
    fn set_up_assistant(&mut self);
}

/// An invitation a message carries, as the card above what the message says shows it.
#[derive(Clone, Copy, Debug)]
pub struct Invited<'a> {
    pub invitation: &'a Invitation,
    /// Where it stands on the person's calendars.
    pub standing: &'a Standing,
    /// The person's zone, its times shown in.
    pub zone: &'a TimeZone,
}

/// Where a draft is being written.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WrittenIn {
    /// Under the conversation it answers, where the reader lays it ([`ReaderHost::answer_here`]).
    Reader,
    /// Over the window, or in its corner.
    Elsewhere,
}

/// How far a message's body has come.
#[derive(Clone, Copy, Debug)]
pub enum Reading<'a> {
    /// On its way from the disk or its server, or being read: nothing shows for the moment that
    /// mostly takes, so the page doesn't jump from the preview to the body; a loader once it
    /// takes longer.
    Pending,
    /// Read: its page shows.
    Read(&'a Document),
    /// Not to be had (on no server Ore reaches, or not readable): its preview stands in.
    Unavailable,
    /// Its server couldn't give it, for this reason: its preview stands in, under why and the
    /// way to have it after all: trying again, or reconnecting an account its server no longer
    /// lets in.
    Failed(&'a ServerError),
}

/// How a message's page shows as its sender laid it out, in a web view the app keeps for it.
#[derive(Clone, Copy, Debug)]
pub enum OriginalView<'a> {
    /// Not at all, not yet or not on this page: the reader draws the page.
    Drawn,
    /// Loading in `0`, which the reader places where the page goes, under its drawing of it
    /// until it shows.
    Loading(&'a NativeView),
    /// Laid out in `view`, `height` points tall.
    Shown { view: &'a NativeView, height: f32 },
}

/// Where the reader placed a message's page as its sender laid it out, and how it reads there.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct OriginalPlace {
    /// The colour scheme of the window it shows in.
    pub window: ColorScheme,
    /// What the page is written on where it sets nothing, as the reader draws it.
    pub paper: Color,
    /// Its words' colour where it sets none, as the reader draws them.
    pub ink: Color,
    /// Its words' size where it sets none, in points before the person's text scale.
    pub text_size: f32,
    /// Where it is in the window, in points: its left, top, width and height.
    pub frame: [f32; 4],
}

impl<'a> Reading<'a> {
    /// The page, once read.
    pub fn document(self) -> Option<&'a Document> {
        match self {
            Self::Read(document) => Some(document),
            Self::Pending | Self::Unavailable | Self::Failed(_) => None,
        }
    }
}

/// The reader's own state.
#[derive(Clone, Debug, Default)]
pub struct Reader {
    /// Which messages of the open conversation are new to the person.
    conversation: OpenConversation,
    /// The messages of the open conversation the person opened up (true) or closed (false). The
    /// rest show as they start (see `fold`), and all are forgotten when the reader leaves the
    /// conversation.
    opened: HashMap<MessageId, bool>,
    /// The messages of the open conversation whose trimmed content the person shows: the history
    /// they quote and their signatures, under the pill that trims them. Forgotten, as `opened`
    /// is, when the reader leaves the conversation.
    untrimmed: HashSet<MessageId>,
    /// The messages whose pictures on the web the person asked to load.
    remote_images: HashSet<MessageId>,
    /// What the reader is asking of the person, over the window.
    asking: Option<Asking>,
    /// Where the message it shows came in from.
    arrival: Arrival,
    /// The open conversation as a chat: how far the person unfolded its bubbles, and which are
    /// on screen.
    chat: Chat,
    /// Where copying the open conversation as Markdown stands.
    transcript: Transcript,
    /// Where the open conversation's summary stands.
    summary: Summary,
    /// The messages read in the person's language: kept from one conversation to the next.
    translations: Translations,
}

/// Where a message the reader opens comes in from: the side of the one it showed before that the
/// list holds it on.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Arrival {
    /// Where it rests, at once: the reader showed no message before, or one whose place it takes, as
    /// when that was filed away, or the list has no place for both.
    #[default]
    InPlace,
    /// Up from below: it is further down the list than the one before.
    FromBelow,
    /// Down from above: it is further up the list.
    FromAbove,
}

impl Arrival {
    /// Where `next` comes in from after `shown`, the message the reader showed, as `rows`, the
    /// list's, hold them.
    pub fn between(shown: Option<MessageId>, next: MessageId, rows: &Rows) -> Self {
        match shown.and_then(|shown| rows.around(shown)) {
            Some((_, below)) if below.contains(&next) => Self::FromBelow,
            Some((above, _)) if above.contains(&next) => Self::FromAbove,
            _ => Self::InPlace,
        }
    }

    /// The edge it comes in from, none in place.
    fn edge(self) -> Option<Edge> {
        match self {
            Self::InPlace => None,
            Self::FromBelow => Some(Edge::Bottom),
            Self::FromAbove => Some(Edge::Top),
        }
    }
}

/// What the reader asks of the person, one thing at a time.
#[derive(Clone, Debug, PartialEq)]
enum Asking {
    /// Whether to open a link that could mislead them.
    OpenLink(LinkCheck),
    /// Whether to open a file that could harm them.
    OpenFile(FileCheck),
    /// What to do with a file: its context menu is open.
    FileMenu(FileMenu),
    /// Where to move the chosen messages, whichever they are when the person says: the Move to…
    /// menu is open.
    MoveTo,
    /// Which labels the chosen messages wear: the Label as… menu is open.
    LabelAs,
    /// Until when to snooze the chosen messages: the Snooze menu is open.
    Snooze,
    /// Until when to snooze these messages, a row's: its Snooze menu is open, under its button.
    SnoozeAt(Vec<MessageId>, PointerPress),
    /// Whether to delete these messages for good.
    DeleteForever(Vec<MessageId>),
    /// What to do with messages in the list: their context menu is open.
    Menu(MessagesMenu),
    /// Whether to leave the list this message came from.
    Unsubscribe(MessageId),
}

impl Reader {
    /// The link waiting for the person's word, if one is.
    pub fn link_check(&self) -> Option<&LinkCheck> {
        match &self.asking {
            Some(Asking::OpenLink(check)) => Some(check),
            _ => None,
        }
    }

    /// Where `message`'s file `part` has its context menu open, if it has.
    fn file_menu(&self, message: MessageId, part: &str) -> Option<PointerPress> {
        match &self.asking {
            Some(Asking::FileMenu(menu)) => menu.at_if_of(message, part),
            _ => None,
        }
    }

    /// The messages a context menu is open on, none while none is: the list outlines their rows.
    pub fn menu_messages(&self) -> &[MessageId] {
        match &self.asking {
            Some(Asking::Menu(menu)) => menu.outlined(),
            _ => &[],
        }
    }

    /// Whether the reader is asking the person something over the window: whether to open a
    /// link or a file, what to do with a file or with messages, where to move them, whether to
    /// delete them.
    pub fn is_asking(&self) -> bool {
        self.asking.is_some()
    }

    /// Stops asking whatever it asks: the person answered, or turned it down.
    pub fn stop_asking(&mut self) {
        self.asking = None;
    }

    /// Leaves what it showed, for several messages, for none, or for one that shows in place. What
    /// it asked about what it showed ends, and the next conversation shows as it starts: what the
    /// person opened up or closed in this one, and the trimmed content they showed, is forgotten.
    /// Pictures they chose to load stay loaded, and messages translated stay translated.
    pub fn leave(&mut self) {
        self.open(Arrival::InPlace);
    }

    /// Leaves what it showed for another message, which comes in as `arrival` says.
    pub fn open(&mut self, arrival: Arrival) {
        self.asking = None;
        self.conversation = OpenConversation::Unmet;
        self.opened.clear();
        self.untrimmed.clear();
        self.chat.leave();
        self.transcript = Transcript::Idle;
        self.summary = Summary::Idle;
        self.translations.leave();
        self.arrival = arrival;
    }

    /// What the person knows of the open conversation, for them to take it up again later.
    pub fn conversation(&self) -> &OpenConversation {
        &self.conversation
    }

    /// Shows the conversation now open as the person left it, knowing of it what `conversation` says.
    pub fn take_up(&mut self, conversation: OpenConversation) {
        self.conversation = conversation;
    }

    /// Moves what the person knows of the open conversation on by `event`: what they see of it for
    /// the first time is the host's to read.
    pub fn follow(&mut self, event: Event) -> Effect {
        open_conversation::step(&mut self.conversation, event)
    }

    /// Calls each message it knows something of as `now` calls it: one that gave way to another goes
    /// on showing as it did, under that one's id (`MailStore::goes_on_as`).
    pub fn rename(&mut self, now: impl Fn(MessageId) -> MessageId) {
        self.conversation = self.conversation.renamed(&now);
        self.opened = self.opened.drain().map(|(message, opened)| (now(message), opened)).collect();
        self.untrimmed = self.untrimmed.drain().map(&now).collect();
        self.remote_images = self.remote_images.drain().map(&now).collect();
        self.chat.rename(&now);
        self.transcript.rename(&now);
        self.summary.rename(&now);
        self.translations.rename(&now);
    }

    /// Lets the message it shows rest where it came to: shown anew, as when the window turns back
    /// to the mail, it shows in place rather than coming in again.
    pub fn rest(&mut self) {
        self.arrival = Arrival::InPlace;
    }

    /// Whether `message` shows what its body trims: the history it quotes and its signature.
    fn shows_trimmed(&self, message: MessageId) -> bool {
        self.untrimmed.contains(&message)
    }

    /// Shows what `message`'s body trims, under the three dots that stand in its place, or trims
    /// it again: the dots' press.
    pub fn turn_trimmed(&mut self, message: MessageId) {
        if !self.untrimmed.remove(&message) {
            self.untrimmed.insert(message);
        }
    }

    fn load_remote_images(&mut self, message: MessageId) {
        self.remote_images.insert(message);
    }

    /// Whether `message` of the open conversation is new to the person: it was unread as they opened
    /// the conversation, or came into it since.
    fn is_new(&self, message: MessageId) -> bool {
        self.conversation.is_new(message)
    }

    /// How `message` shows in the conversation of `open`, the message open in the reader: that
    /// one in full, always; the others in full where they are new to the person and as a line where
    /// they aren't, however they are marked meanwhile, until the person opens one up or closes it.
    fn fold(&self, message: MessageId, open: MessageId) -> Fold {
        if message == open {
            return Fold::Open;
        }
        if self.opened.get(&message).copied().unwrap_or(self.is_new(message)) { Fold::OpenedUp } else { Fold::Closed }
    }

    fn set_opened(&mut self, message: MessageId, opened: bool) {
        self.opened.insert(message, opened);
    }
}

/// How a message of the open conversation shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Fold {
    /// The message open in the reader: in full, always.
    Open,
    /// Another, in full, until the person closes it.
    OpenedUp,
    /// Another, as one line, until the person opens it up.
    Closed,
}

/// Whether `message`'s pictures on the web load: once the person asks, or before that when they
/// chose so in Settings and the message isn't in Junk. Loading them tells the sender when and where
/// the message was read.
pub fn loads_remote_images<H: ReaderHost>(host: &H, message: MessageId) -> bool {
    let store = host.store();
    host.reader().remote_images.contains(&message)
        || store.message(message).is_some_and(|m| host.remote_content().loads_unasked(store.is_junk(m)))
}

/// The messages the reader shows in full, whose bodies the app reads into documents: the open
/// conversation's messages that are opened up, oldest first; as a chat, the bubbles on screen and
/// near it; the whole conversation while it is being copied as Markdown, printed or summed up;
/// and those of it being summed up alone or translated.
pub fn shown<H: ReaderHost>(host: &H) -> Vec<MessageId> {
    let Some(open) = host.selection().open() else { return Vec::new() };
    let conversation = conversation::messages(host, open);
    let summed = summary::gathering(host, open);
    if transcript::gathering(host, open) || summed == conversation {
        return conversation;
    }
    let mut shown: Vec<MessageId> = if host.conversation_view() == ConversationView::Chat {
        chat::shown(host, open)
    } else {
        conversation.iter().copied().filter(|&id| host.reader().fold(id, open) != Fold::Closed).collect()
    };
    // A summary and a translation read what their messages say, shown in full or not.
    for message in summed.into_iter().chain(host.reader().translations.gathering()) {
        if conversation.contains(&message) && !shown.contains(&message) {
            shown.push(message);
        }
    }
    shown
}

/// The addresses of the senders whose faces the reader shows, for the host to have their logos
/// ready ([`ReaderHost::logo`]): every message of the open conversation, open or closed, or the
/// newest of several chosen, on top of their stack.
pub fn faces<H: ReaderHost>(host: &H) -> Vec<&str> {
    let store = host.store();
    let messages = match host.selection() {
        Selection::None | Selection::Closed(_) => Vec::new(),
        Selection::One(open) => {
            conversation::messages(host, *open).into_iter().filter_map(|id| store.message(id)).collect()
        }
        Selection::Several(_) => chosen(host).into_iter().take(1).collect(),
    };
    messages.into_iter().map(|message| message.from.email.as_str()).collect()
}

/// The face of `message`'s sender, `size` points across ([`face_of`]).
pub(crate) fn face<H: ReaderHost>(host: &H, message: &Message, size: f32, scheme: &Scheme) -> El {
    face_of(host, &message.from, size, scheme)
}

/// The face of `person`, `size` points across: the logo of the company they write from where the
/// host has one, else their initials in their own colour.
pub(crate) fn face_of<H: ReaderHost>(host: &H, person: &Address, size: f32, scheme: &Scheme) -> El {
    let logo = host.logo(&person.email);
    Face::new(&person.initials()).tint(scheme.tint_of(&person.email)).logo(logo).size(size).build(scheme)
}

/// What the reader shows: the open message's conversation, coming in as it arrived
/// ([`Arrival`]), with the answer being written under it ([`ReaderHost::answer_here`]) or else
/// under the bar that answers it; or how many messages are chosen. What it showed before goes at
/// once. Nothing while no message is chosen: the host shows what it will in the reader's place.
/// What the answer lays over the window goes into `layer`.
pub fn view<H: ReaderHost>(host: &H, scheme: &Scheme, layer: &mut Vec<El>) -> Option<El> {
    let frame = motion::stepping(col().key("reader").w_full().h_full());
    let shown = match host.selection() {
        Selection::None | Selection::Closed(_) => return None,
        Selection::One(open) => match host.store().message(*open) {
            Some(message) => {
                let answering = host.answer_here(scheme, layer);
                let foot = answer::foot(host, message, answering.is_some(), scheme);
                let page = conversation::view(host, message, answering, scheme)
                    .transition(motion::step_in(host.reader().arrival.edge()));
                return Some(frame.child(page).child(foot));
            }
            // Gone from the store while it was open: deleted from another device, say.
            None => widgets::empty_state(&scheme.kit, "Message unavailable", "It has been deleted."),
        },
        Selection::Several(_) => several::view(host, scheme),
    };
    Some(frame.child(shown))
}

/// Does what `press` does in the reader, while nothing takes typing: `;` opens up every message
/// of the conversation and `:` closes them, r, a and f (or ⌘R, ⇧⌘R and ⇧⌘F) answer the open
/// message, and the rest run a [`Command`] on the chosen messages: e archives, ⌫ moves to Trash.
/// False when it does nothing.
pub fn on_key<H: ReaderHost>(host: &mut H, press: Press<'_>, tx: &mut Tx) -> bool {
    offers::act_for(press, tx).is_some_and(|found| act(host, found, tx))
}

/// The reader's keys, as Settings lists them: filing and marking the chosen messages, answering
/// the open one, and opening up and closing its conversation.
pub fn shortcuts() -> [ShortcutGroup; 3] {
    [
        ShortcutGroup { title: "Messages", shortcuts: triage::shortcuts() },
        ShortcutGroup { title: "Answering", shortcuts: answer::shortcuts() },
        ShortcutGroup { title: "Conversation", shortcuts: conversation::shortcuts() },
    ]
}

/// What the reader lays over the window: the question whether to open a link or a file that
/// could harm the person, a file's or messages' context menu, the Move to… menu, the question
/// whether to delete messages for good. The app mounts them above everything else.
pub fn overlays<H: ReaderHost>(host: &H, scheme: &Scheme, layer: &mut Vec<El>) {
    links::dialog(host, scheme, layer);
    files::overlays(host, scheme, layer);
    menu::overlay(host, scheme, layer);
    snoozing::overlay(host, scheme, layer);
    triage::overlays(host, scheme, layer);
    unsubscribing::dialog(host, scheme, layer);
}

/// The messages the chosen rows stand for ([`stood_for`]) still in the store, newest first, as the
/// list shows them.
pub(crate) fn chosen<H: ReaderHost>(host: &H) -> Vec<&Message> {
    newest_first(host.store(), stood_for(host, host.selection().messages()))
}

/// The messages what is chosen, `chosen`, stands for ([`ReaderHost::stood_for`]).
pub(crate) fn stood_for<H: ReaderHost>(host: &H, chosen: impl IntoIterator<Item = MessageId>) -> Vec<MessageId> {
    host.stood_for(&chosen.into_iter().collect::<Vec<_>>())
}

/// What the rows of `messages` show, each whole ([`ReaderHost::whole_rows`]) and newest first.
pub(crate) fn whole_rows<'a, H: ReaderHost>(host: &'a H, messages: &[&Message]) -> Vec<Vec<&'a Message>> {
    let ids: Vec<MessageId> = messages.iter().map(|m| m.id).collect();
    host.whole_rows(&ids).into_iter().map(|row| newest_first(host.store(), row)).collect()
}

/// Those of `messages` still in `store`, newest first, as the list shows them.
pub(crate) fn newest_first(store: &MailStore, messages: impl IntoIterator<Item = MessageId>) -> Vec<&Message> {
    let mut found: Vec<&Message> = messages.into_iter().filter_map(|id| store.message(id)).collect();
    found.sort_unstable_by_key(|m| Reverse((m.received, m.id)));
    found
}

#[cfg(test)]
mod tests;
