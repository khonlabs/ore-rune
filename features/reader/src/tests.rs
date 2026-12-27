use std::collections::HashMap;
use std::sync::{Arc, mpsc};
use std::time::Duration;

use ore_core::document::{
    Atom, Block, Extent, Image as Placed, ImageSource, Item, Length, LinkSpan, List, ListKind, Look, RemoteContent,
    Space, Text,
};
use ore_core::open_conversation::Held;
use ore_core::{Action, Attachments, Gathering, MailStore, NewMessage, Scope, Selection, Unsubscribe, fixture};
use ore_ui::{Contrast, PaneStyle, Theme, prose};
use rune::memo::MemoVerifyMode;
use rune::{Cx, Env, ImageCache, Key, KeyEvent, Mods, Runtime};

use super::*;
use crate::summary::Summed;

/// How far a page has come in its web view, `height` points tall once that is known.
#[derive(Clone, Copy, Debug)]
pub(crate) enum InWebView {
    Loading(Option<f32>),
    Shown(f32),
}

pub(crate) struct Host {
    pub(crate) theme: Theme,
    /// Drawn in the dark appearance.
    pub(crate) dark: bool,
    pub(crate) store: MailStore,
    pub(crate) scope: Scope,
    pub(crate) selection: Selection,
    pub(crate) remote_content: RemoteContent,
    pub(crate) single_keys: bool,
    /// The keys the person changed.
    pub(crate) keymap: Keymap,
    /// Whether the list's rows are conversations.
    pub(crate) conversations: bool,
    /// The tabs over an inbox's rows.
    pub(crate) tabs: ore_core::Tabs,
    pub(crate) text_scale: TextScale,
    pub(crate) conversation_view: ConversationView,
    pub(crate) chat_order: ChatOrder,
    pub(crate) reader: Reader,
    /// Each body that came, read or found unreadable; the rest are on their way.
    pub(crate) bodies: HashMap<MessageId, Option<Document>>,
    pictures: HashMap<(MessageId, SourceId), Image>,
    /// Every picture that will come has: the rest can't be shown.
    settled: bool,
    /// The links followed, in turn.
    pub(crate) opened: Vec<Href>,
    /// The files opened, each as `(message, part)`.
    pub(crate) opened_files: Vec<(MessageId, String)>,
    /// The files the person asked to save.
    pub(crate) saved_files: Vec<(MessageId, String)>,
    /// The messages whose files the person asked to save together, each time.
    pub(crate) saved_all: Vec<MessageId>,
    /// What is under way with files.
    pub(crate) files: HashMap<(MessageId, String), FileState>,
    /// The composers asked for, each answering a message.
    pub(crate) answers: Vec<(MessageId, Answer)>,
    /// The drafts asked to be gone on with.
    pub(crate) edited: Vec<MessageId>,
    /// Whether a message is being written over the foot of the reader.
    pub(crate) covering: bool,
    /// Whether an answer is being written under the conversation the reader shows.
    pub(crate) answering: bool,
    /// The drafts being written, each with where.
    pub(crate) written: HashMap<MessageId, WrittenIn>,
    /// The bodies their servers couldn't give, each with why.
    pub(crate) failed: HashMap<MessageId, ServerError>,
    /// The bodies the person asked for again.
    pub(crate) asked_again: Vec<MessageId>,
    /// The accounts the person asked to sign in again, in turn.
    pub(crate) reconnected: Vec<AccountId>,
    /// The logos the host has, by the address of who writes from their company.
    pub(crate) logos: HashMap<String, Image>,
    /// The invitations messages carry, read, with where each stands on the person's calendars.
    pub(crate) invitations: HashMap<MessageId, (Invitation, Standing)>,
    /// The person's zone.
    pub(crate) zone: TimeZone,
    /// The invitations answered, each as the event answered and the answer.
    pub(crate) answered: Vec<(EventId, Response)>,
    /// The assistant, as set up.
    pub(crate) assistant: ore_ai::Setup,
    /// The conversations sent to be summed up, in turn, each as it went.
    pub(crate) summaries: Vec<String>,
    /// How many times the person was sent to finish setting the assistant up.
    pub(crate) set_up: usize,
    /// The summaries taken to the assistant's chat to ask about further.
    pub(crate) followed_up: Vec<String>,
    /// Whether the window works in tabs.
    pub(crate) window_tabs: bool,
    /// The messages opened in tabs of their own.
    pub(crate) opened_in_tabs: Vec<MessageId>,
    /// The messages added to what the assistant's chat reads, each time they were.
    pub(crate) added_to_assistant: Vec<Vec<MessageId>>,
    pub(crate) files_added_to_assistant: Vec<(MessageId, String)>,
    /// How to leave the list each message came from, as its body names it.
    pub(crate) unsubscribes: HashMap<MessageId, Unsubscribe>,
    /// The messages whose lists the person said to leave, in turn.
    pub(crate) unsubscribed: Vec<MessageId>,
    /// What was sent to be translated, each with the language it goes into; the request of the
    /// one at `n` is `AskId(1001 + n)`.
    pub(crate) translating: Vec<(String, ore_ai::Language)>,
    /// The conversations printed, in turn.
    pub(crate) printed: Vec<Vec<MessageId>>,
    /// What shows the mail its senders designed.
    pub(crate) renderer: Renderer,
    /// The web views pages are in, each as far as it has come.
    pub(crate) web_views: HashMap<MessageId, (rune::NativeView, InWebView)>,
    /// Each place a page was given for a web view to show it, in turn.
    pub(crate) placed: Vec<(MessageId, WebPagePlace)>,
    /// The messages the person asked to download.
    pub(crate) downloaded: Vec<MessageId>,
    /// The messages forwarded as files, each time.
    pub(crate) forwarded_attached: Vec<Vec<MessageId>>,
    /// The messages the person asked to make a filter like.
    pub(crate) filters_like: Vec<MessageId>,
}

impl Host {
    /// The rows the list shows of the open scope, as the app's list gathers them.
    fn rows(&self) -> Gathering {
        let listed = self.store.messages_in(self.scope);
        if self.conversations { self.store.gather(&listed) } else { self.store.gather_by_message(&listed) }
    }
}

impl ReaderHost for Host {
    fn store(&self) -> &MailStore {
        &self.store
    }

    fn scope(&self) -> Scope {
        self.scope
    }

    fn selection(&self) -> &Selection {
        &self.selection
    }

    fn remote_content(&self) -> RemoteContent {
        self.remote_content
    }

    fn keyboard(&self) -> Keyboard<'_> {
        Keyboard { keymap: &self.keymap, single_keys: self.single_keys }
    }

    fn conversations(&self) -> bool {
        self.conversations
    }

    fn tabs(&self) -> ore_core::Tabs {
        self.tabs
    }

    fn stood_for(&self, chosen: &[MessageId]) -> Vec<MessageId> {
        self.rows().stood_for(&self.store, chosen.iter().copied())
    }

    fn whole_rows(&self, chosen: &[MessageId]) -> Vec<Vec<MessageId>> {
        self.rows().whole_rows(&self.store, chosen.iter().copied())
    }

    fn text_scale(&self) -> TextScale {
        self.text_scale
    }

    fn conversation_view(&self) -> ConversationView {
        self.conversation_view
    }

    fn chat_order(&self) -> ChatOrder {
        self.chat_order
    }

    fn choose_conversation_view(&mut self, view: ConversationView) {
        self.conversation_view = view;
    }

    fn apply(&mut self, intent: MailIntent) {
        self.store.apply(&intent, fixture::DAY0).unwrap();
    }

    fn apply_to_rows(&mut self, intent: MailIntent) {
        let reached = self.rows().reach(&self.store, &intent.action, &intent.messages);
        self.apply(MailIntent::new(intent.action, reached));
    }

    fn reader(&self) -> &Reader {
        &self.reader
    }

    fn reader_mut(&mut self) -> &mut Reader {
        &mut self.reader
    }

    fn reading(&self, message: MessageId) -> Reading<'_> {
        if let Some(why) = self.failed.get(&message) {
            return Reading::Failed(why);
        }
        match self.bodies.get(&message) {
            Some(Some(document)) => Reading::Read(document),
            Some(None) => Reading::Unavailable,
            None => Reading::Pending,
        }
    }

    fn picture(&self, message: MessageId, source: SourceId) -> Picture<'_> {
        match self.pictures.get(&(message, source)) {
            Some(image) => Picture::Loaded(image),
            None if self.settled => Picture::Unavailable,
            None => Picture::Pending,
        }
    }

    fn renderer(&self) -> Renderer {
        self.renderer
    }

    fn web_page(&self, message: MessageId) -> WebPage<'_> {
        match self.web_views.get(&message) {
            None => WebPage::Drawn,
            Some((view, InWebView::Loading(height))) => WebPage::Loading { view, height: *height },
            Some((view, InWebView::Shown(height))) => {
                WebPage::Shown { view, height: *height, covered: self.reader.is_asking() }
            }
        }
    }

    fn place_web_page(&mut self, message: MessageId, place: WebPagePlace) -> bool {
        self.placed.push((message, place));
        false
    }

    fn open_link(&mut self, href: &Href, _: &mut Tx) {
        self.opened.push(href.clone());
    }

    fn unsubscribe(&self, message: MessageId) -> Option<&Unsubscribe> {
        self.unsubscribes.get(&message)
    }

    fn unsubscribe_from(&mut self, message: MessageId, _: &mut Tx) {
        self.unsubscribed.push(message);
    }

    fn open_file(&mut self, message: MessageId, part: &str, _: &mut Tx) {
        self.opened_files.push((message, part.to_owned()));
    }

    fn save_file(&mut self, message: MessageId, part: &str, _: &mut Tx) {
        self.saved_files.push((message, part.to_owned()));
    }

    fn save_files(&mut self, message: MessageId, _: &mut Tx) {
        self.saved_all.push(message);
    }

    fn file_state(&self, message: MessageId, part: &str) -> FileState {
        self.files.get(&(message, part.to_owned())).copied().unwrap_or_default()
    }

    fn print(&mut self, messages: Vec<MessageId>, _: &mut Tx) {
        self.printed.push(messages);
    }

    fn download_message(&mut self, message: MessageId, _: &mut Tx) {
        self.downloaded.push(message);
    }

    fn forward_as_attachment(&mut self, messages: Vec<MessageId>, _: &mut Tx) {
        self.forwarded_attached.push(messages);
    }

    fn block_sender(&mut self, account: ore_core::AccountId, email: &str, blocked: bool) {
        let list = self.store.account(account).unwrap().blocking(email, blocked);
        self.store.edit_account(account, ore_core::AccountEdit::Blocked(list)).unwrap();
    }

    fn filter_like(&mut self, message: MessageId) {
        self.filters_like.push(message);
    }

    fn compose_answer(&mut self, message: MessageId, answer: Answer) {
        self.answers.push((message, answer));
    }

    fn edit_draft(&mut self, message: MessageId) {
        self.edited.push(message);
    }

    fn covers_foot(&self) -> bool {
        self.covering
    }

    fn written_in(&self, message: MessageId) -> Option<WrittenIn> {
        self.written.get(&message).copied()
    }

    fn answer_here(&self, _: &Scheme, _: &mut Vec<El>) -> Option<El> {
        self.answering.then(|| rune::el().key("answer-here").w_full().h(160.0))
    }

    fn download_again(&mut self, message: MessageId) {
        self.failed.remove(&message);
        self.asked_again.push(message);
    }

    fn reconnect(&mut self, account: AccountId) {
        self.reconnected.push(account);
    }

    fn logo(&self, email: &str) -> Option<&Image> {
        self.logos.get(email)
    }

    fn invitation(&self, message: MessageId) -> Option<Invited<'_>> {
        let (invitation, standing) = self.invitations.get(&message)?;
        Some(Invited { invitation, standing, zone: &self.zone })
    }

    fn answer_invitation(&mut self, target: EventId, response: Response) {
        self.answered.push((target, response));
    }

    fn assistant(&self) -> &ore_ai::Setup {
        &self.assistant
    }

    fn summarize(&mut self, conversation: String) -> AskId {
        self.summaries.push(conversation);
        AskId(self.summaries.len() as u64)
    }

    fn follow_up(&mut self, summary: String) {
        self.followed_up.push(summary);
    }

    fn reads_in(&self) -> ore_ai::Language {
        self.assistant.language.unwrap_or(ore_ai::Language::English)
    }

    fn translate(&mut self, text: String, to: ore_ai::Language) -> AskId {
        self.translating.push((text, to));
        AskId(1000 + self.translating.len() as u64)
    }

    fn has_tabs(&self) -> bool {
        self.window_tabs
    }

    fn open_in_tab(&mut self, message: MessageId) {
        self.opened_in_tabs.push(message);
    }

    fn add_to_assistant(&mut self, messages: &[MessageId]) {
        self.added_to_assistant.push(messages.to_vec());
    }

    fn add_file_to_assistant(&mut self, message: MessageId, part: &str) {
        self.files_added_to_assistant.push((message, part.to_owned()));
    }

    fn set_up_assistant(&mut self) {
        self.set_up += 1;
    }
}

/// A conversation of the account with labels that the person answered, a row the list shows in
/// `scope` open beside it: what they were written, in the Inbox, and their reply, in Sent.
pub(crate) fn answered(scope: Scope) -> (Runtime<Host>, MessageId, MessageId) {
    let store = fixture::demo();
    let received = store.messages_in(Scope::Mailbox(fixture::WORK_IMPORTANT))[0];
    let sent = store.messages_in(Scope::Mailbox(fixture::WORK_SENT));
    let reply = store.conversation_at(received).into_iter().find(|id| sent.contains(id)).expect("they answered it");
    let listed = store.messages_in(scope);
    let open = if listed.contains(&received) { received } else { reply };
    assert!(listed.contains(&open), "the list shows the conversation");
    let mut rt = reading(store, scope, open, Document::default());
    rt.update(|host, _| host.conversations = true);
    settle(&mut rt);
    (rt, received, reply)
}

/// The reader under its toolbar, and what it lays over them.
fn view_with_overlays(host: &Host, _: &mut Cx<Host>) -> El {
    let scheme = host.theme.scheme(host.dark, Contrast::Standard, PaneStyle::Separate);
    let mut layer = Vec::new();
    overlays(host, scheme, &mut layer);
    rune_kit::root(
        rune::col().w_full().h_full().child(actions(host, scheme)).children(view(host, scheme, &mut layer)),
        layer,
    )
}

fn href(raw: &str) -> Href {
    Href::parse(raw).unwrap()
}

/// A paragraph of `content` in which `linked` links to `to`.
fn linked(content: &str, linked: &str, to: &str) -> Block {
    let start = content.find(linked).unwrap();
    let link = LinkSpan { range: start..start + linked.len(), href: href(to) };
    Block::Paragraph(Text::new(content.to_owned(), Vec::new(), vec![link]))
}

pub(crate) fn picture(source: u32, alt: &str, size: Option<(u32, u32)>) -> Placed {
    let look = Look {
        width: size.map(|(w, _)| Extent::Length(Length::px(w as f32))),
        height: size.map(|(_, h)| Length::px(h as f32)),
        ..Look::default()
    };
    Placed { source: SourceId(source), alt: alt.to_owned(), look, ..Placed::default() }
}

/// Pictures side by side in a line.
pub(crate) fn line(pictures: Vec<Placed>) -> Block {
    Block::Paragraph(Text::of_atoms(pictures.into_iter().map(Atom::Image).collect()))
}

/// The newest inbox message open in the reader, its body `document`.
pub(crate) fn runtime(document: Document) -> (Runtime<Host>, MessageId) {
    let store = fixture::demo();
    let open = store.messages_in(Scope::AllInboxes)[0];
    (reading(store, Scope::AllInboxes, open, document), open)
}

/// A message to all inboxes that says nothing and came with `attachments`, open in a window `size`
/// points wide and tall.
pub(crate) fn carrying(attachments: impl Into<Attachments>, size: (f32, f32)) -> (Runtime<Host>, MessageId) {
    let mut store = fixture::demo();
    let newest = store.message(store.messages_in(Scope::AllInboxes)[0]).unwrap().clone();
    let message = NewMessage {
        subject: "เอกสารประกอบการประชุม".to_owned(),
        attachments: attachments.into(),
        message_id: None,
        in_reply_to: None,
        references: [].into(),
        thread_hint: None,
        ..NewMessage::from(newest)
    };
    let message = store.ingest(message).unwrap();
    (reading_sized(store, Scope::AllInboxes, message, Document::default(), size), message)
}

/// `open` open in the reader beside `scope`, its body `document`.
pub(crate) fn reading(store: MailStore, scope: Scope, open: MessageId, document: Document) -> Runtime<Host> {
    reading_sized(store, scope, open, document, (900.0, 700.0))
}

/// [`reading`] in a window `size` points wide and tall.
pub(crate) fn reading_sized(
    store: MailStore,
    scope: Scope,
    open: MessageId,
    document: Document,
    size: (f32, f32),
) -> Runtime<Host> {
    let host = Host {
        theme: Theme::ore(),
        dark: false,
        store,
        scope,
        selection: Selection::One(open),
        remote_content: RemoteContent::Ask,
        single_keys: true,
        keymap: Keymap::default(),
        conversations: false,
        tabs: ore_core::Tabs::DEFAULT,
        text_scale: TextScale::ACTUAL,
        conversation_view: ConversationView::Thread,
        chat_order: ChatOrder::NewestFirst,
        reader: Reader::default(),
        bodies: HashMap::from([(open, Some(document))]),
        pictures: HashMap::new(),
        settled: false,
        opened: Vec::new(),
        opened_files: Vec::new(),
        saved_files: Vec::new(),
        saved_all: Vec::new(),
        files: HashMap::new(),
        answers: Vec::new(),
        covering: false,
        answering: false,
        written: HashMap::new(),
        edited: Vec::new(),
        failed: HashMap::new(),
        asked_again: Vec::new(),
        reconnected: Vec::new(),
        logos: HashMap::new(),
        invitations: HashMap::new(),
        zone: TimeZone::get("Asia/Bangkok").unwrap(),
        answered: Vec::new(),
        assistant: ore_ai::Setup::default(),
        summaries: Vec::new(),
        set_up: 0,
        followed_up: Vec::new(),
        window_tabs: true,
        opened_in_tabs: Vec::new(),
        added_to_assistant: Vec::new(),
        files_added_to_assistant: Vec::new(),
        translating: Vec::new(),
        printed: Vec::new(),
        renderer: Renderer::default(),
        web_views: HashMap::new(),
        placed: Vec::new(),
        downloaded: Vec::new(),
        forwarded_attached: Vec::new(),
        filters_like: Vec::new(),
        unsubscribes: HashMap::new(),
        unsubscribed: Vec::new(),
    };
    let mut rt = Runtime::new(host, view_with_overlays, size, Env { system_dark: false, scale: 1.0 });
    // A message kept as it was drawn shows what one drawn anew would.
    rt.verify_memos(MemoVerifyMode::Strict { every: 1 });
    rt.frame(0.0);
    rt
}

/// What shows, the lines each text is set in run together.
pub(crate) fn texts(rt: &Runtime<Host>) -> Vec<String> {
    let shown = rt.elements().into_iter().filter(|element| !element.exiting).filter_map(|element| element.text);
    shown.map(|text| text.replace('\n', "")).collect()
}

/// A logo, ready to draw: the image threads wake the window once it is, a moment after
/// [`Image::wait`] sees it decoded.
pub(crate) fn logo() -> Image {
    let svg =
        br#"<svg xmlns="http://www.w3.org/2000/svg" width="64" height="64"><circle cx="32" cy="32" r="32"/></svg>"#;
    let (wake, woken) = mpsc::channel();
    // Once the test is over, nobody listens.
    let logo = ImageCache::new(Arc::new(move || wake.send(()).unwrap_or(()))).load(&svg[..]);
    woken.recv_timeout(Duration::from_secs(10)).expect("the logo decodes");
    assert!(logo.is_ready() && logo.error().is_none(), "the logo is ready to draw");
    logo
}

/// What the element keyed `key` is drawn on.
pub(crate) fn fill(rt: &Runtime<Host>, key: &str) -> rune::Color {
    rt.elements().into_iter().find(|element| element.key.as_deref() == Some(key)).expect("it is shown").fill
}

pub(crate) fn settle(rt: &mut Runtime<Host>) {
    rt.frame(1.0 / 60.0);
    rt.frame(1.0);
}

/// Opens the conversation shown anew, as the host does when the person chooses it: what of it is
/// unread is new to them.
pub(crate) fn open_anew(rt: &mut Runtime<Host>) {
    rt.update(|host, _| {
        let open = host.selection.open().expect("a message is open");
        let held = Held::with(&host.store, open);
        assert_eq!(host.reader.follow(Event::Opened(held)), Effect::None);
    });
    settle(rt);
}

/// Marks `message` read, or not, as the person does here or on another device.
pub(crate) fn mark_read(rt: &mut Runtime<Host>, message: MessageId, read: bool) {
    let intent = MailIntent::one(Action::MarkRead(read), message);
    rt.update(|host, _| drop(host.store.apply(&intent, fixture::DAY0).unwrap()));
    settle(rt);
}

/// Presses `key` with `mods` as the window hands it to the reader, with no single key: a chord,
/// ⌫. True when the reader did something with it.
pub(crate) fn press(rt: &mut Runtime<Host>, key: Key, mods: Mods) -> bool {
    hand_over(rt, &KeyEvent { key, mods }, None)
}

/// Types `key` on its own as the window hands it to the reader while single keys act. True when
/// the reader did something with it.
pub(crate) fn type_key(rt: &mut Runtime<Host>, key: char) -> bool {
    let mods = Mods { shift: key.is_uppercase(), ..Mods::default() };
    hand_over(rt, &KeyEvent { key: Key::Text(key.to_string()), mods }, Some(key))
}

/// Moves the window's focus to `key` by Tab alone.
pub(crate) fn tab_to(rt: &mut Runtime<Host>, key: &str) {
    for _ in 0..64 {
        if rt.presented_focus_key() == Some(key) {
            return;
        }
        rt.key(KeyEvent { key: Key::Tab, mods: Mods::default() });
        rt.frame(1.0 / 60.0);
    }
    panic!("Tab never reaches {key}");
}

/// Presses the element keyed `key` with the pointer's other button, in its middle.
pub(crate) fn secondary_press(rt: &mut Runtime<Host>, key: &str) {
    let ([x, y, w, h], _) = rt.presented(key).unwrap_or_else(|| panic!("{key} isn’t shown"));
    rt.secondary_down(x + w / 2.0, y + h / 2.0);
    rt.secondary_up(x + w / 2.0, y + h / 2.0);
    settle(rt);
}

/// Where the element keyed `key` is drawn: left, top, width and height.
pub(crate) fn rect(rt: &Runtime<Host>, key: &str) -> [f32; 4] {
    let shown = rt.elements().into_iter().find(|e| !e.exiting && e.key.as_deref() == Some(key));
    shown.unwrap_or_else(|| panic!("{key} isn’t shown")).rect
}

fn hand_over(rt: &mut Runtime<Host>, event: &KeyEvent, single: Option<char>) -> bool {
    let mut done = false;
    rt.update(|host, tx| done = on_key(host, Press::new(event, single), tx));
    settle(rt);
    done
}

/// ⌘ on a Mac, Ctrl elsewhere.
pub(crate) fn command() -> Mods {
    Mods { cmd: true, ..Mods::default() }
}

#[test]
fn the_reader_shows_the_conversation_messages_it_has_opened_up() {
    let (rt, open) = runtime(Document::default());
    let shown = shown(&rt.state);
    assert!(shown.contains(&open));
    let conversation = rt.state.store.conversation(open);
    assert!(shown.iter().all(|id| conversation.contains(id)));
}

#[test]
fn what_the_person_did_to_a_message_stays_with_the_one_it_goes_on_as() {
    let [open, was, is] = [1, 2, 3].map(MessageId);
    let mut reader = Reader::default();
    reader.set_opened(was, true);
    reader.turn_trimmed(was);
    reader.load_remote_images(was);
    reader.chat.set_unfold(was, Some(chat::Unfold::Whole));
    reader.summary = Summary::Gathering { open: was, of: Summed::Message(was) };
    reader.rename(|message| if message == was { is } else { message });
    assert_eq!((reader.fold(is, open), reader.fold(was, open)), (Fold::OpenedUp, Fold::Closed));
    assert!(reader.shows_trimmed(is) && reader.remote_images.contains(&is));
    assert_eq!(reader.chat.unfold(is), Some(chat::Unfold::Whole));
    assert_eq!(reader.summary, Summary::Gathering { open: is, of: Summed::Message(is) });
}

#[test]
fn a_body_shows_its_document_its_preview_without_one_and_nothing_while_it_comes() {
    let (mut rt, open) = runtime(Document::new(vec![Block::Paragraph(Text::plain("Lunch at noon?"))], Vec::new()));
    let (body, preview) = (format!("reader-body-{}", open.0), format!("reader-preview-{}", open.0));
    assert!(rt.find(&body).is_some());
    assert!(rt.find(&preview).is_none());
    assert!(texts(&rt).iter().any(|text| text == "Lunch at noon?"));

    rt.update(|host, _| {
        host.bodies.insert(open, None);
    });
    settle(&mut rt);
    assert!(rt.find(&body).is_none());
    assert!(rt.find(&preview).is_some(), "no body to read: its first lines stand in");

    rt.update(|host, _| host.bodies.clear());
    settle(&mut rt);
    assert!(rt.find(&body).is_none());
    assert!(rt.find(&preview).is_none(), "on its way: nothing yet, so the page doesn't jump");
}

/// How visible the element keyed `key` is, when it is in the window.
fn opacity(rt: &Runtime<Host>, key: &str) -> Option<f32> {
    let element = rt.elements().into_iter().find(|element| !element.exiting && element.key.as_deref() == Some(key))?;
    Some(element.opacity * element.layer_opacity)
}

#[test]
fn a_body_coming_slowly_shows_a_loader_once_it_takes_long_enough_to_notice() {
    let (mut rt, open) = runtime(Document::new(Vec::new(), Vec::new()));
    let loading = format!("reader-loading-{}", open.0);
    assert_eq!(opacity(&rt, &loading), None, "read");

    rt.update(|host, _| host.bodies.clear());
    rt.frame(0.25);
    assert_eq!(opacity(&rt, &loading), Some(0.0), "the disk mostly gives it sooner");
    rt.frame(0.5);
    assert!(opacity(&rt, &loading).is_some_and(|shown| shown > 0.0), "a download takes this long");

    rt.update(|host, _| {
        host.bodies.insert(open, Some(Document::new(Vec::new(), Vec::new())));
    });
    settle(&mut rt);
    assert_eq!(opacity(&rt, &loading), None, "come");
}

#[test]
fn a_body_its_server_couldnt_give_says_why_over_its_preview_and_tries_again() {
    let (mut rt, open) = runtime(Document::new(Vec::new(), Vec::new()));
    let (failed, again) = (format!("reader-download-failed-{}", open.0), format!("reader-download-again-{}", open.0));
    rt.update(|host, _| {
        host.bodies.clear();
        host.failed.insert(open, ServerError::Unavailable("No connection.".to_owned()));
    });
    settle(&mut rt);
    assert!(rt.find(&failed).is_some());
    assert!(texts(&rt).iter().any(|text| text == "Couldn’t download this message. No connection."));
    assert!(rt.find(&format!("reader-preview-{}", open.0)).is_some(), "its first lines stand in");

    rt.click(&again);
    settle(&mut rt);
    assert_eq!(rt.state.asked_again, vec![open]);
    assert!(rt.find(&failed).is_none(), "on its way again");
}

#[test]
fn a_body_its_server_no_longer_lets_the_account_in_for_offers_to_reconnect_it_not_to_try_again() {
    let (mut rt, open) = runtime(Document::new(Vec::new(), Vec::new()));
    let account = rt.state.store.message(open).unwrap().account;
    let email = rt.state.store.account(account).unwrap().email.clone();
    let (reconnect, again) = (format!("reader-reconnect-{}", open.0), format!("reader-download-again-{}", open.0));
    rt.update(|host, _| {
        host.bodies.clear();
        host.failed.insert(open, ServerError::SignInRefused("Token has been expired or revoked.".to_owned()));
    });
    settle(&mut rt);
    let said =
        format!("Couldn’t download this message. Token has been expired or revoked. Reconnect {email} to read it.");
    assert!(texts(&rt).contains(&said), "{:?}", texts(&rt));
    assert!(rt.find(&again).is_none(), "asking again can't change what the server said");
    assert!(rt.find(&format!("reader-preview-{}", open.0)).is_some(), "its first lines stand in");

    rt.click(&reconnect);
    settle(&mut rt);
    assert_eq!(rt.state.reconnected, [account]);
    assert!(rt.state.asked_again.is_empty());
}

#[test]
fn a_body_its_server_will_never_give_says_why_and_offers_nothing_that_cant_help() {
    let (mut rt, open) = runtime(Document::new(Vec::new(), Vec::new()));
    rt.update(|host, _| {
        host.bodies.clear();
        host.failed.insert(open, ServerError::Refused("It’s larger than Ore reads.".to_owned()));
    });
    settle(&mut rt);
    assert!(texts(&rt).iter().any(|text| text == "Couldn’t download this message. It’s larger than Ore reads."));
    assert!(rt.find(&format!("reader-download-again-{}", open.0)).is_none(), "it would be as large again");
    assert!(rt.find(&format!("reader-preview-{}", open.0)).is_some(), "its first lines stand in");
}

#[test]
fn a_body_and_the_preview_standing_in_for_it_are_as_large_as_the_person_reads() {
    let paragraph = Block::Paragraph(Text::plain("Lunch at noon?"));
    let list = Block::List(List {
        kind: ListKind::Numbers { start: 9 },
        items: vec![Item::new(vec![paragraph.clone()]); 2],
        ..List::default()
    });
    let apart = Block::Space(Space::PARAGRAPH);
    let (mut rt, open) = runtime(Document::new(vec![paragraph, apart, list], Vec::new()));
    let height = |rt: &Runtime<Host>, key: &str| {
        let element = rt.elements().into_iter().find(|element| element.key.as_deref() == Some(key) && !element.exiting);
        element.unwrap_or_else(|| panic!("{key} shows")).rect[3]
    };
    let (body, preview) = (format!("reader-body-{}", open.0), format!("reader-preview-{}", open.0));

    let written = height(&rt, &body);
    rt.update(|host, _| host.text_scale = TextScale::nearest(200));
    settle(&mut rt);
    // The paragraph, then the list's two items: its lines are twice as tall, the room between
    // them (a block's, then an item's) as it was.
    let room = prose::BLOCK_GAP + prose::ITEM_GAP;
    assert_eq!(height(&rt, &body), written * 2.0 - room);

    rt.update(|host, _| {
        host.bodies.insert(open, None);
    });
    settle(&mut rt);
    let doubled = height(&rt, &preview);
    rt.update(|host, _| host.text_scale = TextScale::ACTUAL);
    settle(&mut rt);
    assert!(height(&rt, &preview) < doubled);
}

#[test]
fn an_ordinary_link_opens_at_once() {
    let (mut rt, _) =
        runtime(Document::new(vec![linked("See the agenda.", "the agenda", "https://x.example/a")], vec![]));
    rt.click("https://x.example/a");
    settle(&mut rt);
    assert_eq!(rt.state.opened, [href("https://x.example/a")]);
    assert!(rt.state.reader.link_check().is_none());
}

#[test]
fn a_phone_link_calls_at_once() {
    let (mut rt, _) = runtime(Document::new(vec![linked("Call the desk.", "the desk", "tel:+66-2-123-4567")], vec![]));
    rt.click("tel:+66-2-123-4567");
    settle(&mut rt);
    assert_eq!(rt.state.opened, [href("tel:+66-2-123-4567")]);
    assert!(rt.state.reader.link_check().is_none());
}

#[test]
fn a_link_that_reads_as_another_site_asks_first() {
    let document =
        Document::new(vec![linked("Sign in at paypal.com today.", "paypal.com", "https://evil.example/login")], vec![]);
    let (mut rt, _) = runtime(document);
    rt.click("https://evil.example/login");
    settle(&mut rt);
    assert!(rt.state.opened.is_empty(), "nothing opens before the person says so");
    assert!(rt.find("reader-link-check-dialog").is_some());
    assert!(texts(&rt).iter().any(|text| text == "The link reads “paypal.com” but goes to another site."));
    assert!(texts(&rt).iter().any(|text| text == "https://evil.example/login"), "and where it does go");

    rt.click("reader-link-cancel");
    settle(&mut rt);
    assert!(rt.state.opened.is_empty());
    assert!(rt.state.reader.link_check().is_none());

    rt.click("https://evil.example/login");
    settle(&mut rt);
    rt.click("reader-link-open");
    settle(&mut rt);
    assert_eq!(rt.state.opened, [href("https://evil.example/login")]);
    assert!(rt.state.reader.link_check().is_none());
}

#[test]
fn staying_is_the_default_answer_to_a_misleading_link() {
    let document =
        Document::new(vec![linked("Sign in at paypal.com today.", "paypal.com", "https://evil.example/login")], vec![]);
    let (mut rt, _) = runtime(document);
    rt.click("https://evil.example/login");
    settle(&mut rt);
    assert_eq!(rt.presented_focus_key(), Some("reader-link-cancel"));

    // What the dialog says starts where its title does.
    let left = |rt: &Runtime<Host>, wanted: &str| {
        rt.elements().into_iter().find(|e| e.text.as_deref() == Some(wanted)).map(|e| e.rect[0])
    };
    let address = rt.presented("reader-link-address").map(|(rect, _)| rect[0]);
    assert_eq!(address, left(&rt, "Open this link?"));

    rt.key(KeyEvent { key: Key::Enter, mods: Mods::default() });
    settle(&mut rt);
    assert!(rt.state.opened.is_empty(), "Return stays");
    assert!(rt.state.reader.link_check().is_none());
}

#[test]
fn pictures_from_the_web_wait_for_the_person() {
    let document = Document::new(
        vec![line(vec![picture(0, "Our logo", Some((120, 40))), picture(1, "", Some((600, 300)))])],
        vec![
            ImageSource::Remote(href("https://x.example/logo.png")),
            ImageSource::Remote(href("https://x.example/hero.png")),
        ],
    );
    let (mut rt, open) = runtime(document);
    let banner = format!("reader-remote-images-{}", open.0);
    assert!(rt.find(&banner).is_some());
    assert!(texts(&rt).iter().any(|text| text == "Our logo"), "a withheld picture shows its words");
    assert!(rt.find(&format!("reader-picture-{}-1", open.0)).is_none(), "one with no words shows nothing");

    rt.click(&format!("reader-load-images-{}", open.0));
    settle(&mut rt);
    assert!(loads_remote_images(&rt.state, open));
    assert!(rt.find(&banner).is_none());
    // On their way, pictures of a known size keep their room.
    assert!(rt.find(&format!("reader-picture-{}-1", open.0)).is_some());
}

#[test]
fn pictures_from_the_web_load_unasked_when_chosen_but_never_in_junk() {
    let document = || {
        Document::new(
            vec![line(vec![picture(0, "Our logo", Some((120, 40)))])],
            vec![ImageSource::Remote(href("https://x.example/logo.png"))],
        )
    };
    let store = fixture::demo();
    let inbox = store.messages_in(Scope::AllInboxes)[0];
    let spam_box = Scope::Mailbox(fixture::WORK_SPAM);
    let spam = store.messages_in(spam_box)[0];
    for (open, scope, loads) in [(inbox, Scope::AllInboxes, true), (spam, spam_box, false)] {
        let mut rt = reading(fixture::demo(), scope, open, document());
        rt.update(|host, _| host.remote_content = RemoteContent::Load);
        settle(&mut rt);
        assert_eq!(loads_remote_images(&rt.state, open), loads);
        assert_eq!(rt.find(&format!("reader-remote-images-{}", open.0)).is_none(), loads);
    }
}

#[test]
fn a_picture_shows_once_it_has_loaded_at_the_width_its_page_gave_it() {
    let document = Document::new(
        vec![line(vec![picture(0, "Chart", Some((200, 100)))])],
        vec![ImageSource::Attached("chart@x".into())],
    );
    let (mut rt, open) = runtime(document);
    assert!(rt.find(&format!("reader-remote-images-{}", open.0)).is_none(), "nothing to load from the web");

    let cache = ImageCache::new(Arc::new(|| {}));
    let image = cache.rgba(4, 2, vec![255; 4 * 2 * 4]);
    assert_eq!(image.wait(), Ok([4, 2]));
    let key = format!("reader-picture-{}-0", open.0);
    let role = |rt: &Runtime<Host>| {
        let picture = rt.elements().into_iter().find(|element| element.key.as_deref() == Some(key.as_str()));
        picture.map(|picture| picture.role)
    };
    assert_ne!(role(&rt), Some("img"), "on its way, its room is kept");
    rt.update(|host, _| {
        host.pictures.insert((open, SourceId(0)), image);
    });
    settle(&mut rt);
    assert_eq!(role(&rt), Some("img"));
    let (rect, _) = rt.presented(&key).unwrap();
    assert_eq!((rect[2], rect[3]), (200.0, 100.0));
}

#[test]
fn a_picture_that_is_a_link_goes_where_it_does() {
    let mut placed = picture(0, "Open the report", None);
    placed.link = Some(href("https://x.example/report"));
    let document = Document::new(vec![line(vec![placed])], vec![ImageSource::Attached("missing@x".into())]);
    let (mut rt, open) = runtime(document);
    rt.update(|host, _| host.settled = true);
    settle(&mut rt);
    rt.click(&format!("reader-picture-{}-0", open.0));
    settle(&mut rt);
    assert_eq!(rt.state.opened, [href("https://x.example/report")]);
}

#[test]
fn a_picture_shown_twice_is_two_pictures() {
    let spacer = picture(0, "Spacer", Some((8, 8)));
    let document = Document::new(vec![line(vec![spacer.clone(), spacer])], vec![ImageSource::Attached("dot@x".into())]);
    let (mut rt, open) = runtime(document);
    rt.update(|host, _| host.settled = true);
    settle(&mut rt);
    let keys: Vec<_> = rt
        .elements()
        .into_iter()
        .filter_map(|element| element.key)
        .filter(|key| key.starts_with("reader-picture-"))
        .collect();
    assert_eq!(keys, [format!("reader-picture-{}-0", open.0), format!("reader-picture-{}-1", open.0)]);
}

#[test]
fn a_message_comes_in_from_the_side_the_list_holds_it_on_beside_the_one_shown_before() {
    let rows = Rows::from(vec![MessageId(4), MessageId(7), MessageId(2)]);
    assert_eq!(Arrival::between(Some(MessageId(4)), MessageId(2), &rows), Arrival::FromBelow);
    assert_eq!(Arrival::between(Some(MessageId(2)), MessageId(7), &rows), Arrival::FromAbove);

    // Read since, 5 is no longer among those found unread: its row was between those of 4 and 7.
    let rows = Rows::new(vec![MessageId(4), MessageId(7)], Some(1));
    assert_eq!(Arrival::between(Some(MessageId(5)), MessageId(7), &rows), Arrival::FromBelow);
    assert_eq!(Arrival::between(Some(MessageId(5)), MessageId(4), &rows), Arrival::FromAbove);
}

#[test]
fn a_message_shows_in_place_with_nothing_beside_it_in_the_list() {
    let rows = Rows::from(vec![MessageId(4), MessageId(7)]);
    assert_eq!(Arrival::between(None, MessageId(7), &rows), Arrival::InPlace, "nothing shown before");
    assert_eq!(Arrival::between(Some(MessageId(9)), MessageId(7), &rows), Arrival::InPlace, "that one filed away");
    assert_eq!(Arrival::between(Some(MessageId(4)), MessageId(9), &rows), Arrival::InPlace, "this one not listed");
    assert_eq!(Arrival::between(Some(MessageId(7)), MessageId(7), &rows), Arrival::InPlace, "the same one");
}

/// The assistant set up so far as to offer `offer`.
pub(crate) fn offering(offer: ore_ai::Offer) -> ore_ai::Setup {
    use ore_ai::{Change, Offer, Provider};
    let mut setup = ore_ai::Setup::default();
    if offer != Offer::Off {
        setup.apply(Change::Provider(Some(Provider::Compatible)));
        setup.apply(Change::Endpoint("http://localhost:11434/v1".to_owned()));
    }
    if offer == Offer::Ready {
        setup.apply(Change::Model(Provider::Compatible, "llama".to_owned()));
    }
    setup
}
