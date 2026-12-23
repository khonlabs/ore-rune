use std::sync::Arc;

use super::*;
use crate::{Account, AccountId, DraftId, InlineImage, Prefill, Provider, fixture};

fn picture(content_id: &str) -> InlineImage {
    InlineImage { content_id: content_id.to_owned(), mime_type: "image/png".to_owned(), data: Arc::from(&b"png"[..]) }
}

#[test]
fn each_picture_set_has_an_id_of_its_own() {
    let account = Account::new(AccountId(1), Provider::Imap(fixture::servers()), "me@home.example", "Me");
    let mut draft = Draft::start(DraftId::new("D-1"), &Prefill::default(), &account);
    assert_eq!(draft.new_picture_ids().take(2).collect::<Vec<_>>(), ["ore_1_d1", "ore_2_d1"]);
    draft.pictures.push(picture("ore_1_d1"));
    let mut quote = fixture::quote("On Fri, Ploy wrote:", "Lunch?");
    quote.images.push(picture("ore_2_d1"));
    draft.enclosure = Some(quote);
    let next = draft.new_picture_ids().next();
    assert_eq!(next.as_deref(), Some("ore_3_d1"), "nor one the message it encloses shows");
}

#[test]
fn a_picture_reads_as_gmail_writes_it_in_plain_text() {
    assert_eq!(picture_label("cat.png"), "[image: cat.png]");
    assert_eq!(picture_label(" a]b\nc.png "), "[image: a b c.png]");
    assert_eq!(picture_label(""), "[image]");
}
