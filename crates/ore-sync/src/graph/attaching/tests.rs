use ore_core::{OutgoingAttachment, RemoteRef};
use ore_net::FetchError;

use super::{CHUNK, attach};
use crate::graph::testing::{Graph, UPLOADS, account, at, message};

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

    attach(&account(&graph).api, &RemoteRef::new(draft.as_str()), &file(10)).unwrap();

    let files = graph.files_of(&draft).unwrap();
    assert_eq!((files[0].name.as_str(), files[0].content_type.as_str()), ("รายงาน.pdf", "application/pdf"));
    assert_eq!(files[0].data, file(10).data.to_vec());
    assert_eq!(graph.asked().len(), 1);
}

#[test]
fn a_large_file_goes_through_an_upload_session_a_piece_at_a_time() {
    let graph = Graph::new();
    let draft = graph.put(&message("me@outlook.com", "Draft", "d@x"), "f-drafts", at(0));
    let size = 2 * CHUNK + 5;

    attach(&account(&graph).api, &RemoteRef::new(draft.as_str()), &file(size)).unwrap();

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
            format!("bytes 0-{}/{size}", CHUNK - 1),
            format!("bytes {CHUNK}-{}/{size}", 2 * CHUNK - 1),
            format!("bytes {}-{last}/{size}", 2 * CHUNK),
        ]
    );
}

#[test]
fn a_file_that_fails_to_go_says_why() {
    let graph = Graph::new();
    let draft = graph.put(&message("me@outlook.com", "Draft", "d@x"), "f-drafts", at(0));
    graph.cut_off_at(UPLOADS, FetchError::Unanswered("reset".to_owned()));

    let attached = attach(&account(&graph).api, &RemoteRef::new(draft.as_str()), &file(CHUNK + 1));

    assert!(matches!(attached, Err(ore_core::ServerError::Unavailable(_))), "{attached:?}");
    assert_eq!(graph.files_of(&draft), Some(Vec::new()));
}
