use super::*;

#[test]
fn a_batch_writes_each_request_as_http_named_by_its_place() {
    let items = [
        Item::get("/gmail/v1/users/me/messages/a?format=full".to_owned(), 60),
        Item::post("/gmail/v1/users/me/messages/b/modify".to_owned(), br#"{"addLabelIds":["STARRED"]}"#.to_vec(), 5),
    ];
    let written = String::from_utf8(write(&[&items[0], &items[1]], "B")).unwrap();
    assert_eq!(
        written,
        "--B\r\n\
         Content-Type: application/http\r\n\
         Content-ID: <0>\r\n\
         \r\n\
         GET /gmail/v1/users/me/messages/a?format=full HTTP/1.1\r\n\
         \r\n\
         \r\n\
         --B\r\n\
         Content-Type: application/http\r\n\
         Content-ID: <1>\r\n\
         \r\n\
         POST /gmail/v1/users/me/messages/b/modify HTTP/1.1\r\n\
         Content-Type: application/json\r\n\
         Content-Length: 27\r\n\
         \r\n\
         {\"addLabelIds\":[\"STARRED\"]}\r\n\
         --B--\r\n"
    );
}

#[test]
fn answers_are_matched_to_their_requests_whatever_order_they_come_in() {
    let body = "--batch_x\r\n\
                Content-Type: application/http\r\n\
                Content-ID: <response-1>\r\n\
                \r\n\
                HTTP/1.1 404 Not Found\r\n\
                Content-Type: application/json; charset=UTF-8\r\n\
                \r\n\
                {\"error\":{\"code\":404}}\r\n\
                --batch_x\r\n\
                Content-Type: application/http\r\n\
                Content-ID: <response-0>\r\n\
                \r\n\
                HTTP/1.1 200 OK\r\n\
                Content-Type: application/json; charset=UTF-8\r\n\
                Vary: Origin\r\n\
                \r\n\
                {\"id\":\"a\"}\r\n\
                --batch_x--\r\n";
    let answers = read("multipart/mixed; boundary=batch_x", body.as_bytes(), 2).unwrap();
    assert_eq!(
        answers,
        [
            Answer { status: 200, body: br#"{"id":"a"}"#.to_vec() },
            Answer { status: 404, body: br#"{"error":{"code":404}}"#.to_vec() },
        ]
    );
}

#[test]
fn an_answer_with_no_body_is_read_as_empty() {
    let body = "--b\r\nContent-ID: <response-0>\r\n\r\nHTTP/1.1 204 No Content\r\n\r\n\r\n--b--\r\n";
    assert_eq!(
        read("multipart/mixed; boundary=b", body.as_bytes(), 1).unwrap(),
        [Answer { status: 204, body: vec![] }]
    );
}

#[test]
fn a_batch_missing_an_answer_or_not_multipart_is_garbled() {
    let one = "--b\r\nContent-ID: <response-0>\r\n\r\nHTTP/1.1 200 OK\r\n\r\n{}\r\n--b--\r\n";
    assert!(matches!(read("multipart/mixed; boundary=b", one.as_bytes(), 2), Err(ServerError::Garbled(_))));
    assert!(matches!(read("application/json", b"{}", 1), Err(ServerError::Garbled(_))));
    let unnamed = "--b\r\n\r\nHTTP/1.1 200 OK\r\n\r\n{}\r\n--b--\r\n";
    assert!(matches!(read("multipart/mixed; boundary=b", unnamed.as_bytes(), 1), Err(ServerError::Garbled(_))));
}

#[test]
fn a_boundary_is_one_no_content_holds() {
    assert_eq!(boundary(&[b"hello"]), "=_ore_batch_0");
    assert_eq!(boundary(&[b"x =_ore_batch_0 y", b"=_ore_batch_1"]), "=_ore_batch_2");
}

#[test]
fn parts_are_written_between_their_boundaries() {
    let parts = [
        Part { fields: vec![("Content-Type", "application/json".to_owned())], content: b"{}" },
        Part { fields: vec![("Content-Type", "message/rfc822".to_owned())], content: b"Subject: Hi\r\n\r\nBody" },
    ];
    assert_eq!(
        String::from_utf8(multipart(&parts, "B")).unwrap(),
        "--B\r\nContent-Type: application/json\r\n\r\n{}\r\n\
         --B\r\nContent-Type: message/rfc822\r\n\r\nSubject: Hi\r\n\r\nBody\r\n--B--\r\n"
    );
}
