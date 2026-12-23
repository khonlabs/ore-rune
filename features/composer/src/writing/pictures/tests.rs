use ore_core::formatting::Mark;
use ore_core::{Account, Draft, DraftId, MailStore, Prefill, fixture};

use super::*;
use crate::Unattached;

/// A new message from the work account, the caret in it after "See: ".
fn writing() -> Writing {
    let store = fixture::demo();
    let prefill = Prefill { body: "See: ".to_owned(), ..Prefill::default() };
    let mut writing = Writing::new(Draft::start(DraftId::new("D-1"), &prefill, work(&store)), None);
    writing.edit_mut(Field::Body).set_caret(5);
    writing
}

fn work(store: &MailStore) -> &Account {
    store.account(fixture::WORK).unwrap()
}

/// A picture so wide and tall, as far as its first bytes say.
fn png(width: u32, height: u32) -> OutgoingAttachment {
    let mut data = b"\x89PNG\r\n\x1a\n\0\0\0\x0dIHDR".to_vec();
    data.extend(width.to_be_bytes());
    data.extend(height.to_be_bytes());
    OutgoingAttachment { name: "cat.png".to_owned(), mime_type: "image/png".to_owned(), data: data.into() }
}

fn copied(address: &str, shows: Shows) -> CopiedPicture {
    CopiedPicture { address: address.to_owned(), shows }
}

fn shows(width: Option<u32>, height: Option<u32>) -> Shows {
    Shows::Picture { name: Some("cat".to_owned()), width, height }
}

/// The pictures the draft is set with, each by its Content-ID and width.
fn set(writing: &Writing) -> Vec<(&str, Option<u32>)> {
    let mut set = Vec::new();
    for marked in &writing.draft.formatting.marks {
        if let Mark::Picture { id, width } = &marked.mark {
            set.push((id.as_str(), *width));
        }
    }
    set
}

/// What the person wrote, without the signature under it.
fn own(writing: &Writing) -> &str {
    &writing.draft.text[..writing.draft.own_text_end()]
}

#[test]
fn an_emoji_is_the_letter_it_is_and_what_shows_nothing_is_nothing() {
    let mut writing = writing();
    let html = "<p>Hi <img src=\"https://f.example/1f600.png\" alt=\"😀\"><img src=\"https://t.example/o.gif\"> \
                there</p>";
    let copied = vec![
        copied("https://f.example/1f600.png", Shows::Emoji("😀".to_owned())),
        copied("https://t.example/o.gif", Shows::Nothing),
    ];
    assert_eq!(writing.paste_pictured(html, "Hi there", copied, 1.0), None, "there is nothing to get");
    assert_eq!(own(&writing), "See: Hi 😀 there");
    assert_eq!(writing.edit(Field::Body).pills().count(), 0);
    assert!(!writing.awaits_files());
}

#[test]
fn a_picture_goes_in_as_wide_as_it_was_shown_and_no_wider_than_one_does() {
    let html = "<img src=\"https://ore.example/a.png\">";
    for (said, goes) in [
        ((None, None), Some(480)),
        ((Some(300), None), Some(300)),
        ((Some(300), Some(200)), Some(300)),
        ((Some(960), Some(640)), Some(480)),
        ((Some(300), Some(1200)), Some(120)),
        ((None, Some(400)), Some(480)),
        ((None, Some(100)), Some(150)),
    ] {
        let mut writing = writing();
        let copied = vec![copied("https://ore.example/a.png", shows(said.0, said.1))];
        let (attempt, addresses) = writing.paste_pictured(html, "", copied, 1.0).unwrap();
        assert_eq!(addresses, ["https://ore.example/a.png"]);
        assert_eq!(set(&writing), [], "none held yet");
        assert_eq!(writing.came(attempt, 0, Ok(png(1200, 800)), 2.0), []);
        assert_eq!(set(&writing), [("ore_1_d1", goes)], "{said:?}");
        assert_eq!(own(&writing), "See: [image: cat]");
    }
    let mut writing = writing();
    let copied = vec![copied("https://ore.example/a.png", shows(None, None))];
    let (attempt, _) = writing.paste_pictured(html, "", copied, 1.0).unwrap();
    writing.came(attempt, 0, Ok(png(32, 32)), 2.0);
    assert_eq!(set(&writing), [("ore_1_d1", None)], "a small one at its own size");
}

#[test]
fn no_other_picture_goes_by_the_name_of_one_that_never_came() {
    let mut writing = writing();
    let copied = vec![copied("https://ore.example/a.png", shows(None, None))];
    let html = "<img src=\"https://ore.example/a.png\">";
    let (attempt, _) = writing.paste_pictured(html, "", copied, 1.0).unwrap();
    writing.edit_mut(Field::Body).undo();
    writing.typed(Field::Body, 2.0);
    assert_eq!(writing.came(attempt, 0, Err(Unattached::Unavailable), 3.0), [], "nobody misses it");
    writing.take_pasted(png(20, 20), Place::Text, 4.0);
    assert_eq!(set(&writing), [("ore_2_d1", None)]);
}

#[test]
fn one_still_to_come_stands_where_it_did_as_the_message_goes_from_another_account() {
    let store = fixture::demo();
    let mut writing = writing();
    let copied = vec![copied("https://ore.example/a.png", shows(Some(200), None))];
    let html = "A cat <img src=\"https://ore.example/a.png\">";
    let (attempt, _) = writing.paste_pictured(html, "A cat", copied, 1.0).unwrap();
    let personal = store.account(fixture::PERSONAL).unwrap();
    writing.send_from(personal, &personal.email, 2.0);
    assert!(writing.awaits_files());
    assert_eq!(writing.draft.formatting.marks, []);
    writing.came(attempt, 0, Ok(png(1200, 800)), 3.0);
    assert_eq!(set(&writing), [("ore_1_d1", Some(200))]);
}

#[test]
fn the_picture_picked_is_the_one_selected_alone() {
    let mut writing = writing();
    writing.take_pasted(png(1200, 800), Place::Text, 1.0);
    assert_eq!(writing.picked(), None, "the caret is after it");
    assert!(!writing.pick(2), "among words");
    assert!(writing.pick(9));
    let picked = Picked { range: 5..21, content_id: "ore_1_d1".to_owned(), width: Some(480), own: [1200, 800] };
    assert_eq!(writing.picked(), Some(picked));
    writing.edit_mut(Field::Body).set_selection(4, 21);
    assert_eq!(writing.picked(), None, "words with it");
}

#[test]
fn a_size_given_is_one_step_to_undo_and_the_picture_stays_picked() {
    let mut writing = writing();
    writing.take_pasted(png(1200, 800), Place::Text, 1.0);
    writing.pick(9);
    writing.resize_picked(Some(160), 2.0);
    assert_eq!(set(&writing), [("ore_1_d1", Some(160))]);
    writing.resize_picked(None, 3.0);
    assert_eq!(set(&writing), [("ore_1_d1", None)]);
    assert_eq!(writing.picked().map(|picked| picked.width), Some(None));
    writing.edit_mut(Field::Body).undo();
    writing.typed(Field::Body, 4.0);
    assert_eq!(set(&writing), [("ore_1_d1", Some(160))]);

    writing.pick(9);
    writing.remove_picked(5.0);
    assert_eq!((own(&writing), set(&writing)), ("See: ", vec![]));
    writing.edit_mut(Field::Body).undo();
    writing.typed(Field::Body, 6.0);
    assert_eq!(set(&writing), [("ore_1_d1", Some(160))], "and back as it was");
}
