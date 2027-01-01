use std::collections::HashMap;
use std::time::Duration;

use ore_core::chat::{ChatOrder, ConversationView};
use ore_core::density::Density;
use ore_core::document::RemoteContent;
use ore_core::newer::Reveal;
use ore_core::renderer::Renderer;
use ore_core::{AccountEdit, AccountId, Category, MailStore, Platform, Tabs, fixture};
use ore_ui::keys::{Keymap, Reads, ShortcutGroup};
use ore_ui::{Contrast, PaneStyle, Theme};
use rune::{Cx, El, ElementInfo, Env, Key, KeyEvent, Mods, Runtime, Tx, row, text};
use rune_kit::Kit;

use super::*;
use crate::general::AppIcon;

pub(crate) struct Host {
    theme: Theme,
    pub(crate) settings: Settings,
    pub(crate) choices: Choices,
    /// The keys the person changed.
    pub(crate) keymap: Keymap,
    /// Every choice made, in order.
    pub(crate) made: Vec<Choice>,
    pub(crate) store: MailStore,
    /// Which app opens email links, where the system would say; none to start with.
    pub(crate) has_web_view: bool,
    pub(crate) mail_app: Option<MailApp>,
    /// How many times the system has been asked to make Ore that app.
    pub(crate) claims: usize,
    /// How many times the way to add an account was opened.
    pub(crate) adding: usize,
    /// Where keeping each account in step stands; the rest are kept here alone.
    pub(crate) statuses: HashMap<AccountId, Status>,
    /// The accounts the person asked to sign in again, in turn.
    pub(crate) reconnected: Vec<AccountId>,
    /// The accounts removed, in turn, and how far each removal reached.
    pub(crate) removed: Vec<(AccountId, Removal)>,
    /// The pages opened, in turn.
    pub(crate) links: Vec<String>,
    /// Whether the system would show Ore's notifications; unknown to start with.
    pub(crate) notification_access: Option<NotificationAccess>,
    /// How many times the system's settings for Ore's notifications were opened.
    pub(crate) notification_settings: usize,
    /// This copy's updates, where it would keep itself current; none to start with.
    pub(crate) updates: Option<Updates>,
    /// How many times the person asked to look for a newer Ore, and to take the one on offer.
    pub(crate) checks: usize,
    pub(crate) installs: usize,
    pub(crate) ai: ore_ai::Setup,
    /// The keys sent to the credential store, in turn, by provider: none for one forgotten.
    pub(crate) keys: Vec<(ore_ai::Provider, Option<String>)>,
    /// The last request made of the credential store or of a provider.
    pub(crate) asked: u64,
    /// The accounts whose style was asked for, in turn, and the requests stopped.
    pub(crate) styles_asked: Vec<AccountId>,
    pub(crate) stopped: Vec<ore_ai::AskId>,
    /// The filters run on the mail already here, in turn.
    pub(crate) filtered: Vec<(AccountId, ore_core::Filter)>,
}

impl SettingsHost for Host {
    fn settings(&self) -> &Settings {
        &self.settings
    }

    fn settings_mut(&mut self) -> &mut Settings {
        &mut self.settings
    }

    fn choices(&self) -> &Choices {
        &self.choices
    }

    fn make_choice(&mut self, choice: Choice) {
        self.choices.apply(choice);
        self.made.push(choice);
    }

    fn shortcuts(&self) -> Vec<ShortcutGroup> {
        let listed = |bindings: &[Binding<&'static str>], reads| {
            bindings.iter().map(|binding| self.keymap.shortcut(binding, binding.command, reads)).collect()
        };
        vec![
            ShortcutGroup { title: "Messages", shortcuts: listed(&MESSAGES, Reads::Mail) },
            ShortcutGroup { title: "Mail", shortcuts: listed(&WINDOW, Reads::Window) },
            ShortcutGroup { title: "Calendar", shortcuts: listed(&CALENDAR, Reads::Calendar) },
            ShortcutGroup { title: "Writing", shortcuts: listed(&WRITING, Reads::Writing) },
        ]
    }

    fn keyboard(&self) -> Keyboard<'_> {
        Keyboard { keymap: &self.keymap, single_keys: self.choices.single_keys }
    }

    fn change_shortcuts(&mut self, changes: Vec<Change>) {
        for change in changes {
            self.keymap.change(change);
        }
        let listed: Vec<_> = self.shortcuts().into_iter().flat_map(|group| group.shortcuts).collect();
        self.keymap.settle(&listed);
    }

    fn restore_shortcuts(&mut self) {
        self.keymap = Keymap::default();
    }

    fn store(&self) -> &MailStore {
        &self.store
    }

    fn edit_account(&mut self, id: AccountId, edit: AccountEdit) {
        self.store.edit_account(id, edit).unwrap();
    }

    fn move_account(&mut self, id: AccountId, position: usize) {
        self.store.move_account(id, position).unwrap();
    }

    fn unblock(&mut self, id: AccountId, email: &str) {
        let blocked = self.store.account(id).unwrap().blocking(email, false);
        self.edit_account(id, AccountEdit::Blocked(blocked));
    }

    fn filter_existing(&mut self, id: AccountId, filter: &ore_core::Filter) {
        self.filtered.push((id, filter.clone()));
    }

    fn remove_account(&mut self, id: AccountId, removal: Removal, _: &mut Tx) {
        self.store.remove_account(id).unwrap();
        self.removed.push((id, removal));
    }

    fn open_link(&mut self, href: &Href, _: &mut Tx) {
        self.links.push(href.as_str().to_owned());
    }

    fn add_account(&mut self) {
        self.adding += 1;
    }

    fn sync_status(&self, id: AccountId) -> Option<Status> {
        self.statuses.get(&id).cloned()
    }

    fn reconnect(&mut self, id: AccountId) {
        self.reconnected.push(id);
    }

    fn has_web_view(&self) -> bool {
        self.has_web_view
    }

    fn mail_app(&self) -> Option<&MailApp> {
        self.mail_app.as_ref()
    }

    fn make_default_mail_app(&mut self) {
        let Some(mail_app) = &mut self.mail_app else { return };
        if mail_app.step(MailAppEvent::Ask) == MailAppEffect::Claim {
            self.claims += 1;
        }
    }

    fn notification_access(&self) -> Option<NotificationAccess> {
        self.notification_access
    }

    fn open_notification_settings(&mut self, _: &mut Tx) {
        self.notification_settings += 1;
    }

    fn updates(&self) -> Option<&Updates> {
        self.updates.as_ref()
    }

    fn check_for_updates(&mut self) {
        self.checks += 1;
    }

    fn install_update(&mut self) {
        self.installs += 1;
    }

    fn calendar_settings(&self, _: &Kit, layer: &mut Vec<El>) -> El {
        layer.push(text("Over the page").key("calendar-settings-over"));
        text("The calendar's choices").key("calendar-settings")
    }

    fn ai_setup(&self) -> &ore_ai::Setup {
        &self.ai
    }

    fn change_ai(&mut self, change: ore_ai::Change) -> bool {
        self.ai.apply(change)
    }

    fn keep_key(&mut self, provider: ore_ai::Provider, key: ore_core::Secret) -> ore_ai::AskId {
        self.keys.push((provider, Some(key.expose().to_owned())));
        self.ask()
    }

    fn forget_key(&mut self, provider: ore_ai::Provider) -> ore_ai::AskId {
        self.keys.push((provider, None));
        self.ask()
    }

    fn learn_style(&mut self, id: AccountId) -> ore_ai::AskId {
        self.styles_asked.push(id);
        self.ask()
    }

    fn stop_learning(&mut self, ask: ore_ai::AskId) {
        self.stopped.push(ask);
    }
}

impl Host {
    /// A request none has been before.
    pub(crate) fn ask(&mut self) -> ore_ai::AskId {
        self.asked += 1;
        ore_ai::AskId(self.asked)
    }
}

pub(crate) const REPLY: Chord = command('r').with(ChordMod::Alt);

/// The shortcuts of the window Settings is in, each by what it does.
pub(crate) const MESSAGES: [Binding<&str>; 4] = [
    Binding::new("answer.reply", "Reply", Keys::single('r').or(&[REPLY])),
    Binding::new("message.mark-read", "Mark as Read", Keys::single('I')),
    Binding::new("go.inbox", "Go to Inboxes", Keys::then('g', 'i')),
    Binding::new("conversation.summarize", "Summarize…", Keys::NONE),
];
const WINDOW: [Binding<&str>; 2] = [
    Binding::new("window.undo", "Undo", Keys::chords(&[command('z')])),
    Binding::new("window.get-mail", "Get Mail", Keys::chords(&[command('r'), command('n').with(ChordMod::Shift)])),
];
const CALENDAR: [Binding<&str>; 2] = [
    Binding::new("calendar.refresh", "Refresh Calendars", Keys::chords(&[command('r')])),
    Binding::new("calendar.copy-event", "Copy Event", Keys::chords(&[command('c')])),
];
const WRITING: [Binding<&str>; 1] = [Binding::new("writing.bold", "Bold", Keys::chords(&[command('b')]))];

/// `key` with ⌘ on a Mac, Ctrl elsewhere.
const fn command(key: char) -> Chord {
    Chord::new(ChordKey::Char(key)).with(ChordMod::Primary)
}

fn view(host: &Host, cx: &mut Cx<Host>) -> El {
    // As the app's window: a click presses a button without taking the keyboard.
    cx.keyboard_focus_only();
    let scheme = host.theme.scheme(false, Contrast::Standard, PaneStyle::Separate);
    let mut layer = Vec::new();
    overlay(host, scheme, &mut layer);
    let foot = row().w_full().h_full().child(button(host, scheme)).children(update_button(host, scheme));
    rune_kit::root(foot, layer)
}

pub(crate) fn window() -> Runtime<Host> {
    window_of((900.0, 700.0))
}

/// A window `size` across, Settings closed.
fn window_of(size: (f32, f32)) -> Runtime<Host> {
    let host = Host {
        theme: Theme::ore(),
        settings: Settings::default(),
        choices: Choices::DEFAULT,
        keymap: Keymap::default(),
        made: Vec::new(),
        store: fixture::demo(),
        has_web_view: false,
        mail_app: None,
        claims: 0,
        adding: 0,
        statuses: HashMap::new(),
        reconnected: Vec::new(),
        removed: Vec::new(),
        links: Vec::new(),
        notification_access: None,
        notification_settings: 0,
        updates: None,
        checks: 0,
        installs: 0,
        ai: ore_ai::Setup::default(),
        keys: Vec::new(),
        asked: 0,
        styles_asked: Vec::new(),
        stopped: Vec::new(),
        filtered: Vec::new(),
    };
    let mut rt = Runtime::new(host, view, size, Env { system_dark: false, scale: 1.0 });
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

/// Presses the segment named `name` of a choice or of the tabs.
pub(crate) fn pick(rt: &mut Runtime<Host>, name: &str) {
    press_segment(rt, name, |_| true);
}

/// Presses the segment named `name` of the choice keyed `choice`, where another has one by the same
/// name.
pub(crate) fn pick_of(rt: &mut Runtime<Host>, choice: &str, name: &str) {
    let [x, y, w, h] = reach(rt, choice, |e| e.key.as_deref() == Some(choice));
    press_segment(rt, name, |[left, top, ..]| left >= x && left < x + w && top >= y && top < y + h);
}

fn press_segment(rt: &mut Runtime<Host>, name: &str, at: impl Fn([f32; 4]) -> bool) {
    let found = |e: &ElementInfo| matches!(e.role, "radio" | "tab") && e.label.as_deref() == Some(name) && at(e.rect);
    let [x, y, w, h] = reach(rt, name, found);
    let (x, y) = (x + w / 2.0, y + h / 2.0);
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    settle(rt);
}

/// Clicks the control keyed `key`, scrolled to first.
pub(crate) fn press(rt: &mut Runtime<Host>, key: &str) {
    reach(rt, key, |e| e.key.as_deref() == Some(key));
    rt.click(key);
    settle(rt);
}

/// Where the element `found` picks out, `what`, is, scrolled to, as the person would, when the
/// page runs past the panel.
pub(crate) fn reach(rt: &mut Runtime<Host>, what: &str, found: impl Fn(&ElementInfo) -> bool) -> [f32; 4] {
    let at = |rt: &Runtime<Host>| element(rt, &found).unwrap_or_else(|| panic!("{what} is shown")).rect;
    let page = element(rt, |e| e.key.as_deref().is_some_and(|key| key.starts_with("settings-page-")));
    let [px, top, pw, ph] = page.expect("a page shows").rect;
    for _ in 0..24 {
        let [_, y, _, h] = at(rt);
        if y >= top && y + h <= top + ph {
            break;
        }
        rt.wheel(px + pw / 2.0, top + ph / 2.0, if y < top { 60.0 } else { -60.0 });
        settle(rt);
    }
    at(rt)
}

/// The gear opens Settings, on its first page.
pub(crate) fn opened() -> Runtime<Host> {
    let mut rt = window();
    rt.click("settings-button");
    settle(&mut rt);
    rt
}

#[test]
fn the_gear_opens_settings_on_general_and_escape_closes_it() {
    let mut rt = window();
    assert!(!shown(&rt, "settings"));
    rt.click("settings-button");
    settle(&mut rt);
    assert_eq!(rt.state.settings.page(), Some(Page::General));
    assert!(shown(&rt, "settings-appearance"));

    rt.key(KeyEvent { key: Key::Escape, mods: Mods::default() });
    settle(&mut rt);
    assert!(!rt.state.settings.is_open());
    assert!(!shown(&rt, "settings-appearance"));
}

#[test]
fn opening_settings_again_while_open_leaves_it_as_it_is() {
    let mut settings = Settings::default();
    assert_eq!(settings.page(), None);
    settings.show(Page::General);
    assert_eq!(settings.page(), None, "a page shows only while open");
    settings.open();
    settings.open();
    assert_eq!(settings.page(), Some(Page::General));
    settings.close();
    settings.close();
    assert!(!settings.is_open());
}

#[test]
fn the_theme_is_chosen_from_system_light_and_dark() {
    let mut rt = opened();
    pick(&mut rt, "Dark");
    assert_eq!(rt.state.made, [Choice::Appearance(Appearance::Dark)]);
    assert_eq!(rt.state.choices.appearance, Appearance::Dark);
    pick(&mut rt, "System");
    assert_eq!(rt.state.choices.appearance, Appearance::System);
}

#[test]
fn the_panes_are_set_apart_or_joined_as_chosen() {
    let mut rt = opened();
    assert_eq!(rt.state.choices.panes, PaneStyle::Separate);
    pick(&mut rt, "Joined");
    assert_eq!(rt.state.made, [Choice::Panes(PaneStyle::Joined)]);
    assert_eq!(rt.state.choices.panes, PaneStyle::Joined);
    pick(&mut rt, "Separate");
    assert_eq!(rt.state.choices.panes, PaneStyle::Separate);
}

#[test]
fn the_message_list_shows_rows_in_full_or_compact_as_chosen() {
    let mut rt = opened();
    assert_eq!(rt.state.choices.list_density, Density::Full);
    pick(&mut rt, "Compact");
    assert_eq!(rt.state.made, [Choice::ListDensity(Density::Compact)]);
    assert_eq!(rt.state.choices.list_density, Density::Compact);
    pick(&mut rt, "Full");
    assert_eq!(rt.state.choices.list_density, Density::Full);
}

#[test]
fn what_shows_designed_mail_is_chosen_where_the_system_has_a_web_view() {
    let mut rt = opened();
    assert!(rt.find("settings-renderer").is_none(), "nothing to choose between");
    rt.update(|host, _| host.has_web_view = true);
    settle(&mut rt);
    assert_eq!(rt.state.choices.renderer, Renderer::Ore);
    pick(&mut rt, "Web View");
    pick(&mut rt, "Automatic");
    assert_eq!(rt.state.made, [Choice::Renderer(Renderer::WebView), Choice::Renderer(Renderer::Automatic)]);
    assert_eq!(rt.state.choices.renderer, Renderer::Automatic);
}

#[test]
fn the_switch_loads_pictures_on_the_web_unasked_and_again_on_request() {
    let mut rt = opened();
    rt.click("settings-remote-content");
    settle(&mut rt);
    assert_eq!(rt.state.choices.remote_content, RemoteContent::Load);
    rt.click("settings-remote-content");
    settle(&mut rt);
    assert_eq!(rt.state.made, [Choice::RemoteContent(RemoteContent::Load), Choice::RemoteContent(RemoteContent::Ask)],);
}

#[test]
fn the_unread_count_on_the_icon_is_offered_where_the_platform_shows_one() {
    assert_eq!(AppIcon::on(Platform::Mac).map(|icon| icon.place), Some("Dock"));
    assert_eq!(AppIcon::on(Platform::Windows).map(|icon| icon.place), Some("Taskbar"));
    assert_eq!(AppIcon::on(Platform::Linux), None, "nothing shows a count on an app's icon there");

    let mut rt = opened();
    match AppIcon::on(Platform::current()) {
        Some(_) => {
            press(&mut rt, "settings-unread-badge");
            assert_eq!(rt.state.made, [Choice::UnreadBadge(false)]);
            assert!(!rt.state.choices.unread_badge);
        }
        None => assert!(rt.find("settings-unread-badge").is_none()),
    }
}

#[test]
fn conversations_read_as_threads_or_as_chats_newest_first_or_last() {
    let mut rt = opened();
    pick(&mut rt, "Chat");
    assert_eq!(rt.state.choices.conversation_view, ConversationView::Chat);
    press(&mut rt, "settings-chat-newest-first");
    assert_eq!(rt.state.choices.chat_order, ChatOrder::OldestFirst);
    pick(&mut rt, "Thread");
    assert_eq!(
        rt.state.made,
        [
            Choice::ConversationView(ConversationView::Chat),
            Choice::ChatOrder(ChatOrder::OldestFirst),
            Choice::ConversationView(ConversationView::Thread),
        ]
    );
}

#[test]
fn settings_opened_at_a_spot_shows_its_page_and_marks_it_until_the_person_leaves_the_page() {
    let mut settings = Settings::default();
    settings.open();
    settings.show(Page::Shortcuts);
    settings.close();

    settings.open_at(Spot::WindowTabs);
    assert_eq!((settings.page(), settings.spot()), (Some(Page::General), Some(Spot::WindowTabs)));
    settings.show(Page::General);
    assert_eq!(settings.spot(), Some(Spot::WindowTabs), "on its page still");
    settings.show(Page::Accounts);
    assert_eq!(settings.spot(), None);
    settings.show(Page::General);
    assert_eq!(settings.spot(), None, "back on the page, it was found already");

    settings.open_at(Spot::WindowTabs);
    settings.close();
    assert_eq!(settings.spot(), None);
    settings.open();
    assert_eq!((settings.page(), settings.spot()), (Some(Page::General), None), "as the person left it");
}

#[test]
fn tabs_are_turned_off_in_general_where_the_window_sends_the_person_scrolled_to() {
    // Short enough that the page runs past the panel.
    let mut rt = window_of((900.0, 300.0));
    rt.update(|host, tx| open_at(host, Spot::WindowTabs, tx));
    settle(&mut rt);
    let page = element(&rt, |e| e.key.as_deref() == Some("settings-page-general")).expect("General shows").visible;
    let row = element(&rt, |e| e.key.as_deref() == Some(Spot::WindowTabs.key())).expect("the row shows").rect;
    assert!(row[1] >= page[1] && row[1] + row[3] <= page[1] + page[3], "{row:?} in sight within {page:?}");

    rt.click("settings-window-tabs");
    settle(&mut rt);
    assert_eq!(rt.state.made, [Choice::WindowTabs(false)]);
    assert!(!rt.state.choices.window_tabs);
    press(&mut rt, "settings-window-tabs");
    assert!(rt.state.choices.window_tabs, "and back on where they were turned off");
}

#[test]
fn new_mail_above_the_list_brings_a_button_or_scrolls_up_to_it() {
    let mut rt = opened();
    assert_eq!(rt.state.choices.newer_mail, Reveal::Button);
    pick_of(&mut rt, "settings-newer-mail", "Scroll Up");
    assert_eq!(rt.state.choices.newer_mail, Reveal::Scroll);
    pick_of(&mut rt, "settings-newer-mail", "Show Button");
    assert_eq!(rt.state.made, [Choice::NewerMail(Reveal::Scroll), Choice::NewerMail(Reveal::Button)]);
}

#[test]
fn each_category_but_primary_has_a_tab_to_turn_on_or_off() {
    let mut rt = opened();
    assert!(rt.find("settings-inbox-tab-primary").is_none(), "Primary shows while any tab is on");
    press(&mut rt, "settings-inbox-tab-forums");
    press(&mut rt, "settings-inbox-tab-promotions");
    let tabs = Tabs::DEFAULT.with(Category::Forums, true).with(Category::Promotions, false);
    assert_eq!(rt.state.choices.inbox_tabs, tabs);
    for category in [Category::Social, Category::Updates, Category::Forums] {
        press(&mut rt, &format!("settings-inbox-tab-{}", category.name()));
    }
    assert_eq!(rt.state.choices.inbox_tabs, Tabs::NONE, "all off, the Inbox is one list");
}

#[test]
fn the_hold_to_take_a_message_back_is_off_or_up_to_thirty_seconds() {
    let mut rt = opened();
    pick_of(&mut rt, "settings-undo-send", "Off");
    assert_eq!(rt.state.choices.undo_send, Duration::ZERO);
    pick_of(&mut rt, "settings-undo-send", "30 s");
    assert_eq!(rt.state.made, [Choice::UndoSend(Duration::ZERO), Choice::UndoSend(Duration::from_secs(30))]);
}

#[test]
fn the_calendar_page_is_the_hosts_with_what_it_lays_over_the_panel_on_top() {
    let mut rt = opened();
    pick(&mut rt, "Calendar");
    assert_eq!(rt.state.settings.page(), Some(Page::Calendar));
    assert!(shown(&rt, "settings-page-calendar"));
    assert!(shown(&rt, "calendar-settings"), "the host's page, in the panel");

    let elements = rt.elements();
    let at = |key: &str| elements.iter().position(|e| !e.exiting && e.key.as_deref() == Some(key));
    let (page, over) = (at("settings-page-calendar"), at("calendar-settings-over"));
    assert!(over.is_some() && over > page, "its menus sit over the panel, not under it");

    pick(&mut rt, "General");
    assert!(!shown(&rt, "calendar-settings-over"), "only while its page is shown");
}
