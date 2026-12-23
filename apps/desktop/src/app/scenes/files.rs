//! Mail that came with files: one, several, more than show at once; in a chat's bubble; and not
//! listed yet; and a picture a message carries, in its page.

use ore_core::chat::ConversationView;
use ore_core::document::ImageSource;
use ore_core::{
    Attachment, Attachments, Body, Header, MailboxRole, MessageId, NewMessage, RemoteMailboxId, RemoteRef, Scope,
    ServerError, fixture,
};
use ore_feature_reader as reader;
use ore_feature_settings::Choice;
use ore_mime::message::ParsedMessage;
use ore_ui::format;
use ore_ui::prose::TextScale;
use rune::PointerPress;

use super::super::App;
use super::super::sync::demo;
use super::{Here, scene_demo_account_on, scene_demo_reading, scene_reading};

/// What people send each other for a meeting: names long and short, in Thai and not, one of them
/// not the kind of file it says. Each with its type and its size in bytes.
const FILES: [(&str, &str, u64); 10] = [
    ("ใบเสนอราคา.pdf", "application/pdf", 81_233),
    ("รายงานผลการดำเนินงานประจำไตรมาสที่ 3 ปี 2569 ฉบับที่ 2.pdf", "application/pdf", 4_812_331),
    ("งบประมาณ 2570.xlsx", "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet", 233_112),
    ("IMG_4021.HEIC", "image/heic", 2_100_334),
    ("Scan_20260914_103355.pdf", "application/pdf", 1_100_334),
    ("Consulting agreement, information systems (final, signed by both parties).docx", "application/msword", 98_233),
    ("site-plan.dwg", "application/octet-stream", 14_100_334),
    ("รูปหน้างาน.zip", "application/zip", 24_100_334),
    ("minutes.txt", "text/plain", 1_233),
    ("agenda", "application/octet-stream", 12_003),
];

const SUBJECT: &str = "เอกสารประกอบการประชุม";
const TEXT: &str = "เรียนทุกท่าน\n\nส่งเอกสารประกอบการประชุมตามแนบค่ะ\n\nขอบคุณค่ะ";

pub(super) fn one(s: &mut App) {
    carrying(s, 1);
}

pub(super) fn ten(s: &mut App) {
    carrying(s, 10);
}

pub(super) fn forty(s: &mut App) {
    carrying(s, 40);
}

pub(super) fn forty_shown(s: &mut App) {
    let message = carrying(s, 40);
    s.reader.turn_files(message);
}

pub(super) fn ten_larger(s: &mut App) {
    carrying(s, 10);
    s.scale_text(TextScale::nearest(150));
}

pub(super) fn in_a_bubble(s: &mut App) {
    s.make_choice(Choice::ConversationView(ConversationView::Chat));
    carrying(s, 10);
}

/// A message to the demo account whose server says only that it has files, as Outlook's does, and
/// can't be reached for the message itself.
pub(super) fn offline(s: &mut App) {
    let server = demo::server(&demo::account());
    let source = format!(
        "From: Ploy Srisuk <ploy@ore.example>\r\nTo: Nok Chaiyo <nok@demo.example>\r\nSubject: {SUBJECT}\r\n\
         MIME-Version: 1.0\r\nContent-Type: text/plain; charset=utf-8\r\n\r\n{TEXT}\r\n"
    );
    let listed = ParsedMessage::parse(source.as_bytes()).listed(RemoteRef::new("with-files"), format::now());
    server.put(Header {
        mailboxes: vec![RemoteMailboxId::new("INBOX")],
        attachments: Attachments::Unlisted { files: true },
        ..listed
    });
    let unreachable = ServerError::Unavailable("The server can’t be reached.".to_owned());
    scene_demo_account_on(s, &server, Some(unreachable), Here::Newest);
    scene_demo_reading(s, MailboxRole::Inbox, SUBJECT);
}

/// The menu of the picture the newest message in the work inbox shows in its page.
pub(super) fn picture_menu(s: &mut App) {
    scene_reading(s, fixture::WORK_INBOX);
    let Some(message) = s.selection.open().and_then(|open| s.store.message(open)) else { return };
    let shown = message.attachments.listed().iter().find_map(|part| part.content_id.clone()).map(ImageSource::Attached);
    reader::open_on_message(s, message.id, shown.as_ref(), PointerPress { x: 900.0, y: 560.0 });
}

/// A message in the work inbox with `count` files, open.
fn carrying(s: &mut App, count: usize) -> MessageId {
    let work = Scope::Mailbox(fixture::WORK_INBOX);
    let newest = s.store.messages_in(work).first().and_then(|&id| s.store.message(id)).cloned();
    let newest = newest.unwrap_or_else(|| panic!("the demo's work inbox is empty"));
    let files = (0..count).map(|n| {
        let (name, mime_type, size) = FILES[n % FILES.len()];
        let name = if n < FILES.len() { name.to_owned() } else { format!("{} {name}", n / FILES.len() + 1) };
        Attachment { part: (n + 2).to_string(), name, mime_type: mime_type.to_owned(), size, ..Attachment::default() }
    });
    let message = NewMessage {
        subject: SUBJECT.to_owned(),
        preview: TEXT.split_whitespace().collect::<Vec<_>>().join(" "),
        received: format::now(),
        attachments: files.collect(),
        message_id: Some("with-files@ore.example".to_owned()),
        in_reply_to: None,
        references: Vec::new(),
        thread_hint: None,
        ..NewMessage::from(newest)
    };
    let kept = s.store.ingest(message).and_then(|id| s.store.set_body(id, Body::text(TEXT)).map(|()| id));
    let id = kept.unwrap_or_else(|err| panic!("the message doesn’t fit the demo: {err}"));
    s.open_scope(work);
    s.open_message(id);
    id
}
