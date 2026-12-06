use ore_core::new_mail::{Announcement, NewMail, Notice, Summary};
use ore_core::{AccountId, MailStore, MessageId, ThreadId};
use rune_notify::Notification;

use super::{Act, burst, message, name, notice, notifications, senders};

fn mail(id: u64, subject: &str, preview: &str) -> NewMail {
    NewMail {
        message: MessageId(id),
        account: AccountId(1),
        thread: ThreadId(id),
        sender: "Ana Lima".to_owned(),
        subject: subject.to_owned(),
        preview: preview.to_owned(),
    }
}

fn summary(senders: &[&str], sender_count: usize) -> Summary {
    Summary {
        account: AccountId(2),
        count: 12,
        messages: (1..=12).map(MessageId).collect(),
        senders: senders.iter().map(|&sender| sender.to_owned()).collect(),
        sender_count,
    }
}

fn with_acts(notification: Notification) -> Notification {
    notification
        .action("read", "Mark as Read")
        .action("archive", "Archive")
        .action("trash", "Move to Trash")
        .action("reply", "Reply")
}

#[test]
fn each_notice_is_posted_under_a_name_that_says_which_it_is() {
    for posted in [Notice::Message(MessageId(42)), Notice::Summary(AccountId(7))] {
        assert_eq!(notice(&name(posted)), Some(posted));
    }
    assert_eq!(name(Notice::Message(MessageId(42))), "mail.42");
    assert_eq!(name(Notice::Summary(AccountId(7))), "summary.7");
    for stranger in ["", "mail.", "mail.x", "summary.-1", "other.3", "42"] {
        assert_eq!(notice(stranger), None, "{stranger:?}");
    }
}

#[test]
fn a_message_is_told_of_by_its_sender_subject_and_start_offering_what_can_be_done_to_it() {
    let told = message(&mail(42, "  Lunch on Friday? ", "  Shall we try the new place?\n"));
    let expected =
        Notification::new("mail.42", "Ana Lima").body("Lunch on Friday?\nShall we try the new place?").sound(true);
    assert_eq!(told, with_acts(expected));

    let bare = message(&mail(43, " ", ""));
    assert_eq!(bare, with_acts(Notification::new("mail.43", "Ana Lima").body("(No subject)").sound(true)));
}

#[test]
fn each_button_comes_back_as_what_it_does() {
    for (id, act) in [("read", Act::Read), ("archive", Act::Archive), ("trash", Act::Trash), ("reply", Act::Reply)] {
        assert_eq!(Act::of(id), Some(act));
    }
    assert_eq!(Act::of("Reply"), None);
}

#[test]
fn a_burst_is_told_of_as_how_many_came_to_which_account_and_from_whom() {
    let told = burst(&summary(&["Ana", "Ben", "Cat"], 5), "Work");
    let expected = Notification::new("summary.2", "12 New Messages").body("Work\nAna, Ben, Cat and 2 more").sound(true);
    assert_eq!(told, expected);

    let untitled = burst(&summary(&["Ana"], 1), "");
    assert_eq!(untitled, Notification::new("summary.2", "12 New Messages").body("Ana").sound(true));
}

#[test]
fn senders_are_named_as_a_person_would_list_them() {
    assert_eq!(senders(&summary(&[], 0)), "");
    assert_eq!(senders(&summary(&["Ana"], 1)), "Ana");
    assert_eq!(senders(&summary(&["Ana", "Ben"], 2)), "Ana and Ben");
    assert_eq!(senders(&summary(&["Ana", "Ben", "Cat"], 3)), "Ana, Ben and Cat");
    assert_eq!(senders(&summary(&["Ana", "Ben", "Cat"], 4)), "Ana, Ben, Cat and 1 more");
}

#[test]
fn an_announcement_makes_a_notification_for_each_message_or_one_for_the_burst() {
    let store = MailStore::new();
    let each = Announcement::Each(vec![mail(1, "One", ""), mail(2, "Two", "")]);
    assert_eq!(notifications(&store, &each), [message(&mail(1, "One", "")), message(&mail(2, "Two", ""))]);

    let made = notifications(&store, &Announcement::Summary(summary(&["Ana"], 1)));
    assert_eq!(made, [burst(&summary(&["Ana"], 1), "")], "no such account: no title");
}
