use super::*;
use crate::transfer::encode_base64_lines;

const REPORT: &str = "From: Maya <maya@x.com>\r\n\
To: me@icloud.com\r\n\
Subject: =?UTF-8?B?4Lij4Liy4Lii4LiH4Liy4LiZ?= Q3\r\n\
Date: Fri, 16 Oct 2026 09:30:00 +0700 (ICT)\r\n\
Message-ID: <m1@x>\r\n\
Content-Type: multipart/mixed; boundary=\"b\"\r\n\
\r\n\
--b\r\n\
Content-Type: text/plain; charset=utf-8\r\n\
\r\n\
Numbers attached.\r\n\
\r\n\
> earlier thread\r\n\
--b\r\n\
Content-Type: application/pdf; name=\"=?UTF-8?B?4Lij4Liy4Lii4LiH4Liy4LiZ?=.pdf\"\r\n\
Content-Disposition: attachment; filename*=UTF-8''Invoice%E2%80%AEfdp.command\r\n\
Content-Transfer-Encoding: base64\r\n\
\r\n\
JVBERi0x\r\n\
LjQ=\r\n\
--b\r\n\
Content-Type: text/calendar; method=REQUEST\r\n\
\r\n\
BEGIN:VCALENDAR\r\n\
END:VCALENDAR\r\n\
--b--\r\n";

#[test]
fn summarizes_the_header_fields() {
    let summary = ParsedMessage::parse(REPORT.as_bytes()).summary();
    assert_eq!(summary.subject, "รายงาน Q3");
    assert_eq!(summary.from, [Address::new("Maya", "maya@x.com")]);
    assert_eq!(summary.to, [Address::new("", "me@icloud.com")]);
    assert_eq!(summary.date.map(|date| date.as_second()), Some(1_792_117_800));
    assert_eq!(summary.message_id.as_deref(), Some("m1@x"));
    assert!(summary.likely_has_attachments);
    assert_eq!(summary.draft_id, None);
}

#[test]
fn a_header_written_twice_names_everyone_in_both() {
    let summary = HeaderSummary::of_message(
        b"From: maya@x.com\r\nFrom: forged@y.com\r\nTo: me@x.com\r\nTo: Anan <anan@x.com>\r\nCc: a@x.com\r\n\
          CC: b@x.com, c@x.com\r\nReply-To: one@x.com\r\nReply-To: two@x.com\r\nReferences: <1@x>\r\n\
          References: <2@x> <3@x>\r\n\r\n",
    );
    let emails = |list: &[Address]| list.iter().map(|person| person.email.clone()).collect::<Vec<_>>();
    assert_eq!(emails(&summary.to), ["me@x.com", "anan@x.com"]);
    assert_eq!(emails(&summary.cc), ["a@x.com", "b@x.com", "c@x.com"]);
    assert_eq!(emails(&summary.reply_to), ["one@x.com", "two@x.com"]);
    assert_eq!(summary.references, ["1@x", "2@x", "3@x"]);
    assert_eq!(emails(&summary.from), ["maya@x.com"], "whom it is from is the first's to say, as servers check it");
}

#[test]
fn a_decoded_line_break_never_reaches_the_subject() {
    let summary = HeaderSummary::of_message(b"Subject: =?UTF-8?Q?a=0D=0Ab?=\r\n\r\n");
    assert_eq!(summary.subject, "a  b");
}

#[test]
fn how_a_message_was_sent_is_read_from_its_list_and_bulk_fields() {
    let traits = |fields: &str| HeaderSummary::of_message(format!("From: a@x.com\r\n{fields}\r\n").as_bytes()).traits;
    assert_eq!(traits(""), Traits::default(), "a person’s mail says none of it");
    let group = traits("List-Id: <rust.lists.example>\r\nList-Post: <mailto:rust@lists.example>\r\n");
    assert!(group.discussion && group.bulk && !group.automated);
    let announcements = traits("List-Id: <news.example>\r\nList-Post: NO (posting not allowed)\r\n");
    assert!(!announcements.discussion && announcements.bulk, "a list no one writes to");
    assert!(traits("List-Unsubscribe: <https://x.com/leave>\r\n").bulk);
    assert!(traits("Precedence: Bulk\r\n").bulk && traits("Precedence: list\r\n").bulk);
    assert!(!traits("Precedence: first-class\r\n").bulk);
    assert!(traits("Auto-Submitted: auto-generated\r\n").automated);
    assert!(!traits("Auto-Submitted: no\r\n").automated, "a person sent it");
}

#[test]
fn a_message_comes_in_as_the_category_its_sending_says() {
    let listed =
        |source: &str| ParsedMessage::parse(source.as_bytes()).listed(RemoteRef::new("1"), Timestamp::UNIX_EPOCH);
    let person = listed("From: Ploy <ploy@ore.example>\r\nSubject: Lunch?\r\n\r\nFriday?\r\n");
    assert_eq!(person.category, ore_core::Category::Primary);
    let offer = listed(
        "From: Shop <hello@shop.example>\r\nSubject: 30% off today\r\nList-Unsubscribe: <https://shop.example/x>\r\n\r\nDeals\r\n",
    );
    assert_eq!(offer.category, ore_core::Category::Promotions);
    let forum = listed(
        "From: Mika <mika@ore.example>\r\nSubject: Re: async traits\r\nList-Post: <mailto:rust@lists.example>\r\n\r\nYes\r\n",
    );
    assert_eq!(forum.category, ore_core::Category::Forums);
}

/// The summary read from the header block alone is the one the whole message gives.
/// RFC 5322 §4.5.3: several To or Cc fields are one, so a reply to all misses no one. Whom it is from
/// is the first field's to say: a second is most often someone pretending.
#[test]
fn several_recipient_fields_read_as_one() {
    let summary = HeaderSummary::of_message(
        b"From: a@x.com\r\nTo: b@x.com\r\nCc: c@x.com, d@x.com\r\nTo: e@x.com\r\ncc: f@x.com\r\nFrom: z@x.com\r\n\r\n",
    );
    let emails = |list: &[Address]| list.iter().map(|address| address.email.clone()).collect::<Vec<_>>();
    assert_eq!(emails(&summary.to), ["b@x.com", "e@x.com"]);
    assert_eq!(emails(&summary.cc), ["c@x.com", "d@x.com", "f@x.com"]);
    assert_eq!(emails(&summary.from), ["a@x.com"]);
}

#[test]
fn the_header_block_alone_gives_the_same_summary() {
    let file = encode_base64_lines(&vec![7; 1 << 20]);
    let draft = format!(
        "From: A <a@x.com>\r\nTo: b@x.com, C <c@x.com>\r\nCc: d@x.com\r\nSubject: =?UTF-8?B?4Lib4Lij4Liw4LiK4Li44Lih?=\r\n\
         Message-ID: <m1@x>\r\nX-Google-Original-Message-ID: <ours@x>\r\nIn-Reply-To: <m0@x>\r\nReferences: <r@x> <m0@x>\r\nX-Ore-Draft-ID: draft-1\r\n\
         Content-Type: multipart/mixed; boundary=b\r\n\r\n--b\r\nContent-Type: text/plain\r\n\r\nHi\r\n--b\r\n\
         Content-Type: application/octet-stream\r\nContent-Transfer-Encoding: base64\r\n\r\n{file}\r\n--b--\r\n"
    );
    let messages = [
        draft.as_str(),
        "Subject: bare LF\nTo: x@y.com\n  (folded)\n\nX-Ore-Draft-ID: not-a-header\nbody\n",
        "Subject: mixed\r\nTo: x@y.com\n\r\nX-Ore-Draft-ID: still-body\r\n",
        "\r\nSubject: in the body, since the message starts with an empty line\r\n",
        "\nSubject: same with LF\n",
        "Subject: no body at all\r\nTo: x@y.com",
        "",
    ];
    for message in messages {
        let summary = HeaderSummary::of_message(message.as_bytes());
        assert_eq!(summary, ParsedMessage::parse(message.as_bytes()).summary(), "{message:.80}");
    }
    let summary = HeaderSummary::of_message(draft.as_bytes());
    assert_eq!(summary.draft_id.as_deref(), Some("draft-1"));
    assert_eq!(summary.to.iter().map(|to| to.email.as_str()).collect::<Vec<_>>(), ["b@x.com", "c@x.com"]);
    assert_eq!(summary.message_id.as_deref(), Some("m1@x"));
    assert_eq!(summary.original_message_id.as_deref(), Some("ours@x"));
    assert_eq!(summary.in_reply_to.as_deref(), Some("m0@x"));
    assert_eq!(summary.references, ["r@x", "m0@x"]);
    assert_eq!(HeaderSummary::of_message(messages[1].as_bytes()).draft_id, None);
    assert_eq!(HeaderSummary::of_message(messages[2].as_bytes()).draft_id, None);
    assert_eq!(HeaderSummary::of_message(messages[3].as_bytes()), HeaderSummary::default());
}

/// What the store keeps: the body, a preview without the quoted thread, and files under names safe
/// to show and save.
#[test]
fn content_is_what_the_store_keeps() {
    let message = ParsedMessage::parse(REPORT.as_bytes());
    let content = message.content();
    assert_eq!(content.body.text.as_deref(), Some("Numbers attached.\r\n\r\n> earlier thread"));
    assert_eq!(content.body.html, None);
    assert_eq!(content.body.plain, "Numbers attached.\r\n\r\n> earlier thread");
    assert_eq!(content.preview, "Numbers attached.");
    let files: Vec<(&str, &str, &str, u64)> =
        content.attachments.iter().map(|a| (a.part.as_str(), a.name.as_str(), a.mime_type.as_str(), a.size)).collect();
    // The extended name wins over the plain one, its bidi override removed; a bare invitation gets
    // a name that opens it.
    assert_eq!(files, [("2", "Invoicefdp.command", "application/pdf", 8), ("3", "invite.ics", "text/calendar", 30)]);
    assert!(content.attachments.iter().all(|a| !a.inline && a.content_id.is_none()));
    // What each was sent as, where cleaning changed it, and the bytes of each, decoded.
    let sent_as: Vec<Option<&str>> = content.attachments.iter().map(|a| a.sent_as.as_deref()).collect();
    assert_eq!(sent_as, [Some("Invoice[U+202E]fdp.command"), None]);
    let parts: Vec<(&str, usize)> = content.files.iter().map(|f| (f.part.as_str(), f.data.len())).collect();
    assert_eq!(parts, [("2", 8), ("3", 30)]);
}

/// A server in memory lists a message from its source: what the list shows of it is what the
/// message gives once downloaded, so the store never finds it changed.
#[test]
fn a_message_is_listed_as_its_content_gives_it() {
    let message = ParsedMessage::parse(REPORT.as_bytes());
    let received = Timestamp::from_second(1_792_118_000).unwrap();
    let header = message.listed(RemoteRef::new("r1"), received);
    let content = message.content();
    assert_eq!((header.reference.as_str(), header.received), ("r1", received));
    assert_eq!(header.from, Address::new("Maya", "maya@x.com"));
    assert_eq!(header.to, [Address::new("", "me@icloud.com")]);
    assert_eq!(header.subject, "รายงาน Q3");
    assert_eq!(header.message_id.as_deref(), Some("m1@x"));
    assert_eq!((header.preview, header.attachments), (content.preview, content.attachments.into()));
    // Where it is filed, its flags and conversation are the server's own.
    assert!(header.mailboxes.is_empty() && header.flags.is_empty() && header.thread_hint.is_none());
}

/// A message no one signed is listed from no one, not left out.
#[test]
fn a_message_from_no_one_is_listed_from_an_empty_address() {
    let source = b"Subject: Hi\r\nIn-Reply-To: <a@x>\r\nReferences: <r@x> <a@x>\r\n\r\nHello\r\n";
    let header = ParsedMessage::parse(source).listed(RemoteRef::new("r2"), Timestamp::UNIX_EPOCH);
    assert_eq!(header.from, Address::default());
    assert_eq!(
        (header.in_reply_to.as_deref(), header.references),
        (Some("a@x"), vec!["r@x".to_owned(), "a@x".to_owned()])
    );
    assert_eq!(header.preview, "Hello");
}

#[test]
fn a_message_several_people_wrote_is_answered_to_all_of_them() {
    let listed = |fields: &str| {
        let source = format!("{fields}\r\n\r\nHello\r\n");
        ParsedMessage::parse(source.as_bytes()).listed(RemoteRef::new("r"), Timestamp::UNIX_EPOCH)
    };
    let emails = |header: &Header| header.reply_to.iter().map(|person| person.email.clone()).collect::<Vec<_>>();
    let both = listed("From: Maya <maya@x.com>, anan@x.com\r\nSender: maya@x.com");
    assert_eq!(
        (both.from.email.as_str(), emails(&both)),
        ("maya@x.com", vec!["maya@x.com".into(), "anan@x.com".into()])
    );
    let asked = listed("From: maya@x.com, anan@x.com\r\nReply-To: team@x.com");
    assert_eq!(emails(&asked), ["team@x.com"], "unless it asks for replies elsewhere");
    assert!(listed("From: maya@x.com").reply_to.is_empty());
}

/// A message without a text part is searched and previewed by its page's words.
#[test]
fn an_html_message_is_searched_by_its_words() {
    let source = "Content-Type: text/html; charset=utf-8\r\n\r\n<style>p{}</style><p>One &amp; two</p><br>three&#x21;";
    let content = ParsedMessage::parse(source.as_bytes()).content();
    assert_eq!(content.body.text, None);
    assert_eq!(content.body.plain, "One & two\n\nthree!");
    assert_eq!(content.preview, "One & two three!");
}

/// A bare invitation next to the text is a file, whichever provider the message came through.
#[test]
fn a_bare_invitation_is_a_file() {
    let source = "Content-Type: multipart/mixed; boundary=\"b\"\r\n\r\n--b\r\nContent-Type: text/plain\r\n\r\n\
                  See you there.\r\n--b\r\nContent-Type: text/calendar; method=REQUEST\r\n\r\nBEGIN:VCALENDAR\r\n\
                  END:VCALENDAR\r\n--b--\r\n";
    let message = ParsedMessage::parse(source.as_bytes());
    assert_eq!(message.body().text.as_deref(), Some("See you there."));
    let types: Vec<&str> = message.attachments().iter().map(|part| part.mime_type()).collect();
    assert_eq!(types, ["text/calendar"]);
}

/// A second HTML part, reachable by its Content-ID, must never render as a page of its own: only
/// images are shown by `cid:`.
#[test]
fn inline_parts_are_images_only() {
    let source = "Subject: Loading\r\nContent-Type: multipart/related; boundary=\"b\"\r\n\r\n\
                  --b\r\nContent-Type: text/html\r\n\r\n\
                  <meta http-equiv=\"refresh\" content=\"0;url=cid:page\"><img src=\"cid:logo\">\
                  <img src=\"cid:banner\"><img src=\"cid:page\"><img src=\"cid:doc\">\r\n\
                  --b\r\nContent-Type: image/png\r\nContent-ID: <logo>\r\nContent-Transfer-Encoding: base64\r\n\r\n\
                  iVBORw==\r\n\
                  --b\r\nContent-Type: application/octet-stream; name=\"banner.jpg\"\r\nContent-ID: <banner>\r\n\r\n\
                  jpeg\r\n\
                  --b\r\nContent-Type: text/html\r\nContent-Disposition: attachment\r\nContent-ID: <page>\r\n\r\n\
                  <img src=\"https://t.example/o.gif\">\r\n\
                  --b\r\nContent-Type: application/xhtml+xml\r\nContent-ID: <doc>\r\n\r\n<html/>\r\n--b--\r\n";
    let message = ParsedMessage::parse(source.as_bytes());
    let images = message.content().body.images;
    assert_eq!(images.iter().map(|image| image.content_id.as_str()).collect::<Vec<_>>(), ["logo", "banner"]);
    assert!(message.attachments().iter().any(|part| part.content_id() == Some("page")));
}

/// The body keeps the bytes of the pictures its page shows by `cid:`, under the id the page uses,
/// and nothing of the image parts it doesn't show.
#[test]
fn the_body_keeps_the_pictures_its_page_shows() {
    let source = "Content-Type: multipart/related; boundary=\"b\"\r\n\r\n\
                  --b\r\nContent-Type: text/html\r\n\r\n<p>Hi</p><img src=\"cid:Logo%40X\">\r\n\
                  --b\r\nContent-Type: image/png\r\nContent-ID: <logo@x>\r\nContent-Transfer-Encoding: base64\r\n\r\n\
                  iVBORw==\r\n\
                  --b\r\nContent-Type: image/gif\r\nContent-ID: <unused@x>\r\n\r\nGIF89a\r\n--b--\r\n";
    let body = ParsedMessage::parse(source.as_bytes()).content().body;
    let images: Vec<(&str, &str, &[u8])> = body
        .images
        .iter()
        .map(|image| (image.content_id.as_str(), image.mime_type.as_str(), &image.data[..]))
        .collect();
    assert_eq!(images, [("logo@x", "image/png", &b"\x89PNG"[..])]);
    assert!(body.image("logo@x").is_some());
}

/// A list's message says how to leave the list, its field folded over lines as a list writes it.
#[test]
fn a_lists_message_says_how_to_leave_it() {
    let source = "List-Unsubscribe: <mailto:leave@list.example?subject=unsubscribe>,\r\n \
                  <https://list.example/u/42>\r\nList-Unsubscribe-Post: List-Unsubscribe=One-Click\r\n\
                  Content-Type: text/plain\r\n\r\nNews.";
    let content = ParsedMessage::parse(source.as_bytes()).content();
    let one_click = ore_core::Unsubscribe::OneClick("https://list.example/u/42".to_owned());
    assert_eq!(content.body.unsubscribe, Some(one_click));
    let plain = ParsedMessage::parse(b"Content-Type: text/plain\r\n\r\nHi.").content();
    assert_eq!(plain.body.unsubscribe, None, "mail from a person names no list");
}

#[test]
fn the_mailing_list_a_message_came_through_is_read_from_its_list_id() {
    let list = |fields: &str| HeaderSummary::of_message(format!("From: a@x.com\r\n{fields}\r\n").as_bytes()).list_id;
    assert_eq!(list(""), None);
    assert_eq!(list("List-Id: \r\n"), None, "named nothing");
    let named = list("List-Id: Rust Users\r\n <rust-users.lists.example>\r\n");
    assert_eq!(named.as_deref(), Some("Rust Users <rust-users.lists.example>"), "on one line");
    let thai = list("List-Id: =?UTF-8?B?4LiC4LmI4Liy4Lin?= <news.example>\r\n");
    assert_eq!(thai.as_deref(), Some("ข่าว <news.example>"));
}

/// The name of the one file of a message whose file part has `headers`.
fn file_named(headers: &str) -> String {
    let source = format!(
        "Subject: s\r\nContent-Type: multipart/mixed; boundary=b\r\n\r\n--b\r\nContent-Type: text/plain\r\n\r\nHi\r\n\
         --b\r\n{headers}\r\n\r\nx\r\n--b--\r\n"
    );
    let content = ParsedMessage::parse(source.as_bytes()).content();
    content.attachments.first().map(|file| file.name.clone()).unwrap_or_default()
}

/// The system picks the app that opens a file by its extension: a name without one gets its type's.
#[test]
fn a_name_without_an_extension_gets_its_types() {
    let cases = [
        ("Content-Type: application/pdf; name=\"invoice\"", "invoice.pdf"),
        ("Content-Type: application/pdf; name=\"Invoice No. 123\"", "Invoice No. 123.pdf"),
        ("Content-Type: application/pdf; name=\"Statement 12.2025\"", "Statement 12.2025.pdf"),
        ("Content-Type: message/rfc822; name=\"Budget 2026\"", "Budget 2026.eml"),
        ("Content-Type: application/zip", "attachment.zip"),
        ("Content-Type: image/heic\r\nContent-Disposition: attachment", "image.heic"),
        ("Content-Type: application/vnd.openxmlformats-officedocument.spreadsheetml.sheet", "attachment.xlsx"),
    ];
    let got: Vec<String> = cases.iter().map(|(headers, _)| file_named(headers)).collect();
    assert_eq!(got, cases.map(|(_, name)| name));
}

/// The parts of a bounce and a read receipt are text to read.
#[test]
fn the_parts_of_a_report_open_as_text() {
    let named = |mime_type: &str| file_named(&format!("Content-Type: {mime_type}"));
    assert_eq!(named("message/delivery-status"), "delivery-status.txt");
    assert_eq!(named("message/disposition-notification"), "receipt.txt");
    assert_eq!(named("text/rfc822-headers"), "headers.txt");
}

/// Only its HTML says which of a message's pictures its page shows: read whole, the rest are files,
/// and one sent as an attachment isn't when the page shows it.
#[test]
fn a_message_read_whole_lists_the_files_its_page_doesnt_show() {
    let listed = |part: &str| {
        let source = format!(
            "Content-Type: multipart/related; boundary=b\r\n\r\n--b\r\nContent-Type: text/html\r\n\r\n\
             <p>Hi <img src=\"cid:logo@x\"></p>\r\n--b\r\n{part}\r\n\r\nx\r\n--b--\r\n"
        );
        let message = ParsedMessage::parse(source.as_bytes());
        let names = |files: Vec<ore_core::Attachment>| -> Vec<String> {
            files.into_iter().filter(|file| !file.inline).map(|file| file.name).collect()
        };
        let outlined = message.layout().attachments().iter().map(stored_attachment).collect();
        (names(outlined), names(message.content().attachments))
    };
    let (none, photo, logo) = (Vec::<String>::new(), vec!["photo.jpg".to_owned()], vec!["logo.png".to_owned()]);
    let part = "Content-Type: image/jpeg; name=photo.jpg\r\nContent-ID: <photo@x>";
    assert_eq!(listed(part), (none.clone(), photo));
    // As nodemailer 6 sends every picture of a page.
    let part = "Content-Type: image/png; name=logo.png\r\nContent-ID: <logo@x>\r\nContent-Disposition: attachment";
    assert_eq!(listed(part), (logo, none));
    // Nothing can show it: its server's word is enough.
    let invoice = vec!["invoice.pdf".to_owned()];
    let part = "Content-Type: application/octet-stream; name=invoice.pdf";
    assert_eq!(listed(part), (invoice.clone(), invoice));
}

#[test]
fn an_encrypted_message_says_nothing_but_that_it_is() {
    let pgp = "Content-Type: multipart/encrypted; protocol=\"application/pgp-encrypted\"; boundary=\"b\"\r\n\
        \r\n\
        --b\r\nContent-Type: application/pgp-encrypted\r\n\r\nVersion: 1\r\n\
        --b\r\nContent-Type: application/octet-stream; name=\"encrypted.asc\"\r\n\r\n\
        -----BEGIN PGP MESSAGE-----\r\n--b--\r\n";
    let smime = "Content-Type: application/pkcs7-mime; smime-type=enveloped-data; name=smime.p7m\r\n\
        Content-Transfer-Encoding: base64\r\n\r\nMIAGCSqGSIb3DQEHA6CAMIACAQA=\r\n";
    for source in [pgp, smime] {
        let content = ParsedMessage::parse(source.as_bytes()).content();
        assert!(crate::document::of_body(&content.body).is_empty(), "{:?}", content.body);
        assert!(content.attachments.iter().any(ore_core::Attachment::is_encryption), "{:?}", content.attachments);
    }
}
