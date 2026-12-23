use std::time::Duration;

use ore_core::{Category, NewMessage, Scope, Tabs, fixture};
use rune::{Mods, Runtime};

use crate::carrying::tests::{carry, let_go};
use crate::tests::{Host, click_row, host, texts, window};
use crate::{choose_tab, count, reveal, rows, search_for, tabs};

/// The demo's inboxes, as the person keeps Gmail's tabs.
fn tabbed(scope: Scope) -> Host {
    let mut host = host(scope);
    host.tabs = Tabs::DEFAULT;
    host
}

fn tabbed_window(scope: Scope) -> Runtime<Host> {
    let mut rt = window(scope);
    rt.update(|s, _| s.tabs = Tabs::DEFAULT);
    rt.frame(1.0 / 60.0);
    rt
}

fn subjects(host: &Host) -> Vec<String> {
    rows(host).iter().map(|id| host.store.message(*id).unwrap().subject.clone()).collect()
}

fn on_screen(rt: &Runtime<Host>, key: &str) -> bool {
    rt.elements().into_iter().any(|element| !element.exiting && element.key.as_deref() == Some(key))
}

#[test]
fn tabs_stand_over_an_inbox_while_the_person_keeps_them_and_it_isnt_searched() {
    let mut host = tabbed(Scope::AllInboxes);
    assert_eq!(tabs::shown(&host), Some(Tabs::DEFAULT));
    host.scope = Scope::Mailbox(fixture::PERSONAL_INBOX);
    assert_eq!(tabs::shown(&host), Some(Tabs::DEFAULT), "an account’s Inbox too");
    host.scope = Scope::Mailbox(fixture::RECEIPTS);
    assert_eq!(tabs::shown(&host), None, "a label is one list");
    host.scope = Scope::AllSent;
    assert_eq!(tabs::shown(&host), None);

    host.scope = Scope::AllInboxes;
    search_for(&mut host, "lunch");
    host.answer_finds();
    assert_eq!(tabs::shown(&host), None, "a search’s results are one list");

    let host = crate::tests::host(Scope::AllInboxes);
    assert_eq!(tabs::shown(&host), None, "no tabs kept, the Inbox is one list");
}

#[test]
fn all_shows_every_row_and_a_tab_those_of_its_category() {
    let mut host = tabbed(Scope::AllInboxes);
    let all = rows(&host).to_vec();
    assert_eq!(all, host.store.messages_in(Scope::AllInboxes), "the list opens on All");

    choose_tab(&mut host, Some(Category::Promotions));
    assert_eq!(subjects(&host), ["This week in Rust: faster incremental builds"]);
    choose_tab(&mut host, Some(Category::Updates));
    assert_eq!(
        subjects(&host).len(),
        2,
        "the build and the invitation; the bill came to iCloud, which is all Primary’s"
    );
    choose_tab(&mut host, Some(Category::Primary));
    assert!(subjects(&host).contains(&"Lunch on Friday?".to_owned()));
    assert_eq!(rows(&host).len(), all.len() - 3);
    choose_tab(&mut host, Some(Category::Social));
    assert!(rows(&host).is_empty());

    host.scope = Scope::Mailbox(fixture::WORK_INBOX);
    choose_tab(&mut host, Some(Category::Promotions));
    assert!(rows(&host).is_empty(), "the tab holds across the inboxes");
    choose_tab(&mut host, None);
    assert_eq!(rows(&host).len(), host.store.messages_in(host.scope).len());
}

#[test]
fn a_tab_the_person_no_longer_keeps_shows_all_and_its_mail_goes_under_primary() {
    let mut host = tabbed(Scope::AllInboxes);
    choose_tab(&mut host, Some(Category::Updates));
    host.tabs = Tabs::DEFAULT.with(Category::Updates, false);
    assert_eq!(rows(&host).len(), host.store.messages_in(Scope::AllInboxes).len(), "All");
    choose_tab(&mut host, Some(Category::Primary));
    assert!(subjects(&host).contains(&"Nightly build passed on all three platforms".to_owned()));
}

#[test]
fn the_heading_counts_the_tab_shown() {
    let mut host = tabbed(Scope::AllInboxes);
    assert_eq!(count(&host), "3 unread · 8 messages");
    choose_tab(&mut host, Some(Category::Promotions));
    assert_eq!(count(&host), "1 unread · 1 message");
    choose_tab(&mut host, Some(Category::Primary));
    assert_eq!(count(&host), "1 unread · 5 messages");
    host.conversations = true;
    assert_eq!(count(&host), "1 unread · 4 conversations", "Ploy’s two are one");
}

#[test]
fn each_tab_shows_its_unread_count_and_only_the_chosen_one_its_name() {
    let mut rt = tabbed_window(Scope::AllInboxes);
    for key in [
        "message-tab-all",
        "message-tab-primary",
        "message-tab-promotions",
        "message-tab-social",
        "message-tab-updates",
    ] {
        assert!(on_screen(&rt, key), "{key}");
    }
    assert!(!on_screen(&rt, "message-tab-forums"), "Forums isn’t kept");
    let shown = texts(&rt);
    assert!(shown.iter().any(|t| t == "All") && !shown.iter().any(|t| t == "Promotions"));

    rt.click("message-tab-promotions");
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.state.list.tab, Some(Category::Promotions));
    let shown = texts(&rt);
    assert!(shown.iter().any(|t| t == "Promotions") && !shown.iter().any(|t| t == "All"));
    assert!(shown.iter().any(|t| t == "This week in Rust: faster incremental builds"));
    assert!(!shown.iter().any(|t| t == "Lunch on Friday?"));

    rt.click("message-tab-social");
    rt.frame(1.0 / 60.0);
    rt.frame(1.0);
    assert!(texts(&rt).iter().any(|t| t == "Social is empty"));
}

#[test]
fn without_tabs_kept_no_tabs_stand_over_the_rows() {
    let rt = window(Scope::AllInboxes);
    assert!(!on_screen(&rt, "message-tabs"));
}

#[test]
fn rows_let_go_on_a_tab_go_there_with_their_senders_mail() {
    let mut rt = tabbed_window(Scope::Mailbox(fixture::PERSONAL_INBOX));
    let lunch =
        rows(&rt.state).iter().copied().find(|id| rt.state.store.message(*id).unwrap().subject == "Lunch on Friday?");
    let lunch = lunch.expect("Anan’s lunch");
    click_row(&mut rt, lunch, Mods::default());

    carry(&mut rt, lunch, "message-tab-social");
    assert_eq!(rt.state.list.held_over, Some(Category::Social));
    assert!(texts(&rt).iter().any(|t| t == "Social"), "the tab opens to say its name");
    let_go(&mut rt, "message-tab-social");

    assert_eq!(rt.state.sorted, [(vec![lunch], Category::Social)]);
    assert_eq!(rt.state.list.held_over, None);
    let store = &rt.state.store;
    let anan = store.message(lunch).unwrap();
    assert_eq!(store.category_of(anan), Category::Social);
    assert_eq!(store.account(fixture::PERSONAL).unwrap().sorts(&anan.from.email), Some(Category::Social));
}

#[test]
fn all_takes_nothing_let_go_on_it() {
    let mut rt = tabbed_window(Scope::Mailbox(fixture::PERSONAL_INBOX));
    let first = rows(&rt.state)[0];
    carry(&mut rt, first, "message-tab-all");
    let_go(&mut rt, "message-tab-all");
    assert!(rt.state.sorted.is_empty());
}

#[test]
fn a_message_opened_from_elsewhere_shows_its_tab() {
    let mut host = tabbed(Scope::AllInboxes);
    choose_tab(&mut host, Some(Category::Promotions));
    let lunch = host
        .store
        .messages_in(Scope::AllInboxes)
        .iter()
        .copied()
        .find(|id| host.store.message(*id).unwrap().subject == "Lunch on Friday?");
    reveal(&mut host, lunch.unwrap());
    assert_eq!(host.list.tab, Some(Category::Primary));
    assert!(rows(&host).contains(&lunch.unwrap()));

    choose_tab(&mut host, None);
    reveal(&mut host, lunch.unwrap());
    assert_eq!(host.list.tab, None, "All shows it already");
}

#[test]
fn a_message_opened_from_elsewhere_leaves_a_tab_that_shows_its_conversation() {
    let mut host = tabbed(Scope::AllInboxes);
    host.conversations = true;
    // One conversation, its first message out of the inbox and the answers under two tabs.
    let mut said = |mailbox, category, seconds| {
        let message = NewMessage {
            account: fixture::WORK,
            mailboxes: vec![mailbox],
            received: fixture::DAY0 + Duration::from_secs(seconds),
            thread_hint: Some("split".to_owned()),
            category,
            ..NewMessage::default()
        };
        host.store.ingest(message).unwrap()
    };
    let elsewhere = said(fixture::WORK_SENT, Category::Primary, 0);
    let earlier = said(fixture::WORK_INBOX, Category::Primary, 1);
    let newest = said(fixture::WORK_INBOX, Category::Promotions, 2);

    for (shown, stays) in [(Category::Primary, earlier), (Category::Promotions, newest)] {
        choose_tab(&mut host, Some(shown));
        reveal(&mut host, elsewhere);
        assert_eq!(host.list.tab, Some(shown), "its conversation's row is there");
        assert!(rows(&host).members().iter().flatten().any(|id| *id == stays));
    }

    choose_tab(&mut host, Some(Category::Social));
    reveal(&mut host, elsewhere);
    assert_eq!(host.list.tab, Some(Category::Promotions), "under the newest of it, where none shows");

    // Listed itself, it is gone to under its own tab, where what is done to its row is done to it.
    reveal(&mut host, earlier);
    assert_eq!(host.list.tab, Some(Category::Primary));
}
