use ore_core::{Address, Category, Flags, RemoteMailboxId};
use ore_mime::message::ParsedMessage;

use super::*;
use crate::gmail::api::read;
use crate::gmail::labels::Label;
use crate::gmail::testing::{self, Gmail};

/// A message as Gmail describes it for a list: a text in two versions and a file.
const PLAN: &str = r#"{
  "id": "18c1",
  "threadId": "18c0",
  "labelIds": ["INBOX", "UNREAD", "IMPORTANT", "CATEGORY_PERSONAL", "Label_1"],
  "snippet": "Here&#39;s the plan &amp; the file",
  "internalDate": "1796630400000",
  "payload": {
    "partId": "",
    "mimeType": "multipart/mixed",
    "filename": "",
    "headers": [
      { "name": "From", "value": "Ploy Srisuk <ploy@example.com>" },
      { "name": "To", "value": "me@gmail.com" },
      { "name": "Subject", "value": "Plan" },
      { "name": "Message-ID", "value": "<plan@example.com>" },
      { "name": "In-Reply-To", "value": "<kickoff@example.com>" },
      { "name": "Content-Type", "value": "multipart/mixed; boundary=\"b1\"" }
    ],
    "body": { "size": 0 },
    "parts": [
      {
        "partId": "0",
        "mimeType": "multipart/alternative",
        "filename": "",
        "headers": [{ "name": "Content-Type", "value": "multipart/alternative; boundary=\"b2\"" }],
        "body": { "size": 0 },
        "parts": [
          { "partId": "0.0", "mimeType": "text/plain", "filename": "", "headers": [], "body": { "size": 30 } },
          { "partId": "0.1", "mimeType": "text/html", "filename": "", "headers": [], "body": { "size": 60 } }
        ]
      },
      {
        "partId": "1",
        "mimeType": "application/pdf",
        "filename": "plan.pdf",
        "headers": [
          { "name": "Content-Type", "value": "application/pdf; name=\"plan.pdf\"" },
          { "name": "Content-Disposition", "value": "attachment; filename=\"plan.pdf\"" }
        ],
        "body": { "attachmentId": "ANGjdJ8", "size": 48213 }
      }
    ]
  }
}"#;

fn places() -> Places {
    let label = |id: &str, kind: &str| Label { id: id.to_owned(), name: id.to_owned(), kind: kind.to_owned() };
    Places::of(&[label("INBOX", "system"), label("IMPORTANT", "system"), label("Label_1", "user")])
}

#[test]
fn a_message_is_listed_from_what_gmail_says_of_it() {
    let message: Message = read(PLAN.as_bytes()).unwrap();
    let header = header(&message, &places()).unwrap();
    assert_eq!(header.reference, RemoteRef::new("18c1"));
    assert_eq!(header.from, Address::new("Ploy Srisuk", "ploy@example.com"));
    assert_eq!(header.to, [Address::new("", "me@gmail.com")]);
    assert_eq!(header.subject, "Plan");
    assert_eq!(header.preview, "Here's the plan & the file");
    assert_eq!(header.received, Timestamp::from_second(1_796_630_400).unwrap());
    assert_eq!(header.message_id.as_deref(), Some("plan@example.com"));
    assert_eq!(header.in_reply_to.as_deref(), Some("kickoff@example.com"));
    assert_eq!(header.thread_hint.as_deref(), Some("18c0"));
    assert_eq!(header.mailboxes, ["INBOX", "IMPORTANT", "Label_1"].map(RemoteMailboxId::new));
    assert_eq!(header.flags, Flags::empty());
    let [file] = header.attachments.listed() else { panic!("{:?}", header.attachments) };
    assert_eq!((file.part.as_str(), file.name.as_str(), file.size, file.inline), ("2", "plan.pdf", 48_213, false));
}

#[test]
fn a_header_field_with_nothing_in_it_keeps_no_message_from_being_listed() {
    // Google leaves out of its answers what is empty.
    let subject = r#"{ "name": "Subject", "value": "Plan" }"#;
    assert!(PLAN.contains(subject));
    let message: Message = read(PLAN.replace(subject, r#"{ "name": "Subject" }"#).as_bytes()).unwrap();
    let header = header(&message, &places()).unwrap();
    assert_eq!((header.subject.as_str(), header.from.email.as_str()), ("", "ploy@example.com"));
}

#[test]
fn gmails_category_for_a_message_stands_in_place_of_ores_guess() {
    let mut message: Message = read(PLAN.as_bytes()).unwrap();
    assert_eq!(header(&message, &places()).unwrap().category, Category::Primary, "CATEGORY_PERSONAL");
    message.label_ids = ["INBOX", "CATEGORY_UPDATES"].map(str::to_owned).to_vec();
    assert_eq!(header(&message, &places()).unwrap().category, Category::Updates, "though a person wrote it");
    let payload = message.payload.as_mut().unwrap();
    payload.headers.iter_mut().find(|field| field.name == "From").unwrap().value = "no-reply@shop.example".to_owned();
    message.label_ids = vec!["INBOX".to_owned()];
    assert_eq!(header(&message, &places()).unwrap().category, Category::Primary, "though a machine sent it");
}

#[test]
fn a_message_gmail_says_nothing_of_when_it_came_is_garbled() {
    let message = Message { id: "m".to_owned(), ..Message::default() };
    assert!(matches!(header(&message, &Places::default()), Err(ServerError::Garbled(_))));
}

#[test]
fn a_message_lists_the_same_as_it_does_read_whole() {
    let source = b"From: Mika <mika@example.com>\r\nTo: me@gmail.com\r\nSubject: Photos\r\n\
        Message-ID: <photos@example.com>\r\nContent-Type: multipart/mixed; boundary=\"outer\"\r\n\r\n\
        --outer\r\nContent-Type: multipart/related; boundary=\"inner\"\r\n\r\n\
        --inner\r\nContent-Type: text/html; charset=utf-8\r\n\r\n<p>Look <img src=\"cid:sea@x\"></p>\r\n\
        --inner\r\nContent-Type: image/png\r\nContent-ID: <sea@x>\r\nContent-Transfer-Encoding: base64\r\n\r\niVBORw0KGgo=\r\n\
        --inner--\r\n\
        --outer\r\nContent-Type: text/calendar; method=REQUEST\r\nContent-Disposition: attachment; filename=\"invite.ics\"\r\n\r\n\
        BEGIN:VCALENDAR\r\nEND:VCALENDAR\r\n\
        --outer--\r\n";
    let gmail = Gmail::new();
    let id = gmail.put(source, &["INBOX"], Timestamp::from_second(1_796_630_400).unwrap());
    let api = testing::account(&gmail).api;
    let message: Message = api.get(&format!("/messages/{id}?format=full"), cost::MESSAGE).unwrap().unwrap();
    let listed = header(&message, &Places::default()).unwrap();
    let whole = ParsedMessage::parse(source).listed(RemoteRef::new(id.as_str()), listed.received);
    assert_eq!(listed.attachments, whole.attachments);
    assert_eq!((listed.from, listed.subject), (whole.from, whole.subject));
    assert_eq!(listed.flags, Flags::SEEN);
    assert_eq!(listed.size, Some(source.len() as u64), "as Gmail reckons it");
}

#[test]
fn a_list_asks_for_everything_but_the_bodies() {
    let fields = header_fields();
    assert!(fields.starts_with(
        "id,threadId,labelIds,snippet,internalDate,sizeEstimate,payload(mimeType,filename,headers,body/size,parts("
    ));
    assert_eq!(fields.matches("parts(").count(), DEPTH);
    assert!(!fields.contains("data"));
}
