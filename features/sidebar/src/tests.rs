use ore_core::{Account, AccountId, Action, MailIntent, Mailbox, MailboxId, Provider, ServerError, Timestamp, fixture};
use ore_ui::format;
use ore_ui::{Contrast, Theme};
use rune::{Cx, DragPayload, ElementInfo, Env, Runtime, el, row};

use super::*;

/// The key of the mail the pointer carries from beside the sidebar.
pub(crate) const MAIL: &str = "mail";

/// How tall the window is: enough for every mailbox of the demo.
pub(crate) const HEIGHT: f32 = 1000.0;

pub(crate) struct Host {
    theme: Theme,
    pub(crate) store: MailStore,
    pub(crate) scope: Scope,
    pub(crate) arrangement: Arrangement,
    /// Whether there is a list to show what is chosen.
    pub(crate) lists: bool,
    /// The conversations read last, and the one open.
    pub(crate) recents: Vec<MessageId>,
    pub(crate) reading: Option<MessageId>,
    calendar: bool,
    /// How many times the arrangement was handed over to keep.
    pub(crate) kept: usize,
    /// Where keeping each account in step stands; the rest are kept here alone.
    statuses: Vec<(AccountId, Status)>,
    /// The accounts whose password the person asked to give again, in turn.
    passwords: Vec<AccountId>,
    /// Whether the list counts conversations.
    conversations: bool,
    /// What a press on [`MAIL`] carries.
    pub(crate) payload: Option<DragPayload>,
    /// The mail the pointer is known to carry.
    pub(crate) carried: Option<Carried>,
    /// The mail let go on each mailbox, in turn.
    pub(crate) filed: Vec<(Carried, MailboxId)>,
}

impl SidebarHost for Host {
    fn store(&self) -> &MailStore {
        &self.store
    }

    fn conversations(&self) -> bool {
        self.conversations
    }

    fn selected_scope(&self) -> Option<Scope> {
        self.lists.then_some(self.scope)
    }

    fn select_scope(&mut self, scope: Scope, _: &mut Tx) {
        self.scope = scope;
    }

    fn arrangement(&self) -> &Arrangement {
        &self.arrangement
    }

    fn arrangement_mut(&mut self) -> &mut Arrangement {
        &mut self.arrangement
    }

    fn keep_arrangement(&mut self) {
        self.kept += 1;
    }

    fn sync_status(&self, account: AccountId) -> Option<Status> {
        self.statuses.iter().find(|(each, _)| *each == account).map(|(_, status)| status.clone())
    }

    fn update_password(&mut self, account: AccountId) {
        self.passwords.push(account);
    }

    fn carried(&self) -> Option<Carried> {
        self.carried.clone()
    }

    fn takes(&self, carried: &Carried, mailbox: MailboxId) -> bool {
        self.store.file_into(&carried.0, mailbox, self.scope, &carried.0).is_some()
    }

    fn file(&mut self, carried: &Carried, mailbox: MailboxId) {
        self.filed.push((carried.clone(), mailbox));
    }

    fn recents(&self) -> &[MessageId] {
        &self.recents
    }

    fn is_reading(&self, message: MessageId) -> bool {
        self.reading == Some(message)
    }

    fn open_recent(&mut self, message: MessageId) {
        self.reading = Some(message);
    }

    fn forget_recent(&mut self, message: MessageId) {
        self.recents.retain(|&recent| recent != message);
    }

    fn logo(&self, _: &str) -> Option<&Image> {
        None
    }

    fn shows_calendar(&self) -> bool {
        self.calendar
    }

    fn show_calendar(&mut self) {
        self.calendar = true;
    }
}

fn view(host: &Host, _: &mut Cx<Host>) -> El {
    let scheme = host.theme.scheme(false, Contrast::Standard);
    let mail = el().key(MAIL).size(80.0, 40.0).on_drag_payload(|host: &Host| host.payload.clone());
    let sidebar = row().w(240.0).h_full().child(super::view(host, scheme, None));
    rune_kit::root(row().h_full().child(sidebar).child(mail), Vec::new())
}

pub(crate) fn window(store: MailStore, arrangement: Arrangement) -> Runtime<Host> {
    let host = Host {
        theme: Theme::ore(),
        store,
        scope: Scope::AllInboxes,
        arrangement,
        lists: true,
        recents: Vec::new(),
        reading: None,
        calendar: false,
        kept: 0,
        statuses: Vec::new(),
        passwords: Vec::new(),
        conversations: false,
        payload: None,
        carried: None,
        filed: Vec::new(),
    };
    let mut rt = Runtime::new(host, view, (320.0, HEIGHT), Env { system_dark: false, scale: 1.0 });
    rt.frame(0.0);
    rt
}

/// Both of the demo's accounts opened by the person.
pub(crate) fn opened() -> Arrangement {
    let open = [fixture::PERSONAL, fixture::WORK].map(|account| (account, Mailboxes::Open));
    Arrangement::restore(&[], open, Space::All)
}

/// The demo, the first message of the personal Inbox beside the sidebar for the pointer to carry.
pub(crate) fn window_beside_mail() -> Runtime<Host> {
    let mut rt = window(fixture::demo(), opened());
    let message = rt.state.store.messages_in(Scope::Mailbox(fixture::PERSONAL_INBOX))[0];
    rt.state.payload = Some(DragPayload::new(Carried(vec![message])));
    rt.frame(0.0);
    rt
}

pub(crate) fn settle(rt: &mut Runtime<Host>) {
    rt.frame(1.0 / 60.0);
    rt.frame(1.0);
}

pub(crate) fn element(rt: &Runtime<Host>, found: impl Fn(&ElementInfo) -> bool) -> Option<ElementInfo> {
    rt.elements().into_iter().find(|element| !element.exiting && found(element))
}

pub(crate) fn shown(rt: &Runtime<Host>, key: &str) -> bool {
    element(rt, |element| element.key.as_deref() == Some(key)).is_some()
}

pub(crate) fn middle(element: &ElementInfo) -> (f32, f32) {
    let [x, y, w, h] = element.rect;
    (x + w / 2.0, y + h / 2.0)
}

/// Presses the header of the account titled `title`, where it closes and opens.
fn press_header(rt: &mut Runtime<Host>, title: &str) {
    let header = element(rt, |e| e.key.as_deref() == Some("section-header") && e.label.as_deref() == Some(title));
    press_at(rt, &header.expect("the account's header"));
}

/// Presses the row or tile keyed `key`.
pub(crate) fn press(rt: &mut Runtime<Host>, key: &str) {
    let pressed = element(rt, |e| e.key.as_deref() == Some(key));
    press_at(rt, &pressed.unwrap_or_else(|| panic!("{key} shows")));
}

pub(crate) fn press_at(rt: &mut Runtime<Host>, element: &ElementInfo) {
    let (x, y) = middle(element);
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    settle(rt);
}

/// The views across accounts, top to bottom.
fn views(rt: &Runtime<Host>) -> Vec<String> {
    let mut rows: Vec<ElementInfo> = rt
        .elements()
        .into_iter()
        .filter(|e| !e.exiting && e.key.as_deref().is_some_and(|key| key.starts_with("scope-")))
        .collect();
    rows.sort_by(|a, b| a.rect[1].total_cmp(&b.rect[1]));
    rows.into_iter().filter_map(|e| e.key).collect()
}

/// A store with the one account and its inbox.
fn one_account() -> MailStore {
    let mut store = MailStore::new();
    let account = Account::new(AccountId(1), Provider::Imap(ore_core::fixture::servers()), "pim@ore.example", "Pim");
    let inbox = Mailbox::new(MailboxId(1), account.id, MailboxRole::Inbox, "INBOX");
    store.add_account(account, vec![inbox]).unwrap();
    store
}

#[test]
fn the_views_across_accounts_come_in_the_persons_order() {
    let kept = ["all-mail", "flagged"].map(str::to_owned);
    let rt = window(fixture::demo(), Arrangement::restore(&kept, [], Space::All));
    assert_eq!(views(&rt), ["scope-all-mail", "scope-flagged", "scope-all-inboxes", "scope-snoozed", "scope-all-sent"]);
}

#[test]
fn all_sent_shows_only_across_two_accounts_or_more() {
    let rt = window(one_account(), Arrangement::default());
    assert_eq!(views(&rt), ["scope-all-inboxes", "scope-flagged", "scope-snoozed", "scope-all-mail"]);
    let rt = window(fixture::demo(), Arrangement::default());
    assert!(shown(&rt, "scope-all-sent"));
}

#[test]
fn flagged_counts_the_mail_flagged_and_all_inboxes_the_mail_unread() {
    let mut store = fixture::demo();
    let flagged = store.messages_in(Scope::Flagged).len();
    let mut rt = window(store.clone(), Arrangement::default());
    let said =
        |rt: &Runtime<Host>, key: &str| element(rt, |e| e.key.as_deref() == Some(key)).and_then(|e| e.description);
    assert_eq!(said(&rt, "scope-flagged").as_deref(), Some(flagged.to_string().as_str()));
    let unread = store.unread_count(Scope::AllInboxes).to_string();
    assert_eq!(said(&rt, "scope-all-inboxes").as_deref(), Some(unread.as_str()));
    assert_eq!(said(&rt, "scope-all-mail"), None, "no count where it would be noise");

    let unflagged = store
        .messages_in(Scope::AllMail)
        .iter()
        .copied()
        .find(|&id| store.message(id).is_some_and(|message| !message.is_flagged()));
    store.apply(&MailIntent::new(Action::Flag(true), unflagged), fixture::DAY0).unwrap();
    rt.update(|host, _| host.store = store);
    settle(&mut rt);
    assert_eq!(said(&rt, "scope-flagged"), Some((flagged + 1).to_string()));
}

#[test]
fn closing_an_account_puts_its_mailboxes_out_of_sight_and_keeps_that() {
    let mut rt = window(fixture::demo(), opened());
    let work_inbox = row_key(Scope::Mailbox(fixture::WORK_INBOX));
    let personal_inbox = row_key(Scope::Mailbox(fixture::PERSONAL_INBOX));
    let work = rt.state.store.account(fixture::WORK).unwrap().title().to_owned();
    assert!(shown(&rt, &work_inbox));

    press_header(&mut rt, &work);
    assert!(!shown(&rt, &work_inbox) && shown(&rt, &personal_inbox), "only the work account closes");
    assert!(rt.state.arrangement.is_closed(&rt.state.store, fixture::WORK));
    assert_eq!(rt.state.kept, 1);
    let header = element(&rt, |e| e.key.as_deref() == Some("section-header") && e.label.as_deref() == Some(&*work));
    assert_eq!(header.and_then(|e| e.expanded), Some(false), "it says it is closed");

    press_header(&mut rt, &work);
    assert!(shown(&rt, &work_inbox));
    assert!(!rt.state.arrangement.is_closed(&rt.state.store, fixture::WORK));
    assert_eq!(rt.state.kept, 2);
}

#[test]
fn accounts_start_closed_where_there_are_several_but_for_one_the_person_opened() {
    let rt = window(fixture::demo(), Arrangement::default());
    for inbox in [fixture::PERSONAL_INBOX, fixture::WORK_INBOX] {
        assert!(!shown(&rt, &row_key(Scope::Mailbox(inbox))));
    }
    let opened = Arrangement::restore(&[], [(fixture::WORK, Mailboxes::Open)], Space::All);
    let rt = window(fixture::demo(), opened);
    assert!(!shown(&rt, &row_key(Scope::Mailbox(fixture::PERSONAL_INBOX))));
    assert!(shown(&rt, &row_key(Scope::Mailbox(fixture::WORK_INBOX))));

    let rt = window(one_account(), Arrangement::default());
    assert!(shown(&rt, &row_key(Scope::Mailbox(MailboxId(1)))), "one alone is open");
}

#[test]
fn a_closed_account_says_how_much_unread_mail_waits_in_its_inbox() {
    let mut rt = window(fixture::demo(), Arrangement::default());
    let waiting = |rt: &Runtime<Host>| element(rt, |e| e.key.as_deref() == Some(&*waiting_key(fixture::WORK)));
    let unread = rt.state.store.unread_count(Scope::Mailbox(fixture::WORK_INBOX));
    assert!(unread > 0);
    assert_eq!(waiting(&rt).and_then(|e| e.text), Some(unread.to_string()));

    let work = rt.state.store.account(fixture::WORK).unwrap().title().to_owned();
    press_header(&mut rt, &work);
    assert!(waiting(&rt).is_none(), "open, its inbox's row says it");
}

#[test]
fn a_view_dragged_to_the_top_goes_there_and_the_order_is_kept() {
    let mut rt = window(fixture::demo(), Arrangement::default());
    let top = middle(&element(&rt, |e| e.key.as_deref() == Some("scope-all-inboxes")).unwrap());
    let (x, y) = middle(&element(&rt, |e| e.key.as_deref() == Some("scope-all-mail")).unwrap());
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    for step in 1..=6 {
        rt.pointer_move(x, y + (top.1 - y) * step as f32 / 6.0 - 4.0);
        rt.frame(f64::from(step) / 60.0);
    }
    rt.pointer_up(x, top.1 - 4.0);
    settle(&mut rt);

    assert_eq!(rt.state.arrangement.order(), ["all-mail", "all-inboxes", "flagged", "snoozed", "all-sent"]);
    assert_eq!(rt.state.kept, 1);
    assert_eq!(views(&rt), ["scope-all-mail", "scope-all-inboxes", "scope-flagged", "scope-snoozed", "scope-all-sent"]);
    assert_eq!(rt.state.scope, Scope::AllInboxes, "a drag opens nothing");
}

#[test]
fn a_press_on_a_view_that_doesnt_move_opens_it() {
    let mut rt = window(fixture::demo(), Arrangement::default());
    rt.click("scope-flagged");
    settle(&mut rt);
    assert_eq!(rt.state.scope, Scope::Flagged);
    assert_eq!(rt.state.kept, 0, "nothing moved, nothing to keep");
    assert_eq!(rt.state.arrangement.order(), ["all-inboxes", "flagged", "snoozed", "all-sent", "all-mail"]);
}

/// Has the host say `status` of the one account, and draws it.
fn say(rt: &mut Runtime<Host>, status: Status) {
    rt.update(|host, _| host.statuses = vec![(AccountId(1), status)]);
    settle(rt);
}

fn mark(rt: &Runtime<Host>) -> Option<ElementInfo> {
    let key = status_key(AccountId(1));
    element(rt, |element| element.key.as_deref() == Some(key.as_str()))
}

#[test]
fn an_accounts_name_is_marked_only_while_its_syncing_is_worth_a_look() {
    let mut rt = window(one_account(), Arrangement::default());
    assert!(mark(&rt).is_none(), "kept here alone");
    let at = Timestamp::from_second(1_796_428_800).unwrap();
    say(&mut rt, Status::Updated(Some(at)));
    assert!(mark(&rt).is_none(), "in step");

    let until = Timestamp::from_second(1_796_428_920).unwrap();
    say(&mut rt, Status::Paused { why: ServerError::Unavailable("No connection.".to_owned()), until });
    let tried_again = format!("No connection. Ore tries again at {}.", format::time_of_day(until));
    assert_eq!(mark(&rt).and_then(|mark| mark.help), Some(tried_again));

    say(&mut rt, Status::Failed(ServerError::Refused("The server has no mailbox “Trips”.".to_owned())));
    assert_eq!(mark(&rt).and_then(|mark| mark.help).as_deref(), Some("The server has no mailbox “Trips”."));
    say(&mut rt, Status::SignedOut);
    assert_eq!(mark(&rt).and_then(|mark| mark.help).as_deref(), Some("Ore isn’t signed in to this account."));
}

/// Presses the mark beside the one account's name.
fn press_mark(rt: &mut Runtime<Host>) {
    let (x, y) = middle(&mark(rt).expect("the mark"));
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    settle(rt);
}

#[test]
fn the_key_of_a_password_turned_down_asks_for_it_again() {
    let mut rt = window(one_account(), Arrangement::default());
    let until = Timestamp::from_second(1_796_428_920).unwrap();
    let why = ServerError::SignInRefused("Wrong password.".to_owned());
    say(&mut rt, Status::Paused { why, until });
    let key = mark(&rt).expect("marked");
    assert_eq!(key.label.as_deref(), Some("Update Password…"));
    assert_eq!(key.role, "button");

    press_mark(&mut rt);
    assert_eq!(rt.state.passwords, [AccountId(1)]);
    assert!(!rt.state.arrangement.is_closed(&rt.state.store, AccountId(1)), "the press is the key's, not the header's");

    say(&mut rt, Status::SignedOut);
    press_mark(&mut rt);
    assert_eq!(rt.state.passwords, [AccountId(1), AccountId(1)]);
}

#[test]
fn an_account_with_no_password_kept_has_a_key_that_only_says_why() {
    let mut store = MailStore::new();
    store.add_account(Account::new(AccountId(1), Provider::Demo, "pim@ore.example", "Pim"), Vec::new()).unwrap();
    let mut rt = window(store, Arrangement::default());
    say(&mut rt, Status::SignedOut);
    let key = mark(&rt).expect("marked");
    assert_eq!(key.label.as_deref(), Some("Ore isn’t signed in to this account."));
    assert_ne!(key.role, "button");

    press_mark(&mut rt);
    assert!(rt.state.passwords.is_empty());
}

#[test]
fn a_check_shows_its_loader_only_once_it_runs_long_enough_to_notice() {
    let mut rt = window(one_account(), Arrangement::default());
    rt.update(|host, _| host.statuses = vec![(AccountId(1), Status::Checking)]);
    rt.frame(0.5);
    let waiting = mark(&rt).expect("in place, waiting to show");
    assert_eq!(waiting.opacity * waiting.layer_opacity, 0.0, "not yet");
    rt.frame(1.0);
    let shown = mark(&rt).expect("shown");
    assert!(shown.opacity * shown.layer_opacity > 0.0, "a check this long shows");
    assert_eq!(shown.help.as_deref(), Some("Checking for mail…"));
}

#[test]
fn by_conversation_the_unread_count_is_of_conversations_as_gmails() {
    let mut store = fixture::demo();
    let inbox = Scope::Mailbox(fixture::WORK_INBOX);
    let listed = store.messages_in(inbox).into_owned();
    store.apply(&MailIntent::new(Action::MarkRead(false), listed.iter().copied()), fixture::DAY0).unwrap();
    let mut rt = window(store.clone(), opened());
    let said = |rt: &Runtime<Host>| {
        element(rt, |e| e.key.as_deref() == Some(&row_key(inbox))).and_then(|e| e.description).unwrap_or_default()
    };
    assert_eq!(said(&rt), store.unread_count(inbox).to_string(), "messages, while the list is by message");
    rt.update(|host, _| host.conversations = true);
    settle(&mut rt);
    let conversations = store.unread_conversations(inbox);
    assert!(conversations < store.unread_count(inbox));
    assert_eq!(said(&rt), conversations.to_string());
}
