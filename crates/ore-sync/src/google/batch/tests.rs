use super::*;

fn answered(status: u16, body: &[u8]) -> Response {
    Response { status, content_type: None, retry_after: None, body: body.to_vec() }
}

#[test]
fn a_batch_writes_each_request_as_http_named_by_its_place() {
    let items = [
        Item::get("/gmail/v1/users/me/messages/a?format=full".to_owned(), 60),
        Item::get("/gmail/v1/users/me/messages/b?format=minimal&fields=id".to_owned(), 20),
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
         GET /gmail/v1/users/me/messages/b?format=minimal&fields=id HTTP/1.1\r\n\
         \r\n\
         \r\n\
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
    assert_eq!(answers, [answered(200, br#"{"id":"a"}"#), answered(404, br#"{"error":{"code":404}}"#),]);
}

#[test]
fn an_answer_with_no_body_is_read_as_empty() {
    let body = "--b\r\nContent-ID: <response-0>\r\n\r\nHTTP/1.1 204 No Content\r\n\r\n\r\n--b--\r\n";
    assert_eq!(read("multipart/mixed; boundary=b", body.as_bytes(), 1).unwrap(), [answered(204, b"")]);
}

#[test]
fn a_batch_missing_an_answer_or_not_multipart_cant_be_read() {
    let one = "--b\r\nContent-ID: <response-0>\r\n\r\nHTTP/1.1 200 OK\r\n\r\n{}\r\n--b--\r\n";
    assert!(read("multipart/mixed; boundary=b", one.as_bytes(), 2).is_none());
    assert!(read("application/json", b"{}", 1).is_none());
    let unnamed = "--b\r\n\r\nHTTP/1.1 200 OK\r\n\r\n{}\r\n--b--\r\n";
    assert!(read("multipart/mixed; boundary=b", unnamed.as_bytes(), 1).is_none());
}

#[test]
fn a_boundary_is_one_no_request_holds() {
    let item = |path: &str| Item::get(path.to_owned(), 1);
    assert_eq!(boundary(&[&item("/hello")]), "=_ore_batch_0");
    assert_eq!(boundary(&[&item("/x=_ore_batch_0y"), &item("/=_ore_batch_1")]), "=_ore_batch_2");
}
