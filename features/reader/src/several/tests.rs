use ore_core::selection::{self, Event};
use ore_core::{Action, Discarded, Document, MailIntent, MessageId, Scope, fixture};
use ore_ui::{Contrast, PaneStyle};
use rune::Runtime;

use super::*;
use crate::tests::{Host, fill, logo, reading, settle, texts};

/// The first `n` messages `scope` lists, chosen together.
fn choosing(scope: Scope, n: usize) -> (Runtime<Host>, Vec<MessageId>) {
    let store = fixture::demo();
    let rows = store.messages_in(scope).into_owned();
    assert!(rows.len() >= n, "the demo lists {n} there");
    let mut rt = reading(store, scope, rows[0], Document::default());
    rt.update(|host, _| {
        // The reader leaves the conversation it showed, as the app has it do.
        let effect = selection::step(&mut host.selection, Event::ExtendTo(rows[n - 1]), &rows.clone().into());
        assert_eq!(effect, selection::Effect::Left);
        host.reader.leave();
    });
    settle(&mut rt);
    (rt, rows[..n].to_vec())
}

fn run_now(rt: &mut Runtime<Host>, command: Command) -> bool {
    let mut ran = false;
    rt.update(|host, tx| ran = triage::run(host, command, tx));
    settle(rt);
    ran
}

fn apply(rt: &mut Runtime<Host>, action: Action, messages: &[MessageId]) {
    rt.update(|host, _| {
        host.store.apply(&MailIntent::new(action, messages.iter().copied()), fixture::DAY0).unwrap();
    });
    settle(rt);
}

fn label(rt: &Runtime<Host>, key: &str) -> Option<String> {
    rt.elements().into_iter().find(|element| element.key.as_deref() == Some(key)).and_then(|element| element.label)
}

fn every<'a>(rt: &'a Runtime<Host>, messages: &'a [MessageId]) -> impl Iterator<Item = &'a ore_core::Message> {
    messages.iter().map(|id| rt.state.store.message(*id).unwrap())
}

#[test]
fn several_show_as_a_stack_of_the_newest_with_how_many_there_are() {
    let (rt, chosen) = choosing(Scope::Mailbox(fixture::PERSONAL_INBOX), 3);
    let shown = texts(&rt);
    assert!(shown.iter().any(|text| text == "3 messages selected"), "{shown:?}");
    assert!(rt.find("reader-several-stack").is_some());
    let newest = rt.state.store.message(chosen[0]).unwrap();
    assert!(shown.iter().any(|text| text == newest.display_subject()), "the top card is the newest");
    assert!(rt.find("reader-subject").is_none(), "no one conversation shows");
    for key in ["archive", "trash", "read", "flag"] {
        assert!(rt.find(&format!("reader-several-{key}")).is_some(), "{key}");
    }
    assert!(rt.find("reader-several-junk").is_none(), "the toolbar has the rest");
}

#[test]
fn the_toolbar_and_the_page_act_on_every_chosen_message() {
    let (mut rt, chosen) = choosing(Scope::Mailbox(fixture::PERSONAL_INBOX), 2);
    rt.click("reader-several-flag");
    settle(&mut rt);
    assert!(every(&rt, &chosen).all(|m| m.is_flagged()));

    rt.click("reader-archive");
    settle(&mut rt);
    assert!(every(&rt, &chosen).all(|m| m.mailboxes == [fixture::PERSONAL_ARCHIVE]));
}

#[test]
fn any_unread_marks_them_read_and_any_unflagged_flags_them() {
    let (mut rt, chosen) = choosing(Scope::Mailbox(fixture::PERSONAL_INBOX), 2);
    apply(&mut rt, Action::MarkRead(true), &chosen);
    apply(&mut rt, Action::MarkRead(false), &chosen[..1]);
    apply(&mut rt, Action::Flag(true), &chosen[..1]);
    assert_eq!(label(&rt, "reader-several-read").as_deref(), Some("Mark as Read"));

    assert!(run_now(&mut rt, Command::ToggleFlag));
    assert!(every(&rt, &chosen).all(|m| m.is_flagged()), "one was unflagged: both are flagged");
    assert!(run_now(&mut rt, Command::ToggleFlag));
    assert!(every(&rt, &chosen).all(|m| !m.is_flagged()), "all were: none is");

    rt.click("reader-several-read");
    settle(&mut rt);
    assert!(every(&rt, &chosen).all(|m| m.is_read()));
    assert_eq!(label(&rt, "reader-several-read").as_deref(), Some("Mark as Unread"));
}

#[test]
fn several_in_trash_are_deleted_forever_together_once_confirmed() {
    let (mut rt, chosen) = choosing(Scope::Mailbox(fixture::PERSONAL_INBOX), 2);
    apply(&mut rt, Action::Trash, &chosen);
    assert!(rt.find("reader-several-delete").is_some(), "in Trash, the way out for good");

    assert!(run_now(&mut rt, Command::Trash));
    assert!(texts(&rt).iter().any(|text| text == "Delete 2 messages forever?"));
    rt.click("reader-delete-confirm");
    settle(&mut rt);
    assert!(chosen.iter().all(|id| rt.state.store.message(*id).is_none()));
    assert!(!rt.state.reader.is_asking());
}

#[test]
fn kept_mail_and_mail_thrown_away_together_are_offered_the_way_in() {
    let (mut rt, chosen) = choosing(Scope::Mailbox(fixture::PERSONAL_INBOX), 2);
    apply(&mut rt, Action::MarkJunk, &chosen[..1]);
    let store = &rt.state.store;
    assert_eq!(store.discarded(store.message(chosen[0]).unwrap()), Some(Discarded::Junk));
    assert!(rt.find("reader-archive").is_some());
    assert!(!run_now(&mut rt, Command::DeleteForever), "kept mail isn't deleted for good");

    assert!(run_now(&mut rt, Command::Junk));
    assert!(every(&rt, &chosen).all(|m| m.mailboxes == [fixture::PERSONAL_JUNK]), "not all in Junk: into it");
    assert!(run_now(&mut rt, Command::Junk));
    assert!(every(&rt, &chosen).all(|m| m.mailboxes == [fixture::PERSONAL_INBOX]), "all in Junk: out of it");
}

#[test]
fn several_move_together_within_one_account_only() {
    let (mut rt, chosen) = choosing(Scope::Mailbox(fixture::PERSONAL_INBOX), 2);
    rt.click("reader-move");
    settle(&mut rt);
    rt.click(&format!("move-to-{}", fixture::RECEIPTS.0));
    settle(&mut rt);
    assert!(every(&rt, &chosen).all(|m| m.mailboxes == [fixture::RECEIPTS]));

    let (mut rt, _) = choosing(Scope::AllInboxes, rt.state.store.messages_in(Scope::AllInboxes).len());
    assert!(rt.find("reader-move").is_none(), "each account moves mail among its own mailboxes");
    assert!(!run_now(&mut rt, Command::MoveTo));
}

#[test]
fn the_top_card_shows_the_newest_senders_logo_where_the_host_has_one() {
    let (mut rt, chosen) = choosing(Scope::AllInboxes, 3);
    let newest = rt.state.store.message(chosen[0]).unwrap().from.email.clone();
    assert_eq!(crate::faces(&rt.state), [newest.as_str()], "the cards beneath show no face");
    let initials = fill(&rt, "reader-several-face");

    rt.update(|host, _| {
        host.logos.insert(newest, logo());
    });
    settle(&mut rt);
    assert_ne!(initials, rt.state.theme.scheme(false, Contrast::Standard, PaneStyle::Separate).logo_ground);
    assert_eq!(
        fill(&rt, "reader-several-face"),
        rt.state.theme.scheme(false, Contrast::Standard, PaneStyle::Separate).logo_ground
    );
}
