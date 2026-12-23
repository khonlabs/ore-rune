use ore_core::{InlineImage, OutgoingAttachment, RemoteRef};
use ore_net::FetchError;

use super::{LEAST_UPLOAD, MOST_INLINE, Part, attach, picture_name};
use crate::graph::testing::{Failure, Graph, UPLOADS, account, at, message};
use crate::graph::uploading::PIECE;

fn file(size: usize) -> OutgoingAttachment {
    let data: Vec<u8> = (0..size).map(|n| (n % 253) as u8).collect();
    OutgoingAttachment {
        name: "รายงาน.pdf".to_owned(), mime_type: "application/pdf".to_owned(), data: data.into()
    }
}

#[test]
fn a_small_file_goes_in_one_request() {
    let graph = Graph::new();
    let draft = graph.put(&message("me@outlook.com", "Draft", "d@x"), "f-drafts", at(0));

    attach(&account(&graph).api, &RemoteRef::new(draft.as_str()), &Part::File(file(10))).unwrap();

    let files = graph.files_of(&draft).unwrap();
    assert_eq!((files[0].name.as_str(), files[0].content_type.as_str()), ("รายงาน.pdf", "application/pdf"));
    assert_eq!(files[0].data, file(10).data.to_vec());
    assert_eq!(graph.asked().len(), 1);
}

#[test]
fn a_large_file_goes_through_an_upload_session_a_piece_at_a_time() {
    let graph = Graph::new();
    let draft = graph.put(&message("me@outlook.com", "Draft", "d@x"), "f-drafts", at(0));
    let size = 2 * PIECE + 5;

    attach(&account(&graph).api, &RemoteRef::new(draft.as_str()), &Part::File(file(size))).unwrap();

    assert_eq!(graph.files_of(&draft).unwrap()[0].data, file(size).data.to_vec());
    let ranges: Vec<String> = graph
        .asked()
        .iter()
        .filter(|request| request.url.starts_with(UPLOADS))
        .map(|request| request.headers.iter().find(|(name, _)| *name == "Content-Range").unwrap().1.clone())
        .collect();
    let last = size - 1;
    assert_eq!(
        ranges,
        vec![
            format!("bytes 0-{}/{size}", PIECE - 1),
            format!("bytes {PIECE}-{}/{size}", 2 * PIECE - 1),
            format!("bytes {}-{last}/{size}", 2 * PIECE),
        ]
    );
}

#[test]
fn a_file_too_small_for_an_upload_session_and_large_for_a_message_goes_too() {
    let graph = Graph::new();
    let draft = graph.put(&message("me@outlook.com", "Draft", "d@x"), "f-drafts", at(0));
    // Outlook takes files “under 3 MB” in one request and larger ones in a session, and says not
    // which megabytes it counts in.
    for size in [MOST_INLINE + 1, LEAST_UPLOAD - 1_000, LEAST_UPLOAD] {
        attach(&account(&graph).api, &RemoteRef::new(draft.as_str()), &Part::File(file(size))).unwrap();
        assert_eq!(graph.files_of(&draft).unwrap().last().unwrap().data.len(), size);
    }
}

#[test]
fn a_file_that_fails_to_go_says_why() {
    let graph = Graph::new();
    let draft = graph.put(&message("me@outlook.com", "Draft", "d@x"), "f-drafts", at(0));
    graph.fail(Failure::cut_off(FetchError::Unanswered("reset".to_owned())).at(UPLOADS));

    let attached = attach(&account(&graph).api, &RemoteRef::new(draft.as_str()), &Part::File(file(PIECE + 1)));

    assert!(matches!(attached, Err(ore_core::ServerError::Unavailable(_))), "{attached:?}");
    assert_eq!(graph.files_of(&draft), Some(Vec::new()));
}

#[test]
fn a_picture_is_shown_by_its_content_id_however_it_goes() {
    let graph = Graph::new();
    let draft = graph.put(&message("me@outlook.com", "Draft", "d@x"), "f-drafts", at(0));

    for size in [10, PIECE] {
        let picture =
            InlineImage { content_id: "p1@ore".to_owned(), mime_type: "image/png".to_owned(), data: file(size).data };
        attach(&account(&graph).api, &RemoteRef::new(draft.as_str()), &Part::Picture(picture)).unwrap();
    }

    let files = graph.files_of(&draft).unwrap();
    assert_eq!(files.iter().map(|file| file.data.len()).collect::<Vec<_>>(), [10, PIECE]);
    for file in files {
        assert_eq!((file.name.as_str(), file.content_type.as_str()), ("image.png", "image/png"));
        assert_eq!(file.shown_as.as_deref(), Some("p1@ore"));
    }
}

#[test]
fn a_picture_is_named_for_its_kind() {
    assert_eq!(picture_name("image/jpeg"), "image.jpeg");
    assert_eq!(picture_name("image/svg+xml"), "image.svg");
    assert_eq!(picture_name("application/octet-stream"), "image");
}
