use jiff::tz::TimeZone;

use super::*;
use crate::{AccountId, Mailbox, MailboxId, MailboxRole, NewMessage, Provider, SenderAlias};

const ME: AccountId = AccountId(1);
const INBOX: MailboxId = MailboxId(1);
const SENT: MailboxId = MailboxId(2);
const JUNK: MailboxId = MailboxId(3);

/// One account, "me@home.example", that also sends as its own "me@alias.example" and from a
/// shared "help@home.example" that isn't the person's.
fn store() -> MailStore {
    let mut account = Account::new(ME, Provider::Imap(crate::fixture::servers()), "me@home.example", "Me");
    account.aliases = vec![
        SenderAlias::new("me@alias.example"),
        SenderAlias { is_own: false, ..SenderAlias::new("help@home.example") },
    ];
    let mailboxes = vec![
        Mailbox::new(INBOX, ME, MailboxRole::Inbox, "INBOX"),
        Mailbox::new(SENT, ME, MailboxRole::Sent, "Sent"),
        Mailbox::new(JUNK, ME, MailboxRole::Junk, "Junk"),
    ];
    let mut store = MailStore::new();
    store.add_account(account, mailboxes).unwrap();
    store
}

fn ploy() -> Address {
    Address::new("Ploy Srisuk", "ploy@example.com")
}

/// A message to the person from Ploy, Fri 4 Dec 2026 at 17:00 UTC.
fn received() -> NewMessage {
    NewMessage {
        account: ME,
        mailboxes: vec![INBOX],
        from: ploy().into(),
        to: [Address::new("Me", "me@home.example")].into(),
        subject: "Lunch on Friday".to_owned(),
        received: Timestamp::from_second(1_796_403_600).unwrap(),
        message_id: Some("m3@example.com".into()),
        in_reply_to: Some("m2@example.com".into()),
        references: ["m1@example.com".into(), "m2@example.com".into()].into(),
        ..NewMessage::default()
    }
}

fn answered(store: &mut MailStore, new: NewMessage, text: &str, how: Answer) -> Prefill {
    let id = store.ingest(new).unwrap();
    answer(store, store.message(id).unwrap(), text, None, how, &TimeZone::UTC).unwrap()
}

fn emails(addresses: &[Address]) -> Vec<&str> {
    addresses.iter().map(|a| a.email.as_str()).collect()
}

#[test]
fn a_reply_goes_back_to_the_sender_quoting_them() {
    let reply = answered(&mut store(), received(), "See you there.\n\nPloy", Answer::Reply);
    assert_eq!(reply.to, [ploy()]);
    assert!(reply.cc.is_empty());
    assert_eq!(reply.subject, "Re: Lunch on Friday");
    assert_eq!(quoted(&reply), "On Fri 4 Dec 2026 at 17:00, Ploy Srisuk wrote:\n> See you there.\n>\n> Ploy");
    assert_eq!(reply.account, Some(ME));
    assert_eq!(reply.from.as_deref(), Some("me@home.example"));
    assert_eq!(reply.in_reply_to.as_deref(), Some("m3@example.com"));
    assert_eq!(reply.references, ["m1@example.com", "m2@example.com", "m3@example.com"]);
    assert_eq!(reply.body, "");
}

#[test]
fn a_reply_goes_where_the_message_asks_replies_to_go() {
    let list = Address::new("Lunch Club", "club@lists.example");
    let new = NewMessage { reply_to: [list.clone(), Address::email("CLUB@lists.example")].into(), ..received() };
    assert_eq!(answered(&mut store(), new, "", Answer::Reply).to, [list]);
}

#[test]
fn a_message_asking_for_replies_at_an_address_of_the_persons_is_answered_to_its_sender() {
    let mine = |reply_to: Vec<Address>| NewMessage { reply_to: reply_to.into(), ..received() };
    let to_me = answered(&mut store(), mine(vec![Address::email("Me@Home.example")]), "", Answer::Reply);
    assert_eq!(to_me.to, [ploy()], "a reply to oneself reaches no one");
    let team = Address::email("team@example.com");
    let to_both =
        answered(&mut store(), mine(vec![Address::email("me@alias.example"), team.clone()]), "", Answer::Reply);
    assert_eq!(to_both.to, [team], "the others it asks for are whom it goes to");
}

#[test]
fn replying_to_all_goes_where_the_message_asks_and_copies_whom_it_went_to_as_gmail_does() {
    let new = NewMessage {
        reply_to: [Address::email("club@lists.example")].into(),
        to: [Address::email("Club@lists.example"), Address::email("me@home.example")].into(),
        cc: [Address::email("anan@example.com")].into(),
        ..received()
    };
    let reply = answered(&mut store(), new, "", Answer::ReplyAll);
    assert_eq!((emails(&reply.to), emails(&reply.cc)), (vec!["club@lists.example"], vec!["anan@example.com"]));
}

#[test]
fn every_answer_goes_from_the_address_the_message_came_to() {
    let new = NewMessage {
        to: [Address::email("friends@example.com")].into(),
        cc: [Address::email("Me@Alias.example")].into(),
        ..received()
    };
    let elsewhere = NewMessage { to: [Address::email("friends@example.com")].into(), ..received() };
    let mine = NewMessage {
        mailboxes: vec![SENT],
        from: Address::new("Me", "me@alias.example").into(),
        to: [ploy()].into(),
        ..received()
    };
    for answer in [Answer::Reply, Answer::ReplyAll, Answer::Forward] {
        let from = |message: &NewMessage| answered(&mut store(), message.clone(), "", answer).from;
        assert_eq!(from(&new).as_deref(), Some("me@alias.example"), "{answer:?}");
        assert_eq!(from(&elsewhere).as_deref(), Some("me@home.example"), "{answer:?}: the account's own, for none");
        assert_eq!(from(&mine).as_deref(), Some("me@alias.example"), "{answer:?}: or the one it went from");
    }
}

#[test]
fn replying_to_all_copies_everyone_else_once_and_never_the_person() {
    let new = NewMessage {
        to: vec![
            Address::new("Me", "me@home.example"),
            Address::email("anan@example.com"),
            Address::email("PLOY@example.com"),
        ]
        .into(),
        cc: vec![
            Address::email("me@alias.example"),
            Address::email("help@home.example"),
            Address::email("Anan@example.com"),
            Address::email(" "),
            Address::email("nok@example.com"),
        ]
        .into(),
        ..received()
    };
    let reply = answered(&mut store(), new, "", Answer::ReplyAll);
    assert_eq!(reply.to, [ploy()]);
    assert_eq!(emails(&reply.cc), ["anan@example.com", "help@home.example", "nok@example.com"]);
    assert_eq!(reply.from.as_deref(), Some("me@home.example"));
}

#[test]
fn replying_to_all_leaves_out_the_person_at_an_address_with_a_tag() {
    let mut store = MailStore::new();
    let account = Account::new(ME, Provider::Gmail, "me@gmail.com", "Me");
    store.add_account(account, vec![Mailbox::new(INBOX, ME, MailboxRole::Inbox, "INBOX")]).unwrap();
    let new = NewMessage {
        to: [Address::email("me+trips@gmail.com"), Address::email("anan@example.com")].into(),
        ..received()
    };
    let reply = answered(&mut store, new, "", Answer::ReplyAll);
    assert_eq!((emails(&reply.to), emails(&reply.cc)), (vec!["ploy@example.com"], vec!["anan@example.com"]));
}

#[test]
fn a_reply_to_the_persons_own_message_goes_to_whoever_it_went_to() {
    let mine = NewMessage {
        mailboxes: vec![SENT],
        from: Address::new("Me", "me@alias.example").into(),
        to: [Address::email("me@home.example"), ploy()].into(),
        cc: [Address::email("anan@example.com")].into(),
        ..received()
    };
    let reply = answered(&mut store(), mine.clone(), "", Answer::Reply);
    assert_eq!(reply.to, [ploy()]);
    assert_eq!(reply.from.as_deref(), Some("me@alias.example"), "from the address it went from");
    let all = answered(&mut store(), mine, "", Answer::ReplyAll);
    assert_eq!(emails(&all.cc), ["anan@example.com"]);

    let phone = NewMessage { from: Address::email("me+phone@gmail.com").into(), to: [ploy()].into(), ..received() };
    let mut gmail = MailStore::new();
    let account = Account::new(ME, Provider::Gmail, "me@gmail.com", "Me");
    gmail.add_account(account, vec![Mailbox::new(INBOX, ME, MailboxRole::Inbox, "INBOX")]).unwrap();
    let reply = answered(&mut gmail, phone, "", Answer::Reply);
    assert_eq!(reply.to, [ploy()]);
    assert_eq!(reply.from.as_deref(), Some("me@gmail.com"), "or the one it sends from, where mail to that comes");

    let note = NewMessage {
        from: Address::email("me@home.example").into(),
        to: [Address::email("me@home.example")].into(),
        ..received()
    };
    assert_eq!(emails(&answered(&mut store(), note, "", Answer::Reply).to), ["me@home.example"], "a note to themself");
}

/// [`store`], its own alias asking for replies at an address of its own, as Gmail's "Send mail as"
/// sets one.
fn store_answered_at(reply_to: &str) -> MailStore {
    let mut store = store();
    let mut aliases = store.account(ME).unwrap().aliases.clone();
    aliases[0].reply_to = reply_to.to_owned();
    store.edit_account(ME, crate::AccountEdit::Aliases(aliases)).unwrap();
    store
}

#[test]
fn a_reply_to_mail_the_person_sent_goes_on_to_whom_it_went_wherever_it_asked_for_replies() {
    let sent = |reply_to: &str| NewMessage {
        mailboxes: vec![SENT],
        from: Address::new("Me", "me@alias.example").into(),
        to: [ploy()].into(),
        reply_to: [Address::email(reply_to)].into(),
        ..received()
    };
    let to_alias = answered(&mut store_answered_at("desk@home.example"), sent("Desk@home.example"), "", Answer::Reply);
    assert_eq!(to_alias.to, [ploy()], "the alias's own Reply-To is where others answer the person");
    let to_self = answered(&mut store(), sent("me@home.example"), "", Answer::Reply);
    assert_eq!(to_self.to, [ploy()], "and so is an address of theirs");
}

#[test]
fn a_reply_to_mail_the_person_sent_from_an_address_they_share_goes_on_to_whom_it_went() {
    let shared = |mailbox: MailboxId| NewMessage {
        mailboxes: vec![mailbox],
        from: Address::new("Help", "help@home.example").into(),
        to: [ploy()].into(),
        cc: [Address::email("me@home.example")].into(),
        ..received()
    };
    let sent = answered(&mut store(), shared(SENT), "", Answer::Reply);
    assert_eq!(sent.to, [ploy()]);
    assert_eq!(sent.from.as_deref(), Some("help@home.example"), "from the address it went from");
    let colleagues = answered(&mut store(), shared(INBOX), "", Answer::Reply);
    assert_eq!(emails(&colleagues.to), ["help@home.example"], "someone else sent this one");
}

#[test]
fn a_reply_to_mail_the_person_sent_to_copies_alone_goes_to_those() {
    let copied = |to: Vec<Address>| NewMessage {
        mailboxes: vec![SENT],
        from: Address::email("me@home.example").into(),
        to: to.into(),
        cc: [ploy(), Address::email("anan@example.com")].into(),
        ..received()
    };
    for to in [Vec::new(), vec![Address::email("me@home.example")]] {
        let reply = answered(&mut store(), copied(to), "", Answer::ReplyAll);
        assert_eq!(emails(&reply.to), ["ploy@example.com", "anan@example.com"]);
        assert!(reply.cc.is_empty(), "each once: {:?}", reply.cc);
    }
}

#[test]
fn a_message_asking_for_replies_elsewhere_is_not_the_persons_own() {
    let shared = NewMessage {
        from: Address::email("me@home.example").into(),
        reply_to: [Address::email("team@example.com")].into(),
        ..received()
    };
    assert_eq!(emails(&answered(&mut store(), shared, "", Answer::Reply).to), ["team@example.com"]);
}

#[test]
fn an_answer_to_junk_continues_no_conversation_it_claims() {
    for answer in [Answer::Reply, Answer::Forward] {
        let junk = NewMessage { mailboxes: vec![JUNK], ..received() };
        assert_eq!(answered(&mut store(), junk, "", answer).references, ["m3@example.com"]);
    }
}

#[test]
fn references_fall_back_to_in_reply_to_and_hold_each_id_once() {
    let mut store = store();
    let id = store.ingest(NewMessage { references: [].into(), ..received() }).unwrap();
    let message = store.message(id).unwrap().clone();
    assert_eq!(references(&message, false), ["m2@example.com", "m3@example.com"]);
    let looped = Message { references: ["m1".into(), "m3@example.com".into(), "m1".into()].into(), ..message.clone() };
    assert_eq!(references(&looped, false), ["m1", "m3@example.com"]);
    let unnamed = Message { message_id: None, ..message };
    assert_eq!(references(&unnamed, false), ["m2@example.com"]);
}

#[test]
fn quotes_nest_and_leave_no_line_ending_in_a_space() {
    let text = "\r\n\r\nThanks!  \r\n\r\n> Are we on?\r\n>> Friday?\r\nPloy\r\n\r\n\r\n";
    assert_eq!(quote(text, "On…"), "On…\n> Thanks!\n>\n>> Are we on?\n>>> Friday?\n> Ploy");
    assert_eq!(quote(" \n\n ", "On…"), "On…", "nothing to quote");
}

#[test]
fn an_attribution_names_the_sender_by_name_else_address() {
    let unnamed = NewMessage { from: Address::email("ploy@example.com").into(), ..received() };
    let reply = answered(&mut store(), unnamed, "Hi", Answer::Reply);
    assert!(quoted(&reply).starts_with("On Fri 4 Dec 2026 at 17:00, ploy@example.com wrote:\n"), "{}", quoted(&reply));
    let nobody = NewMessage { from: Address::default().into(), ..received() };
    let reply = answered(&mut store(), nobody, "Hi", Answer::Reply);
    assert!(quoted(&reply).contains(", (No Sender) wrote:"), "{}", quoted(&reply));
    assert!(reply.to.is_empty(), "no one to reply to");
}

#[test]
fn a_forward_carries_the_message_under_who_it_was_from_and_to() {
    let new = NewMessage {
        to: [Address::new("Me", "me@alias.example"), Address::new("Doe, Jane", "jane@example.com")].into(),
        cc: [Address::email("anan@example.com")].into(),
        subject: String::new(),
        ..received()
    };
    let mut store = store();
    let id = store.ingest(new).unwrap();
    let forward =
        answer(&store, store.message(id).unwrap(), "Friday works.\r\n\r\n", None, Answer::Forward, &TimeZone::UTC);
    let forward = forward.unwrap();
    assert_eq!(
        quoted(&forward),
        "---------- Forwarded message ----------\n\
         From: Ploy Srisuk <ploy@example.com>\n\
         Date: Fri 4 Dec 2026 at 17:00\n\
         Subject: (No subject)\n\
         To: Me <me@alias.example>, \"Doe, Jane\" <jane@example.com>\n\
         Cc: anan@example.com\n\
         \n\
         Friday works."
    );
    assert_eq!(forward.subject, "Fwd:");
    assert!(forward.to.is_empty() && forward.cc.is_empty());
    assert_eq!(forward.in_reply_to, None, "it answers no one");
    let conversation = ["m1@example.com", "m2@example.com", "m3@example.com"];
    assert_eq!(forward.references, conversation, "it stays in the conversation, as a reply does");
}

#[test]
fn a_forward_without_text_or_copies_is_its_header_block() {
    let forward = answered(&mut store(), received(), "  \n", Answer::Forward);
    assert!(quoted(&forward).ends_with("\nTo: Me <me@home.example>"), "{}", quoted(&forward));
}

#[test]
fn dates_read_in_the_persons_zone() {
    let mut store = store();
    let id = store.ingest(received()).unwrap();
    let bangkok = TimeZone::get("Asia/Bangkok").unwrap();
    let reply = answer(&store, store.message(id).unwrap(), "", None, Answer::Reply, &bangkok).unwrap();
    assert_eq!(quoted(&reply), "On Sat 5 Dec 2026 at 00:00, Ploy Srisuk wrote:");
}

/// What `prefill` encloses, as plain text.
fn quoted(prefill: &Prefill) -> String {
    prefill.enclosure.as_ref().map(Enclosure::text).unwrap_or_default()
}

#[test]
fn a_reply_names_the_message_it_answers_as_its_sender_wrote_it() {
    let new = NewMessage {
        message_id: Some("<CAF+Xy9Z@mail.gmail.com>".into()),
        references: ["caf+xy9z@mail.gmail.com".into(), "Root@Example.com".into()].into(),
        ..received()
    };
    let reply = answered(&mut store(), new, "", Answer::Reply);
    assert_eq!(reply.in_reply_to.as_deref(), Some("CAF+Xy9Z@mail.gmail.com"), "ids are compared case and all");
    assert_eq!(reply.references, ["Root@Example.com", "CAF+Xy9Z@mail.gmail.com"], "each once, the one answered last");
}
