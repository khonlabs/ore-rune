use std::path::PathBuf;
use std::sync::Arc;

use ore_core::{
    Account, AccountId, Answer, Mailbox, MailboxId, MailboxRole, MessageId, Prefill, Provider, Scope, fixture,
};
use ore_ui::{Contrast, PaneStyle, Theme};
use rune::{Cx, Env, Key, KeyEvent, Mods, Runtime, col};

use super::*;
use crate::writing::Writing;

/// A window with nothing in it but the dock, keeping drafts in the demo store.
pub(crate) struct Host {
    pub(crate) theme: Theme,
    pub(crate) store: MailStore,
    pub(crate) dock: Dock,
    drafts: u32,
    /// Each message a composer asked to have read: for which composer, and whether with its files.
    pub(crate) reads: Vec<(ComposerId, MessageId, bool)>,
    /// Each batch of files a composer asked to have read.
    pub(crate) file_reads: Vec<(FileBatch, Vec<PathBuf>)>,
    /// How many times a draft was kept.
    pub(crate) saves: usize,
    /// Each draft whose composer the person was done with.
    pub(crate) finished: Vec<DraftId>,
    pub(crate) sent: Vec<Draft>,
    /// Each message scheduled, with when it goes.
    pub(crate) scheduled: Vec<(Draft, Timestamp)>,
    /// What the composer offers of the assistant.
    pub(crate) assistant: ore_ai::Setup,
    /// What the assistant was asked, in turn.
    pub(crate) tasks: Vec<ore_ai::Task>,
    /// How many times the person was sent to finish setting the assistant up.
    pub(crate) set_up: usize,
    /// The page each composer encloses, once read.
    pub(crate) pages: std::collections::HashMap<ComposerId, Document>,
    /// The conversation the reader shows, under which answers to it are written: none.
    pub(crate) reading: Vec<MessageId>,
}

impl Host {
    pub(crate) fn new() -> Self {
        Self {
            theme: Theme::ore(),
            store: fixture::demo(),
            dock: Dock::default(),
            drafts: 0,
            reads: Vec::new(),
            file_reads: Vec::new(),
            saves: 0,
            finished: Vec::new(),
            sent: Vec::new(),
            scheduled: Vec::new(),
            assistant: ore_ai::Setup::default(),
            tasks: Vec::new(),
            set_up: 0,
            pages: std::collections::HashMap::new(),
            reading: Vec::new(),
        }
    }
}

impl ComposerHost for Host {
    fn store(&self) -> &MailStore {
        &self.store
    }

    fn dock(&self) -> &Dock {
        &self.dock
    }

    fn dock_mut(&mut self) -> &mut Dock {
        &mut self.dock
    }

    fn new_draft_id(&mut self) -> DraftId {
        self.drafts += 1;
        DraftId::new(format!("D-{}", self.drafts))
    }

    fn read_message(&mut self, composer: ComposerId, message: MessageId, files: bool) {
        self.reads.push((composer, message, files));
    }

    fn read_files(&mut self, batch: FileBatch, paths: Vec<PathBuf>) {
        self.file_reads.push((batch, paths));
    }

    fn save_draft(&mut self, draft: Draft, filed: Option<MessageId>) -> Option<MessageId> {
        self.saves += 1;
        Some(self.store.save_draft(draft, filed, fixture::stamp(fixture::DAY0)).unwrap())
    }

    fn finish_draft(&mut self, id: &DraftId) {
        self.finished.push(id.clone());
    }

    fn discard_draft(&mut self, id: &DraftId, filed: Option<MessageId>) {
        self.store.discard_draft(id, filed, fixture::DAY0);
    }

    fn send(&mut self, draft: Draft) {
        self.sent.push(draft);
    }

    fn schedule(&mut self, draft: Draft, at: Timestamp) {
        self.scheduled.push((draft, at));
    }

    fn assistant(&self) -> &ore_ai::Setup {
        &self.assistant
    }

    fn assist(&mut self, task: ore_ai::Task) -> ore_ai::AskId {
        self.tasks.push(task);
        ore_ai::AskId(self.tasks.len() as u64)
    }

    fn set_up_assistant(&mut self) {
        self.set_up += 1;
    }

    fn people_matching(&self, typed: &str, limit: usize) -> Vec<ore_core::Address> {
        let mut people = ore_core::people::People::default();
        self.store.meet_correspondents(&mut people, usize::MAX);
        people.matching(typed, limit)
    }

    fn enclosed_page(&self, composer: ComposerId) -> Option<&Document> {
        self.pages.get(&composer)
    }

    fn enclosed_picture(&self, _composer: ComposerId, _source: ore_core::document::SourceId) -> Picture<'_> {
        Picture::Pending
    }

    fn picture(&self, _composer: ComposerId, _content_id: &str) -> Picture<'_> {
        Picture::Pending
    }

    fn answers_here(&self, message: MessageId) -> bool {
        self.reading.contains(&message) && self.store.message(message).is_some()
    }

    fn awaits_text_of(&self, _message: MessageId) -> bool {
        false
    }
}

/// The message filed under `message_id`.
pub(crate) fn message(store: &MailStore, message_id: &str) -> MessageId {
    let found = store
        .messages_in(Scope::AllMail)
        .iter()
        .copied()
        .find(|&id| store.message(id).and_then(|message| message.message_id.as_deref()) == Some(message_id));
    found.unwrap_or_else(|| panic!("no message {message_id}"))
}

/// Adds account `id`, with a Drafts when `drafts`: an account just added has none until its
/// server's mailboxes are listed.
pub(crate) fn added(host: &mut Host, id: u64, drafts: bool) -> AccountId {
    let id = AccountId(id);
    let drafts = drafts.then(|| Mailbox::new(MailboxId(id.0 * 10), id, MailboxRole::Drafts, "Drafts"));
    let account = Account::new(id, Provider::Gmail, format!("ploy{}@ore.example", id.0), "Ploy");
    host.store.add_account(account, drafts.into_iter().collect()).unwrap();
    id
}

fn view_all(host: &Host, cx: &mut Cx<Host>) -> El {
    // As the app's window: a click presses a button without taking the keyboard.
    cx.keyboard_focus_only();
    let scheme = host.theme.scheme(false, Contrast::Standard, PaneStyle::Separate);
    let mut layer = Vec::new();
    let answers = inline(host, scheme, &mut layer);
    let dock = view(host, scheme, &mut layer);
    overlays(host, scheme, &mut layer);
    let page = col().key("page").w_full().h_full().min_h(0.0).scroll(rune::ScrollSpec::default()).children(answers);
    rune_kit::root(col().w_full().h_full().child(page).children(dock.corner).children(dock.full_size), layer)
}

pub(crate) fn window() -> Runtime<Host> {
    let mut rt = Runtime::new(Host::new(), view_all, (1200.0, 800.0), Env { system_dark: false, scale: 1.0 });
    rt.frame(0.0);
    rt
}

/// A window with a new message open in it.
pub(crate) fn writing_new() -> Runtime<Host> {
    let mut rt = window();
    rt.update(|host, _| assert!(open(host, Request::New(Box::default()))));
    settle(&mut rt);
    rt
}

pub(crate) fn settle(rt: &mut Runtime<Host>) {
    rt.frame(1.0 / 60.0);
    rt.frame(1.0 / 60.0);
}

pub(crate) fn texts(rt: &Runtime<Host>) -> Vec<String> {
    rt.elements().into_iter().filter(|element| !element.exiting).filter_map(|element| element.text).collect()
}

pub(crate) fn type_text(rt: &mut Runtime<Host>, text: &str) {
    rt.key(KeyEvent { key: Key::Text(text.to_owned()), mods: Mods::default() });
    settle(rt);
}

/// ⌘ and `key` on a Mac, Ctrl and `key` elsewhere, with Shift and Option as asked.
pub(crate) fn command(rt: &mut Runtime<Host>, key: Key, shift: bool, alt: bool) {
    rt.key(KeyEvent { key, mods: Mods { cmd: true, shift, alt, ..Mods::default() } });
    settle(rt);
}

pub(crate) fn click(rt: &mut Runtime<Host>, key: &str) {
    assert!(rt.find(key).is_some(), "no {key} to click");
    rt.click(key);
    settle(rt);
}

/// The composer in the dock, when there is one.
pub(crate) fn only(rt: &Runtime<Host>) -> &Writing {
    let [composer] = rt.state.dock.composers() else { panic!("one composer, not {}", rt.state.dock.composers().len()) };
    composer.writing().expect("writing")
}

pub(crate) fn focused(writing: &Writing) -> Option<Field> {
    Field::ALL.into_iter().find(|&field| writing.edit(field).focused)
}

fn poll_now(rt: &mut Runtime<Host>) -> bool {
    let mut saved = false;
    rt.update(|host, tx| saved = poll(host, tx.clock()));
    saved
}

#[test]
fn a_new_message_opens_in_the_corner_with_the_keyboard_in_to() {
    let mut rt = writing_new();
    assert!(rt.find("composer-1-panel").is_some());
    assert!(texts(&rt).iter().any(|text| text == "New Message"));
    assert_eq!(focused(only(&rt)), Some(Field::To));
    type_text(&mut rt, "ploy@ore.example");
    assert_eq!(only(&rt).draft.to, "ploy@ore.example");
}

#[test]
fn the_draft_is_kept_a_moment_after_typing_pauses() {
    let mut rt = writing_new();
    type_text(&mut rt, "ploy@ore.example");
    assert!(!poll_now(&mut rt), "not while the person may go on");
    let due = rt.state.dock.next_due().expect("due");
    rt.frame(due);
    assert!(poll_now(&mut rt));
    assert_eq!(rt.state.saves, 1);
    assert!(rt.state.store.draft_message(&DraftId::new("D-1")).is_some());
    assert!(!poll_now(&mut rt), "kept once");
    assert_eq!(rt.state.dock.next_due(), None);
}

#[test]
fn closing_keeps_the_draft_and_an_empty_one_is_not_kept() {
    let mut rt = writing_new();
    type_text(&mut rt, "ploy@ore.example");
    click(&mut rt, "composer-1-close");
    assert!(rt.state.dock.is_empty());
    assert!(rt.find("composer-dock").is_none());
    assert_eq!(
        rt.state.store.draft(rt.state.store.draft_message(&DraftId::new("D-1")).unwrap()).unwrap().to,
        "ploy@ore.example"
    );

    rt.update(|host, _| assert!(open(host, Request::New(Box::default()))));
    settle(&mut rt);
    click(&mut rt, "composer-2-close");
    assert_eq!(rt.state.saves, 1);
    assert!(rt.state.store.draft_message(&DraftId::new("D-2")).is_none());
}

#[test]
fn emptied_a_kept_draft_is_thrown_away_on_closing() {
    let mut rt = writing_new();
    type_text(&mut rt, "ploy@ore.example");
    rt.update(|host, _| leave_all(host));
    assert!(rt.state.store.draft_message(&DraftId::new("D-1")).is_some());
    command(&mut rt, Key::Command('a'), false, false);
    rt.key(KeyEvent { key: Key::Backspace, mods: Mods::default() });
    settle(&mut rt);
    click(&mut rt, "composer-1-close");
    assert!(rt.state.store.draft_message(&DraftId::new("D-1")).is_none(), "no empty draft in Drafts");
}

#[test]
fn emptied_a_kept_draft_is_thrown_away_as_the_window_goes_too() {
    let mut rt = writing_new();
    type_text(&mut rt, "ploy@ore.example");
    rt.update(|host, _| leave_all(host));
    command(&mut rt, Key::Command('a'), false, false);
    rt.key(KeyEvent { key: Key::Backspace, mods: Mods::default() });
    settle(&mut rt);
    rt.update(|host, _| leave_all(host));
    assert!(rt.state.store.draft_message(&DraftId::new("D-1")).is_none(), "it doesn't come back with Ore");
}

#[test]
fn leaving_keeps_each_draft_changed_since_it_was_last_kept() {
    let mut rt = writing_new();
    type_text(&mut rt, "ploy@ore.example");
    rt.update(|host, _| leave_all(host));
    assert_eq!(rt.state.saves, 1);
    rt.update(|host, _| leave_all(host));
    assert_eq!(rt.state.saves, 1, "nothing new to keep");
}

#[test]
fn discarding_asks_first_and_keeping_is_the_default() {
    let mut rt = writing_new();
    type_text(&mut rt, "ploy@ore.example");
    rt.update(|host, _| leave_all(host));
    click(&mut rt, "composer-1-discard");
    assert!(rt.find("composer-1-discard-dialog").is_some());
    assert!(rt.state.dock.is_asking());
    assert_eq!(rt.presented_focus_key(), Some("composer-1-discard-cancel"));
    rt.key(KeyEvent { key: Key::Enter, mods: Mods::default() });
    settle(&mut rt);
    assert!(rt.find("composer-1-discard-dialog").is_none());
    assert!(!rt.state.dock.is_empty(), "Return keeps it");

    command(&mut rt, Key::Backspace, true, false);
    assert!(rt.find("composer-1-discard-dialog").is_some(), "⇧⌘⌫ asks too");
    click(&mut rt, "composer-1-discard-confirm");
    assert!(rt.state.dock.is_empty());
    assert!(rt.state.store.draft_message(&DraftId::new("D-1")).is_none(), "and what was kept goes");
}

#[test]
fn a_draft_discarded_from_elsewhere_closes_its_composer_unsaved() {
    let mut rt = writing_new();
    type_text(&mut rt, "ploy@ore.example");
    rt.update(|host, _| leave_all(host));
    type_text(&mut rt, ", pim@ore.example");
    rt.update(|host, _| discard_draft(host, &DraftId::new("D-1")));
    settle(&mut rt);
    assert!(rt.state.dock.is_empty(), "closed, so it can't keep the draft again");
    assert!(rt.state.store.draft_message(&DraftId::new("D-1")).is_none());
    assert_eq!(rt.state.saves, 1, "what changed since isn't kept");

    // One no composer is writing goes all the same.
    rt.update(|host, _| assert!(open(host, Request::New(Box::default()))));
    settle(&mut rt);
    type_text(&mut rt, "ploy@ore.example");
    click(&mut rt, "composer-2-close");
    rt.update(|host, _| discard_draft(host, &DraftId::new("D-2")));
    assert!(rt.state.store.draft_message(&DraftId::new("D-2")).is_none());
}

#[test]
fn an_empty_draft_is_discarded_without_asking() {
    let mut rt = writing_new();
    command(&mut rt, Key::Backspace, true, false);
    assert!(rt.state.dock.is_empty());
}

#[test]
fn send_waits_for_a_recipient_and_says_what_is_wrong_with_one() {
    let mut rt = writing_new();
    click(&mut rt, "composer-1-send");
    assert!(rt.state.sent.is_empty(), "no one to send it to");

    type_text(&mut rt, "Ploy");
    command(&mut rt, Key::Command('d'), true, false);
    assert!(rt.state.sent.is_empty());
    assert!(rt.find("composer-1-alert-dialog").is_some());
    assert!(texts(&rt).iter().any(|text| text == "Check the recipient addresses: “Ploy”."));
    click(&mut rt, "composer-1-alert-ok");
    assert!(rt.find("composer-1-alert-dialog").is_none());
    assert_eq!(focused(only(&rt)), Some(Field::To), "back to put it right");

    type_text(&mut rt, " <ploy@ore.example>");
    command(&mut rt, Key::Command('d'), true, false);
    assert!(rt.state.sent.is_empty(), "nothing in it: asked first, as Gmail asks");
    assert!(texts(&rt).iter().any(|text| text == "This message has no subject and nothing written in it."));
    click(&mut rt, "composer-1-send-anyway-confirm");
    assert!(rt.state.dock.is_empty());
    let [sent] = rt.state.sent.as_slice() else { panic!("one message sent") };
    assert_eq!(sent.to, "Ploy <ploy@ore.example>");
    assert!(rt.state.store.draft_message(&sent.id).is_some(), "kept in Drafts until it goes");
}

/// `text` as an input method shows it while the person composes it, no part of the field's text yet.
pub(crate) fn compose(rt: &mut Runtime<Host>, text: &str) {
    rt.ime(rune::Ime::Preedit(text.to_owned(), None, Vec::new()));
    settle(rt);
}

/// A window with a message to Ploy that says "Hi " in it, the keyboard after that.
fn saying_hi() -> Runtime<Host> {
    let mut rt = writing_new();
    type_text(&mut rt, "ploy@ore.example");
    command(&mut rt, Key::Command('4'), false, true);
    type_text(&mut rt, "Plan");
    rt.update(|host, _| {
        let id = host.dock.composers()[0].id;
        host.dock.writing_mut(id).unwrap().focus(Field::Body);
    });
    settle(&mut rt);
    type_text(&mut rt, "Hi ");
    rt
}

#[test]
fn a_word_still_being_composed_goes_with_the_message() {
    let mut rt = saying_hi();
    compose(&mut rt, "にほん");
    command(&mut rt, Key::Command('d'), true, false);
    let [sent] = rt.state.sent.as_slice() else { panic!("one message sent") };
    assert!(sent.text.starts_with("Hi にほん"), "as the person saw it: {:?}", sent.text);
}

#[test]
fn a_word_still_being_composed_is_kept_as_the_window_goes() {
    let mut rt = saying_hi();
    compose(&mut rt, "にほん");
    rt.update(|host, _| leave_all(host));
    let kept = rt.state.store.draft_message(&DraftId::new("D-1")).unwrap();
    assert!(rt.state.store.draft(kept).unwrap().text.starts_with("Hi にほん"));
}

#[test]
fn a_word_still_being_composed_as_its_draft_left_drafts_is_kept_as_the_window_goes() {
    let mut rt = saying_hi();
    rt.update(|host, _| leave_all(host));
    compose(&mut rt, "にほん");
    rt.update(|host, _| {
        // Deleted on the person's phone, say.
        host.store.discard_draft(&DraftId::new("D-1"), None, fixture::DAY0);
        assert!(follow_drafts(host));
        leave_all(host);
    });
    let kept = rt.state.store.draft_message(&DraftId::new("D-1")).expect("the word is only here");
    assert!(rt.state.store.draft(kept).unwrap().text.starts_with("Hi にほん"));
}

#[test]
fn a_file_spoken_of_but_not_attached_is_asked_about_before_it_goes() {
    let mut rt = writing_new();
    type_text(&mut rt, "ploy@ore.example");
    command(&mut rt, Key::Command('4'), false, true);
    type_text(&mut rt, "Plan");
    rt.update(|host, _| {
        let id = host.dock.composers()[0].id;
        host.dock.writing_mut(id).unwrap().focus(Field::Body);
    });
    settle(&mut rt);
    type_text(&mut rt, "The plan is attached.");
    click(&mut rt, "composer-1-send");
    assert!(rt.state.sent.is_empty());
    assert!(texts(&rt).iter().any(|text| text == "Did you mean to attach files?"));
    assert!(texts(&rt).iter().any(|text| text.contains("You wrote “attached” in your message")));
    click(&mut rt, "composer-1-send-anyway-cancel");
    assert!(rt.state.sent.is_empty() && !rt.state.dock.is_empty(), "back to attach it");
    assert!(rt.find("composer-1-send-anyway-confirm").is_none());

    click(&mut rt, "composer-1-send");
    click(&mut rt, "composer-1-send-anyway-confirm");
    let [sent] = rt.state.sent.as_slice() else { panic!("sent once the person says so") };
    assert!(sent.text.starts_with("The plan is attached."));
}

#[test]
fn keys_go_to_each_field_and_bcc_shows_for_it() {
    let mut rt = writing_new();
    assert!(rt.find("composer-1-bcc").is_none());
    command(&mut rt, Key::Command('3'), false, true);
    assert!(rt.find("composer-1-bcc").is_some());
    assert_eq!(focused(only(&rt)), Some(Field::Bcc));
    command(&mut rt, Key::Command('2'), false, true);
    assert_eq!(focused(only(&rt)), Some(Field::Cc));
    command(&mut rt, Key::Command('4'), false, true);
    type_text(&mut rt, "Release notes");
    assert!(texts(&rt).iter().any(|text| text == "Release notes"), "the subject names the composer");
    command(&mut rt, Key::Command('1'), false, true);
    assert_eq!(focused(only(&rt)), Some(Field::To));
}

#[test]
fn lines_pasted_into_a_header_field_keep_their_words_apart() {
    let mut rt = writing_new();
    rt.paste("ploy@x.com\r\nanan@y.com\n");
    settle(&mut rt);
    assert_eq!(only(&rt).draft.to, "ploy@x.com, anan@y.com", "a line each, as a column of addresses has them");
    command(&mut rt, Key::Command('4'), false, true);
    rt.paste("Hello\nBcc: spy@evil.com");
    settle(&mut rt);
    assert_eq!(only(&rt).draft.subject, "Hello Bcc: spy@evil.com");
    rt.paste(" again");
    settle(&mut rt);
    assert_eq!(only(&rt).draft.subject, "Hello Bcc: spy@evil.com again", "a paste on one line is the field's own");
    command(&mut rt, Key::Command('z'), false, false);
    assert_eq!(only(&rt).edit(Field::Subject).text, "Hello Bcc: spy@evil.com", "each paste undoes as one");
}

#[test]
fn text_dropped_on_a_field_goes_in_where_it_was_let_go() {
    let mut rt = writing_new();
    type_text(&mut rt, "ploy@x.com");
    command(&mut rt, Key::Command('4'), false, true);
    type_text(&mut rt, " news");
    command(&mut rt, Key::Command('1'), false, true);

    rt.drop_text("Big\r\nweek", Some(start_of(&rt, "composer-1-subject/value/input")));
    settle(&mut rt);
    assert_eq!(only(&rt).draft.subject, "Big week news", "at the place let go, on one line");
    assert_eq!(focused(only(&rt)), Some(Field::Subject), "the field that took it has the keyboard");

    rt.drop_text("anan@y.com\nnok@z.com\n", Some(start_of(&rt, "composer-1-to/value/input")));
    settle(&mut rt);
    assert_eq!(only(&rt).draft.to, "ploy@x.com, anan@y.com, nok@z.com", "entries join after those there");
    command(&mut rt, Key::Command('z'), false, false);
    assert_eq!(only(&rt).edit(Field::To).text.trim_end(), "ploy@x.com", "a drop undoes as one");

    rt.drop_text("Line two\n", Some(start_of(&rt, "composer-1-body/input")));
    settle(&mut rt);
    rt.drop_text("Line one\n", Some(start_of(&rt, "composer-1-body/input")));
    settle(&mut rt);
    assert_eq!(only(&rt).draft.text, "Line one\nLine two\n", "the message keeps its lines");
}

/// A point on the first character of the text field at `path`.
fn start_of(rt: &Runtime<Host>, path: &str) -> (f32, f32) {
    let element = rt.elements().into_iter().find(|element| !element.exiting && element.path.ends_with(path));
    let [x, y, _, h] = element.unwrap_or_else(|| panic!("no {path}")).rect;
    (x + 1.0, y + h.min(16.0) / 2.0)
}

#[test]
fn settings_lists_the_composers_keys_in_the_order_it_reads_them() {
    let writing = shortcuts();
    assert_eq!(writing.title, "Writing");
    let does: Vec<&str> = writing.shortcuts.iter().map(|shortcut| shortcut.does).collect();
    let listed = [
        "Send",
        "Attach Files…",
        "Discard Draft",
        "Write with AI…",
        "Go to To",
        "Go to Cc",
        "Go to Bcc",
        "Go to Subject",
        "Bold",
        "Italic",
        "Underline",
        "Strikethrough",
        "Numbered List",
        "Bulleted List",
        "Indent Less",
        "Indent More",
        "Quote",
        "Remove Formatting",
        "Insert Link…",
    ];
    assert_eq!(does, listed);
    assert_eq!(writing.shortcuts[0].keys.chords[0], keys::SEND, "Gmail's ⌘Return first");
    assert!(writing.shortcuts.iter().all(|shortcut| shortcut.keys.single.is_none()), "keys go into the fields");
}

#[test]
fn one_composer_is_expanded_at_a_time_and_its_title_bar_brings_one_forward() {
    let mut rt = writing_new();
    type_text(&mut rt, "ploy@ore.example");
    rt.update(|host, _| assert!(open(host, Request::New(Box::default()))));
    settle(&mut rt);
    assert!(rt.find("composer-1-page").is_none(), "the first waits as its title bar");
    assert!(rt.find("composer-1-title-bar").is_some());
    assert!(rt.find("composer-2-page").is_some());

    click(&mut rt, "composer-1-title-bar");
    assert!(rt.find("composer-1-page").is_some());
    assert!(rt.find("composer-2-page").is_none());
    let first = rt.state.dock.composers()[0].writing().unwrap();
    assert_eq!(focused(first), Some(Field::To), "where it was left");

    click(&mut rt, "composer-1-minimize");
    assert!(rt.find("composer-1-page").is_none());
    assert!(rt.find("composer-2-page").is_none());
}

#[test]
fn a_composer_fills_the_window_until_the_dimmed_window_is_clicked() {
    let mut rt = writing_new();
    click(&mut rt, "composer-1-full-size");
    assert!(rt.find("composer-scrim").is_some());
    let (x, y) = (8.0, 8.0);
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    settle(&mut rt);
    assert!(rt.find("composer-scrim").is_none());
    assert!(rt.find("composer-1-page").is_some(), "back in the corner");
}

#[test]
fn the_dock_says_how_far_it_reaches_along_the_foot() {
    let mut rt = writing_new();
    assert_eq!(footprint(&rt.state.dock), 16.0 + 560.0, "the edge, then the expanded composer");
    rt.update(|host, _| assert!(open(host, Request::New(Box::default()))));
    settle(&mut rt);
    assert_eq!(footprint(&rt.state.dock), 16.0 + 240.0 + 16.0 + 560.0, "a title bar beside it");
    click(&mut rt, "composer-2-full-size");
    assert_eq!(footprint(&rt.state.dock), 16.0 + 240.0, "the one filling the window isn't in the corner");
    rt.update(|host, _| host.dock = Dock::default());
    assert_eq!(footprint(&rt.state.dock), 0.0);
}

#[test]
fn a_composer_fits_a_small_window() {
    let mut rt = Runtime::new(Host::new(), view_all, (480.0, 400.0), Env { system_dark: false, scale: 1.0 });
    rt.frame(0.0);
    rt.update(|host, _| assert!(open(host, Request::New(Box::default()))));
    settle(&mut rt);
    let [x, y, w, h] = rt.presented("composer-1-panel").unwrap().0;
    assert!(x >= 16.0 && y >= 16.0, "inside the window's edge: {x}, {y}");
    assert!(x + w <= 480.0 - 16.0 + 0.5 && y + h <= 400.0 - 16.0 + 0.5, "{w}×{h} at {x}, {y}");
    assert!(rt.find("composer-1-send").is_some(), "its actions still show");
}

#[test]
fn a_reply_waits_for_what_it_quotes() {
    let mut rt = window();
    let lunch = message(&rt.state.store, "lunch@example.org");
    rt.update(|host, _| assert!(open(host, Request::Answer(lunch, Answer::Reply))));
    settle(&mut rt);
    assert!(rt.find("composer-1-preparing").is_some());
    let [(composer, read, false)] = rt.state.reads.as_slice() else { panic!("one read, without files") };
    let (composer, read) = (*composer, *read);
    assert_eq!(read, lunch);

    let text = "Hey!\n\nAre you free for lunch on Friday?".to_owned();
    rt.update(|host, _| read_original(host, composer, text));
    settle(&mut rt);
    assert!(rt.find("composer-1-preparing").is_none());
    let writing = only(&rt);
    assert_eq!(writing.draft.subject, "Re: Lunch on Friday?");
    assert_eq!(writing.draft.to, "Anan Thongdee <anan@example.org>");
    assert!(writing.draft.quoted().contains("> Are you free for lunch on Friday?"));
    assert_eq!(focused(writing), Some(Field::Body));

    rt.update(|host, _| assert!(open(host, Request::Answer(lunch, Answer::Reply))));
    assert_eq!(rt.state.dock.composers().len(), 1, "one reply to a message at a time");
}

#[test]
fn a_replys_quote_waits_behind_three_dots_and_can_be_taken_off() {
    let mut rt = window();
    let lunch = message(&rt.state.store, "lunch@example.org");
    rt.update(|host, _| assert!(open(host, Request::Answer(lunch, Answer::Reply))));
    settle(&mut rt);
    let composer = rt.state.reads[0].0;
    rt.update(|host, _| read_original(host, composer, "Are you free for lunch on Friday?".to_owned()));
    settle(&mut rt);
    let quoted = |rt: &Runtime<Host>| texts(rt).iter().any(|text| text.contains("Are you free for lunch"));
    assert!(rt.find("composer-1-quoted").is_some() && !quoted(&rt), "as Gmail trims it");

    click(&mut rt, "composer-1-quoted");
    assert!(rt.find("composer-1-enclosed").is_some() && quoted(&rt));
    assert!(texts(&rt).iter().any(|text| text.ends_with("wrote:")), "under its attribution");

    click(&mut rt, "composer-1-unquote");
    assert!(only(&rt).draft.enclosure.is_none(), "a reply that quotes nothing");
    assert!(rt.find("composer-1-quoted").is_none() && !quoted(&rt));
    assert!(only(&rt).saving.due().is_some(), "and kept so");
}

#[test]
fn a_forward_written_in_html_shows_as_it_was_written_once_its_page_is_read() {
    use ore_core::document::{Block, Text};
    let mut rt = window();
    let lunch = message(&rt.state.store, "lunch@example.org");
    rt.update(|host, _| assert!(open(host, Request::Answer(lunch, Answer::Forward))));
    settle(&mut rt);
    let composer = rt.state.reads[0].0;
    let html = Some("<p>Lunch is <b>on us</b> on Friday.</p>".to_owned());
    let original = Original { text: Some("Lunch is on us on Friday.".to_owned()), html, ..Original::default() };
    rt.update(|host, _| read(host, composer, original));
    settle(&mut rt);
    let said = |rt: &Runtime<Host>| texts(rt).iter().any(|text| text.contains("Lunch is"));
    assert!(texts(&rt).iter().any(|text| text.contains("Forwarded message")), "its block shows at once");
    assert!(!said(&rt), "its words wait for its page rather than show as text, then change");
    let wanted: Vec<ComposerId> = rt.state.dock.enclosures().map(|(id, _)| id).collect();
    assert_eq!(wanted, [composer], "the host is asked to read it");

    let page = Document::new(vec![Block::Paragraph(Text::plain("Lunch is on us on Friday."))], Vec::new());
    rt.update(|host, _| {
        host.pages.insert(composer, page);
    });
    settle(&mut rt);
    assert!(rt.find("composer-1-enclosed-body").is_some(), "drawn as the reader draws a body");
    assert!(said(&rt));
}

#[test]
fn a_replys_quote_is_read_as_a_page_only_while_it_shows() {
    let mut rt = window();
    let lunch = message(&rt.state.store, "lunch@example.org");
    rt.update(|host, _| assert!(open(host, Request::Answer(lunch, Answer::Reply))));
    settle(&mut rt);
    let composer = rt.state.reads[0].0;
    let html = Some("<p>Are you free for lunch on Friday?</p>".to_owned());
    let original = Original { text: Some("Are you free for lunch on Friday?".to_owned()), html, ..Original::default() };
    rt.update(|host, _| read(host, composer, original));
    settle(&mut rt);
    assert_eq!(rt.state.dock.enclosures().count(), 0, "behind its dots, nothing to read");
    click(&mut rt, "composer-1-quoted");
    assert_eq!(rt.state.dock.enclosures().count(), 1);
}

#[test]
fn an_account_removed_closes_the_replies_to_its_mail_and_moves_what_is_written_from_it() {
    let mut rt = window();
    let lunch = message(&rt.state.store, "lunch@example.org");
    let going = rt.state.store.message(lunch).unwrap().account;
    let from = Request::New(Box::new(Prefill { account: Some(going), ..Prefill::default() }));
    rt.update(|host, _| assert!(open(host, from)));
    settle(&mut rt);
    type_text(&mut rt, "ploy@ore.example");
    rt.update(|host, _| assert!(open(host, Request::Answer(lunch, Answer::Reply))));
    settle(&mut rt);
    let [(reply, _, _)] = rt.state.reads.as_slice() else { panic!("the reply waits for what it quotes") };
    let reply = *reply;

    rt.update(|host, _| account_removed(host, going));
    settle(&mut rt);
    assert!(rt.find("composer-2-panel").is_none(), "the reply goes with what it answers");
    assert_eq!(rt.state.saves, 1, "what was typed is kept where it went");
    click(&mut rt, "composer-1-title-bar");
    assert!(rt.find("composer-1-alert-dialog").is_some(), "and says so");

    rt.update(|host, _| read_original(host, reply, "Lunch?".to_owned()));
    assert_eq!(rt.state.dock.composers().len(), 1, "what comes for the reply after is passed over");
}

#[test]
fn a_message_kept_nowhere_asks_before_it_closes() {
    let mut rt = window();
    rt.update(|host, _| host.store.remove_account(fixture::WORK).unwrap());
    rt.update(|host, _| assert!(open(host, Request::New(Box::default()))));
    settle(&mut rt);
    type_text(&mut rt, "ploy@ore.example");
    rt.update(|host, _| {
        account_removed(host, fixture::PERSONAL);
        host.store.remove_account(fixture::PERSONAL).unwrap();
    });
    settle(&mut rt);
    click(&mut rt, "composer-1-alert-ok");

    click(&mut rt, "composer-1-minimize");
    click(&mut rt, "composer-1-close");
    assert!(rt.find("composer-1-close-dialog").is_some(), "closing it, even minimized, asks first");
    assert_eq!(rt.presented_focus_key(), Some("composer-1-close-cancel"));
    rt.key(KeyEvent { key: Key::Enter, mods: Mods::default() });
    settle(&mut rt);
    assert!(rt.find("composer-1-close-dialog").is_none());
    assert!(!rt.state.dock.is_empty(), "Return keeps it");

    click(&mut rt, "composer-1-close");
    click(&mut rt, "composer-1-close-confirm");
    assert!(rt.state.dock.is_empty());
    assert_eq!(rt.state.saves, 0, "kept nowhere");
}

pub(crate) fn read_original(host: &mut Host, composer: ComposerId, text: String) {
    read(host, composer, Original { text: Some(text), ..Original::default() });
}

#[test]
fn files_dropped_on_a_composer_attach_once_read() {
    let mut rt = writing_new();
    let (x, y) = rt.find("composer-1-panel").unwrap();
    rt.drop_files(vec![PathBuf::from("/tmp/plan.pdf")], Some((x, y)));
    settle(&mut rt);
    let [(batch, paths)] = rt.state.file_reads.as_slice() else { panic!("one batch") };
    let batch = *batch;
    assert_eq!(paths, &[PathBuf::from("/tmp/plan.pdf")]);
    assert!(texts(&rt).iter().any(|text| text == "plan.pdf"), "its name stands in for it");

    let file = OutgoingAttachment {
        name: "plan.pdf".to_owned(),
        mime_type: "application/pdf".to_owned(),
        data: Arc::from(&b"%PDF"[..]),
    };
    rt.update(|host, tx| attach(host, batch, 0, Ok(file), tx.clock()));
    settle(&mut rt);
    assert_eq!(only(&rt).draft.files.len(), 1);
    assert!(rt.find("composer-1-file-0").is_some());

    click(&mut rt, "composer-1-file-0-remove");
    assert!(only(&rt).draft.files.is_empty());
    assert!(rt.find("composer-1-files").is_none());
}

#[test]
fn a_file_that_cant_be_read_is_said() {
    let mut rt = writing_new();
    let (x, y) = rt.find("composer-1-panel").unwrap();
    rt.drop_files(vec![PathBuf::from("/tmp/locked.pdf")], Some((x, y)));
    settle(&mut rt);
    let batch = rt.state.file_reads[0].0;
    rt.update(|host, tx| attach(host, batch, 0, Err(Unattached::Unreadable("locked.pdf".to_owned())), tx.clock()));
    settle(&mut rt);
    assert!(texts(&rt).iter().any(|text| text == "Couldn’t read “locked.pdf”, so it isn’t attached."));
    assert!(only(&rt).coming.is_empty());
}

#[test]
fn files_left_out_for_either_reason_are_said_together() {
    let mut rt = writing_new();
    let (x, y) = rt.find("composer-1-panel").unwrap();
    let dropped = ["Photos", "pipe", "film.mov", "backup.zip"].map(|name| PathBuf::from("/tmp").join(name));
    rt.drop_files(dropped.to_vec(), Some((x, y)));
    settle(&mut rt);
    let batch = rt.state.file_reads[0].0;
    let unattached = [
        Unattached::Unreadable("Photos".to_owned()),
        Unattached::TooLarge("film.mov".to_owned()),
        Unattached::Unreadable("pipe".to_owned()),
        Unattached::TooLarge("backup.zip".to_owned()),
    ];
    for (index, unattached) in unattached.into_iter().enumerate() {
        rt.update(|host, tx| attach(host, batch, index, Err(unattached), tx.clock()));
        settle(&mut rt);
        assert_eq!(asked(&rt), index == 3, "said once the last has come, not one alert after another");
    }
    let said = "Couldn’t read “Photos” and “pipe”, so they aren’t attached. “film.mov” and “backup.zip” are too \
                large to send by email, so they aren’t attached.";
    assert!(texts(&rt).iter().any(|text| text == said), "{:?}", texts(&rt));
    assert!(only(&rt).coming.is_empty());
}

#[test]
fn a_file_slow_to_come_can_be_stopped_and_sending_waits_for_it_no_longer() {
    let mut rt = writing_new();
    type_text(&mut rt, "ploy@ore.example");
    let (x, y) = rt.find("composer-1-panel").unwrap();
    rt.drop_files(vec![PathBuf::from("/tmp/notes.txt"), PathBuf::from("/Volumes/Far/film.mov")], Some((x, y)));
    settle(&mut rt);
    let batch = rt.state.file_reads[0].0;
    let file = OutgoingAttachment {
        name: "notes.txt".to_owned(),
        mime_type: "text/plain".to_owned(),
        data: Arc::from(&b"step one"[..]),
    };
    rt.update(|host, tx| attach(host, batch, 0, Ok(file), tx.clock()));
    settle(&mut rt);
    assert_eq!(only(&rt).draft.files.len(), 1, "each comes as it is read");
    assert!(!can_send(&rt), "the other is still on its way");

    let [coming] = coming_keys(&rt).try_into().expect("one file on its way");
    click(&mut rt, &format!("{coming}-stop"));
    assert!(can_send(&rt), "stopped, it holds sending up no longer");
    assert!(rt.find(&coming).is_none());
    assert!(!asked(&rt), "the person stopped it: nothing to say");

    // Read at last, it is let go.
    let late =
        OutgoingAttachment { name: "film.mov".to_owned(), mime_type: "video/quicktime".to_owned(), ..file_of(&rt) };
    rt.update(|host, tx| attach(host, batch, 1, Ok(late), tx.clock()));
    settle(&mut rt);
    assert_eq!(only(&rt).draft.files.len(), 1);
}

#[test]
fn stopping_the_last_file_to_come_says_those_that_couldnt_be_attached() {
    let mut rt = writing_new();
    let (x, y) = rt.find("composer-1-panel").unwrap();
    rt.drop_files(vec![PathBuf::from("/tmp/locked.pdf"), PathBuf::from("/Volumes/Far/film.mov")], Some((x, y)));
    settle(&mut rt);
    let batch = rt.state.file_reads[0].0;
    rt.update(|host, tx| attach(host, batch, 0, Err(Unattached::Unreadable("locked.pdf".to_owned())), tx.clock()));
    settle(&mut rt);
    assert!(!asked(&rt), "one is still on its way");

    let [coming] = coming_keys(&rt).try_into().expect("one file on its way");
    click(&mut rt, &format!("{coming}-stop"));
    assert!(texts(&rt).iter().any(|text| text == "Couldn’t read “locked.pdf”, so it isn’t attached."));
    assert!(only(&rt).coming.is_empty());
}

/// The keys of the chips of the files on their way.
fn coming_keys(rt: &Runtime<Host>) -> Vec<String> {
    let is_chip = |key: &str| key.starts_with("composer-1-coming-") && !key.ends_with("-stop");
    let shown = rt.elements().into_iter().filter(|element| !element.exiting);
    shown.filter_map(|element| element.key).filter(|key| is_chip(key)).collect()
}

/// Whether the menu bar offers to send the message in front.
pub(crate) fn can_send(rt: &Runtime<Host>) -> bool {
    offers(&rt.state).iter().any(|offer| offer.title == "Send" && offer.enabled)
}

/// Whether the composer asks the person something.
fn asked(rt: &Runtime<Host>) -> bool {
    rt.state.dock.is_asking()
}

/// The first file attached, to make another like it.
fn file_of(rt: &Runtime<Host>) -> OutgoingAttachment {
    only(rt).draft.files[0].clone()
}

#[test]
fn composers_that_dont_fit_wait_in_a_menu_and_open_from_it() {
    let mut rt = Runtime::new(Host::new(), view_all, (900.0, 640.0), Env { system_dark: false, scale: 1.0 });
    rt.frame(0.0);
    for _ in 0..8 {
        rt.update(|host, _| assert!(open(host, Request::New(Box::default()))));
        settle(&mut rt);
    }
    assert_eq!(shown_panels(&rt), ["composer-7-panel", "composer-8-panel"], "the newest, beside the one expanded");
    for key in shown_panels(&rt) {
        let (x, _) = rt.find(&key).unwrap();
        assert!((0.0..900.0).contains(&x), "{key} is in the window, at {x}");
    }
    assert!(texts(&rt).contains(&"6 More".to_owned()), "{:?}", texts(&rt));

    click(&mut rt, "composer-more");
    click(&mut rt, "composer-2-more");
    assert_eq!(rt.state.dock.expanded().map(|id| id.key("panel")), Some("composer-2-panel".to_owned()));
    assert_eq!(shown_panels(&rt), ["composer-2-panel", "composer-8-panel"], "the newest minimized beside it");
    assert!(rt.find("composer-2-more").is_none(), "the menu closed");
}

/// The keys of the composers' panels that show, in the order they lie.
fn shown_panels(rt: &Runtime<Host>) -> Vec<String> {
    let is_panel = |key: &str| key.starts_with("composer-") && key.ends_with("-panel");
    let shown = rt.elements().into_iter().filter(|element| !element.exiting);
    shown.filter_map(|element| element.key).filter(|key| is_panel(key)).collect()
}

#[test]
fn a_draft_written_elsewhere_is_saved_in_its_place() {
    let mut rt = window();
    let elsewhere = message(&rt.state.store, "lunch-re@example.com");
    rt.update(|host, _| assert!(open(host, Request::Edit(elsewhere))));
    settle(&mut rt);
    let composer = rt.state.reads[0].0;
    rt.update(|host, _| {
        read(
            host,
            composer,
            Original {
                text: Some("Friday works! 12:00?".to_owned()),
                html: Some("<p>Hi</p>".to_owned()),
                ..Original::default()
            },
        )
    });
    settle(&mut rt);
    assert!(texts(&rt).iter().any(|text| text == "Formatting Not Kept"));
    click(&mut rt, "composer-1-alert-ok");

    type_text(&mut rt, " See you there.");
    click(&mut rt, "composer-1-close");
    let kept = rt.state.store.draft(elsewhere).expect("in the place of the one written elsewhere");
    assert_eq!(kept.text, "Friday works! 12:00? See you there.");
}

/// What the menu bar is offered, as `(title, enabled)`.
fn offered(rt: &Runtime<Host>) -> Vec<(&'static str, bool)> {
    offers(&rt.state).iter().map(|offer| (offer.title, offer.enabled)).collect()
}

#[test]
fn the_menu_bar_is_offered_the_composers_commands_on_the_expanded_one() {
    let mut rt = window();
    assert!(offered(&rt).iter().all(|&(_, enabled)| !enabled), "no composer, nothing to do");
    let mut ran = true;
    rt.update(|host, tx| ran = run(host, Command::Send, tx));
    assert!(!ran);

    let mut rt = writing_new();
    assert_eq!(
        offered(&rt),
        [
            ("Send", false),
            ("Attach Files…", true),
            ("Discard Draft", true),
            ("Write with AI…", false),
            ("To", true),
            ("Cc", true),
            ("Bcc", true),
            ("Subject", true),
            ("Bold", true),
            ("Italic", true),
            ("Underline", true),
            ("Strikethrough", true),
            ("Numbered List", true),
            ("Bulleted List", true),
            ("Indent Less", true),
            ("Indent More", true),
            ("Quote", true),
            ("Remove Formatting", true),
            ("Insert Link…", true),
        ],
        "Send waits for someone to send to, Write with AI… for a provider; the fields go as their labels name them",
    );
    type_text(&mut rt, "ploy@ore.example");
    assert_eq!(offered(&rt)[0], ("Send", true));

    click(&mut rt, "composer-1-minimize");
    assert!(offered(&rt).iter().all(|&(_, enabled)| !enabled), "minimized, it isn't the one written in");
}

#[test]
fn a_command_from_the_menu_bar_does_what_its_key_does() {
    let mut rt = writing_new();
    let mut ran = false;
    rt.update(|host, tx| ran = run(host, Command::GoTo(Field::Bcc), tx));
    settle(&mut rt);
    assert!(ran);
    assert_eq!(focused(only(&rt)), Some(Field::Bcc), "Bcc shows, with the keyboard in it");

    rt.update(|host, tx| ran = run(host, Command::Discard, tx));
    settle(&mut rt);
    assert!(rt.state.dock.composers().is_empty(), "an empty draft goes without asking");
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
