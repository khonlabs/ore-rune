use std::sync::mpsc;

use ore_core::{MailboxId, MessageId, Scope, fixture};
use ore_feature_settings::Choice;
use ore_ui::{format, space};
use rune::{Key, Runtime};

use crate::app::{App, Notice};
use crate::testing::{click, command, press, reading, settle, told, type_key, window};

/// Ore with the first message of the personal Inbox open.
fn reading_inbox() -> (Runtime<App>, mpsc::Receiver<()>, MessageId) {
    let (app, open) = reading(Scope::Mailbox(fixture::PERSONAL_INBOX));
    let (mut rt, woken) = window(app);
    settle(&mut rt, &woken);
    (rt, woken, open)
}

fn filed_in(rt: &Runtime<App>, message: MessageId, mailbox: MailboxId) -> bool {
    rt.state.store.message(message).is_some_and(|m| m.is_filed_in(mailbox))
}

/// The one notice showing: its id and what it says.
fn the_notice(rt: &Runtime<App>) -> (u64, String) {
    let [notice] = &told(rt)[..] else { panic!("one notice: {:?}", told(rt)) };
    notice.clone()
}

#[test]
fn archiving_says_so_and_undo_there_brings_the_message_back() {
    let (mut rt, woken, open) = reading_inbox();
    click(&mut rt, &woken, "reader-archive");
    let (id, said) = the_notice(&rt);
    assert_eq!(said, "Archived");
    assert!(rt.find(&format!("notice-{id}")).is_some());

    click(&mut rt, &woken, &format!("notice-{id}-undo"));
    assert!(filed_in(&rt, open, fixture::PERSONAL_INBOX));
    assert_eq!(rt.state.selection.open(), Some(open), "it opens again");
    assert!(told(&rt).is_empty());
}

#[test]
fn moving_says_where_and_the_next_change_takes_the_notices_place() {
    let (mut rt, woken, _) = reading_inbox();
    type_key(&mut rt, 'v');
    click(&mut rt, &woken, &format!("move-to-{}", fixture::TRAVEL_JAPAN.0));
    assert_eq!(the_notice(&rt).1, "Moved to Japan 2027");
    // The next row is a conversation whose answer waits in Drafts: what is in the Inbox of it goes.
    let open = rt.state.selection.open().unwrap();
    let conversation = rt.state.store.conversation_at(open);
    assert_eq!(conversation.len(), 2);
    assert_eq!(ore_feature_message_list::stood_for(&rt.state, [open]), [open]);
    type_key(&mut rt, '#');
    assert_eq!(the_notice(&rt).1, "Moved to Trash");
    let draft = *conversation.iter().find(|id| **id != open).unwrap();
    let drafts = rt.state.store.messages_in(Scope::Mailbox(fixture::PERSONAL_DRAFTS));
    assert!(drafts.contains(&draft), "the draft stays to be gone on with");
}

#[test]
fn a_notice_is_as_tall_as_all_it_says() {
    let (mut rt, woken, _) = reading_inbox();
    rt.update(|app, _| {
        app.notices
            .say(Notice::Problem("Couldn’t save your changes: disk full. Ore keeps them and tries again.".to_owned()));
        app.notices.say(Notice::Problem(
            "Couldn’t reach mail.example.com. Ore tries again once you’re back online.".to_owned(),
        ));
    });
    settle(&mut rt, &woken);
    rt.settle_all();
    let (id, _) = the_notice(&rt);
    let (notice, _) = rt.presented(&format!("notice-{id}")).unwrap();
    let (said, _) = rt.presented(&format!("notice-{id}-said")).unwrap();
    assert!(said[3] > 2.0 * space::MD, "it takes more than one line: {said:?}");
    let (above, below) = (said[1] - notice[1], notice[1] + notice[3] - said[1] - said[3]);
    assert!(above >= space::SM && below >= space::SM, "{said:?} in {notice:?}");
}

#[test]
fn a_notice_closes_on_its_own_but_not_while_the_pointer_rests_on_it() {
    let (mut rt, woken, _) = reading_inbox();
    // Alerts before events would wake the window too.
    rt.update(|app, _| app.make_choice(Choice::EventAlerts(false)));
    type_key(&mut rt, 'e');
    let (id, _) = the_notice(&rt);
    // Until the message that opens in its place has come in, and the notice is where it stays.
    settle(&mut rt, &woken);
    rt.settle_all();
    rt.frame(1.0 / 60.0);
    // A window at rest draws nothing: it wakes when the notice is due.
    assert_eq!(rt.wake_deadline(), rt.state.notices.next_due());
    assert!(rt.wake_deadline().is_some());
    let (rect, _) = rt.presented(&format!("notice-{id}")).unwrap();
    rt.pointer_move(rect[0] + rect[2] / 2.0, rect[1] + rect[3] / 2.0);
    rt.frame(1.0 / 60.0);
    rt.frame(60.0);
    assert_eq!(told(&rt).len(), 1, "it waits under the pointer");

    rt.pointer_move(1.0, 1.0);
    rt.frame(1.0 / 60.0);
    rt.frame(4.0);
    assert_eq!(told(&rt).len(), 1, "the rest of its time runs from where it stopped");
    rt.frame(5.0);
    assert!(told(&rt).is_empty());
    // Nothing is left to wake for until the day ends, when the list's dates move on: its wake is
    // that far from the window's clock, which is past zero.
    let day_end = ore_feature_message_list::dates_due(&rt.state).expect("the list counts from today");
    let day_end = format::now().duration_until(day_end).as_secs_f64();
    assert!(rt.wake_deadline().is_some_and(|due| due >= day_end), "nothing is left to wake for sooner");
}

#[test]
fn a_notices_undo_takes_back_its_own_change_and_command_z_the_newest() {
    let (mut rt, woken, open) = reading_inbox();
    type_key(&mut rt, 'e');
    let next = rt.state.selection.open().unwrap();
    // Flagging shows where it happens: the archive's notice stays.
    type_key(&mut rt, 's');
    assert!(rt.state.store.message(next).unwrap().is_flagged());
    let (id, said) = the_notice(&rt);
    assert_eq!(said, "Archived");

    click(&mut rt, &woken, &format!("notice-{id}-undo"));
    assert!(filed_in(&rt, open, fixture::PERSONAL_INBOX));
    assert!(rt.state.store.message(next).unwrap().is_flagged(), "the flag set since stays");
    press(&mut rt, Key::Command('z'), command());
    assert!(!rt.state.store.message(next).unwrap().is_flagged());
}

#[test]
fn command_z_closes_the_notice_of_the_change_it_takes_back() {
    let (mut rt, _woken, open) = reading_inbox();
    type_key(&mut rt, 'e');
    assert_eq!(told(&rt).len(), 1);
    press(&mut rt, Key::Command('z'), command());
    assert!(filed_in(&rt, open, fixture::PERSONAL_INBOX));
    assert!(told(&rt).is_empty());
}

/// Settings covers the window: what it did is told over it, and taken back there.
#[test]
fn what_is_done_in_settings_is_told_over_it_and_taken_back_there() {
    let (mut rt, woken, open) = reading_inbox();
    let message = rt.state.store.message(open).unwrap().clone();
    rt.update(move |app, _| {
        let account = app.store.account(message.account).unwrap().clone();
        app.settings.open();
        app.settings.new_filter(&account, &ore_core::filter::Criteria::from(&message.from.email));
    });
    settle(&mut rt, &woken);
    for control in ["star", "existing", "keep"] {
        click(&mut rt, &woken, &format!("settings-filter-{control}"));
    }
    assert!(rt.state.store.message(open).unwrap().is_flagged());
    let (id, said) = the_notice(&rt);
    assert!(said.starts_with("Filter applied to"), "{said}");

    click(&mut rt, &woken, &format!("notice-{id}-undo"));
    assert!(!rt.state.store.message(open).unwrap().is_flagged());
    assert!(rt.state.settings.is_open(), "pressing the notice is no press outside Settings");
    assert!(told(&rt).is_empty());
}
