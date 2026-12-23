use super::*;

#[test]
fn a_picture_shows_at_its_own_size_within_what_a_composer_shows() {
    assert_eq!(fitted([200, 100]), Some([200.0, 100.0]));
    assert_eq!(fitted([960, 480]), Some([480.0, 240.0]), "wide: narrowed to fit");
    assert_eq!(fitted([300, 1200]), Some([120.0, 480.0]), "tall: shortened to fit");
    assert_eq!(fitted([0, 10]), None);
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
        let set = draft.formatting.marks.iter().find(|marked| marked.mark == Mark::Picture("ore_1_d1".to_owned()));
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
        assert!(draft.pictures.is_empty() && draft.pictures_lacking().is_empty());
    }
}
