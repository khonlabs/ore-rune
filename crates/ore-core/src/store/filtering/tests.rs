use super::*;
use crate::filter::{Actions, Criteria};
use crate::store::sync::tests::{HOME, WORK, at, header, inbox, mailbox, name, named, store, upserts, work_listing};
use crate::store::tests::{open_from, saved};
use crate::{AccountEdit, Address, Flags, Header, RemoteMailbox, Scope};

/// `headers` come from `account`'s server, as mail that arrived, through its filters.
fn arrive(store: &mut MailStore, account: crate::AccountId, headers: Vec<Header>) -> Applied {
    let applied = store.apply_changes(account, upserts(inbox(), headers)).unwrap();
    let applied = Applied { arrived: applied.inserted.clone(), ..applied };
    store.apply_filters(applied, at(100))
}

fn from(remote: &str, name: &str, email: &str) -> Header {
    Header { from: Address::new(name, email), ..header(remote, &["INBOX"], 10) }
}

fn filed_in(store: &MailStore, account: crate::AccountId, id: MessageId) -> Vec<String> {
    let message = store.message(id).unwrap();
    let mut names: Vec<String> = message
        .mailboxes
        .iter()
        .map(|m| store.mailbox(*m).unwrap().remote.clone().unwrap().as_str().to_owned())
        .collect();
    names.sort();
    assert_eq!(message.account, account);
    names
}

fn edit(store: &mut MailStore, account: crate::AccountId, edit: AccountEdit) {
    store.edit_account(account, edit).unwrap();
}

#[test]
fn mail_from_a_blocked_address_goes_to_junk_unannounced() {
    let mut store = store();
    let blocked = store.account(HOME).unwrap().blocking("Spam@Example.com", true);
    edit(&mut store, HOME, AccountEdit::Blocked(blocked));

    let applied =
        arrive(&mut store, HOME, vec![from("1", "Spammer", "spam@example.com"), from("2", "Ploy", "ploy@example.com")]);
    let (one, two) = (named(&store, HOME, "1"), named(&store, HOME, "2"));
    assert_eq!(filed_in(&store, HOME, one), ["Junk"], "whatever its case");
    assert_eq!(filed_in(&store, HOME, two), ["INBOX"]);
    assert_eq!(applied.arrived, [two], "only mail not blocked is new");
    assert!(store.take_changes().messages().any(|m| m.id == one), "the server hears of it");

    let unblocked = store.account(HOME).unwrap().blocking("spam@example.com", false);
    assert!(unblocked.is_empty());
    edit(&mut store, HOME, AccountEdit::Blocked(unblocked));
    arrive(&mut store, HOME, vec![from("3", "Spammer", "spam@example.com")]);
    assert_eq!(filed_in(&store, HOME, named(&store, HOME, "3")), ["INBOX"], "unblocked, it comes in");
}

#[test]
fn a_filters_actions_meet_the_mail_it_finds_as_it_arrives() {
    let mut store = store();
    let design = mailbox(&store, WORK, "Label_1");
    let filters = vec![
        Filter {
            criteria: Criteria::from("news@example.com"),
            actions: Actions { skip_inbox: true, mark_read: true, label: Some(design), ..Actions::default() },
        },
        Filter {
            criteria: Criteria { subject: "invoice".to_owned(), ..Criteria::default() },
            actions: Actions { star: true, ..Actions::default() },
        },
    ];
    edit(&mut store, WORK, AccountEdit::Filters(filters));

    let mut invoice = from("2", "Ploy", "ploy@example.com");
    invoice.subject = "Invoice for December".to_owned();
    let applied = arrive(&mut store, WORK, vec![from("1", "News", "news@example.com"), invoice]);
    let (news, bill) = (named(&store, WORK, "1"), named(&store, WORK, "2"));
    assert_eq!(filed_in(&store, WORK, news), ["Label_1"], "labelled, out of the inbox");
    assert!(store.message(news).unwrap().is_read());
    assert_eq!(filed_in(&store, WORK, bill), ["INBOX"]);
    assert!(store.message(bill).unwrap().flags.contains(Flags::FLAGGED));
    assert_eq!(applied.arrived, [bill], "mail taken out of the inbox is no news");
}

#[test]
fn a_filter_moves_mail_into_a_folder_and_one_deleting_wins_over_the_rest() {
    let mut store = store();
    let projects = mailbox(&store, HOME, "Projects");
    let filters = vec![
        Filter {
            criteria: Criteria { words: "plans".to_owned(), ..Criteria::default() },
            actions: Actions { label: Some(projects), ..Actions::default() },
        },
        Filter {
            criteria: Criteria { from: "ploy".to_owned(), without: "plans".to_owned(), ..Criteria::default() },
            actions: Actions { delete: true, skip_inbox: true, ..Actions::default() },
        },
    ];
    edit(&mut store, HOME, AccountEdit::Filters(filters));

    let mut plans = header("1", &["INBOX"], 10);
    plans.preview = "Our plans for Friday".to_owned();
    arrive(&mut store, HOME, vec![plans, header("2", &["INBOX"], 11)]);
    assert_eq!(filed_in(&store, HOME, named(&store, HOME, "1")), ["Projects"], "found by its preview");
    assert_eq!(filed_in(&store, HOME, named(&store, HOME, "2")), ["Trash"]);
}

#[test]
fn only_mail_that_arrives_in_the_inbox_is_filtered() {
    let mut store = store();
    let blocked = store.account(HOME).unwrap().blocking("ploy@example.com", true);
    edit(&mut store, HOME, AccountEdit::Blocked(blocked));

    // An account's first read brings mail that was there before: inserted, not arrived.
    let first = store.apply_changes(HOME, upserts(inbox(), vec![header("old", &["INBOX"], 1)])).unwrap();
    store.apply_filters(first, at(100));
    assert_eq!(filed_in(&store, HOME, named(&store, HOME, "old")), ["INBOX"]);

    arrive(&mut store, HOME, vec![header("archived", &["Archive"], 2)]);
    assert_eq!(filed_in(&store, HOME, named(&store, HOME, "archived")), ["Archive"]);
}

#[test]
fn a_filter_can_meet_the_mail_already_there() {
    let mut store = store();
    store
        .apply_changes(HOME, upserts(inbox(), vec![header("1", &["INBOX"], 1), header("2", &["Archive"], 2)]))
        .unwrap();
    let mut other = from("3", "Mika", "mika@example.com");
    other.received = at(3);
    store.apply_changes(HOME, upserts(inbox(), vec![other])).unwrap();
    let filter = Filter {
        criteria: Criteria::from("ploy@example.com"),
        actions: Actions { skip_inbox: true, star: true, ..Actions::default() },
    };

    let filtered = store.filter_existing(HOME, &filter, at(100));
    assert_eq!(filtered.found, 2);
    let (one, two, three) = (named(&store, HOME, "1"), named(&store, HOME, "2"), named(&store, HOME, "3"));
    assert_eq!(filed_in(&store, HOME, one), ["Archive"]);
    assert!([one, two].iter().all(|id| store.message(*id).unwrap().flags.contains(Flags::FLAGGED)));
    assert_eq!(filed_in(&store, HOME, three), ["INBOX"]);
    assert!(store.messages_in(Scope::AllMail).contains(&three));
    assert_eq!(store.filter_existing(WORK, &filter, at(100)).found, 0, "another account's mail is its own");

    store.undo(&filtered.undo, at(101));
    assert_eq!(filed_in(&store, HOME, one), ["INBOX"], "taken back whole");
    assert!([one, two].iter().all(|id| !store.message(*id).unwrap().flags.contains(Flags::FLAGGED)));
}

/// What a filter takes out of the inbox is what lies there: what the person filed stays where they
/// filed it, and what they wrote never came in.
#[test]
fn a_filter_run_on_mail_already_there_leaves_what_was_filed_and_written_where_it_is() {
    let mut store = store();
    let headers = [("in", "INBOX"), ("filed", "Projects"), ("written", "Drafts")];
    let headers = headers.map(|(remote, folder)| header(remote, &[folder], 1)).to_vec();
    store.apply_changes(HOME, upserts(inbox(), headers)).unwrap();
    let filter = |actions: Actions| Filter { criteria: Criteria::from("ploy@example.com"), actions };

    let skipping = filter(Actions { skip_inbox: true, mark_read: true, ..Actions::default() });
    assert_eq!(store.filter_existing(HOME, &skipping, at(100)).found, 2);
    let place = |store: &MailStore, remote: &str| filed_in(store, HOME, named(store, HOME, remote));
    assert_eq!(place(&store, "in"), ["Archive"]);
    assert_eq!(place(&store, "filed"), ["Projects"]);

    store.filter_existing(HOME, &filter(Actions { delete: true, ..Actions::default() }), at(100));
    assert_eq!(place(&store, "filed"), ["Trash"]);
    assert_eq!(place(&store, "written"), ["Drafts"]);
}

/// Each of these once found every message that came in.
#[test]
fn a_filter_finds_only_what_its_criteria_say() {
    let finds = |criteria: Criteria, header: Header| {
        let mut store = store();
        let filter = Filter { criteria, actions: Actions { star: true, ..Actions::default() } };
        edit(&mut store, WORK, AccountEdit::Filters(vec![filter]));
        arrive(&mut store, WORK, vec![header]);
        store.message(named(&store, WORK, "1")).unwrap().is_flagged()
    };
    let sender = |email: &str| from("1", "Someone", email);
    let about = |subject: &str| Header { subject: subject.to_owned(), ..sender("an@ore.example") };
    let words = |words: &str| Criteria { words: words.to_owned(), ..Criteria::default() };
    let subject = |subject: &str| Criteria { subject: subject.to_owned(), ..Criteria::default() };
    let without = |without: &str| Criteria { without: without.to_owned(), ..Criteria::from("ore.example") };

    assert!(finds(Criteria::from("an@ore.example"), sender("An@Ore.example")));
    for other in ["an@ore.example.org", "dean@ore.example", "an.b@ore.example"] {
        assert!(!finds(Criteria::from("an@ore.example"), sender(other)), "{other}");
    }
    assert!(finds(subject("!!!"), about("Sale!!!")) && !finds(subject("!!!"), about("Sale")));
    assert!(finds(subject("🎉"), about("🎉 Friday")) && !finds(subject("🎉"), about("Friday")));
    assert!(finds(subject("x"), about("Project X")) && !finds(subject("x"), about("Project")));

    let labelled = Header { mailboxes: header("1", &["INBOX", "Label_1"], 10).mailboxes, ..about("Plans") };
    assert!(finds(words("label:design"), labelled.clone()) && !finds(words("label:design"), about("Plans")));
    assert!(finds(words("-label:design"), about("Plans")) && !finds(words("-label:design"), labelled.clone()));
    assert!(finds(without("label:design"), about("Plans")) && !finds(without("label:design"), labelled));
    assert!(finds(without("urgent asap"), about("Plans")) && !finds(without("urgent asap"), about("Asap, please")));
}

#[test]
fn a_filter_reads_a_category_and_a_mailing_list_as_search_does() {
    let mut store = store();
    let filter = |words: &str, actions: Actions| Filter {
        criteria: Criteria { words: words.to_owned(), ..Criteria::default() },
        actions,
    };
    let filters = vec![
        filter("category:promotions", Actions { mark_read: true, ..Actions::default() }),
        filter("list:rust-users@lists.example", Actions { star: true, ..Actions::default() }),
    ];
    edit(&mut store, HOME, AccountEdit::Filters(filters));
    let deal = Header { category: crate::Category::Promotions, ..from("1", "Shop", "deals@shop.example") };
    let post = Header {
        list_id: Some("Rust Users <rust-users.lists.example>".to_owned()),
        ..from("2", "Mika", "mika@example.com")
    };
    arrive(&mut store, HOME, vec![deal, post, from("3", "Ploy", "ploy@example.com")]);
    let flags = |remote: &str| store.message(named(&store, HOME, remote)).unwrap().flags;
    assert_eq!([flags("1"), flags("2"), flags("3")], [Flags::SEEN, Flags::FLAGGED, Flags::empty()]);
}

/// A filter outlives the label it gives. A label made since, even after Ore opened again, is another:
/// mail filed under it by a filter that never named it is misfiled where the person won't look.
#[test]
fn a_filter_whose_label_went_files_nothing_under_one_made_after_ore_opened_again() {
    let mut store = store();
    let with = |label: &str| {
        let mut listing = work_listing();
        listing.push(RemoteMailbox::new(name(label), MailboxRole::Custom, label));
        listing
    };
    store.replace_mailboxes(WORK, with("Receipts")).unwrap();
    let receipts = mailbox(&store, WORK, "Receipts");
    let filter = Filter {
        criteria: Criteria::from("news@example.com"),
        actions: Actions { star: true, label: Some(receipts), ..Actions::default() },
    };
    edit(&mut store, WORK, AccountEdit::Filters(vec![filter]));
    store.replace_mailboxes(WORK, work_listing()).unwrap();

    let mut reopened = open_from(saved(&store.take_changes())).unwrap();
    reopened.replace_mailboxes(WORK, with("Travel")).unwrap();
    assert_ne!(mailbox(&reopened, WORK, "Travel"), receipts);
    arrive(&mut reopened, WORK, vec![from("1", "News", "news@example.com")]);
    let news = named(&reopened, WORK, "1");
    assert_eq!(filed_in(&reopened, WORK, news), ["INBOX"]);
    assert!(reopened.message(news).unwrap().flags.contains(Flags::FLAGGED), "the rest of it stands");
}
