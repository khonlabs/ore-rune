use super::*;
use crate::{Account, AccountId, OutgoingAttachment, Prefill, Provider};
use crate::{DraftId, fixture};

fn account() -> Account {
    let mut account = Account::new(AccountId(1), Provider::Imap(fixture::servers()), "me@home.example", "Me");
    account.signature = "Anan".to_owned();
    account
}

fn draft(subject: &str, typed: &str) -> Draft {
    let mut draft = Draft::start(DraftId::new("D-1"), &Prefill::default(), &account());
    draft.subject = subject.to_owned();
    draft.text.insert_str(0, typed);
    draft
}

fn no_files(said: &str) -> Option<Doubt> {
    Some(Doubt::NoFiles { said: said.to_owned() })
}

#[test]
fn a_message_with_no_subject_and_nothing_of_its_own_to_say_is_asked_about() {
    assert_eq!(draft("", "").doubt(), Some(Doubt::Empty), "the signature alone says nothing");
    assert_eq!(draft(" ", " \n").doubt(), Some(Doubt::Empty));
    assert_eq!(draft("Lunch", "").doubt(), None, "a subject is enough");
    assert_eq!(draft("", "Noon?").doubt(), None, "and so is text");
    let mut forward = draft("", "");
    forward.enclosure = Some(fixture::quote("On Fri, Ploy wrote:", "Friday?"));
    assert_eq!(forward.doubt(), None, "a message it carries is something to send");
}

#[test]
fn text_that_speaks_of_a_file_with_none_attached_is_asked_about() {
    assert_eq!(draft("Plan", "Please find the plan Attached.").doubt(), no_files("Attached"));
    assert_eq!(draft("Plan", "The attachment is the plan").doubt(), no_files("attachment"));
    assert_eq!(draft("แผน", "ส่งไฟล์แนบมาให้ครับ").doubt(), no_files("แนบ"));
    let mut sent = draft("Plan", "Please find the plan attached.");
    sent.files.push(OutgoingAttachment {
        name: "plan.pdf".to_owned(),
        mime_type: "application/pdf".to_owned(),
        data: std::sync::Arc::from(&b"%PDF"[..]),
    });
    assert_eq!(sent.doubt(), None, "with a file there is nothing to ask");
}

#[test]
fn words_that_only_look_like_it_are_not() {
    assert_eq!(draft("Hi", "I'm attaché to the embassy, unattached to the plan.").doubt(), None);
    assert_eq!(draft("Hi", "เราสองคนสนิทกันแนบแน่น งานแนบเนียนมาก").doubt(), None);
    assert_eq!(draft("Re: Plan", "Thanks!\n> I attached the plan").doubt(), None, "quoted lines are another message's");
}

#[test]
fn the_signature_doesnt_count() {
    let mut signed = account();
    signed.signature = "Attachments are confidential.".to_owned();
    let mut draft = Draft::start(DraftId::new("D-1"), &Prefill::default(), &signed);
    draft.subject = "Hi".to_owned();
    draft.text.insert_str(0, "See you");
    assert_eq!(draft.doubt(), None);
}
