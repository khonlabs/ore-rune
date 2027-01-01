use ore_core::filter::{Actions, Criteria, Filter};
use ore_core::fixture::{PERSONAL, RECEIPTS, WORK};
use ore_core::{AccountEdit, AccountId, Discarded, MailboxId, MailboxRole, RemoteMailbox, RemoteMailboxId};
use rune::{Key, KeyEvent, Mods, Runtime};

use crate::SettingsHost;
use crate::tests::{Host, element, opened, pick, press, settle, shown};

/// Settings open on `id`'s page.
fn account(id: AccountId) -> Runtime<Host> {
    let mut rt = opened();
    pick(&mut rt, "Accounts");
    rt.click(&format!("settings-account-{}", id.0));
    settle(&mut rt);
    rt
}

fn type_in(rt: &mut Runtime<Host>, key: &str, text: &str) {
    rt.click(key);
    settle(rt);
    rt.key(KeyEvent { key: Key::Text(text.to_owned()), mods: Mods::default() });
    settle(rt);
}

fn filters(rt: &Runtime<Host>, id: AccountId) -> Vec<Filter> {
    rt.state.store.account(id).unwrap().filters.clone()
}

fn news() -> Filter {
    Filter {
        criteria: Criteria::from("news@ore.example"),
        actions: Actions { skip_inbox: true, label: Some(RECEIPTS), ..Actions::default() },
    }
}

#[test]
fn a_filter_is_made_from_what_it_finds_and_what_it_does() {
    let mut rt = account(PERSONAL);
    press(&mut rt, "settings-filter-create");
    assert!(shown(&rt, "settings-filter-dialog"));
    assert!(element_disabled(&rt, "settings-filter-keep"), "it asks for nothing yet");

    type_in(&mut rt, "settings-filter-from", "news@ore.example");
    assert!(element_disabled(&rt, "settings-filter-keep"), "and does nothing yet");
    rt.click("settings-filter-skip-inbox");
    rt.click("settings-filter-read");
    settle(&mut rt);
    rt.click("settings-filter-keep");
    settle(&mut rt);

    let made = Filter {
        criteria: Criteria::from("news@ore.example"),
        actions: Actions { skip_inbox: true, mark_read: true, ..Actions::default() },
    };
    assert_eq!(filters(&rt, PERSONAL), [made]);
    assert!(!shown(&rt, "settings-filter-dialog"), "the dialog closes");
    assert!(rt.state.filtered.is_empty(), "the mail already here is left as it is");
    assert!(shown(&rt, "settings-filter-0"), "listed on the page");
}

#[test]
fn a_filter_can_meet_the_mail_already_here_as_it_is_kept() {
    let mut rt = account(PERSONAL);
    press(&mut rt, "settings-filter-create");
    type_in(&mut rt, "settings-filter-subject", "invoice");
    rt.click("settings-filter-star");
    rt.click("settings-filter-existing");
    settle(&mut rt);
    rt.click("settings-filter-keep");
    settle(&mut rt);
    let kept = filters(&rt, PERSONAL);
    assert_eq!(kept.len(), 1);
    assert_eq!(rt.state.filtered, [(PERSONAL, kept[0].clone())]);
}

#[test]
fn a_filter_is_edited_in_its_place_and_deleted() {
    let mut rt = account(PERSONAL);
    let other = Filter { criteria: Criteria::from("ploy@ore.example"), ..news() };
    let both = vec![news(), other.clone()];
    rt.update(move |host, _| host.edit_account(PERSONAL, AccountEdit::Filters(both.clone())));
    settle(&mut rt);
    assert!(shown(&rt, "settings-filter-0") && shown(&rt, "settings-filter-1"));

    press(&mut rt, "settings-filter-0-edit");
    assert!(shown(&rt, "settings-filter-dialog"));
    rt.click("settings-filter-star");
    settle(&mut rt);
    rt.click("settings-filter-keep");
    settle(&mut rt);
    let starred = Filter { actions: Actions { star: true, ..news().actions }, ..news() };
    assert_eq!(filters(&rt, PERSONAL), [starred, other.clone()], "in its place");

    press(&mut rt, "settings-filter-0-delete");
    rt.click("settings-delete-filter-cancel");
    settle(&mut rt);
    assert_eq!(filters(&rt, PERSONAL).len(), 2, "deleting asks first");
    press(&mut rt, "settings-filter-0-delete");
    rt.click("settings-delete-filter-confirm");
    settle(&mut rt);
    assert_eq!(filters(&rt, PERSONAL), [other]);
    assert!(!shown(&rt, "settings-delete-filter-dialog"));
}

#[test]
fn a_filter_made_twice_is_one_and_a_click_beside_it_leaves_it_being_written() {
    let mut rt = account(PERSONAL);
    rt.update(move |host, _| host.edit_account(PERSONAL, AccountEdit::Filters(vec![news()])));
    press(&mut rt, "settings-filter-create");
    type_in(&mut rt, "settings-filter-from", "news@ore.example");
    rt.click("settings-filter-skip-inbox");
    settle(&mut rt);
    rt.click("settings-filter-label-trigger");
    settle(&mut rt);
    rt.click(&format!("settings-filter-label-option-{}", RECEIPTS.0));
    settle(&mut rt);
    rt.pointer_move(4.0, 4.0);
    rt.pointer_down(4.0, 4.0);
    rt.pointer_up(4.0, 4.0);
    settle(&mut rt);
    assert!(shown(&rt, "settings-filter-dialog"), "only Cancel, Escape and its close button close it");
    rt.click("settings-filter-keep");
    settle(&mut rt);
    assert_eq!(filters(&rt, PERSONAL), [news()]);
}

#[test]
fn a_filter_whose_label_went_says_so_until_it_is_edited() {
    let mut rt = account(PERSONAL);
    let gone = Filter { actions: Actions { label: Some(MailboxId(900)), ..news().actions }, ..news() };
    rt.update(move |host, _| host.edit_account(PERSONAL, AccountEdit::Filters(vec![gone])));
    settle(&mut rt);
    let said = element(&rt, |e| e.text.as_deref() == Some("Skip the Inbox, Move to a folder that is gone"));
    assert!(said.is_some());

    press(&mut rt, "settings-filter-0-edit");
    rt.click("settings-filter-keep");
    settle(&mut rt);
    let kept = Filter { actions: Actions { label: None, ..news().actions }, ..news() };
    assert_eq!(filters(&rt, PERSONAL), [kept], "as the dialog showed it");
}

#[test]
fn a_folder_thrown_away_is_offered_to_the_filter_that_files_there_alone() {
    let mut rt = account(PERSONAL);
    let folder = |name: &str| RemoteMailbox::new(RemoteMailboxId::new(name), MailboxRole::Custom, name);
    let inbox = RemoteMailbox::new(RemoteMailboxId::new("INBOX"), MailboxRole::Inbox, "Inbox");
    let listed = vec![inbox, folder("Bills"), folder("Old").lying_in(Some(Discarded::Trash))];
    rt.update(move |host, _| host.store.replace_mailboxes(PERSONAL, listed).unwrap());
    let id = |name: &str| rt.state.store.mailbox_named(PERSONAL, &RemoteMailboxId::new(name)).unwrap().id;
    let (bills, old) = (id("Bills"), id("Old"));
    let there = Filter { actions: Actions { label: Some(old), ..news().actions }, ..news() };
    let filter = there.clone();
    rt.update(move |host, _| host.edit_account(PERSONAL, AccountEdit::Filters(vec![filter])));
    settle(&mut rt);
    let offered = |rt: &mut Runtime<Host>| {
        rt.click("settings-filter-label-trigger");
        settle(rt);
        [bills, old].map(|folder| shown(rt, &format!("settings-filter-label-option-{}", folder.0)))
    };

    press(&mut rt, "settings-filter-create");
    assert_eq!(offered(&mut rt), [true, false]);
    rt.click(&format!("settings-filter-label-option-{}", bills.0));
    settle(&mut rt);
    rt.click("settings-filter-cancel");
    settle(&mut rt);

    press(&mut rt, "settings-filter-0-edit");
    assert_eq!(offered(&mut rt), [true, true]);
    rt.click(&format!("settings-filter-label-option-{}", old.0));
    settle(&mut rt);
    rt.click("settings-filter-keep");
    settle(&mut rt);
    assert_eq!(filters(&rt, PERSONAL), [there], "kept as it was");
}

#[test]
fn cancel_keeps_nothing() {
    let mut rt = account(PERSONAL);
    press(&mut rt, "settings-filter-create");
    type_in(&mut rt, "settings-filter-from", "news@ore.example");
    rt.click("settings-filter-delete");
    rt.click("settings-filter-cancel");
    settle(&mut rt);
    assert!(!shown(&rt, "settings-filter-dialog"));
    assert!(filters(&rt, PERSONAL).is_empty());
}

#[test]
fn a_blocked_address_is_listed_to_unblock() {
    let mut rt = account(WORK);
    assert!(!shown(&rt, "settings-blocked-0"));
    rt.update(|host, _| host.edit_account(WORK, AccountEdit::Blocked(vec!["spam@ore.example".to_owned()])));
    settle(&mut rt);
    press(&mut rt, "settings-blocked-0-unblock");
    assert!(rt.state.store.account(WORK).unwrap().blocked.is_empty());
    assert!(!shown(&rt, "settings-blocked-0"));
}

#[test]
fn a_filter_like_a_message_opens_written_over_its_accounts_page() {
    let mut rt = opened();
    rt.update(|host, _| {
        let account = host.store.account(WORK).unwrap().clone();
        host.settings.new_filter(&account, &Criteria::from("ploy@ore.example"));
    });
    settle(&mut rt);
    assert_eq!(rt.state.settings.opened_account(), Some(WORK));
    assert!(shown(&rt, "settings-filter-dialog"));
    rt.click("settings-filter-skip-inbox");
    settle(&mut rt);
    rt.click("settings-filter-keep");
    settle(&mut rt);
    let made = Filter {
        criteria: Criteria::from("ploy@ore.example"),
        actions: Actions { skip_inbox: true, ..Actions::default() },
    };
    assert_eq!(filters(&rt, WORK), [made]);
}

/// Whether the control keyed `key` can't be pressed.
fn element_disabled(rt: &Runtime<Host>, key: &str) -> bool {
    crate::tests::element(rt, |e| e.key.as_deref() == Some(key)).is_some_and(|e| e.disabled)
}
