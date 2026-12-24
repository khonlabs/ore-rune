use ore_ai::{ChatChange, KeptChat, Offer};
use ore_core::{Action, MailIntent, MessageId, Scope, Selection, fixture};
use ore_ui::format;
use rune::Runtime;

use crate::tests::{Host, answer, chatting, chips, click, says, settle, shows, type_text, window};
use crate::{Aside, follow, restore};

/// The chats the panel hands over to be kept, of what it hands over.
fn kept(changes: Vec<ChatChange>) -> Vec<KeptChat> {
    changes
        .into_iter()
        .map(|change| match change {
            ChatChange::Keep(chat) => chat,
            ChatChange::Forget(id) => panic!("chat {id} is forgotten"),
        })
        .collect()
}

/// Asks the chat that shows to sum its mail up, and has the model answer `said`.
fn exchange(rt: &mut Runtime<Host>, said: &str) {
    click(rt, "assistant-starter-summarize");
    answer(rt, said);
}

/// Chooses `selection` in the list, the panel following.
fn choose(rt: &mut Runtime<Host>, selection: Selection) {
    rt.update(|host, _| {
        host.selection = selection;
        follow(host);
    });
    settle(rt);
}

/// A message of the personal inbox, outside the conversation `open` is of.
fn another(rt: &Runtime<Host>, open: MessageId) -> MessageId {
    let store = &rt.state.store;
    let rows = store.messages_in(Scope::Mailbox(fixture::PERSONAL_INBOX));
    rows.iter().copied().find(|id| !store.conversation(open).contains(id)).unwrap()
}

/// The keys of the chats the open list shows, from the top.
fn listed(rt: &Runtime<Host>) -> Vec<String> {
    let chat = |key: &str| key.strip_prefix("assistant-history-").is_some_and(|id| id.parse::<u64>().is_ok());
    rt.elements()
        .into_iter()
        .filter(|element| !element.exiting)
        .filter_map(|element| element.key)
        .filter(|key| chat(key))
        .collect()
}

#[test]
fn a_chat_is_handed_over_to_be_kept_once_something_was_answered_in_it_and_again_as_it_changes() {
    let (mut rt, open) = chatting();
    assert_eq!(rt.state.panel.take_changes(), [], "nothing was asked");
    click(&mut rt, "assistant-starter-summarize");
    assert_eq!(rt.state.panel.take_changes(), [], "nor answered yet");
    answer(&mut rt, "About the design [1].");

    let chats = kept(rt.state.panel.take_changes());
    let [chat] = chats.as_slice() else { panic!("one chat, not {chats:?}") };
    assert_eq!(chat.about, Some(ore_ai::Source::Conversation(open)));
    assert_eq!(chat.accounts, [fixture::WORK], "the account whose mail it read");
    assert_eq!(chat.numbers.message(1), Some(rt.state.store.conversation(open)[0]), "what its answers cite");
    let [said] = chat.exchanges.as_slice() else { panic!("one exchange") };
    assert_eq!(said.answer.written(), "About the design [1].");
    assert!(said.at <= format::now(), "with when it came");
    assert_eq!(rt.state.panel.take_changes(), [], "once");

    // Mail added to it is kept with it, and so is what is said next.
    click(&mut rt, "assistant-suggest-0");
    assert_eq!(kept(rt.state.panel.take_changes())[0].added.len(), 1);
    exchange_typed(&mut rt, "Who decides?", "Mika does.");
    let again = kept(rt.state.panel.take_changes());
    assert_eq!((again.len(), again[0].id, again[0].exchanges.len()), (1, chat.id, 2));
}

/// Types `question` in the chat that shows, and has the model answer `said`.
fn exchange_typed(rt: &mut Runtime<Host>, question: &str, said: &str) {
    click(rt, "assistant-field");
    type_text(rt, question);
    click(rt, "assistant-ask");
    answer(rt, said);
}

#[test]
fn chats_kept_come_back_as_they_were_left() {
    let (mut before, open) = chatting();
    click(&mut before, "assistant-suggest-0");
    exchange(&mut before, "About the design [1].");
    let other = another(&before, open);
    choose(&mut before, Selection::One(other));
    exchange(&mut before, "About dinner.");
    let chats = kept(before.state.panel.take_changes());
    assert_eq!(chats.len(), 2);

    let mut rt = window(Selection::One(open), Offer::Ready);
    // The newest first, as the disk may give them in any order.
    rt.update(|host, _| restore(host, chats.iter().rev().cloned().collect()));
    click(&mut rt, "assistant-button");
    assert!(says(&rt, "About the design"), "the chat about what is open, with what was said");
    assert_eq!(chips(&rt).len(), 2, "and the mail it read besides");
    assert_eq!(rt.state.panel.take_changes(), [], "nothing is kept again that didn't change");

    // It goes on where it was left: what was said goes along, and a new chat gets a new number.
    exchange_typed(&mut rt, "Who decides?", "Mika does.");
    assert_eq!(rt.state.asked[0].question.said.len(), 3);
    assert_eq!(kept(rt.state.panel.take_changes())[0].exchanges.len(), 2);
    choose(&mut rt, Selection::None);
    exchange_typed(&mut rt, "How do I say no politely?", "Thank them first.");
    let new = kept(rt.state.panel.take_changes());
    assert!(chats.iter().all(|chat| chat.id < new[0].id), "{new:?}");
}

#[test]
fn the_history_lists_the_chats_kept_and_goes_back_to_one() {
    let (mut rt, open) = chatting();
    assert!(!shows(&rt, "assistant-history"), "no chat is kept yet");
    exchange(&mut rt, "About the design.");
    let design = rt.state.panel.shown.unwrap().0;
    let other = another(&rt, open);
    choose(&mut rt, Selection::One(other));
    exchange(&mut rt, "About dinner.");
    let dinner = rt.state.panel.shown.unwrap().0;

    click(&mut rt, "assistant-history");
    assert_eq!(
        listed(&rt),
        [format!("assistant-history-{dinner}"), format!("assistant-history-{design}")],
        "the one last asked in first"
    );
    let subject = rt.state.store.message(open).unwrap().display_subject().to_owned();
    assert!(says(&rt, &subject), "each by the mail it is about");

    // Going back to one about a conversation opens it in the reader, the chat beside it.
    click(&mut rt, &format!("assistant-history-{design}"));
    assert_eq!(rt.state.panel.aside, Aside::Nothing, "the list closes");
    assert_eq!(rt.state.shown, [open]);
    assert!(says(&rt, "About the design.") && !says(&rt, "About dinner."));
    rt.update(|host, _| {
        host.selection = Selection::One(open);
        assert!(!follow(host), "the chat about what is now open");
    });
}

#[test]
fn a_chat_about_no_mail_gone_back_to_stays_until_other_mail_is_chosen() {
    let mut rt = window(Selection::None, Offer::Ready);
    click(&mut rt, "assistant-button");
    exchange_typed(&mut rt, "How do I say\nno politely?", "Thank them first.");
    let general = rt.state.panel.shown.unwrap().0;
    let open = crate::tests::design(&rt.state.store);
    choose(&mut rt, Selection::One(open));
    assert!(shows(&rt, "assistant-starters"), "the chat about the conversation");

    click(&mut rt, "assistant-history");
    assert!(says(&rt, "How do I say no politely?"), "it goes by what was first asked, on one line");
    click(&mut rt, &format!("assistant-history-{general}"));
    assert!(says(&rt, "Thank them first."));
    assert_eq!(rt.state.shown, [], "there is no mail of its own to open");
    rt.update(|host, _| assert!(!follow(host), "it stays beside what is open"));

    let other = another(&rt, open);
    choose(&mut rt, Selection::One(other));
    assert!(!says(&rt, "Thank them first."), "until other mail is chosen");
}

#[test]
fn a_new_chat_leaves_the_one_before_among_the_chats_kept() {
    let (mut rt, open) = chatting();
    exchange(&mut rt, "About the design.");
    let first = rt.state.panel.shown.unwrap().0;
    rt.state.panel.take_changes();
    click(&mut rt, "assistant-new");
    assert!(shows(&rt, "assistant-starters") && shows(&rt, "assistant-history"));
    assert_eq!(rt.state.panel.take_changes(), [], "nothing is forgotten");

    // Left with nothing asked in it, the new one is let go of: the conversation's chat is the
    // one before again.
    let other = another(&rt, open);
    choose(&mut rt, Selection::One(other));
    choose(&mut rt, Selection::One(open));
    assert!(says(&rt, "About the design."));

    // Asked in, it is the conversation's chat from then on, the one before still listed.
    click(&mut rt, "assistant-new");
    exchange(&mut rt, "Round two is up.");
    let second = rt.state.panel.shown.unwrap().0;
    choose(&mut rt, Selection::One(other));
    choose(&mut rt, Selection::One(open));
    assert!(says(&rt, "Round two is up.") && !says(&rt, "About the design."));
    click(&mut rt, "assistant-history");
    assert_eq!(listed(&rt), [format!("assistant-history-{second}"), format!("assistant-history-{first}")]);
}

#[test]
fn the_chat_that_shows_is_deleted_from_the_list_and_every_chat_once_the_person_says_so_again() {
    let (mut rt, open) = chatting();
    exchange(&mut rt, "About the design.");
    let design = rt.state.panel.shown.unwrap().0;
    let other = another(&rt, open);
    choose(&mut rt, Selection::One(other));
    exchange(&mut rt, "About dinner.");
    let dinner = rt.state.panel.shown.unwrap().0;
    choose(&mut rt, Selection::None);
    exchange_typed(&mut rt, "How do I say no politely?", "Thank them first.");
    let general = rt.state.panel.shown.unwrap().0;
    assert_eq!(rt.state.panel.take_changes().len(), 3);

    click(&mut rt, "assistant-history");
    click(&mut rt, "assistant-history-delete");
    assert!(!says(&rt, "Thank them first.") && shows(&rt, "assistant-no-mail"), "a new chat about what is chosen");
    assert_eq!(rt.state.panel.take_changes(), [ChatChange::Forget(general)]);

    // A chat nothing was answered in has nothing to delete; every chat asks first.
    click(&mut rt, "assistant-history");
    assert!(!shows(&rt, "assistant-history-delete"));
    click(&mut rt, "assistant-history-delete-all");
    assert!(says(&rt, "Delete all 2 chats kept?"));
    click(&mut rt, "assistant-history-keep");
    assert!(!shows(&rt, "assistant-history-deleting"));
    assert_eq!(rt.state.panel.take_changes(), [], "kept after all");

    // One with a question on its way goes too, the question stopped.
    choose(&mut rt, Selection::One(open));
    click(&mut rt, "assistant-field");
    type_text(&mut rt, "Who decides?");
    click(&mut rt, "assistant-ask");
    let asked = ore_ai::AskId(rt.state.asked.len() as u64);
    click(&mut rt, "assistant-history");
    click(&mut rt, "assistant-history-delete-all");
    click(&mut rt, "assistant-history-delete-all-confirm");
    assert_eq!(rt.state.stopped, [asked]);
    assert!(!shows(&rt, "assistant-history") && shows(&rt, "assistant-starters"), "a new chat, none kept");
    let mut forgotten = rt.state.panel.take_changes();
    forgotten.sort_by_key(|change| match change {
        ChatChange::Forget(id) | ChatChange::Keep(KeptChat { id, .. }) => *id,
    });
    assert_eq!(forgotten, [ChatChange::Forget(design), ChatChange::Forget(dinner)]);
}

#[test]
fn a_chat_goes_with_the_mail_it_is_about_and_with_an_account_whose_mail_it_read() {
    let (mut rt, open) = chatting();
    exchange(&mut rt, "About the design.");
    let design = rt.state.panel.shown.unwrap().0;
    // One about no mail that read the personal account's.
    choose(&mut rt, Selection::None);
    rt.update(|host, _| crate::add(host, &[another_of(host, open)]));
    settle(&mut rt);
    exchange_typed(&mut rt, "What is this about?", "About dinner.");
    let dinner = rt.state.panel.shown.unwrap().0;
    exchange_in_a_new_chat(&mut rt);
    let general = rt.state.panel.shown.unwrap().0;
    assert_eq!(rt.state.panel.take_changes().len(), 3);

    // The message a chat is about deleted for good: the chat goes, shown or not.
    rt.update(|host, _| {
        host.store.apply(&MailIntent::new(Action::Trash, [open]), format::now()).unwrap();
        assert!(!follow(host), "in Trash it is still there");
        host.store.apply(&MailIntent::new(Action::DeleteForever, [open]), format::now()).unwrap();
        assert!(follow(host));
    });
    assert_eq!(rt.state.panel.take_changes(), [ChatChange::Forget(design)]);

    // An account removed: the chat that read its mail goes, the one that read none stays.
    rt.update(|host, _| {
        host.store.remove_account(fixture::PERSONAL).unwrap();
        assert!(follow(host));
        assert!(!follow(host), "looked for once for each change to the mail");
    });
    assert_eq!(rt.state.panel.take_changes(), [ChatChange::Forget(dinner)]);
    settle(&mut rt);
    click(&mut rt, "assistant-history");
    assert_eq!(listed(&rt), [format!("assistant-history-{general}")]);
}

/// A message of the personal inbox, outside the conversation `open` is of.
fn another_of(host: &Host, open: MessageId) -> MessageId {
    let rows = host.store.messages_in(Scope::Mailbox(fixture::PERSONAL_INBOX));
    rows.iter().copied().find(|id| !host.store.conversation(open).contains(id)).unwrap()
}

/// Begins a new chat about no mail, reading none, and has one question answered in it.
fn exchange_in_a_new_chat(rt: &mut Runtime<Host>) {
    click(rt, "assistant-new");
    click(rt, "assistant-source-0-remove");
    exchange_typed(rt, "How do I say no politely?", "Thank them first.");
}
