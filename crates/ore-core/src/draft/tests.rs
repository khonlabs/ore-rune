use std::sync::Arc;

use super::*;
use crate::{Address, Provider, SenderAlias};

const HOME: AccountId = AccountId(1);
const WORK: AccountId = AccountId(2);

fn home() -> Account {
    let mut account = Account::new(HOME, Provider::Imap(crate::fixture::servers()), "me@home.example", "Me");
    account.aliases = vec![SenderAlias::new("me@alias.example")];
    account.signature = "Anan\nBangkok".to_owned();
    account
}

fn work() -> Account {
    let mut account = Account::new(WORK, Provider::Gmail, "anan@work.example", "Anan T.");
    account.signature = "Anan Thongdee\r\nKhon Labs\n".to_owned();
    account
}

fn unsigned() -> Account {
    Account::new(AccountId(3), Provider::Imap(crate::fixture::servers()), "anan@plain.example", "Anan")
}

fn id() -> DraftId {
    DraftId::new("D-1")
}

fn reply() -> Prefill {
    Prefill {
        to: vec![Address::new("Ploy Srisuk", "ploy@example.com")],
        subject: "Re: Lunch".to_owned(),
        enclosure: Some(crate::fixture::quote("On Fri 4 Dec 2026 at 17:00, Ploy Srisuk wrote:", "Friday?")),
        from: Some("me@alias.example".to_owned()),
        in_reply_to: Some("m3@example.com".to_owned()),
        references: vec!["m1@example.com".to_owned(), "m3@example.com".to_owned()],
        ..Prefill::default()
    }
}

/// Types `typed` where the caret starts, as the person would.
fn type_text(draft: &mut Draft, typed: &str) {
    let at = draft.own_text_end();
    draft.text.insert_str(at, typed);
}

#[test]
fn a_new_message_ends_with_the_signature_and_starts_the_caret_above_it() {
    let prefill = Prefill {
        to: vec![Address::new("Doe, Jane", "jane@example.com"), Address::email("nok@example.com")],
        subject: " Plans\r\nBcc: spy@evil.com ".to_owned(),
        body: "Hello,\r\n".to_owned(),
        ..Prefill::default()
    };
    let draft = Draft::start(id(), &prefill, &home());
    assert_eq!(draft.to, r#""Doe, Jane" <jane@example.com>, nok@example.com"#);
    assert_eq!((draft.cc.as_str(), draft.bcc.as_str()), ("", ""));
    assert_eq!(draft.subject, "Plans  Bcc: spy@evil.com", "a subject is one line");
    assert_eq!(draft.text, "Hello,\n\n\n-- \nAnan\nBangkok");
    assert_eq!(draft.own_text_end(), "Hello,\n".len());
    assert_eq!((draft.account, draft.from.as_str()), (HOME, "me@home.example"));
    assert!(draft.files.is_empty() && draft.in_reply_to.is_none() && draft.references.is_empty());
}

#[test]
fn an_answer_puts_the_signature_above_the_quote_without_its_separator() {
    let draft = Draft::start(id(), &reply(), &home());
    assert_eq!(draft.text, "\n\nAnan\nBangkok", "what it quotes is enclosed apart");
    assert_eq!(draft.plain(), "\n\nAnan\nBangkok\n\nOn Fri 4 Dec 2026 at 17:00, Ploy Srisuk wrote:\n> Friday?");
    assert_eq!(draft.own_text_end(), 0, "the caret starts at the top");
    assert_eq!(draft.to, "Ploy Srisuk <ploy@example.com>");
    assert_eq!(draft.from, "me@alias.example", "from the address it came to");
    assert_eq!(draft.in_reply_to.as_deref(), Some("m3@example.com"));
    assert_eq!(draft.references, ["m1@example.com", "m3@example.com"]);

    let plain = Draft::start(id(), &reply(), &unsigned());
    assert_eq!(plain.text, "");
    assert_eq!(
        plain.plain(),
        "On Fri 4 Dec 2026 at 17:00, Ploy Srisuk wrote:\n> Friday?",
        "nothing written, the quote alone"
    );
    assert_eq!(plain.from, "anan@plain.example", "an account that can't send from it sends from its own");
}

#[test]
fn a_separator_written_into_the_signature_is_not_doubled() {
    let mut account = home();
    account.signature = "--\nAnan".to_owned();
    assert_eq!(Draft::start(id(), &Prefill::default(), &account).text, "\n\n-- \nAnan");
    account.signature = "-- \n\nAnan".to_owned();
    assert_eq!(Draft::start(id(), &reply(), &account).text.lines().nth(2), Some("Anan"));
    account.signature = "--Anan".to_owned();
    assert_eq!(Draft::start(id(), &Prefill::default(), &account).text, "\n\n-- \n--Anan", "not a separator");
    account.signature = " \n ".to_owned();
    assert_eq!(Draft::start(id(), &Prefill::default(), &account).text, "", "a blank signature is none");
}

#[test]
fn a_signature_alone_is_nothing_to_keep() {
    let mut draft = Draft::start(id(), &Prefill::default(), &home());
    assert!(!draft.has_content());
    type_text(&mut draft, "  \n ");
    assert!(!draft.has_content(), "nor is space");
    type_text(&mut draft, "Hi");
    assert!(draft.has_content());

    for fill in [
        |d: &mut Draft| d.to = "bob".to_owned(),
        |d: &mut Draft| d.bcc = "x@y.com".to_owned(),
        |d: &mut Draft| d.subject = "Plans".to_owned(),
        |d: &mut Draft| d.text = "Anan\nBangkok".to_owned(),
        |d: &mut Draft| {
            d.files.push(OutgoingAttachment {
                name: "a.txt".into(),
                mime_type: "text/plain".into(),
                data: Arc::from([]),
            })
        },
    ] {
        let mut draft = Draft::start(id(), &Prefill::default(), &home());
        fill(&mut draft);
        assert!(draft.has_content(), "{draft:?}");
    }
    let block = "---------- Forwarded message ----------";
    let forward = Prefill { enclosure: Some(crate::fixture::forward(block, "")), ..Prefill::default() };
    assert!(Draft::start(id(), &forward, &home()).has_content(), "a forwarded message is");
}

#[test]
fn an_answer_says_nothing_until_the_person_writes_in_it() {
    let block = "---------- Forwarded message ----------";
    let filled = Prefill {
        to: vec![Address::email("ploy@ore.example")],
        subject: "Re: Plans".to_owned(),
        enclosure: Some(crate::fixture::forward(block, "")),
        ..Prefill::default()
    };
    let mut draft = Draft::start(id(), &filled, &home());
    assert!(draft.has_content(), "it is kept");
    assert!(!draft.says_anything(), "who it goes to, what it encloses and the signature are Ore's");
    type_text(&mut draft, " \n");
    assert!(!draft.says_anything(), "nor is space");
    type_text(&mut draft, "Sounds good");
    assert!(draft.says_anything());

    let mut with_file = Draft::start(id(), &filled, &home());
    with_file.files.push(OutgoingAttachment {
        name: "a.txt".into(),
        mime_type: "text/plain".into(),
        data: Arc::from([]),
    });
    assert!(!with_file.says_anything(), "a file may be the one a forward carries");

    // The person set a picture, then took it out: its bytes stay at hand for ⌘Z to bring it back.
    let mut with_picture = Draft::start(id(), &filled, &home());
    with_picture.pictures.push(crate::InlineImage {
        content_id: "ore_1_d".into(),
        mime_type: "image/png".into(),
        data: Arc::from([]),
    });
    assert!(!with_picture.says_anything(), "a picture shows only where the text has it");
    type_text(&mut with_picture, "[image: sketch.png]");
    assert!(with_picture.says_anything(), "and says something there");
    assert!(with_file.has_content());
}

#[test]
fn an_answer_switched_to_another_way_keeps_what_the_person_wrote() {
    let reply = Prefill {
        to: vec![Address::email("ploy@ore.example")],
        subject: "Re: Plans".to_owned(),
        in_reply_to: Some("plans@ore.example".to_owned()),
        references: vec!["plans@ore.example".to_owned()],
        enclosure: Some(crate::fixture::quote("On Friday, Ploy wrote:", "Lunch?")),
        from: Some("me@alias.example".to_owned()),
        ..Prefill::default()
    };
    let mut draft = Draft::start(id(), &reply, &home());
    type_text(&mut draft, "Sounds good");
    draft.bcc = "nok@ore.example".to_owned();
    let text = draft.text.clone();
    assert_eq!(draft.from, "me@alias.example", "it came to that one");

    let forward = Prefill {
        subject: "Fwd: Plans".to_owned(),
        account: Some(draft.account),
        from: Some("me@home.example".to_owned()),
        enclosure: Some(crate::fixture::forward("---------- Forwarded message ----------", "Lunch?")),
        ..Prefill::default()
    };
    draft.answer_as(&forward);
    assert_eq!((draft.to.as_str(), draft.cc.as_str()), ("", ""), "a forward goes to whom the person picks");
    assert_eq!(draft.subject, "Fwd: Plans");
    assert_eq!((draft.in_reply_to.as_deref(), draft.references.len()), (None, 0), "nor continues the conversation");
    assert_eq!(draft.enclosure, forward.enclosure);
    assert_eq!(draft.from, "me@home.example");
    assert_eq!((draft.text.as_str(), draft.bcc.as_str()), (text.as_str(), "nok@ore.example"));

    // Moved to another account, it goes from there still.
    draft.send_from(&work(), "anan@work.example");
    draft.answer_as(&forward);
    assert_eq!(draft.from, "anan@work.example");
}

#[test]
fn moving_to_another_account_brings_its_signature_along() {
    let mut draft = Draft::start(id(), &Prefill::default(), &home());
    type_text(&mut draft, "Hi");
    draft.send_from(&work(), "anan@work.example");
    assert_eq!(draft.text, "Hi\n\n-- \nAnan Thongdee\nKhon Labs");
    assert_eq!((draft.account, draft.from.as_str()), (WORK, "anan@work.example"));
    draft.send_from(&unsigned(), "anan@plain.example");
    assert_eq!(draft.text, "Hi", "an account without one takes it away");
    draft.send_from(&home(), "me@alias.example");
    assert_eq!(draft.text, "Hi\n\n-- \nAnan\nBangkok", "and one with one puts it back");
    assert_eq!(draft.from, "me@alias.example");

    let mut answer = Draft::start(id(), &reply(), &home());
    type_text(&mut answer, "Friday works.");
    answer.send_from(&work(), "anan@work.example");
    assert_eq!(answer.text, "Friday works.\n\nAnan Thongdee\nKhon Labs", "above the quote, without its separator");
    assert_eq!(answer.own_text_end(), "Friday works.".len());
}

#[test]
fn a_signature_the_person_changed_stays_as_they_left_it() {
    let mut draft = Draft::start(id(), &Prefill::default(), &home());
    draft.text.push_str(" (on leave)");
    draft.send_from(&work(), "anan@work.example");
    assert_eq!(draft.text, "\n\n-- \nAnan\nBangkok (on leave)");
    assert_eq!(draft.own_text_end(), draft.text.len(), "all of it is theirs now");
    assert!(draft.has_content());

    let mut answer = Draft::start(id(), &reply(), &home());
    answer.text.push_str("\n> and Saturday?");
    answer.send_from(&work(), "anan@work.example");
    assert!(answer.text.contains("Anan\nBangkok"), "a changed quote leaves the signature be too");
}

#[test]
fn an_address_the_account_does_not_send_from_goes_from_its_own() {
    let mut draft = Draft::start(id(), &Prefill::default(), &home());
    draft.send_from(&home(), " me@alias.example ");
    assert_eq!(draft.from, "me@alias.example");
    draft.send_from(&home(), "someone@else.example");
    assert_eq!(draft.from, "me@home.example");
    assert_eq!(draft.text, "\n\n-- \nAnan\nBangkok", "the same account keeps its signature");
}

#[test]
fn what_it_says_previews_as_the_persons_own_text() {
    let mut draft = Draft::start(id(), &reply(), &home());
    assert_eq!(draft.preview(), "", "neither the signature nor the quote");
    type_text(&mut draft, "Friday\n\n  works.\n");
    assert_eq!(draft.preview(), "Friday works.");
    draft.text = "ก".repeat(300);
    assert_eq!(draft.preview().chars().count(), 200);
}

#[test]
fn it_goes_out_from_the_address_chosen_under_that_addresss_name() {
    let mut account = home();
    account.aliases[0].name = "Anan (Alias)".to_owned();
    account.aliases[0].reply_to = "replies@alias.example".to_owned();
    let mut draft = Draft::start(id(), &reply(), &account);
    draft.cc = r#""Doe, Jane" <jane@example.com>"#.to_owned();
    draft.files.push(OutgoingAttachment { name: "a.txt".into(), mime_type: "text/plain".into(), data: Arc::from([]) });
    let message = draft.outgoing(&account).unwrap();
    assert_eq!(message.draft, Some(id()));
    assert_eq!(message.from, Address::new("Anan (Alias)", "me@alias.example"));
    assert_eq!(message.reply_to, [Address::email("replies@alias.example")]);
    assert_eq!(message.to, [Address::new("Ploy Srisuk", "ploy@example.com")]);
    assert_eq!(message.cc, [Address::new("Doe, Jane", "jane@example.com")]);
    assert_eq!((message.subject.as_str(), message.text.as_str()), (draft.subject.as_str(), draft.text.as_str()));
    assert_eq!(message.in_reply_to.as_deref(), Some("m3@example.com"));
    assert_eq!(message.attachments, draft.files);
}

#[test]
fn it_never_goes_from_another_address_than_the_one_it_was_written_from() {
    let mut draft = Draft::start(id(), &reply(), &home());
    assert_eq!(draft.from, "me@alias.example");
    let mut account = home();
    account.aliases.clear();
    assert_eq!(draft.outgoing(&account), Err(Unsendable::NotFrom("me@alias.example".to_owned())));
    assert_eq!(draft.filed(&account).from, Address::email("me@alias.example"), "it says so in Drafts still");

    draft.send_from(&account, "me@alias.example");
    assert_eq!(draft.outgoing(&account).map(|m| m.from), Ok(account.address()));
}

#[test]
fn it_is_not_sent_to_what_names_no_address_or_to_no_one() {
    let mut draft = Draft::start(id(), &Prefill::default(), &home());
    assert_eq!(draft.outgoing(&home()), Err(Unsendable::NoRecipients));
    draft.to = " , ;".to_owned();
    assert_eq!(draft.outgoing(&home()), Err(Unsendable::NoRecipients));
    draft.to = "bob, ploy@example.com".to_owned();
    draft.cc = "Carol <carol@>".to_owned();
    draft.bcc = "anan@example.org, dave@".to_owned();
    let unreadable = ["bob", "Carol <carol@>", "dave@"].map(str::to_owned).to_vec();
    assert_eq!(draft.outgoing(&home()), Err(Unsendable::Unreadable(unreadable)));
    draft.to = String::new();
    draft.cc = String::new();
    draft.bcc = "anan@example.org".to_owned();
    assert_eq!(
        draft.outgoing(&home()).map(|m| m.bcc),
        Ok(vec![Address::email("anan@example.org")]),
        "Bcc alone will do"
    );
    draft.bcc = "ploy@ตัวอย่าง.ไทย, nok@ตัว_อย่าง.ไทย".to_owned();
    assert_eq!(
        draft.outgoing(&home()),
        Err(Unsendable::Unreadable(vec!["nok@ตัว_อย่าง.ไทย".to_owned()])),
        "a domain beyond ASCII that is no domain name"
    );
}

#[test]
fn it_is_not_sent_while_an_entry_names_more_than_one_address() {
    let mut draft = Draft::start(id(), &Prefill::default(), &home());
    // A comma left out: Bob would otherwise never get it, with nothing said.
    draft.to = "Jane <jane@example.com> bob@example.com".to_owned();
    draft.cc = "<carol@example.com> <dave@example.com>".to_owned();
    let unreadable = [draft.to.clone(), draft.cc.clone()].to_vec();
    assert_eq!(draft.outgoing(&home()), Err(Unsendable::Unreadable(unreadable)));
}

#[test]
fn unfinished_it_is_filed_in_drafts_to_what_its_fields_name_so_far() {
    let mut draft = Draft::start(id(), &reply(), &home());
    draft.cc = "Carol".to_owned();
    draft.bcc = "anan@example.org, dave@".to_owned();
    assert!(draft.outgoing(&home()).is_err());

    let filed = draft.filed(&home());
    assert_eq!(filed.to, [Address::new("Ploy Srisuk", "ploy@example.com")]);
    assert_eq!(filed.cc, [], "a name alone names no address");
    let bcc = [Address::email("anan@example.org"), Address::email("dave@")];
    assert_eq!(filed.bcc, bcc, "Bcc and all, finished or not: whoever finishes it has no envelope");
    assert_eq!(filed.draft, Some(id()));
    assert_eq!((filed.from, filed.text), (home().sender(&draft.from), draft.text.clone()));
    draft.to = String::new();
    assert_eq!(draft.filed(&home()).to, [], "to no one yet");
}

/// What a draft written elsewhere that says `text` alone says.
fn said(text: &str) -> TakenUp {
    TakenUp { text: text.to_owned(), ..TakenUp::default() }
}

#[test]
fn a_draft_taken_up_from_elsewhere_goes_on_as_it_was_filed() {
    let store = crate::fixture::demo();
    let filed = store.messages_in(crate::Scope::Mailbox(crate::fixture::PERSONAL_DRAFTS))[0];
    let message = store.message(filed).unwrap();
    let account = store.account(message.account).unwrap();
    let mut draft = Draft::take_up(id(), message, account, said("Friday works!\n12:00?"), Vec::new());
    assert_eq!(draft.account, message.account);
    assert_eq!(draft.from, message.from.email, "it goes from where it was written to go from");
    assert_eq!(draft.to, "Anan Thongdee <anan@example.org>");
    assert_eq!(draft.subject, "Re: Lunch on Friday?");
    assert_eq!(draft.text, "Friday works!\n12:00?");
    assert_eq!(draft.in_reply_to.as_deref(), Some("lunch@example.org"));
    assert_eq!(draft.own_text_end(), draft.text.len(), "all of it is the person's");

    draft.send_from(&home(), "me@home.example");
    assert_eq!(draft.text, "Friday works!\n12:00?", "Ore placed no signature, so none comes with an account");
    assert_eq!(draft.from, "me@home.example");
}

#[test]
fn the_signature_of_a_draft_taken_up_from_elsewhere_follows_a_change_of_account() {
    let store = crate::fixture::demo();
    let filed = store.messages_in(crate::Scope::Mailbox(crate::fixture::PERSONAL_DRAFTS))[0];
    let mut message = store.message(filed).unwrap().clone();
    message.from = std::sync::Arc::new(Address::email("me@home.example"));
    let quoted = said("Friday works.\n\nAnan\nBangkok");
    let quoted = TakenUp { enclosure: reply().enclosure, ..quoted };
    for (written, own) in [(said("Hello,\n\n-- \nAnan\nBangkok"), "Hello,"), (quoted, "Friday works.")] {
        let mut draft = Draft::take_up(id(), &message, &home(), written, Vec::new());
        assert_eq!(&draft.text[..draft.own_text_end()], own);
        draft.send_from(&unsigned(), "anan@plain.example");
        assert_eq!(draft.text, own, "none from an account without one");
    }

    let mut other = Draft::take_up(id(), &message, &home(), said("Hello,\n\n-- \nNok"), Vec::new());
    other.send_from(&unsigned(), "anan@plain.example");
    assert_eq!(other.text, "Hello,\n\n-- \nNok", "one Ore knows nothing of stays");
}

#[test]
fn a_draft_taken_up_from_elsewhere_keeps_the_address_it_was_written_from() {
    let store = crate::fixture::demo();
    let filed = store.messages_in(crate::Scope::Mailbox(crate::fixture::PERSONAL_DRAFTS))[0];
    let mut message = store.message(filed).unwrap().clone();
    let mut account = store.account(message.account).unwrap().clone();
    message.from = std::sync::Arc::new(Address::new("Nok", "sales@example.com"));
    let taken = Draft::take_up(id(), &message, &account, said("Friday works!"), Vec::new());
    assert_eq!(taken.from, "sales@example.com", "though the account doesn't send from it, now or yet");
    assert_eq!(taken.outgoing(&account), Err(Unsendable::NotFrom("sales@example.com".to_owned())));
    account.aliases = vec![SenderAlias::new("sales@example.com")];
    assert_eq!(taken.outgoing(&account).map(|going| going.from.email), Ok("sales@example.com".to_owned()));

    message.from = std::sync::Arc::new(Address::email(""));
    let taken = Draft::take_up(id(), &message, &account, said("Friday works!"), Vec::new());
    assert_eq!(taken.from, account.default_sender().email, "one that names none goes from where new mail does");
}

#[test]
fn the_persons_own_text_is_told_from_the_signature_and_the_quote() {
    let mut draft = Draft::start(id(), &reply(), &home());
    type_text(&mut draft, "Friday works.");
    let own = draft.own_range().unwrap();
    assert_eq!(&draft.text[own], "Friday works.");
    assert_eq!(draft.quoted(), "On Fri 4 Dec 2026 at 17:00, Ploy Srisuk wrote:\n> Friday?");
    assert!(draft.signs());
}

#[test]
fn without_a_signature_the_own_text_runs_to_the_quote() {
    let mut draft = Draft::start(id(), &reply(), &unsigned());
    type_text(&mut draft, "Sure.");
    assert_eq!(&draft.text[draft.own_range().unwrap()], "Sure.");
    assert!(draft.quoted().starts_with("On Fri 4 Dec 2026"));
    assert!(!draft.signs());
    let new = Draft::start(id(), &Prefill::default(), &unsigned());
    assert_eq!(new.own_range(), Some(0..0));
    assert_eq!(new.quoted(), "");
}

#[test]
fn once_the_signature_is_changed_ore_cant_tell_the_own_text() {
    let mut draft = Draft::start(id(), &reply(), &home());
    draft.text = draft.text.replace("Bangkok", "Chiang Mai");
    assert_eq!(draft.own_range(), None);
    assert!(draft.quoted().starts_with("On Fri 4 Dec 2026"), "what it quotes is apart from the text");
}

#[test]
fn moving_to_another_account_keeps_the_persons_formatting_and_drops_the_old_signatures() {
    use crate::formatting::{Line, Mark, Marked};
    let mut draft = Draft::start(id(), &Prefill::default(), &home());
    type_text(&mut draft, "Hi\nmilk");
    let signed = draft.text.rfind("Anan").unwrap();
    draft.formatting = Formatting {
        marks: vec![Marked { range: 0..2, mark: Mark::Bold }, Marked { range: signed..signed + 4, mark: Mark::Italic }],
        lines: vec![Line::Paragraph, Line::Bullet(0)],
    };
    assert_eq!(draft.plain(), "Hi\n* milk\n\n-- \nAnan\nBangkok", "the list reads as one in plain text");
    draft.send_from(&work(), "anan@work.example");
    assert_eq!(draft.text, "Hi\nmilk\n\n-- \nAnan Thongdee\nKhon Labs");
    assert_eq!(draft.formatting.marks, vec![Marked { range: 0..2, mark: Mark::Bold }]);
    assert_eq!((draft.formatting.line(0), draft.formatting.line(1)), (Line::Paragraph, Line::Bullet(0)));
    assert_eq!(draft.formatting.line(4), Line::Paragraph);
    assert_eq!(draft.filed(&work()).formatting, draft.formatting, "it goes out as formatted");
}
