use std::sync::Arc;

use super::*;
use crate::formatting::Marked;
use crate::{AccountId, DraftId, Prefill, fixture};

fn account(provider: Provider) -> Account {
    Account::new(AccountId(1), provider, "me@home.example", "Me")
}

fn draft() -> Draft {
    Draft::start(DraftId::new("D-1"), &Prefill::default(), &account(Provider::Gmail))
}

fn file(mime_type: &str, bytes: usize) -> OutgoingAttachment {
    OutgoingAttachment { name: "a file".to_owned(), mime_type: mime_type.to_owned(), data: vec![0; bytes].into() }
}

fn picture(content_id: &str, bytes: usize) -> InlineImage {
    InlineImage { content_id: content_id.to_owned(), mime_type: "image/png".to_owned(), data: vec![0; bytes].into() }
}

/// What `draft` comes to beyond its words and headers.
fn beyond_words(draft: &Draft) -> u64 {
    let words = Draft { files: Vec::new(), pictures: Vec::new(), ..draft.clone() };
    draft.sent_size() - words.sent_size()
}

#[test]
fn a_file_goes_in_letters_broken_into_lines() {
    let with = |bytes: usize| beyond_words(&Draft { files: vec![file("application/pdf", bytes)], ..draft() });
    assert_eq!(with(0), 0);
    assert_eq!(with(1), 4 + 2);
    assert_eq!(with(57), 76 + 2, "one full line");
    assert_eq!(with(58), 80 + 4);
    assert_eq!(with(25 << 20), 35_872_340, "25 MB of files are what Gmail's SMTP server takes, less its headers");
}

#[test]
fn an_attached_message_goes_as_it_stands() {
    let draft = Draft { files: vec![file("message/rfc822", 1_000_000)], ..draft() };
    assert_eq!(beyond_words(&draft), 1_000_000);
}

#[test]
fn only_the_pictures_set_among_the_words_go() {
    let mut draft = Draft { text: "[image: doi.png]".to_owned(), pictures: vec![picture("doi@ore", 57)], ..draft() };
    assert_eq!((draft.pictures_set(), draft.files_size()), (0, 0), "it was taken out again");
    draft.formatting.marks.push(Marked { range: 0..16, mark: Mark::Picture { id: "doi@ore".to_owned(), width: None } });
    assert_eq!((draft.pictures_set(), draft.files_size(), beyond_words(&draft)), (1, 57, 78));
}

#[test]
fn what_an_answer_encloses_goes_with_its_pictures() {
    let mut forward = draft();
    let mut enclosure = fixture::quote("On Fri, Ploy wrote:", "Friday?");
    enclosure.html = Some("<img src=\"cid:doi@ore\">".to_owned());
    enclosure.images = vec![picture("doi@ore", 5_700_000)];
    forward.enclosure = Some(enclosure);
    assert_eq!(forward.files_size(), 5_700_000);
    assert!(forward.sent_size() > 7_800_000);
    forward.enclosure.as_mut().unwrap().html = None;
    assert_eq!(forward.files_size(), 0, "no page shows them");
}

#[test]
fn a_draft_and_the_message_made_of_it_come_to_the_same() {
    let mut draft = Draft { files: vec![file("application/pdf", 1_000)], ..draft() };
    draft.to = "ploy@ore.example".to_owned();
    draft.text = "แผนงานประจำเดือน\nSee you".to_owned();
    let message = draft.outgoing(&account(Provider::Gmail)).expect("ready to go");
    assert_eq!(message.sent_size(), draft.sent_size());
}

#[test]
fn a_draft_is_past_what_its_account_takes_by_its_files_and_pictures_together() {
    let film: Arc<[u8]> = vec![0; 15_000_000].into();
    let film = OutgoingAttachment { data: film, ..file("video/quicktime", 0) };
    let one = Draft { files: vec![film.clone()], ..draft() };
    let two = Draft { files: vec![film.clone(), film], ..draft() };
    let past = |draft: &Draft, provider: Provider| draft.past_limit(&account(provider)).map(|limit| limit.files);
    for provider in [
        Provider::Gmail,
        Provider::GmailImap(fixture::servers()),
        Provider::Microsoft(Directory::Personal),
        Provider::Icloud(fixture::servers()),
    ] {
        assert_eq!(past(&one, provider.clone()), None, "{provider:?}");
        assert!(past(&two, provider.clone()).is_some(), "{provider:?}");
    }
    assert_eq!(past(&two, Provider::Imap(fixture::servers())), None, "its server says it");
}

#[test]
fn a_long_draft_is_past_it_by_the_letters_it_is_written_in() {
    // As plain text and as HTML: 20 MB in Latin letters, three times that in Thai ones.
    let [latin, thai] = ["a".repeat(10_000_000), "ก".repeat(3_333_333)].map(|text| Draft { text, ..draft() });
    assert_eq!(latin.past_limit(&account(Provider::Gmail)), None);
    assert!(thai.past_limit(&account(Provider::Gmail)).is_some());
}

#[test]
fn what_a_service_says_to_people_fits_in_what_its_servers_take() {
    for provider in [
        Provider::Gmail,
        Provider::GmailImap(fixture::servers()),
        Provider::Microsoft(Directory::Personal),
        Provider::Microsoft(Directory::Organization),
        Provider::Icloud(fixture::servers()),
    ] {
        let limit = provider.message_limit().expect("a service whose limit is known");
        let full = Draft { files: vec![file("application/zip", limit.files as usize)], ..draft() };
        assert!(full.sent_size() <= limit.sent, "{provider:?}");
        let past = Draft { files: vec![file("application/zip", (limit.files + limit.files / 10) as usize)], ..draft() };
        assert!(past.sent_size() > limit.sent, "{provider:?}: and a tenth more doesn't");
    }
}
