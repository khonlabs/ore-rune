use ore_core::fixture::{PERSONAL, WORK};
use ore_core::sync::Status;
use ore_core::{
    Account, AccountEdit, AccountId, Directory, PendingWork, Provider, Revocation, SenderAlias, ServerError, Timestamp,
};
use rune::{Key, KeyEvent, KeyPlatform, Mods, Runtime};

use crate::account::{access, lost};
use crate::tests::{Host, element, opened, pick, reach, settle, shown, window_of};
use crate::{Removal, SettingsHost};

/// Settings open on Accounts.
fn accounts() -> Runtime<Host> {
    let mut rt = opened();
    pick(&mut rt, "Accounts");
    rt
}

/// Settings open on `id`'s page.
fn account(id: AccountId) -> Runtime<Host> {
    let mut rt = accounts();
    rt.click(&format!("settings-account-{}", id.0));
    settle(&mut rt);
    assert_eq!(rt.state.settings.opened_account(), Some(id));
    rt
}

fn press(rt: &mut Runtime<Host>, key: Key, mods: Mods) {
    rt.key(KeyEvent { key, mods });
    settle(rt);
}

fn type_text(rt: &mut Runtime<Host>, text: &str) {
    press(rt, Key::Text(text.to_owned()), Mods::default());
}

fn click(rt: &mut Runtime<Host>, key: &str) {
    assert!(shown(rt, key), "no {key} to click");
    rt.click(key);
    settle(rt);
}

/// Moves the keyboard on with Tab until it reaches `key`, which shows it.
fn tab_to(rt: &mut Runtime<Host>, key: &str) {
    for _ in 0..16 {
        if rt.presented_focus_key() == Some(key) {
            return;
        }
        press(rt, Key::Tab, Mods::default());
    }
    panic!("Tab never reaches {key}");
}

/// Where the element keyed `key` is, from the window's top.
fn top(rt: &Runtime<Host>, key: &str) -> f32 {
    element(rt, |e| e.key.as_deref() == Some(key)).unwrap_or_else(|| panic!("no {key}")).rect[1]
}

fn order(rt: &Runtime<Host>) -> Vec<AccountId> {
    rt.state.store.accounts().iter().map(|account| account.id).collect()
}

fn text_of(rt: &Runtime<Host>, key: &str) -> Option<String> {
    element(rt, |e| e.key.as_deref() == Some(key)).and_then(|e| e.text)
}

#[test]
fn the_accounts_are_listed_as_the_sidebar_lists_them_and_each_opens_its_page() {
    let mut rt = accounts();
    assert!(shown(&rt, "settings-page-accounts"));
    assert!(top(&rt, "settings-account-1") < top(&rt, "settings-account-2"));

    click(&mut rt, "settings-account-2");
    assert_eq!(rt.state.settings.opened_account(), Some(WORK));
    assert!(shown(&rt, "settings-account-nickname"));
    assert!(!shown(&rt, "settings-account-1"), "its page in place of the list");

    click(&mut rt, "settings-account-back");
    assert_eq!(rt.state.settings.opened_account(), None);
    tab_to(&mut rt, "settings-account-1");
    press(&mut rt, Key::Text(" ".to_owned()), Mods::default());
    assert_eq!(rt.state.settings.opened_account(), Some(PERSONAL), "Space opens the row in focus");
}

#[test]
fn an_accounts_page_opens_at_its_top_however_far_down_the_list_was() {
    let mut rt = window_of((900.0, 320.0));
    rt.click("settings-button");
    settle(&mut rt);
    pick(&mut rt, "Accounts");
    let before = top(&rt, "settings-account-1");
    reach(&mut rt, "Add…", |e| e.key.as_deref() == Some("settings-add-account"));
    assert!(top(&rt, "settings-account-1") < before, "the list is scrolled down");
    click(&mut rt, "settings-account-2");
    let page = top(&rt, "settings-page-accounts-2");
    assert!(top(&rt, "settings-account-back") >= page, "the way back shows at the top of its page");
}

#[test]
fn leaving_the_page_or_the_panel_goes_back_to_the_list() {
    let mut rt = account(WORK);
    pick(&mut rt, "General");
    pick(&mut rt, "Accounts");
    assert_eq!(rt.state.settings.opened_account(), None);

    click(&mut rt, "settings-account-2");
    press(&mut rt, Key::Escape, Mods::default());
    assert!(!rt.state.settings.is_open());
    click(&mut rt, "settings-button");
    assert_eq!(rt.state.settings.opened_account(), None, "on the list, where Accounts starts");
}

#[test]
fn an_account_dragged_below_another_moves_there_in_the_sidebar_and_opens_nothing() {
    let mut rt = accounts();
    // By its handle, at the row's leading edge.
    let [x, y, _, h] = element(&rt, |e| e.key.as_deref() == Some("settings-accounts-item-1")).unwrap().rect;
    let (x, from) = (x + 2.0 * ore_ui::space::SM, y + h / 2.0);
    rt.pointer_move(x, from);
    rt.pointer_down(x, from);
    for step in 1..=8 {
        rt.pointer_move(x, from + step as f32 * h / 4.0);
        rt.frame(2.0 + f64::from(step) / 60.0);
    }
    rt.pointer_up(x, from + 2.0 * h);
    rt.frame(3.0);

    assert_eq!(order(&rt), [WORK, PERSONAL]);
    assert_eq!(rt.state.settings.opened_account(), None);
}

#[test]
fn the_keys_that_move_an_account_are_named_as_this_system_names_them() {
    let rt = accounts();
    let is_hint = |element: &rune::ElementInfo| element.text.as_deref().is_some_and(|text| text.contains("Drag an"));
    let hint = element(&rt, is_hint).and_then(|element| element.text).expect("the hint");
    assert_eq!(hint.contains('⌥'), KeyPlatform::current() == KeyPlatform::Mac, "{hint}");
    assert_eq!(hint.contains("Alt+"), KeyPlatform::current() != KeyPlatform::Mac, "{hint}");
}

#[test]
fn option_and_an_arrow_move_the_account_in_focus() {
    let mut rt = accounts();
    tab_to(&mut rt, "settings-accounts-item-1");

    press(&mut rt, Key::Down, Mods { alt: true, ..Mods::default() });
    assert_eq!(order(&rt), [WORK, PERSONAL]);
    press(&mut rt, Key::Up, Mods { alt: true, ..Mods::default() });
    assert_eq!(order(&rt), [PERSONAL, WORK]);
}

#[test]
fn names_and_the_signature_are_kept_as_they_are_written() {
    let mut rt = account(PERSONAL);
    click(&mut rt, "settings-account-nickname");
    type_text(&mut rt, " Home ");
    let personal = rt.state.store.account(PERSONAL).unwrap();
    assert_eq!(personal.nickname, "Personal Home", "without the spaces around it");
    assert_eq!(text_of(&rt, "settings-account-title").as_deref(), Some("Personal Home"));

    click(&mut rt, "settings-account-sender");
    type_text(&mut rt, "!");
    // Below the page's fold: Tab brings it into view, past Also Send As.
    press(&mut rt, Key::Tab, Mods::default());
    press(&mut rt, Key::Tab, Mods::default());
    type_text(&mut rt, "Nok");
    press(&mut rt, Key::Enter, Mods::default());
    type_text(&mut rt, "Ore");
    let personal = rt.state.store.account(PERSONAL).unwrap();
    assert_eq!((personal.display_name.as_str(), personal.signature.as_str()), ("Nok Chaiyo!", "Nok\nOre"));
}

/// Selects all of the field in focus, as ⌘A does.
fn select_all(rt: &mut Runtime<Host>) {
    press(rt, Key::Command('a'), Mods { cmd: true, ..Mods::default() });
}

fn aliases(rt: &Runtime<Host>) -> Vec<SenderAlias> {
    rt.state.store.account(PERSONAL).unwrap().aliases.clone()
}

/// Gives the personal account `alias`, then opens its page with Also Send As in focus, the caret
/// at its end.
fn writing_aliases(alias: &str) -> Runtime<Host> {
    let mut rt = accounts();
    rt.update(|host, _| host.edit_account(PERSONAL, AccountEdit::Aliases(vec![SenderAlias::new(alias)])));
    click(&mut rt, "settings-account-1");
    click(&mut rt, "settings-account-aliases");
    press(&mut rt, Key::End, Mods::default());
    rt
}

#[test]
fn addresses_are_kept_once_the_person_leaves_the_field_and_the_page_says_which_is_not_one() {
    let mut rt = writing_aliases("hello@nok.example");
    let had = vec![SenderAlias::new("hello@nok.example")];
    select_all(&mut rt);
    press(&mut rt, Key::Backspace, Mods::default());
    assert_eq!(aliases(&rt), had, "an empty field, on the way to new addresses, takes none away");
    type_text(&mut rt, "hi@nok.example, nobody");
    assert_eq!(aliases(&rt), had, "nor an address half written");
    let quiet = text_of(&rt, "settings-account-aliases-detail").unwrap();
    assert!(quiet.starts_with("Other addresses"), "nothing said while the person is typing: {quiet}");

    press(&mut rt, Key::Tab, Mods::default());
    assert_eq!(text_of(&rt, "settings-account-aliases-detail").as_deref(), Some("“nobody” isn’t an email address."));
    assert_eq!(aliases(&rt), had, "nothing kept while one is no address");

    click(&mut rt, "settings-account-aliases");
    press(&mut rt, Key::End, Mods::default());
    for _ in 0.."nobody".len() + 2 {
        press(&mut rt, Key::Backspace, Mods::default());
    }
    assert!(text_of(&rt, "settings-account-aliases-detail").unwrap().starts_with("Other addresses"), "fixed");
    assert_eq!(aliases(&rt), had, "kept once left");
    press(&mut rt, Key::Enter, Mods::default());
    assert_eq!(aliases(&rt), [SenderAlias::new("hi@nok.example")], "or once Return is pressed");
}

#[test]
fn addresses_written_are_kept_as_the_person_leaves_the_page_or_the_panel() {
    /// A way out of the page.
    type Leave = fn(&mut Runtime<Host>);
    let leave: [(&str, Leave); 3] = [
        ("Back", |rt| click(rt, "settings-account-back")),
        ("another page", |rt| pick(rt, "General")),
        ("Escape", |rt| press(rt, Key::Escape, Mods::default())),
    ];
    for (how, leave) in leave {
        let mut rt = writing_aliases("hello@nok.example");
        type_text(&mut rt, ", hi@nok.example");
        leave(&mut rt);
        assert_eq!(rt.state.settings.opened_account(), None, "{how} leaves the page");
        let kept = [SenderAlias::new("hello@nok.example"), SenderAlias::new("hi@nok.example")];
        assert_eq!(aliases(&rt), kept, "{how} keeps what was written");
    }

    let mut rt = writing_aliases("hello@nok.example");
    type_text(&mut rt, ", nobody");
    press(&mut rt, Key::Escape, Mods::default());
    assert!(!rt.state.settings.is_open());
    assert_eq!(aliases(&rt), [SenderAlias::new("hello@nok.example")], "what isn't an address is never kept");
    click(&mut rt, "settings-button");
    click(&mut rt, "settings-account-1");
    assert!(element(&rt, |e| e.text.as_deref() == Some("hello@nok.example")).is_some(), "written as kept");
}

#[test]
fn an_account_whose_server_lists_its_addresses_shows_them_to_be_changed_there() {
    let mut rt = account(WORK);
    let says = |rt: &Runtime<Host>, words: &str| element(rt, |e| e.text.as_deref() == Some(words)).is_some();
    assert!(!shown(&rt, "settings-account-aliases"), "nothing to write them in");
    assert!(shown(&rt, "settings-account-listed-aliases"));
    assert!(says(&rt, "None"));
    assert!(says(&rt, "Read from your Gmail settings. Add or verify addresses there."));

    let listed = vec![SenderAlias::new("team@ore.example"), SenderAlias::new("nok@chaiyo.example")];
    rt.update(|host, _| host.store.list_senders(WORK, listed).unwrap());
    settle(&mut rt);
    assert!(says(&rt, "team@ore.example") && says(&rt, "nok@chaiyo.example"));
    assert!(!says(&rt, "None"));
}

#[test]
fn removing_asks_first_and_goes_back_to_the_list() {
    let mut rt = account(PERSONAL);
    tab_to(&mut rt, "settings-remove-account");
    click(&mut rt, "settings-remove-account");
    assert!(shown(&rt, "settings-remove-account-confirm"));
    press(&mut rt, Key::Escape, Mods::default());
    assert!(!shown(&rt, "settings-remove-account-confirm"));
    assert!(rt.state.settings.is_open(), "Escape answers the question, not the panel");
    assert_eq!(order(&rt), [PERSONAL, WORK]);

    click(&mut rt, "settings-remove-account");
    let ends_access = ["settings-remove-account-revoke", "settings-remove-account-open-permissions"];
    assert!(!ends_access.iter().any(|key| shown(&rt, key)), "iCloud's password is ended where it was made");
    click(&mut rt, "settings-remove-account-confirm");
    assert_eq!(order(&rt), [WORK]);
    assert_eq!(rt.state.removed, [(PERSONAL, Removal::Here)]);
    assert_eq!(rt.state.settings.opened_account(), None);
    assert!(shown(&rt, "settings-account-2") && !shown(&rt, "settings-account-1"));
}

#[test]
fn a_gmail_account_can_be_removed_with_its_access_ended_or_kept() {
    let mut rt = account(WORK);
    tab_to(&mut rt, "settings-remove-account");
    click(&mut rt, "settings-remove-account");
    assert!(!shown(&rt, "settings-remove-account-open-permissions"));
    click(&mut rt, "settings-remove-account-revoke");
    assert_eq!(rt.state.removed, [(WORK, Removal::Revoking)]);
    assert!(rt.state.links.is_empty());

    let mut rt = account(WORK);
    tab_to(&mut rt, "settings-remove-account");
    click(&mut rt, "settings-remove-account");
    click(&mut rt, "settings-remove-account-confirm");
    assert_eq!(rt.state.removed, [(WORK, Removal::Here)], "its access stays unless asked");
}

#[test]
fn an_outlook_account_is_removed_and_its_app_permissions_page_opened_for_the_person_to_end_ores_access() {
    const OUTLOOK: AccountId = AccountId(7);
    for (directory, page) in [
        (Directory::Personal, "https://account.live.com/consent/Manage"),
        (Directory::Organization, "https://myapps.microsoft.com"),
    ] {
        let mut rt = accounts();
        let outlook = Account::new(OUTLOOK, Provider::Microsoft(directory), "nok@outlook.com", "Nok");
        rt.update(|host, _| host.store.add_account(outlook, Vec::new()).unwrap());
        settle(&mut rt);
        click(&mut rt, "settings-account-7");
        tab_to(&mut rt, "settings-remove-account");
        click(&mut rt, "settings-remove-account");
        assert!(!shown(&rt, "settings-remove-account-revoke"), "Ore can't end it itself");
        click(&mut rt, "settings-remove-account-open-permissions");
        assert_eq!(rt.state.removed, [(OUTLOOK, Removal::Here)]);
        assert_eq!(rt.state.links, [page]);
    }
}

#[test]
fn the_question_says_what_becomes_of_ores_access() {
    let email = "nok@ore.example";
    assert_eq!(access(email, Revocation::None), None);
    assert_eq!(
        access(email, Revocation::OnRequest).as_deref(),
        Some("Revoking access also signs Ore out of nok@ore.example on your other computers.")
    );
    assert_eq!(
        access(email, Revocation::ByPerson("https://myapps.microsoft.com")).as_deref(),
        Some(
            "Ore keeps its access to nok@ore.example until you remove Ore from that account’s app permissions, \
             which also signs it out on your other computers."
        )
    );
}

#[test]
fn the_question_says_what_removing_loses_that_is_here_alone() {
    assert_eq!(lost(PendingWork::default()), None);
    assert_eq!(
        lost(PendingWork { unsent: 1, drafts: 0, changes: 0 }).as_deref(),
        Some("This also deletes 1 message that hasn’t been sent.")
    );
    assert_eq!(
        lost(PendingWork { unsent: 2, drafts: 3, changes: 0 }).as_deref(),
        Some("This also deletes 2 messages that haven’t been sent and 3 drafts kept only on this computer.")
    );
    assert_eq!(
        lost(PendingWork { unsent: 1, drafts: 1, changes: 4 }).as_deref(),
        Some(
            "This also deletes 1 message that hasn’t been sent, 1 draft kept only on this computer and 4 changes \
             the server doesn’t have yet."
        )
    );
}

#[test]
fn add_opens_the_way_to_add_an_account_with_accounts_or_without() {
    let mut rt = accounts();
    click(&mut rt, "settings-add-account");
    assert_eq!(rt.state.adding, 1);
    assert!(rt.state.settings.is_open(), "the way to add one opens over Settings");

    rt.update(|host, _| {
        for id in [PERSONAL, WORK] {
            host.store.remove_account(id).unwrap();
        }
    });
    settle(&mut rt);
    click(&mut rt, "settings-add-account");
    assert_eq!(rt.state.adding, 2);
}

/// What the sign-in row says under its name.
fn sign_in_said(rt: &Runtime<Host>) -> String {
    let detail = element(rt, |element| element.key.as_deref() == Some("settings-account-sign-in-detail"));
    detail.and_then(|element| element.text).expect("the sign-in row")
}

/// Every text the window shows.
fn texts(rt: &Runtime<Host>) -> Vec<String> {
    rt.elements().into_iter().filter(|element| !element.exiting).filter_map(|element| element.text).collect()
}

#[test]
fn an_account_whose_password_ore_keeps_reconnects_with_a_new_one() {
    let mut rt = account(PERSONAL);
    assert!(texts(&rt).iter().any(|text| text == "Password"));
    assert!(sign_in_said(&rt).starts_with("Kept in your system’s credential store."));
    tab_to(&mut rt, "settings-account-reconnect");
    click(&mut rt, "settings-account-reconnect");
    assert_eq!(rt.state.reconnected, [PERSONAL]);
}

#[test]
fn an_account_signed_in_on_its_services_page_reconnects_there() {
    let mut rt = account(WORK);
    assert!(texts(&rt).iter().any(|text| text == "Google Account"));
    assert!(sign_in_said(&rt).starts_with("Signed in on Google’s page."));
    click(&mut rt, "settings-account-reconnect");
    assert_eq!(rt.state.reconnected, [WORK]);
}

#[test]
fn an_account_its_server_no_longer_lets_in_says_why_on_its_page_and_in_the_list() {
    let mut rt = accounts();
    let revoked = ServerError::SignInRefused("Token has been expired or revoked.".to_owned());
    rt.update(|host, _| {
        host.statuses.insert(WORK, Status::Paused { why: revoked, until: Timestamp::UNIX_EPOCH });
    });
    settle(&mut rt);
    assert!(texts(&rt).iter().any(|text| text == "Needs to reconnect"), "the list says which");

    rt.click(&format!("settings-account-{}", WORK.0));
    settle(&mut rt);
    let said = "Token has been expired or revoked. Reconnect to keep this account up to date.";
    assert_eq!(sign_in_said(&rt), said);
    click(&mut rt, "settings-account-reconnect");
    assert_eq!(rt.state.reconnected, [WORK]);
}

#[test]
fn an_account_that_signs_in_with_nothing_ore_keeps_has_no_way_to_reconnect() {
    let mut rt = accounts();
    let demo = AccountId(9);
    rt.update(|host, _| {
        let account = Account::new(demo, Provider::Demo, "pim@ore.example", "Pim");
        host.store.add_account(account, Vec::new()).unwrap();
        host.statuses.insert(demo, Status::SignedOut);
    });
    settle(&mut rt);
    rt.click(&format!("settings-account-{}", demo.0));
    settle(&mut rt);
    assert!(!shown(&rt, "settings-account-reconnect"));
}
