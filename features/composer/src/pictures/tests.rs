use super::*;

#[test]
fn a_picture_goes_in_no_larger_than_a_composer_shows_at_once() {
    assert_eq!(best_fit([200, 100]), None, "small: at its own size");
    assert_eq!(best_fit([480, 480]), None);
    assert_eq!(best_fit([960, 480]), Some(480), "wide");
    assert_eq!(best_fit([300, 1200]), Some(120), "tall");
    assert_eq!(best_fit([1, 100_000]), Some(1), "never nothing");
}

#[test]
fn a_picture_shows_as_wide_as_it_is_sent_and_no_wider_than_the_message() {
    assert_eq!(shown_size([200, 100], None, 500.0), [200.0, 100.0]);
    assert_eq!(shown_size([200, 100], Some(320.0), 500.0), [320.0, 160.0], "pulled larger");
    assert_eq!(shown_size([2000, 1000], None, 500.0), [500.0, 250.0], "at its own size, as wide as there is room");
}

mod setting {
    use std::path::PathBuf;
    use std::sync::Arc;

    use ore_core::OutgoingAttachment;
    use ore_core::formatting::Mark;

    use crate::tests::{click, command, only, settle, texts, type_text, writing_new};
    use crate::{attach, formatting::Format};

    fn file(name: &str, mime_type: &str) -> OutgoingAttachment {
        OutgoingAttachment { name: name.to_owned(), mime_type: mime_type.to_owned(), data: Arc::from(&b"bytes"[..]) }
    }

    #[test]
    fn pictures_dropped_on_the_message_are_set_in_it_and_other_files_attached() {
        let mut rt = writing_new();
        type_text(&mut rt, "ploy@ore.example");
        command(&mut rt, rune::Key::Command('4'), false, true);
        type_text(&mut rt, "Our cat");
        rt.update(|host, _| {
            let id = host.dock.composers()[0].id;
            host.dock.writing_mut(id).unwrap().focus(crate::writing::Field::Body);
        });
        settle(&mut rt);
        type_text(&mut rt, "Look: ");
        assert!(rt.find("composer-1-insert-photo").is_some(), "Insert Photo is in the bar");

        let (x, y) = rt.find("composer-1-body").unwrap();
        let dropped = ["/tmp/cat.png", "/tmp/plan.pdf"].map(PathBuf::from).to_vec();
        rt.drop_files(dropped, Some((x, y)));
        settle(&mut rt);
        let batch = rt.state.file_reads[0].0;
        rt.update(|host, tx| attach(host, batch, 0, Ok(file("cat.png", "image/png")), tx.clock()));
        rt.update(|host, tx| attach(host, batch, 1, Ok(file("plan.pdf", "application/pdf")), tx.clock()));
        settle(&mut rt);

        let draft = &only(&rt).draft;
        assert!(draft.text.starts_with("Look: [image: cat.png]"), "set where the caret was: {:?}", draft.text);
        let [picture] = &draft.pictures[..] else { panic!("one picture set") };
        assert_eq!((picture.content_id.as_str(), picture.mime_type.as_str()), ("ore_1_d1", "image/png"));
        let set = draft
            .formatting
            .marks
            .iter()
            .find(|marked| marked.mark == Mark::Picture { id: "ore_1_d1".to_owned(), width: None });
        assert_eq!(set.map(|marked| marked.range.clone()), Some(6..22));
        assert_eq!(draft.files.iter().map(|file| file.name.as_str()).collect::<Vec<_>>(), ["plan.pdf"]);
        assert!(texts(&rt).iter().any(|text| text.contains("[image: cat.png]")), "named until it is ready");

        rt.update(|host, tx| crate::formatting::apply(host, host.dock.composers()[0].id, Format::Clear, tx.clock()));
        assert_eq!(only(&rt).draft.formatting.marks.len(), 1, "Remove Formatting leaves pictures");

        click(&mut rt, "composer-1-send");
        let [sent] = rt.state.sent.as_slice() else { panic!("sent") };
        assert_eq!(sent.pictures.len(), 1);
    }
}

mod pasting {
    use std::path::PathBuf;

    use rune::{ClipboardContent, ClipboardImage, Key};

    use crate::tests::{command, only, settle, type_text, writing_new};
    use crate::writing::Field;

    /// A picture's PNG header, all a clipboard's picture is checked for: 2 by 1 pixels.
    fn screenshot() -> ClipboardImage {
        let mut png = b"\x89PNG\r\n\x1a\n\0\0\0\x0dIHDR".to_vec();
        png.extend(2u32.to_be_bytes());
        png.extend(1u32.to_be_bytes());
        ClipboardImage::from_png(png).unwrap()
    }

    fn writing_in_the_message() -> rune::Runtime<crate::tests::Host> {
        let mut rt = writing_new();
        rt.update(|host, _| {
            let id = host.dock.composers()[0].id;
            host.dock.writing_mut(id).unwrap().focus(Field::Body);
        });
        settle(&mut rt);
        type_text(&mut rt, "Here: ");
        rt
    }

    #[test]
    fn a_picture_pasted_on_its_own_is_set_where_the_caret_is() {
        let mut rt = writing_in_the_message();
        rt.paste_content(ClipboardContent::new("").with_image(screenshot()));
        settle(&mut rt);
        let draft = &only(&rt).draft;
        assert!(draft.text.starts_with("Here: [image: image.png]"), "{:?}", draft.text);
        assert_eq!(draft.pictures.len(), 1);
        assert_eq!(draft.pictures[0].mime_type, "image/png");
    }

    #[test]
    fn words_pasted_with_a_picture_go_in_as_words() {
        let mut rt = writing_in_the_message();
        rt.paste_content(ClipboardContent::new("Q3 | 12").with_image(screenshot()));
        settle(&mut rt);
        let draft = &only(&rt).draft;
        assert!(draft.text.starts_with("Here: Q3 | 12"), "{:?}", draft.text);
        assert!(draft.pictures.is_empty());
    }

    #[test]
    fn a_picture_copied_in_a_browser_goes_in_as_the_picture_not_as_its_address() {
        // WebKit's Copy Image puts the address beside the picture; Chrome's, an `<img>` of it.
        let address = "https://ore.example/cat.png";
        let img = format!("<meta charset='utf-8'><img src=\"{address}\"/>");
        let copied = ClipboardContent::new(address).with_image(screenshot());
        for copied in [copied.clone(), copied.with_html(img), ClipboardContent::new("\n").with_image(screenshot())] {
            let mut rt = writing_in_the_message();
            rt.paste_content(copied);
            settle(&mut rt);
            assert_eq!(only(&rt).draft.text, "Here: [image: image.png]");
        }
    }

    #[test]
    fn an_address_copied_out_of_a_sheet_goes_in_as_the_words_it_is() {
        let cell = "<table><tr><td>https://ore.example</td></tr></table>";
        let mut rt = writing_in_the_message();
        rt.paste_content(ClipboardContent::new("https://ore.example").with_html(cell).with_image(screenshot()));
        settle(&mut rt);
        assert_eq!(only(&rt).draft.text, "Here: https://ore.example");
        assert!(only(&rt).draft.pictures.is_empty());
    }

    #[test]
    fn what_is_pasted_in_a_header_field_attaches() {
        for field in [Field::To, Field::Cc, Field::Bcc, Field::Subject] {
            let mut rt = writing_new();
            rt.update(|host, _| {
                let id = host.dock.composers()[0].id;
                host.dock.writing_mut(id).unwrap().focus(field);
            });
            settle(&mut rt);
            rt.paste_content(ClipboardContent::new("plan.pdf").with_files([PathBuf::from("/tmp/plan.pdf")]));
            rt.paste_content(ClipboardContent::new("").with_image(screenshot()));
            settle(&mut rt);
            let [(_, paths)] = rt.state.file_reads.as_slice() else { panic!("{field:?}: one batch read") };
            assert_eq!(paths, &[PathBuf::from("/tmp/plan.pdf")]);
            let writing = only(&rt);
            assert_eq!(writing.draft.files.len(), 1, "{field:?}: the screenshot, a file there");
            assert_eq!(writing.edit(field).text, "", "{field:?} holds only words");
        }
    }

    #[test]
    fn files_pasted_are_read_to_be_set_or_attached() {
        let mut rt = writing_in_the_message();
        rt.paste_content(ClipboardContent::new("cat.png").with_files([PathBuf::from("/tmp/cat.png")]));
        settle(&mut rt);
        let [(_, paths)] = rt.state.file_reads.as_slice() else { panic!("one batch read") };
        assert_eq!(paths, &[PathBuf::from("/tmp/cat.png")]);
        assert!(!only(&rt).draft.text.contains("cat.png"), "not its name as words");
    }

    /// Writes a new message with `words` in it, the caret after them.
    fn another(rt: &mut rune::Runtime<crate::tests::Host>, words: &str) {
        rt.update(|host, _| assert!(crate::open(host, crate::Request::New(Box::default()))));
        settle(rt);
        rt.update(|host, _| {
            let id = host.dock.expanded().unwrap();
            host.dock.writing_mut(id).unwrap().focus(Field::Body);
        });
        settle(rt);
        type_text(rt, words);
    }

    fn written(rt: &rune::Runtime<crate::tests::Host>) -> &ore_core::Draft {
        &rt.state.dock.writing(rt.state.dock.expanded().unwrap()).unwrap().draft
    }

    #[test]
    fn a_picture_copied_into_another_message_comes_along() {
        let mut rt = writing_in_the_message();
        rt.use_clipboard(&rune::clipboard::memory());
        rt.paste_content(ClipboardContent::new("").with_image(screenshot()));
        settle(&mut rt);
        let set = only(&rt).draft.pictures.clone();
        command(&mut rt, Key::Command('a'), false, false);
        command(&mut rt, Key::Command('c'), false, false);
        another(&mut rt, "Look: ");
        command(&mut rt, Key::Command('v'), false, false);
        assert_eq!(written(&rt).pictures, set, "{:?}", written(&rt).text);

        // The message it was copied from is thrown away: there is no picture any more.
        rt.update(|host, _| {
            for id in host.dock.composers().iter().map(|composer| composer.id).collect::<Vec<_>>() {
                crate::leaving::discard(host, id);
            }
        });
        another(&mut rt, "Look: ");
        command(&mut rt, Key::Command('v'), false, false);
        let draft = written(&rt);
        assert!(draft.text.contains("[image: image.png]"), "its name stays: {:?}", draft.text);
        assert!(draft.pictures.is_empty() && draft.formatting.marks.is_empty());
    }
}

mod with_words {
    use ore_core::OutgoingAttachment;
    use ore_core::formatting::{Mark, Marked};
    use rune::{ClipboardContent, Key, Runtime};

    use crate::tests::{Host, click, command, file, only, settle, texts, type_text, writing_new};
    use crate::writing::Field;
    use crate::{Unattached, attach, poll};

    /// A picture so wide and tall, as far as its first bytes say.
    fn png(width: u32, height: u32) -> OutgoingAttachment {
        let mut data = b"\x89PNG\r\n\x1a\n\0\0\0\x0dIHDR".to_vec();
        data.extend(width.to_be_bytes());
        data.extend(height.to_be_bytes());
        OutgoingAttachment { data: data.into(), ..file("", "image/png") }
    }

    /// `html` pasted after "Here: " in a new message, reading as `words` in plain text.
    fn pasted(html: &str, words: &str) -> Runtime<Host> {
        let mut rt = writing_new();
        rt.update(|host, _| {
            let id = host.dock.composers()[0].id;
            host.dock.writing_mut(id).unwrap().focus(Field::Body);
        });
        settle(&mut rt);
        type_text(&mut rt, "Here: ");
        rt.paste_content(ClipboardContent::new(words).with_html(html));
        settle(&mut rt);
        rt
    }

    /// Picture `index` of those fetched together is `read`.
    fn fetched(rt: &mut Runtime<Host>, index: usize, read: Result<OutgoingAttachment, Unattached>) {
        let batch = rt.state.fetches[0].0;
        rt.update(|host, tx| attach(host, batch, index, read, tx.clock()));
        settle(rt);
    }

    fn body(rt: &Runtime<Host>) -> &str {
        &only(rt).edit(Field::Body).text
    }

    /// The pictures the draft is set with: where each is, by what it goes, and how wide.
    fn set(rt: &Runtime<Host>) -> Vec<(&str, &str, Option<u32>)> {
        let draft = &only(rt).draft;
        let mut set = Vec::new();
        for Marked { range, mark } in &draft.formatting.marks {
            if let Mark::Picture { id, width } = mark {
                set.push((&draft.text[range.clone()], id.as_str(), *width));
            }
        }
        set
    }

    const PAGE: &str = "<p>A <img src=\"https://ore.example/cat.png\" alt=\"cat\" width=\"120\" height=\"80\"> and \
                        <b>a <img src=\"https://ore.example/dog.png\"></b> dog</p>";

    #[test]
    fn pictures_pasted_among_words_stand_where_they_were_and_come_as_they_can() {
        let mut rt = pasted(PAGE, "A and a dog");
        assert_eq!(body(&rt), "Here: A [image: cat] and a [image: image.png] dog");
        let [(_, addresses)] = rt.state.fetches.as_slice() else { panic!("one batch, not {:?}", rt.state.fetches) };
        assert_eq!(addresses, &["https://ore.example/cat.png", "https://ore.example/dog.png"]);
        assert_eq!(set(&rt), [], "the draft names no picture it doesn't hold");
        assert_eq!(only(&rt).draft.text, body(&rt), "only their names, as words");

        fetched(&mut rt, 1, Ok(png(1920, 1080)));
        assert_eq!(set(&rt), [("[image: image.png]", "ore_2_d1", Some(480))], "as wide as one goes in at");
        fetched(&mut rt, 0, Ok(png(1200, 800)));
        let both = [("[image: cat]", "ore_1_d1", Some(120)), ("[image: image.png]", "ore_2_d1", Some(480))];
        assert_eq!(set(&rt), both, "the first as wide as its page showed it");
        assert!(only(&rt).draft.formatting.marks.iter().any(|marked| marked.mark == Mark::Bold), "the words as copied");
        assert_eq!(rt.state.dock.composers().len(), 1);
        assert!(!only(&rt).awaits_files());
    }

    #[test]
    fn what_was_pasted_is_one_step_to_undo_and_comes_back_whole() {
        let mut rt = pasted(PAGE, "A and a dog");
        command(&mut rt, Key::Command('z'), false, false);
        assert_eq!(body(&rt), "Here: ");
        assert!(!only(&rt).awaits_files(), "nothing in the message waits for them");
        fetched(&mut rt, 0, Ok(png(120, 80)));
        fetched(&mut rt, 1, Err(Unattached::Unavailable));
        assert!(!texts(&rt).iter().any(|text| text.contains("Couldn’t")), "nor is one lost worth telling of");
        assert_eq!(body(&rt), "Here: ");

        command(&mut rt, Key::Command('z'), true, false);
        rt.update(|host, tx| _ = poll(host, tx.clock()));
        settle(&mut rt);
        assert_eq!(set(&rt), [("[image: cat]", "ore_1_d1", Some(120))], "the one that came");
        assert!(body(&rt).ends_with("a [image: image.png] dog"), "the other, its name");
    }

    #[test]
    fn one_that_cant_be_had_is_its_name_and_the_person_is_told_once() {
        let mut rt = pasted(PAGE, "A and a dog");
        fetched(&mut rt, 0, Err(Unattached::Unavailable));
        assert!(!texts(&rt).iter().any(|text| text.contains("Couldn’t Paste")), "not before the last has come");
        fetched(&mut rt, 1, Err(Unattached::Unavailable));
        assert!(texts(&rt).iter().any(|text| text == "Couldn’t Paste Pictures"));
        assert!(texts(&rt).iter().any(|text| text.starts_with("2 pictures couldn’t be downloaded")));
        assert_eq!(body(&rt), "Here: A [image: cat] and a [image: image.png] dog");
        assert_eq!(only(&rt).edit(Field::Body).pills().count(), 0, "words like any other");
        assert_eq!(set(&rt), []);
    }

    #[test]
    fn sending_waits_for_them_and_not_for_one_taken_out_again() {
        let mut rt = pasted(PAGE, "A and a dog");
        rt.update(|host, _| {
            let id = host.dock.composers()[0].id;
            host.dock.edit_mut(id, Field::To).unwrap().insert("ploy@ore.example");
            host.dock.writing_mut(id).unwrap().typed(Field::To, 0.0);
        });
        let id = rt.state.dock.composers()[0].id;
        assert!(rt.state.dock.ready(id).is_err(), "a picture is still to come");
        fetched(&mut rt, 0, Ok(png(120, 80)));
        assert!(rt.state.dock.ready(id).is_err());
        // The other is taken out: Backspace after it takes it whole.
        rt.update(|host, _| {
            let at = host.dock.writing(id).unwrap().edit(Field::Body).text.find(" dog").unwrap();
            host.dock.edit_mut(id, Field::Body).unwrap().set_caret(at);
        });
        rt.key(rune::KeyEvent { key: Key::Backspace, mods: rune::Mods::default() });
        settle(&mut rt);
        assert_eq!(body(&rt), "Here: A [image: cat] and a  dog");
        assert!(rt.state.dock.ready(id).is_ok());
        click(&mut rt, "composer-1-send");
        let [sent] = rt.state.sent.as_slice() else { panic!("sent") };
        assert_eq!(sent.pictures.len(), 1);
    }

    #[test]
    fn the_same_picture_twice_is_fetched_once_and_shows_at_each_size() {
        let twice = "<img src=\"https://ore.example/a.png\" width=\"40\"> or <img src=\"https://ore.example/a.png\" \
                     width=\"2000\" height=\"1000\">";
        let mut rt = pasted(twice, "or");
        assert_eq!(rt.state.fetches[0].1, ["https://ore.example/a.png"]);
        fetched(&mut rt, 0, Ok(png(2000, 1000)));
        let shown = [("[image: image.png]", "ore_1_d1", Some(40)), ("[image: image.png]", "ore_1_d1", Some(480))];
        assert_eq!(set(&rt), shown);
        assert_eq!(only(&rt).draft.pictures.len(), 1);
    }

    #[test]
    fn words_go_on_being_written_while_pictures_come() {
        let mut rt = pasted(PAGE, "A and a dog");
        type_text(&mut rt, ", both ours");
        fetched(&mut rt, 0, Ok(png(120, 80)));
        fetched(&mut rt, 1, Ok(png(120, 80)));
        assert_eq!(body(&rt), "Here: A [image: cat] and a [image: image.png] dog, both ours");
        assert_eq!(only(&rt).edit(Field::Body).focus, body(&rt).len(), "the caret where they write");
        command(&mut rt, Key::Command('z'), false, false);
        assert_eq!(body(&rt), "Here: A [image: cat] and a [image: image.png] dog", "a picture coming is no step");
        assert_eq!(set(&rt).len(), 2);
    }

    #[test]
    fn words_without_pictures_are_pasted_as_ever() {
        let mut rt = pasted("<p>Only <b>words</b></p>", "Only words");
        assert_eq!(body(&rt), "Here: Only words");
        assert!(rt.state.fetches.is_empty());
        command(&mut rt, Key::Command('z'), false, false);
        assert_eq!(body(&rt), "Here: ");
    }
}
