use jiff::{SignedDuration, Timestamp};

use super::*;
use crate::{
    Account, Action, Address, Attachments, ChangeSet, Header, MailIntent, Organization, Provider, RemoteMailbox,
    RemoteMailboxId, RemoteRef, SenderAlias, SyncScope, fixture,
};

/// An account of IMAP folders, with an alias of its own and a shared one.
const HOME: AccountId = AccountId(1);
/// An account of Gmail labels.
const WORK: AccountId = AccountId(2);

fn now() -> Timestamp {
    Timestamp::from_second(1_796_428_800).unwrap()
}

fn store() -> MailStore {
    let mut store = MailStore::new();
    let mut home = Account::new(HOME, Provider::Imap(fixture::servers()), "me@home.example", "Me");
    home.aliases = vec![
        SenderAlias::new("me@alias.example"),
        SenderAlias { is_own: false, ..SenderAlias::new("help@home.example") },
    ];
    store.add_account(home, Vec::new()).unwrap();
    let folders = [
        ("INBOX", MailboxRole::Inbox),
        ("Archive", MailboxRole::Archive),
        ("Drafts", MailboxRole::Drafts),
        ("Sent", MailboxRole::Sent),
        ("Junk", MailboxRole::Junk),
        ("Trash", MailboxRole::Trash),
        ("Projects", MailboxRole::Custom),
    ];
    store.replace_mailboxes(HOME, listing(&folders)).unwrap();
    let work = Account::new(WORK, Provider::Gmail, "me@work.example", "Me").with_organization(Organization::Labels);
    store.add_account(work, Vec::new()).unwrap();
    let labels = [
        ("INBOX", MailboxRole::Inbox),
        ("SPAM", MailboxRole::Junk),
        ("TRASH", MailboxRole::Trash),
        ("Label_1", MailboxRole::Custom),
    ];
    store.replace_mailboxes(WORK, listing(&labels)).unwrap();
    store
}

fn listing(mailboxes: &[(&str, MailboxRole)]) -> Vec<RemoteMailbox> {
    mailboxes.iter().map(|(name, role)| RemoteMailbox::new(RemoteMailboxId::new(*name), *role, *name)).collect()
}

/// Someone known by `name`, at an address of their name.
fn person(name: &str) -> Address {
    Address::new(name, format!("{}@example.com", name.to_lowercase()))
}

/// A message its server calls `remote`, from `from`, filed in `mailboxes`, dated `ago` before now.
fn header(remote: &str, mailboxes: &[&str], from: Address, ago: SignedDuration) -> Header {
    Header {
        reference: RemoteRef::new(remote),
        mailboxes: mailboxes.iter().map(|name| RemoteMailboxId::new(*name)).collect(),
        from,
        to: vec![Address::new("Me", "me@home.example")],
        cc: Vec::new(),
        bcc: Vec::new(),
        reply_to: Vec::new(),
        subject: format!("About {remote}"),
        preview: format!("What {remote} says"),
        received: now() - ago,
        flags: Flags::empty(),
        message_id: Some(format!("<{remote}@example.com>")),
        original_message_id: None,
        in_reply_to: None,
        references: Vec::new(),
        thread_hint: None,
        size: None,
        attachments: Attachments::default(),
        draft_id: None,
        version: None,
        revised: false,
        list_id: None,
        category: crate::Category::Primary,
    }
}

/// An unread message from Ana in the Inbox, `minutes` old.
fn inbox(remote: &str, minutes: i64) -> Header {
    header(remote, &["INBOX"], person("Ana"), SignedDuration::from_mins(minutes))
}

/// `headers` arriving in `account`: the messages new to Ore, in the order given.
fn arrive(store: &mut MailStore, account: AccountId, headers: Vec<Header>) -> Vec<MessageId> {
    let changes = ChangeSet { upserts: headers, ..ChangeSet::new(SyncScope::Account) };
    store.apply_changes(account, changes).unwrap().inserted
}

/// What `headers` arriving in `account` come to, told of for the first time.
fn announced(account: AccountId, headers: Vec<Header>) -> Option<Announcement> {
    let mut store = store();
    let arrived = arrive(&mut store, account, headers);
    announce(&store, account, &arrived, now(), Rule::default(), &mut Told::new())
}

/// The messages told of one by one, by subject.
fn each(announcement: Option<Announcement>) -> Vec<String> {
    match announcement {
        None => Vec::new(),
        Some(Announcement::Each(mail)) => mail.into_iter().map(|mail| mail.subject).collect(),
        Some(Announcement::Summary(summary)) => panic!("told of as a summary: {summary:?}"),
    }
}

fn summary(announcement: Option<Announcement>) -> Summary {
    match announcement {
        Some(Announcement::Summary(summary)) => summary,
        other => panic!("not a summary: {other:?}"),
    }
}

#[test]
fn an_unread_message_arriving_in_the_inbox_is_told_of_by_sender_subject_and_preview() {
    let mut store = store();
    let arrived = arrive(&mut store, HOME, vec![inbox("1", 5)]);
    let message = store.message(arrived[0]).unwrap();

    let announcement = announce(&store, HOME, &arrived, now(), Rule::default(), &mut Told::new());
    assert_eq!(
        announcement,
        Some(Announcement::Each(vec![NewMail {
            message: message.id,
            account: HOME,
            thread: message.thread,
            sender: "Ana".into(),
            subject: "About 1".into(),
            preview: "What 1 says".into(),
        }]))
    );
}

#[test]
fn a_sender_without_a_name_is_told_of_by_address() {
    let nameless = header("1", &["INBOX"], Address::email("ana@example.com"), SignedDuration::from_mins(5));
    let Some(Announcement::Each(mail)) = announced(HOME, vec![nameless]) else { panic!("not told of") };
    assert_eq!(mail[0].sender, "ana@example.com");
}

#[test]
fn mail_filed_anywhere_but_the_inbox_is_not_new() {
    let elsewhere = ["Archive", "Drafts", "Sent", "Junk", "Trash", "Projects"]
        .iter()
        .map(|folder| header(folder, &[folder], person("Ana"), SignedDuration::from_mins(5)))
        .collect();
    assert_eq!(announced(HOME, elsewhere), None);
}

#[test]
fn a_label_beside_the_inbox_leaves_mail_new_but_spam_or_trash_beside_it_does_not() {
    let labelled = header("labelled", &["INBOX", "Label_1"], person("Ana"), SignedDuration::from_mins(5));
    let spam = header("spam", &["INBOX", "SPAM"], person("Ana"), SignedDuration::from_mins(5));
    let trash = header("trash", &["INBOX", "TRASH"], person("Ana"), SignedDuration::from_mins(5));
    assert_eq!(each(announced(WORK, vec![labelled, spam, trash])), ["About labelled"]);
}

#[test]
fn mail_already_read_and_drafts_are_not_new() {
    let read = Header { flags: Flags::SEEN, ..inbox("read", 5) };
    let draft = Header { flags: Flags::DRAFT, ..inbox("draft", 5) };
    let flagged = Header { flags: Flags::FLAGGED, ..inbox("flagged", 5) };
    assert_eq!(each(announced(HOME, vec![read, draft, flagged])), ["About flagged"]);
}

#[test]
fn mail_from_the_person_themself_is_not_new_but_from_a_shared_address_is() {
    let from = |remote: &str, email: &str| header(remote, &["INBOX"], Address::email(email), SignedDuration::ZERO);
    let headers = vec![
        from("own", "ME@home.example "),
        from("alias", "me@alias.example"),
        from("shared", "help@home.example"),
        from("other account", "me@work.example"),
    ];
    assert_eq!(each(announced(HOME, headers)), ["About shared", "About other account"]);
}

#[test]
fn mail_dated_more_than_three_days_ago_is_not_new_and_mail_dated_ahead_counts_as_now() {
    let headers = vec![
        header("at the limit", &["INBOX"], person("Ana"), RECENT),
        header("too old", &["INBOX"], person("Ana"), RECENT + SignedDuration::from_secs(1)),
        header("ahead", &["INBOX"], person("Ana"), -SignedDuration::from_hours(24 * 30)),
    ];
    assert_eq!(each(announced(HOME, headers)), ["About at the limit", "About ahead"]);
}

#[test]
fn new_mail_is_told_of_oldest_first_so_the_newest_ends_on_top() {
    let headers = vec![inbox("newest", 1), inbox("oldest", 30), inbox("between", 10)];
    assert_eq!(each(announced(HOME, headers)), ["About oldest", "About between", "About newest"]);
}

#[test]
fn old_mail_coming_with_a_little_new_mail_does_not_make_a_burst() {
    let mut headers: Vec<Header> = (0..BURST).map(|n| inbox(&format!("new {n}"), 1)).collect();
    headers.extend((0..10).map(|n| header(&format!("old {n}"), &["INBOX"], person("Ana"), RECENT * 2)));
    assert_eq!(each(announced(HOME, headers)).len(), BURST);
}

#[test]
fn a_burst_is_told_of_as_one_summary_naming_the_newest_senders() {
    let senders = [person("Ana"), person("Ben"), Address::new("Ana", "ANA@example.com"), person("Cat"), person("Dan")];
    let senders = senders.into_iter().chain([person("Eve")]);
    let headers: Vec<Header> = senders
        .enumerate()
        .map(|(n, from)| header(&n.to_string(), &["INBOX"], from, SignedDuration::from_mins(60 - n as i64)))
        .collect();
    let mut store = store();
    let arrived = arrive(&mut store, HOME, headers);

    let summary = summary(announce(&store, HOME, &arrived, now(), Rule::default(), &mut Told::new()));
    assert_eq!(summary.account, HOME);
    assert_eq!(summary.count, 6);
    assert_eq!(summary.messages, arrived.iter().rev().copied().collect::<Vec<_>>(), "newest first");
    assert_eq!(summary.senders, ["Eve", "Dan", "Cat"]);
    assert_eq!(summary.sender_count, 5, "Ana is one sender, whatever the case of their address");
}

#[test]
fn a_summary_names_only_the_newest_of_a_great_burst() {
    let headers: Vec<Header> = (0..80).map(|n| inbox(&n.to_string(), 100 - n)).collect();
    let mut store = store();
    let arrived = arrive(&mut store, HOME, headers);

    let summary = summary(announce(&store, HOME, &arrived, now(), Rule::default(), &mut Told::new()));
    assert_eq!(summary.count, 80);
    assert_eq!(summary.messages, arrived[30..].iter().rev().copied().collect::<Vec<_>>());
    assert_eq!(summary.senders, ["Ana"]);
    assert_eq!(summary.sender_count, 1);
}

#[test]
fn a_message_is_told_of_once() {
    let mut store = store();
    let arrived = arrive(&mut store, HOME, vec![inbox("1", 5)]);
    let mut told = Told::new();

    assert!(announce(&store, HOME, &arrived, now(), Rule::default(), &mut told).is_some());
    assert_eq!(
        announce(&store, HOME, &arrived, now(), Rule::default(), &mut told),
        None,
        "read again by the next pass"
    );
}

#[test]
fn copies_of_one_message_are_told_of_once_whatever_their_message_id_looks_like() {
    let mut store = store();
    let first =
        arrive(&mut store, HOME, vec![Header { message_id: Some("<Same@Example.com>".into()), ..inbox("1", 5) }]);
    let mut told = Told::new();
    assert!(announce(&store, HOME, &first, now(), Rule::default(), &mut told).is_some());

    let copy = Header { message_id: Some(" same@example.com ".into()), ..inbox("2", 5) };
    let copies = arrive(&mut store, HOME, vec![copy]);
    assert_eq!(copies.len(), 1, "another message to the store");
    assert_eq!(announce(&store, HOME, &copies, now(), Rule::default(), &mut told), None);
}

#[test]
fn messages_without_a_message_id_are_told_apart_by_their_own() {
    let mut store = store();
    let bare = |remote| Header { message_id: None, ..inbox(remote, 5) };
    let arrived = arrive(&mut store, HOME, vec![bare("1"), bare("2")]);
    let mut told = Told::new();

    assert_eq!(each(announce(&store, HOME, &arrived, now(), Rule::default(), &mut told)), ["About 1", "About 2"]);
    assert_eq!(announce(&store, HOME, &arrived, now(), Rule::default(), &mut told), None);
}

#[test]
fn messages_told_of_in_a_summary_are_told_of_once_too() {
    let mut store = store();
    let arrived = arrive(&mut store, HOME, (0..8).map(|n| inbox(&n.to_string(), 10 - n)).collect());
    let mut told = Told::new();

    summary(announce(&store, HOME, &arrived, now(), Rule::default(), &mut told));
    assert_eq!(announce(&store, HOME, &arrived[..2], now(), Rule::default(), &mut told), None);
}

#[test]
fn the_oldest_told_are_forgotten_once_too_many_are_remembered() {
    let mut store = store();
    let headers: Vec<Header> = (0..=TOLD).map(|n| inbox(&n.to_string(), 1)).collect();
    let arrived = arrive(&mut store, HOME, headers);
    let mut told = Told::new();
    for id in &arrived {
        announce(&store, HOME, &[*id], now(), Rule::default(), &mut told);
    }

    assert!(announce(&store, HOME, &arrived[..1], now(), Rule::default(), &mut told).is_some(), "the first, forgotten");
    assert_eq!(
        announce(&store, HOME, &arrived[TOLD..], now(), Rule::default(), &mut told),
        None,
        "the last, remembered"
    );
}

#[test]
fn only_the_accounts_own_messages_still_here_are_told_of() {
    let mut store = store();
    let home = arrive(&mut store, HOME, vec![inbox("home", 5)]);
    let work = arrive(&mut store, WORK, vec![inbox("work", 5)]);
    let gone = arrive(&mut store, HOME, vec![inbox("gone", 5)]);
    let vanished = ChangeSet { vanished: vec![RemoteRef::new("gone")], ..ChangeSet::new(SyncScope::Account) };
    store.apply_changes(HOME, vanished).unwrap();

    let arrived = [work, gone, home].concat();
    assert_eq!(each(announce(&store, HOME, &arrived, now(), Rule::default(), &mut Told::new())), ["About home"]);
    assert_eq!(
        announce(&store, AccountId(9), &arrived, now(), Rule::default(), &mut Told::new()),
        None,
        "no such account"
    );
}

/// An unread message from `name` in the Inbox, sorted into `category` by its server.
fn sorted(name: &str, category: Category) -> Header {
    Header { category, ..header(name, &["INBOX"], person(name), SignedDuration::from_mins(5)) }
}

/// One message in each category, the sender of each named after it.
fn one_in_each() -> Vec<Header> {
    Category::ALL.into_iter().map(|category| sorted(category.title(), category)).collect()
}

/// What of `headers` arriving in HOME `rule` tells of, by subject.
fn told_by(rule: Rule, headers: Vec<Header>) -> Vec<String> {
    let mut store = store();
    let arrived = arrive(&mut store, HOME, headers);
    each(announce(&store, HOME, &arrived, now(), rule, &mut Told::new()))
}

#[test]
fn the_person_is_told_of_none_of_the_new_mail_of_primarys_or_of_all_of_it() {
    let rule = |notify| Rule { notify, tabs: Tabs::DEFAULT };
    assert_eq!(Notify::default(), Notify::Primary, "as Gmail tells");
    assert!(told_by(rule(Notify::Off), one_in_each()).is_empty());
    assert_eq!(
        told_by(rule(Notify::Primary), one_in_each()),
        ["About Primary", "About Forums"],
        "Forums has no tab: its mail shows under Primary"
    );
    assert_eq!(told_by(rule(Notify::All), one_in_each()).len(), Category::ALL.len());
}

#[test]
fn an_inbox_without_tabs_is_all_primary() {
    let rule = Rule { notify: Notify::Primary, tabs: Tabs::NONE };
    assert_eq!(told_by(rule, one_in_each()).len(), Category::ALL.len());
}

#[test]
fn mail_is_told_of_by_the_tab_the_person_sorted_its_sender_into() {
    let mut store = store();
    let first = arrive(&mut store, HOME, vec![sorted("Ana", Category::Primary), sorted("Shop", Category::Promotions)]);
    store.apply(&MailIntent::one(Action::Sort(Category::Promotions), first[0]), now()).unwrap();
    store.apply(&MailIntent::one(Action::Sort(Category::Primary), first[1]), now()).unwrap();

    let again = |name: &str, remote: &str, category| Header {
        reference: RemoteRef::new(remote),
        message_id: None,
        ..sorted(name, category)
    };
    let next = vec![again("Ana", "2", Category::Primary), again("Shop", "3", Category::Promotions)];
    let arrived = arrive(&mut store, HOME, next);
    let announcement = announce(&store, HOME, &arrived, now(), Rule::default(), &mut Told::new());
    assert_eq!(each(announcement), ["About Shop"]);
}

#[test]
fn mail_left_out_makes_no_burst_and_counts_in_no_summary() {
    let shops = || (0..20).map(|n| sorted(&format!("Shop{n}"), Category::Promotions));
    let people = |count: usize| (0..count).map(|n| inbox(&format!("new {n}"), 1));
    assert_eq!(told_by(Rule::default(), shops().chain(people(BURST)).collect()).len(), BURST);

    let summary = summary(announced(HOME, shops().chain(people(BURST + 1)).collect()));
    assert_eq!(summary.count, BURST + 1);
    assert_eq!(summary.messages.len(), BURST + 1);
    assert_eq!(summary.senders, ["Ana"]);
}

#[test]
fn mail_left_out_is_never_told_of_later() {
    let mut store = store();
    let arrived = arrive(&mut store, HOME, one_in_each());
    for left_out in [Notify::Off, Notify::Primary] {
        let mut told = Told::new();
        announce(&store, HOME, &arrived, now(), Rule { notify: left_out, tabs: Tabs::DEFAULT }, &mut told);
        let all = Rule { notify: Notify::All, tabs: Tabs::DEFAULT };
        assert_eq!(announce(&store, HOME, &arrived, now(), all, &mut told), None, "{left_out:?}");
    }
}

#[test]
fn which_new_mail_is_told_of_reads_back_by_its_name_and_by_nothing_else() {
    for notify in Notify::ALL {
        assert_eq!(Notify::named(notify.name()), Some(notify));
        assert_eq!(notify.is_on(), notify != Notify::Off);
    }
    assert_eq!(Notify::named("Primary"), None);
    assert_eq!(Notify::named("true"), None);
}

#[test]
fn a_notice_goes_out_of_date_once_its_message_is_read_filed_or_gone() {
    let mut store = store();
    let arrived =
        arrive(&mut store, HOME, vec![inbox("read", 5), inbox("filed", 4), inbox("gone", 3), inbox("left", 2)]);
    let mut posted = Posted::new();
    posted.post(&announce(&store, HOME, &arrived, now(), Rule::default(), &mut Told::new()).unwrap());
    assert!(posted.out_of_date(&store).is_empty(), "all still wait");

    store.apply(&MailIntent::one(Action::MarkRead(true), arrived[0]), now()).unwrap();
    store.apply(&MailIntent::one(Action::Archive, arrived[1]), now()).unwrap();
    let vanished = ChangeSet { vanished: vec![RemoteRef::new("gone")], ..ChangeSet::new(SyncScope::Account) };
    store.apply_changes(HOME, vanished).unwrap();

    let expected: Vec<Notice> = arrived[..3].iter().map(|id| Notice::Message(*id)).collect();
    assert_eq!(posted.out_of_date(&store), expected);
    assert!(posted.out_of_date(&store).is_empty(), "each taken back once");
    assert!(!posted.is_empty(), "the one left still waits");
}

#[test]
fn a_summary_stays_while_any_of_its_messages_waits() {
    let mut store = store();
    let arrived = arrive(&mut store, HOME, (0..7).map(|n| inbox(&n.to_string(), 10 - n)).collect());
    let mut posted = Posted::new();
    posted.post(&announce(&store, HOME, &arrived, now(), Rule::default(), &mut Told::new()).unwrap());

    for id in &arrived[1..] {
        store.apply(&MailIntent::one(Action::MarkRead(true), *id), now()).unwrap();
    }
    assert!(posted.out_of_date(&store).is_empty());
    store.apply(&MailIntent::one(Action::Trash, arrived[0]), now()).unwrap();
    assert_eq!(posted.out_of_date(&store), [Notice::Summary(HOME)]);
    assert!(posted.is_empty());
}

#[test]
fn what_an_earlier_run_left_showing_goes_out_of_date_as_this_runs_does() {
    let mut store = store();
    let arrived = arrive(&mut store, HOME, vec![inbox("read", 3), inbox("left", 2)]);
    store.apply(&MailIntent::one(Action::MarkRead(true), arrived[0]), now()).unwrap();
    let mut posted = Posted::new();
    let gone = Notice::Message(MessageId(99));
    for notice in [Notice::Message(arrived[0]), Notice::Message(arrived[1]), gone, Notice::Summary(WORK)] {
        posted.take_up(notice, &store);
    }
    // What it told of isn't known: it waits with the account's mail.
    posted.take_up(Notice::Summary(HOME), &store);
    assert_eq!(posted.out_of_date(&store), [Notice::Message(arrived[0]), gone, Notice::Summary(WORK)]);

    store.apply(&MailIntent::one(Action::Archive, arrived[1]), now()).unwrap();
    assert_eq!(posted.out_of_date(&store), [Notice::Message(arrived[1]), Notice::Summary(HOME)]);
}

#[test]
fn a_notice_this_run_posted_isnt_taken_for_an_earlier_ones() {
    let mut store = store();
    let arrived = arrive(&mut store, HOME, (0..6).map(|n| inbox(&n.to_string(), 10 - n)).collect());
    let mut posted = Posted::new();
    posted.post(&announce(&store, HOME, &arrived, now(), Rule::default(), &mut Told::new()).unwrap());
    arrive(&mut store, HOME, vec![inbox("later", 1)]);
    posted.take_up(Notice::Summary(HOME), &store);

    for id in &arrived {
        store.apply(&MailIntent::one(Action::MarkRead(true), *id), now()).unwrap();
    }
    assert_eq!(posted.out_of_date(&store), [Notice::Summary(HOME)], "it tells of what it did");
}

#[test]
fn another_burst_in_an_account_takes_the_place_of_its_summary() {
    let mut store = store();
    let first = arrive(&mut store, HOME, (0..6).map(|n| inbox(&format!("a{n}"), 20 - n)).collect());
    let second = arrive(&mut store, HOME, (0..6).map(|n| inbox(&format!("b{n}"), 10 - n)).collect());
    let mut told = Told::new();
    let mut posted = Posted::new();
    posted.post(&announce(&store, HOME, &first, now(), Rule::default(), &mut told).unwrap());
    posted.post(&announce(&store, HOME, &second, now(), Rule::default(), &mut told).unwrap());

    for id in &second {
        store.apply(&MailIntent::one(Action::MarkRead(true), *id), now()).unwrap();
    }
    assert_eq!(posted.out_of_date(&store), [Notice::Summary(HOME)], "the first burst's mail no longer counts");
}

#[test]
fn the_oldest_notices_are_forgotten_once_too_many_are_kept() {
    let mut store = store();
    let arrived = arrive(&mut store, HOME, (0..=POSTED).map(|n| inbox(&n.to_string(), 1)).collect());
    let mut told = Told::new();
    let mut posted = Posted::new();
    for id in &arrived {
        posted.post(&announce(&store, HOME, &[*id], now(), Rule::default(), &mut told).unwrap());
    }

    for id in &arrived {
        store.apply(&MailIntent::one(Action::MarkRead(true), *id), now()).unwrap();
    }
    let expected: Vec<Notice> = arrived[1..].iter().map(|id| Notice::Message(*id)).collect();
    assert_eq!(posted.out_of_date(&store), expected, "all but the first, forgotten");
}
