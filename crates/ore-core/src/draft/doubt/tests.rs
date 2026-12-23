use super::*;
use crate::formatting::{Mark, Marked};
use crate::{AccountId, DraftId, InlineImage, OutgoingAttachment, Prefill, Provider, fixture};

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
    assert_eq!(draft("", "").doubt(&account()), Some(Doubt::Empty), "the signature alone says nothing");
    assert_eq!(draft(" ", " \n").doubt(&account()), Some(Doubt::Empty));
    assert_eq!(draft("Lunch", "").doubt(&account()), None, "a subject is enough");
    assert_eq!(draft("", "Noon?").doubt(&account()), None, "and so is text");
    let mut forward = draft("", "");
    forward.enclosure = Some(fixture::quote("On Fri, Ploy wrote:", "Friday?"));
    assert_eq!(forward.doubt(&account()), None, "a message it carries is something to send");
}

#[test]
fn text_that_speaks_of_a_file_with_none_attached_is_asked_about() {
    assert_eq!(draft("Plan", "Please find the plan Attached.").doubt(&account()), no_files("Attached"));
    assert_eq!(draft("Plan", "The attachment is the plan").doubt(&account()), no_files("attachment"));
    assert_eq!(draft("แผน", "ส่งไฟล์แนบมาให้ครับ").doubt(&account()), no_files("แนบ"));
    let mut sent = draft("Plan", "Please find the plan attached.");
    sent.files.push(OutgoingAttachment {
        name: "plan.pdf".to_owned(),
        mime_type: "application/pdf".to_owned(),
        data: std::sync::Arc::from(&b"%PDF"[..]),
    });
    assert_eq!(sent.doubt(&account()), None, "with a file there is nothing to ask");
}

#[test]
fn every_common_way_to_say_a_file_is_attached_is_read() {
    for (text, said) in [
        ("I attach the plan.", "attach"),
        ("This attaches the plan.", "attaches"),
        ("PFA the plan", "PFA"),
        ("The attachement is the plan", "attachement"),
        ("ส่งไฟล์เเนบมาให้ครับ", "แนบ"),
        ("สิ่งที่ส่งมาด้วย: แผนงาน", "สิ่งที่ส่งมาด้วย"),
        ("There was no attachment before. It is attached now.", "attached"),
    ] {
        assert_eq!(draft("Plan", text).doubt(&account()), no_files(said), "{text}");
    }
}

#[test]
fn a_picture_among_the_words_is_a_file() {
    let mut draft = draft("Doi Suthep", "The photo is attached: [image: doi.jpg]");
    let picture = InlineImage {
        content_id: "doi@ore".to_owned(),
        mime_type: "image/jpeg".to_owned(),
        data: std::sync::Arc::from(&b"\xff\xd8\xff"[..]),
    };
    let mark = Marked { range: 23..39, mark: Mark::Picture { id: picture.content_id.clone(), width: None } };
    draft.pictures.push(picture);
    assert_eq!(draft.doubt(&account()), no_files("attached"), "one taken out again, kept for undoing that, is none");
    draft.formatting.marks.push(mark);
    assert_eq!(draft.doubt(&account()), None);
}

#[test]
fn more_than_the_account_takes_is_asked_about_first() {
    let gmail = Account::new(AccountId(1), Provider::Gmail, "me@gmail.example", "Me");
    let mut draft = draft("", "");
    let film = OutgoingAttachment {
        name: "film.mov".to_owned(),
        mime_type: "video/quicktime".to_owned(),
        data: vec![0; 20_000_000].into(),
    };
    draft.files.push(film.clone());
    assert_eq!(draft.doubt(&gmail), Some(Doubt::Empty));
    draft.files.push(film);
    assert_eq!(draft.doubt(&gmail), Some(Doubt::TooLarge(gmail.provider.message_limit().unwrap())));
    assert_eq!(draft.doubt(&account()), Some(Doubt::Empty), "a server whose limit isn't known says it as it is sent");
}

#[test]
fn words_that_only_look_like_it_are_not() {
    assert_eq!(draft("Hi", "I'm attaché to the embassy, unattached to the plan.").doubt(&account()), None);
    assert_eq!(draft("Hi", "เราสองคนสนิทกันแนบแน่น งานแนบเนียนมาก ประตูปิดแนบสนิทแล้ว").doubt(&account()), None);
    assert_eq!(draft("Hi", "ไม่มีไฟล์แนบนะคะ ฉันไม่ได้แนบอะไร").doubt(&account()), None);
    assert_eq!(draft("Hi", "There is no attachment. The plan is not attached.").doubt(&account()), None);
    assert_eq!(
        draft("Re: Plan", "Thanks!\n> I attached the plan").doubt(&account()),
        None,
        "quoted lines are another message's"
    );
    let mut quoting = draft("Re: Plan", "Thanks!\nI attached the plan");
    quoting.formatting.lines = vec![Line::Paragraph, Line::Quote];
    assert_eq!(quoting.doubt(&account()), None, "and so are those set as a quote");
}

#[test]
fn the_signature_doesnt_count() {
    let mut signed = account();
    signed.signature = "Attachments are confidential.".to_owned();
    let mut draft = Draft::start(DraftId::new("D-1"), &Prefill::default(), &signed);
    draft.subject = "Hi".to_owned();
    draft.text.insert_str(0, "See you");
    assert_eq!(draft.doubt(&account()), None);
}
