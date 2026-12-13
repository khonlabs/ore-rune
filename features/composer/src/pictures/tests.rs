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
