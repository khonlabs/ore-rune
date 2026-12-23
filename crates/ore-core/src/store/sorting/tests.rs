use super::*;
use crate::store::sync::tests::{HOME, WORK, at, header, inbox, named, store, upserts};
use crate::{Address, Header, MailIntent, Undo};

/// A message its server calls `remote` in the Inbox, from `from`, which came in as `category`.
fn from(remote: &str, from: &str, category: Category, seconds: i64) -> Header {
    Header { from: Address::new("", from), category, ..header(remote, &["INBOX"], seconds) }
}

/// HOME's Inbox with a person's mail, a shop's offers (one conversation of two), a network's news,
/// a bill and a forum's post.
fn sorted_store() -> MailStore {
    let mut store = store();
    let answer = Header {
        subject: "Re: Message at 20".to_owned(),
        in_reply_to: Some("<deal-1@example.com>".to_owned()),
        references: vec!["<deal-1@example.com>".to_owned()],
        ..from("deal-2", "deals@shop.example", Category::Promotions, 30)
    };
    let headers = vec![
        from("ploy", "ploy@example.com", Category::Primary, 10),
        from("deal-1", "deals@shop.example", Category::Promotions, 20),
        answer,
        from("social", "news@social.example", Category::Social, 40),
        from("bill", "billing@power.example", Category::Updates, 50),
        from("forum", "list@forum.example", Category::Forums, 60),
    ];
    store.apply_changes(HOME, upserts(inbox(), headers)).unwrap();
    store
}

fn sort(store: &mut MailStore, ids: &[MessageId], category: Category) -> Undo {
    store.apply(&MailIntent::new(Action::Sort(category), ids.iter().copied()), at(100)).unwrap()
}

fn categories(store: &MailStore, remotes: &[&str]) -> Vec<Category> {
    remotes.iter().map(|remote| store.category_of(store.message(named(store, HOME, remote)).unwrap())).collect()
}

fn ids(store: &MailStore, remotes: &[&str]) -> Vec<MessageId> {
    remotes.iter().map(|remote| named(store, HOME, remote)).collect()
}

#[test]
fn each_message_shows_under_its_categorys_tab_or_primarys_when_it_has_none() {
    let store = sorted_store();
    let all = ids(&store, &["ploy", "deal-1", "deal-2", "social", "bill", "forum"]);
    let tabs = Tabs::DEFAULT;
    assert_eq!(store.in_tab(&all, Category::Promotions, tabs), ids(&store, &["deal-1", "deal-2"]));
    assert_eq!(store.in_tab(&all, Category::Social, tabs), ids(&store, &["social"]));
    assert_eq!(store.in_tab(&all, Category::Updates, tabs), ids(&store, &["bill"]));
    assert_eq!(store.in_tab(&all, Category::Primary, tabs), ids(&store, &["ploy", "forum"]), "Forums has no tab");
    assert_eq!(store.in_tab(&all, Category::Forums, tabs), []);

    let fewer = Tabs::NONE.with(Category::Updates, true);
    assert_eq!(
        store.in_tab(&all, Category::Primary, fewer),
        ids(&store, &["ploy", "deal-1", "deal-2", "social", "forum"])
    );
}

#[test]
fn unread_counts_messages_or_conversations_under_each_tab() {
    let mut store = sorted_store();
    let deals = ids(&store, &["deal-1", "deal-2"]);
    store.apply(&MailIntent::one(Action::MarkRead(true), named(&store, HOME, "bill")), at(90)).unwrap();

    let messages = store.unread_in_tabs(Scope::AllInboxes, Tabs::DEFAULT, false);
    assert_eq!(
        Category::ALL.map(|category| messages.of(category)),
        [2, 2, 1, 0, 0],
        "Primary takes the forum's mail; the bill is read"
    );
    assert_eq!(store.message(deals[0]).unwrap().thread, store.message(deals[1]).unwrap().thread, "one conversation");
    let conversations = store.unread_in_tabs(Scope::AllInboxes, Tabs::DEFAULT, true);
    assert_eq!(conversations.of(Category::Promotions), 1);
    assert_eq!(conversations.of(Category::Primary), 2);
    assert_eq!(
        store.unread_in_tabs(Scope::AllInboxes, Tabs::NONE, false).of(Category::Primary),
        5,
        "no tabs: one list"
    );
}

#[test]
fn sorting_a_message_sorts_all_its_senders_mail_now_and_to_come() {
    let mut store = sorted_store();
    let one = named(&store, HOME, "deal-1");
    sort(&mut store, &[one], Category::Primary);
    assert_eq!(categories(&store, &["deal-1", "deal-2"]), [Category::Primary, Category::Primary]);
    assert_eq!(store.message(one).unwrap().category, Category::Promotions, "what it came in as stays");

    store
        .apply_changes(HOME, upserts(inbox(), vec![from("deal-3", "Deals@Shop.example", Category::Promotions, 70)]))
        .unwrap();
    assert_eq!(categories(&store, &["deal-3"]), [Category::Primary], "the address in any case");
    let work = from("work-deal", "deals@shop.example", Category::Promotions, 80);
    store.apply_changes(WORK, upserts(inbox(), vec![work])).unwrap();
    let theirs = store.message(named(&store, WORK, "work-deal")).unwrap();
    assert_eq!(store.category_of(theirs), Category::Promotions, "another account learns nothing");
}

#[test]
fn undo_puts_each_sender_back_where_it_was_sorted() {
    let mut store = sorted_store();
    let [deal, answer, social] =
        [named(&store, HOME, "deal-1"), named(&store, HOME, "deal-2"), named(&store, HOME, "social")];
    sort(&mut store, &[deal], Category::Updates);
    let undo = sort(&mut store, &[deal, social, answer], Category::Primary);
    assert_eq!(undo.messages().count(), 3, "each message once");
    store.undo(&undo, at(110));
    assert_eq!(
        categories(&store, &["deal-1", "deal-2", "social"]),
        [Category::Updates, Category::Updates, Category::Social]
    );
    let account = store.account(HOME).unwrap();
    assert_eq!(account.sorts("deals@shop.example"), Some(Category::Updates));
    assert_eq!(account.sorts("news@social.example"), None, "as it came in");
}

#[test]
fn sorting_where_a_sender_already_is_changes_nothing() {
    let mut store = sorted_store();
    let deal = named(&store, HOME, "deal-1");
    sort(&mut store, &[deal], Category::Social);
    store.take_changes();
    assert!(sort(&mut store, &[deal], Category::Social).is_empty());
    assert!(store.take_changes().is_empty());
}

#[test]
fn sorting_is_kept_with_the_account_and_asks_nothing_of_its_server() {
    let mut store = sorted_store();
    store.take_changes();
    let deal = named(&store, HOME, "deal-1");
    sort(&mut store, &[deal], Category::Social);
    let changes = store.take_changes();
    let account = &changes.accounts().next().expect("the account is saved").account;
    assert_eq!(
        account.sorted,
        [crate::SortedSender { email: "deals@shop.example".into(), category: Category::Social }]
    );
    assert_eq!(changes.request(deal), None, "the tabs are Ore's");
    assert_eq!(changes.messages().count(), 0, "no message changes");
}

#[test]
fn what_its_server_says_of_a_messages_category_holds_when_it_says_it_again() {
    let mut store = sorted_store();
    let sorted_again = from("forum", "list@forum.example", Category::Updates, 60);
    store.apply_changes(HOME, upserts(inbox(), vec![sorted_again])).unwrap();
    assert_eq!(categories(&store, &["forum"]), [Category::Updates]);
}

#[test]
fn mail_its_server_sorts_again_moves_but_the_persons_sorting_stays() {
    let mut store = sorted_store();
    let bill = ids(&store, &["bill"]);
    sort(&mut store, &bill, Category::Social);
    store.take_changes();
    let named = |remote: &str| crate::store::sync::tests::reference(remote);
    let changes = crate::ChangeSet {
        categories: vec![
            (named("deal-1"), Category::Primary),
            (named("social"), Category::Social),
            (named("bill"), Category::Primary),
            (named("gone"), Category::Updates),
        ],
        ..crate::ChangeSet::new(crate::SyncScope::Account)
    };
    store.apply_changes(HOME, changes).unwrap();
    assert_eq!(
        categories(&store, &["deal-1", "social", "bill"]),
        [Category::Primary, Category::Social, Category::Social]
    );
    let kept: Vec<MessageId> = store.take_changes().messages().map(|message| message.id).collect();
    assert_eq!(kept.len(), 2, "what changed is kept on disk, the rest is left");
}

#[test]
fn icloud_mail_is_all_primary_but_for_senders_the_person_sorted() {
    const ICLOUD: crate::AccountId = crate::AccountId(77);
    let mut store = store();
    let provider = crate::Provider::Icloud(crate::Servers::icloud("me", "me@icloud.example"));
    store.add_account(crate::Account::new(ICLOUD, provider, "me@icloud.example", "Me"), Vec::new()).unwrap();
    store.replace_mailboxes(ICLOUD, crate::store::sync::tests::home_listing()).unwrap();
    let headers = vec![
        from("deal", "deals@shop.example", Category::Promotions, 10),
        from("bill", "billing@power.example", Category::Updates, 20),
    ];
    store.apply_changes(ICLOUD, upserts(inbox(), headers)).unwrap();
    let [deal, bill] = ["deal", "bill"].map(|remote| named(&store, ICLOUD, remote));
    let of = |store: &MailStore, id| store.category_of(store.message(id).unwrap());
    assert_eq!((of(&store, deal), of(&store, bill)), (Category::Primary, Category::Primary));

    let undo = sort(&mut store, &[deal], Category::Promotions);
    assert_eq!((of(&store, deal), of(&store, bill)), (Category::Promotions, Category::Primary));
    store.undo(&undo, at(200));
    assert_eq!(of(&store, deal), Category::Primary);
}
