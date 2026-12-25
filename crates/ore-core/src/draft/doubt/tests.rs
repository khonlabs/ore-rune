use super::*;
use crate::formatting::{Mark, Marked};
use crate::{AccountId, DraftId, Enclosed, InlineImage, OutgoingAttachment, Prefill, Provider, fixture};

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
    assert_eq!(draft("", "").doubts(&account()).next(), Some(Doubt::Empty), "the signature alone says nothing");
    assert_eq!(draft(" ", " \n").doubts(&account()).next(), Some(Doubt::Empty));
    assert_eq!(draft("Lunch", "").doubts(&account()).next(), None, "a subject is enough");
    assert_eq!(draft("", "Noon?").doubts(&account()).next(), None, "and so is text");
    let mut forward = draft("", "");
    forward.enclosure = Some(fixture::quote("On Fri, Ploy wrote:", "Friday?"));
    assert_eq!(forward.doubts(&account()).next(), None, "a message it carries is something to send");
}

#[test]
fn text_that_speaks_of_a_file_with_none_attached_is_asked_about() {
    assert_eq!(draft("Plan", "Please find the plan Attached.").doubts(&account()).next(), no_files("Attached"));
    assert_eq!(draft("Plan", "The attachment is the plan").doubts(&account()).next(), no_files("attachment"));
    assert_eq!(draft("แผน", "ส่งไฟล์แนบมาให้ครับ").doubts(&account()).next(), no_files("แนบ"));
    let mut sent = draft("Plan", "Please find the plan attached.");
    sent.files.push(OutgoingAttachment {
        name: "plan.pdf".to_owned(),
        mime_type: "application/pdf".to_owned(),
        data: std::sync::Arc::from(&b"%PDF"[..]),
    });
    assert_eq!(sent.doubts(&account()).next(), None, "with a file there is nothing to ask");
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
        assert_eq!(draft("Plan", text).doubts(&account()).next(), no_files(said), "{text}");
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
    assert_eq!(
        draft.doubts(&account()).next(),
        no_files("attached"),
        "one taken out again, kept for undoing that, is none"
    );
    draft.formatting.marks.push(mark);
    assert_eq!(draft.doubts(&account()).next(), None);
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
    assert_eq!(draft.doubts(&gmail).next(), Some(Doubt::Empty));
    draft.files.push(film);
    assert_eq!(draft.doubts(&gmail).next(), Some(Doubt::TooLarge(gmail.provider.message_limit().unwrap())));
    assert_eq!(
        draft.doubts(&account()).next(),
        Some(Doubt::Empty),
        "a server whose limit isn't known says it as it is sent"
    );
}

#[test]
fn words_that_only_look_like_it_are_not() {
    assert_eq!(draft("Hi", "I'm attaché to the embassy, unattached to the plan.").doubts(&account()).next(), None);
    assert_eq!(draft("Hi", "เราสองคนสนิทกันแนบแน่น งานแนบเนียนมาก ประตูปิดแนบสนิทแล้ว").doubts(&account()).next(), None);
    assert_eq!(draft("Hi", "ไม่มีไฟล์แนบนะคะ ฉันไม่ได้แนบอะไร").doubts(&account()).next(), None);
    assert_eq!(draft("Hi", "There is no attachment. The plan is not attached.").doubts(&account()).next(), None);
    assert_eq!(
        draft("Re: Plan", "Thanks!\n> I attached the plan").doubts(&account()).next(),
        None,
        "quoted lines are another message's"
    );
    let mut quoting = draft("Re: Plan", "Thanks!\nI attached the plan");
    quoting.formatting.lines = vec![Line::Paragraph, Line::Quote];
    assert_eq!(quoting.doubts(&account()).next(), None, "and so are those set as a quote");
}

#[test]
fn the_signature_doesnt_count() {
    let mut signed = account();
    signed.signature = "Attachments are confidential.".to_owned();
    let mut draft = Draft::start(DraftId::new("D-1"), &Prefill::default(), &signed);
    draft.subject = "Hi".to_owned();
    draft.text.insert_str(0, "See you");
    assert_eq!(draft.doubts(&account()).next(), None);
}

#[test]
fn a_message_that_may_have_gone_already_is_asked_about_before_all_else() {
    let mut draft = draft("Plan", "I attached it.");
    draft.maybe_sent_as = vec!["1@home.example".to_owned()];
    let doubts: Vec<Doubt> = draft.doubts(&account()).collect();
    assert_eq!(doubts, [Doubt::MaybeSent, Doubt::NoFiles { said: "attached".to_owned() }], "each in its turn");
}

#[test]
fn a_message_that_lacks_what_it_was_to_have_is_asked_about_until_the_person_attaches_it() {
    let mut draft = draft("Fwd: Contract", "The contract is attached.");
    let without = |names: &[&str]| LeftOut {
        text: false,
        files: Missing::named(names.iter().map(|name| (*name).to_owned()).collect()),
    };
    draft.left_out = without(&["contract.pdf", "terms.pdf"]);
    let doubts: Vec<Doubt> = draft.doubts(&account()).collect();
    assert_eq!(doubts, [Doubt::Incomplete(draft.left_out.clone())], "once: that is the file it speaks of");

    // One of that name was there before, of the two there are.
    draft.files.push(OutgoingAttachment::read("contract.pdf".to_owned(), b"%PDF"[..].into()));
    assert_eq!(draft.doubts(&account()).next(), Some(Doubt::Incomplete(draft.left_out.clone())));
    draft.left_out.files.supply("contract.pdf");
    assert_eq!(draft.doubts(&account()).next(), Some(Doubt::Incomplete(without(&["terms.pdf"]))));
    draft.left_out.files.supply("lunch.pdf");
    assert_eq!(draft.left_out, without(&["terms.pdf"]), "not one it lacks");
    draft.left_out.files.supply("terms.pdf");
    assert_eq!(draft.doubts(&account()).next(), None);

    draft.left_out = without(&["image001.png", "image001.png"]);
    draft.left_out.files.supply("image001.png");
    assert_eq!(draft.left_out, without(&["image001.png"]), "each stands for one");

    draft.left_out = LeftOut { text: true, files: Missing::Unnamed };
    draft.left_out.files.supply("contract.pdf");
    assert!(matches!(draft.doubts(&account()).next(), Some(Doubt::Incomplete(_))), "of no name, none can tell");
}

#[test]
fn a_reply_without_its_quote_is_asked_about_and_one_that_quotes_a_preview_is_not() {
    let mut reply = draft("Re: Lunch", "Friday works.");
    reply.left_out.text = true;
    assert_eq!(reply.doubts(&account()).next(), Some(Doubt::Incomplete(reply.left_out.clone())));
    reply.enclosure = Some(fixture::quote("On Fri, Ploy wrote:", "Fri"));
    assert_eq!(reply.doubts(&account()).next(), None, "whoever it answers has all they wrote");
    reply.enclosure.as_mut().unwrap().kind = Enclosed::Forward;
    assert_eq!(reply.doubts(&account()).next(), Some(Doubt::Incomplete(reply.left_out.clone())), "forwarded, no");
}
