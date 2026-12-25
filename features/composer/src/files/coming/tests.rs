use std::sync::Arc;

use super::*;

fn file(name: &str, mime_type: &str) -> OutgoingAttachment {
    OutgoingAttachment { name: name.to_owned(), mime_type: mime_type.to_owned(), data: Arc::from(&b"bytes"[..]) }
}

fn names(names: &[&str]) -> Vec<String> {
    names.iter().map(|&name| name.to_owned()).collect()
}

/// The files that go in the message now, each by its name and where it goes.
fn taken(coming: &mut Coming, still: bool) -> Vec<(String, Spot)> {
    std::iter::from_fn(|| coming.next(still)).map(|come| (come.file.name, come.into)).collect()
}

/// Whether the message waits for anything, all its pictures being among its words still.
fn waits(coming: &Coming) -> bool {
    coming.awaited(|_| true).next().is_some()
}

#[test]
fn a_file_is_waited_for_until_it_comes_or_is_stopped() {
    let mut coming = Coming::default();
    let attempt = coming.expect(names(&["notes.txt", "film.mov"]), None);
    assert!(coming.awaits(attempt, 0) && coming.awaits(attempt, 1) && !coming.awaits(attempt, 2));

    coming.came(attempt, 0, Ok(file("notes.txt", "text/plain")));
    assert!(!coming.awaits(attempt, 0), "read once");
    assert_eq!(taken(&mut coming, true), [("notes.txt".to_owned(), Spot::Attached)]);
    coming.stop(attempt, 1);
    assert!(!coming.awaits(attempt, 1));
    coming.came(attempt, 1, Ok(file("film.mov", "video/quicktime")));
    assert_eq!(taken(&mut coming, true), [], "let go");
    assert_eq!(coming.left_out(), []);
    assert!(!waits(&coming));
}

#[test]
fn pictures_wait_for_the_words_to_hold_still_and_other_files_dont() {
    let mut coming = Coming::default();
    let attempt = coming.expect(names(&["cat.png", "plan.pdf", "dog.heic"]), Some(4));
    coming.came(attempt, 0, Ok(file("cat.png", "image/png")));
    coming.came(attempt, 1, Ok(file("plan.pdf", "application/pdf")));
    coming.came(attempt, 2, Ok(file("dog.heic", "image/heic")));
    assert_eq!(
        taken(&mut coming, false),
        [("plan.pdf".to_owned(), Spot::Attached), ("dog.heic".to_owned(), Spot::Attached)]
    );
    assert_eq!(coming.held(), 5, "the picture is in memory, and not in the message");
    assert_eq!(coming.left_out(), []);
    assert!(waits(&coming), "nothing is lost while it waits");
    assert_eq!(taken(&mut coming, true), [("cat.png".to_owned(), Spot::At(4))]);
    assert_eq!(coming.held(), 0);
}

#[test]
fn pictures_for_the_same_place_stand_in_the_order_they_were_picked() {
    let mut coming = Coming::default();
    let first = coming.expect(names(&["a.png", "b.png"]), Some(4));
    let second = coming.expect(names(&["c.png"]), Some(4));
    let into = |coming: &mut Coming| coming.next(true).map(|come| come.into);

    // The one dropped later comes first: the others go before it.
    coming.came(second, 0, Ok(file("c.png", "image/png")));
    assert_eq!(into(&mut coming), Some(Spot::At(4)));
    coming.set(second, 4, 10);
    coming.came(first, 0, Ok(file("a.png", "image/png")));
    assert_eq!(into(&mut coming), Some(Spot::At(4)));
    coming.set(first, 4, 10);
    coming.came(first, 1, Ok(file("b.png", "image/png")));
    assert_eq!(into(&mut coming), Some(Spot::At(14)), "after the first of its own");
}

#[test]
fn a_place_stays_between_the_words_it_was_between() {
    for (before, at, after, is) in [
        ("Hello Nok", 5, "Hello Nok, how are you?", 5),
        ("Hello Nok", 5, "Oh, hello Nok", 9),
        ("Hello Nok", 9, "Hello Nok", 9),
        // Typed where it was dropped: what comes goes before it.
        ("Hello", 5, "Hello there", 5),
        // The words around it were written over, or are gone.
        ("Hello Nok", 5, "Good morning", 12),
        ("Hello Nok", 5, "", 0),
        ("สวัสดีค่ะ", 18, "สวัสดีตอนเช้าค่ะ", 18),
        ("สวัสดีค่ะ", 18, "พี่นก สวัสดีค่ะ", 34),
        // Letters that share their first bytes.
        ("กก", 3, "ขก", 3),
    ] {
        let place = followed(at, before, after);
        assert_eq!(place, is, "{before:?} to {after:?}");
        assert!(after.is_char_boundary(place));
    }
}

#[test]
fn a_picture_that_stands_for_one_still_to_come_is_no_file_on_its_way() {
    let stand = |content_id: &str| Stand {
        content_id: content_id.to_owned(),
        name: "cat.png".to_owned(),
        width: Some(20),
        height: None,
    };
    let mut coming = Coming::default();
    let attempt = coming.expect_standing(vec![stand("a"), stand("b")]);
    assert_eq!((coming.files().count(), coming.to_attach()), (0, 0), "nothing for the shelf to show");
    let awaited = |stands: fn(&str) -> bool| coming.awaited(stands).collect::<Vec<_>>();
    assert_eq!(awaited(|content_id| content_id == "b"), ["cat.png"]);
    assert!(awaited(|_| false).is_empty(), "none of them is among the words any more");
    assert_eq!(coming.standing("a"), Some(&stand("a")));

    coming.came(attempt, 0, Ok(file("", "image/png")));
    assert_eq!(taken(&mut coming, false), [], "the words are written over");
    assert_eq!(taken(&mut coming, true), [(String::new(), Spot::Standing(stand("a")))]);
    assert_eq!(coming.standing("a"), None);
    coming.came(attempt, 1, Err(Unattached::Unavailable));
    assert_eq!(coming.left_out(), [Unattached::Unavailable]);
    assert!(coming.has_stood("a") && coming.has_stood("b") && !coming.has_stood("c"));
}
