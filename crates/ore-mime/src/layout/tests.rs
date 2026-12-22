//! Messages as Apple Mail, iOS Mail, Outlook, Gmail, list servers and scripts send them.

use super::*;
use crate::message::ParsedMessage;

/// A part: its headers, then its body.
fn part(headers: &str, body: &str) -> String {
    format!("{}\r\n\r\n{body}", headers.replace('\n', "\r\n"))
}

/// A multipart of `parts`, with a boundary of its own.
fn multipart(subtype: &str, parts: &[String], parameters: &str) -> String {
    let boundary = format!("b-{subtype}-{}-{}", parts.len(), parts.concat().len());
    let mut body: String = parts.iter().map(|part| format!("--{boundary}\r\n{part}\r\n")).collect();
    body += &format!("--{boundary}--\r\n");
    part(&format!("Content-Type: multipart/{subtype}; boundary=\"{boundary}\"{parameters}"), &body)
}

/// A whole message around `root`.
fn message(root: &str) -> String {
    format!("From: a@example.com\r\nSubject: s\r\nMIME-Version: 1.0\r\n{root}")
}

fn plain(text: &str) -> String {
    part("Content-Type: text/plain; charset=utf-8", text)
}

fn html(html: &str) -> String {
    part("Content-Type: text/html; charset=utf-8", html)
}

fn pdf() -> String {
    part(
        "Content-Type: application/pdf; name=Contract.pdf\nContent-Disposition: inline; filename=Contract.pdf\n\
         Content-Transfer-Encoding: base64",
        "JVBERi0xLjQK",
    )
}

fn photo(content_id: Option<&str>) -> String {
    let content_id = content_id.map(|id| format!("\nContent-Id: <{id}>")).unwrap_or_default();
    part(
        &format!(
            "Content-Type: image/jpeg; name=IMG_0001.jpg\nContent-Disposition: inline; filename=IMG_0001.jpg\n\
             Content-Transfer-Encoding: base64{content_id}"
        ),
        "/9j/4AAQ",
    )
}

fn file_names(message: &ParsedMessage<'_>) -> Vec<String> {
    message.attachments().iter().filter_map(|part| part.sent_filename().map(str::to_owned)).collect()
}

/// Apple Mail, with a file attached between two paragraphs: the HTML before it, the file, the HTML
/// after it.
#[test]
fn apple_mail_shows_the_text_after_a_file() {
    let source = message(&multipart(
        "alternative",
        &[
            plain("Hi Sam, contract attached:\n\nPlease sign page 3.\n— Alex"),
            multipart(
                "mixed",
                &[
                    html("<html><body>Hi Sam, contract attached:</body></html>"),
                    pdf(),
                    html("<html><body>Please sign page 3.<br>— Alex</body></html>"),
                ],
                "",
            ),
        ],
        "",
    ));
    let message = ParsedMessage::parse(source.as_bytes());
    let body = message.body();
    let page = body.html.as_deref().unwrap_or_default();
    assert!(page.contains("Hi Sam, contract attached:") && page.contains("Please sign page 3."));
    assert_eq!(body.text.as_deref(), Some("Hi Sam, contract attached:\n\nPlease sign page 3.\n— Alex"));
    assert_eq!(file_names(&message), ["Contract.pdf"]);
}

/// iOS Mail puts a photo between the text it was typed into. It shows where it was, and is listed
/// to save.
#[test]
fn ios_photos_show_where_they_were_typed() {
    for content_id in [Some("2C1F@apple.com"), None] {
        let source = message(&multipart(
            "alternative",
            &[
                plain("Here is the photo\n\nThe meeting moved to Friday."),
                multipart(
                    "mixed",
                    &[
                        html("<html><body>Here is the photo</body></html>"),
                        photo(content_id),
                        html("<html><body>The meeting moved to Friday.<br>Sent from my iPhone</body></html>"),
                    ],
                    "",
                ),
            ],
            "",
        ));
        let message = ParsedMessage::parse(source.as_bytes());
        let body = message.body();
        let page = body.html.as_deref().unwrap_or_default();
        let shown_as = content_id.unwrap_or("part-2.2@ore");
        let photo = page.find(&format!("<img src=\"cid:{shown_as}\"")).unwrap_or_default();
        assert!(page.find("Here is the photo").is_some_and(|text| text < photo), "{page}");
        assert!(page.find("Sent from my iPhone").is_some_and(|text| text > photo), "{page}");
        let listed: Vec<(Option<&str>, bool)> =
            body.attachments.iter().map(|a| (a.content_id.as_deref(), a.inline)).collect();
        assert_eq!(listed, [(Some(shown_as), false)]);
        assert_eq!(message.inline_images().get(shown_as).map(|part| part.mime_type()), Some("image/jpeg"));
        assert_eq!(file_names(&message), ["IMG_0001.jpg"]);
    }
}

/// Apple Mail's plain-text form of the same: both halves of the text, with the file listed.
#[test]
fn plain_text_around_a_file_keeps_both_halves() {
    let source = message(&multipart("mixed", &[plain("See attached."), pdf(), plain("Thanks,\nAlex")], ""));
    let message = ParsedMessage::parse(source.as_bytes());
    assert_eq!(message.body().html, None);
    assert_eq!(message.body().text.as_deref(), Some("See attached.\nThanks,\nAlex"));
    assert_eq!(file_names(&message), ["Contract.pdf"]);
}

/// A list server adds its footer as a text part after an HTML post: the post's words are the
/// preview and what search finds, not the footer alone.
#[test]
fn a_list_footer_after_an_html_post_keeps_the_post() {
    let source = message(&multipart(
        "mixed",
        &[html("<p>The release is out.</p>"), plain("--\nUnsubscribe: https://lists.example.org/u")],
        "",
    ));
    let message = ParsedMessage::parse(source.as_bytes());
    let body = message.body();
    assert_eq!(body.text.as_deref(), Some("The release is out.\n--\nUnsubscribe: https://lists.example.org/u"));
    let page = body.html.as_deref().unwrap_or_default();
    assert!(page.contains("The release is out."));
    assert!(page.contains(r#"<a href="https://lists.example.org/u">"#));
}

/// AMP and Apple Watch versions are other renderings of the same message, not files.
#[test]
fn versions_the_reader_does_not_show_are_not_files() {
    let source = message(&multipart(
        "alternative",
        &[
            plain("Plain"),
            part("Content-Type: text/x-amp-html; charset=utf-8", "<html ⚡4email>AMP</html>"),
            part("Content-Type: text/watch-html; charset=utf-8", "<b>Watch</b>"),
            html("<p>HTML</p>"),
        ],
        "",
    ));
    let message = ParsedMessage::parse(source.as_bytes());
    assert_eq!(message.body().html.as_deref(), Some("<p>HTML</p>"));
    assert!(message.body().attachments.is_empty());
}

/// Outlook sends an invitation as a version of its message: the invitation card reads it as a file.
#[test]
fn an_invitation_among_the_versions_stays_a_file() {
    let source = message(&multipart(
        "alternative",
        &[
            plain("Meeting"),
            html("<p>Meeting</p>"),
            part("Content-Type: text/calendar; method=REQUEST; charset=utf-8", "BEGIN:VCALENDAR\r\nEND:VCALENDAR"),
        ],
        "",
    ));
    let message = ParsedMessage::parse(source.as_bytes());
    assert_eq!(message.body().html.as_deref(), Some("<p>Meeting</p>"));
    let types: Vec<&str> = message.attachments().iter().map(|part| part.mime_type()).collect();
    assert_eq!(types, ["text/calendar"]);
}

/// Scripts and CI send logs as text parts with a name and no disposition: a file to open, not more
/// body text.
#[test]
fn a_text_part_with_a_file_name_is_a_file() {
    let source = message(&multipart(
        "mixed",
        &[
            plain("Build failed, log attached."),
            part("Content-Type: text/plain; name=build.log", "error: ld returned 1"),
        ],
        "",
    ));
    let message = ParsedMessage::parse(source.as_bytes());
    assert_eq!(message.body().text.as_deref(), Some("Build failed, log attached."));
    assert_eq!(file_names(&message), ["build.log"]);
}

/// A newsletter's images are what its HTML shows by `cid:`: not files. One it doesn't show is.
#[test]
fn related_images_the_html_shows_are_not_files() {
    let source = message(&multipart(
        "related",
        &[
            html(r#"<p><img src="cid:logo@x"> News</p>"#),
            part("Content-Type: image/png\nContent-ID: <logo@x>\nContent-Transfer-Encoding: base64", "iVBORw0K"),
            part(
                "Content-Type: image/png; name=unused.png\nContent-ID: <unused@x>\nContent-Transfer-Encoding: base64",
                "iVBORw0K",
            ),
        ],
        "",
    ));
    let message = ParsedMessage::parse(source.as_bytes());
    let body = message.body();
    assert_eq!(body.html.as_deref(), Some(r#"<p><img src="cid:logo@x"> News</p>"#));
    assert_eq!(body.attachments.iter().map(|a| a.inline).collect::<Vec<_>>(), [true, false]);
    assert_eq!(file_names(&message), ["unused.png"]);
    // Sync, before the HTML is read, lists neither.
    assert_eq!(message.layout().attachments().iter().map(|a| a.inline).collect::<Vec<_>>(), [true, true]);
}

/// The root of `related` is the part its `start` names, wherever it is.
#[test]
fn related_shows_the_part_its_start_names() {
    let source = message(&multipart(
        "related",
        &[
            part("Content-Type: image/png\nContent-ID: <logo@x>\nContent-Transfer-Encoding: base64", "iVBORw0K"),
            part("Content-Type: text/html; charset=utf-8\nContent-ID: <root@x>", r#"<img src="cid:logo@x">"#),
        ],
        "; type=\"text/html\"; start=\"<root@x>\"",
    ));
    let message = ParsedMessage::parse(source.as_bytes());
    assert_eq!(message.body().html.as_deref(), Some(r#"<img src="cid:logo@x">"#));
    assert!(message.attachments().is_empty());
}

/// A message that is only a photo shows it.
#[test]
fn a_photo_on_its_own_is_shown() {
    let source = message(&photo(None));
    let message = ParsedMessage::parse(source.as_bytes());
    assert!(message.body().html.as_deref().is_some_and(|page| page.contains(r#"<img src="cid:part-1@ore""#)));
    assert_eq!(file_names(&message), ["IMG_0001.jpg"]);
}

/// The common shapes: one text, one HTML, files after them.
#[test]
fn ordinary_messages_read_as_expected() {
    let simple = message(&multipart("alternative", &[plain("Hello"), html("<p>Hello</p>")], ""));
    let expected =
        Body { html: Some("<p>Hello</p>".to_owned()), text: Some("Hello".to_owned()), attachments: Vec::new() };
    assert_eq!(ParsedMessage::parse(simple.as_bytes()).body(), &expected);

    let with_file = message(&multipart(
        "mixed",
        &[
            multipart("alternative", &[plain("See file"), html("<p>See file</p>")], ""),
            part("Content-Type: application/pdf; name=a.pdf\nContent-Disposition: attachment; filename=a.pdf", "x"),
        ],
        "",
    ));
    let with_file = ParsedMessage::parse(with_file.as_bytes());
    assert_eq!(with_file.body().html.as_deref(), Some("<p>See file</p>"));
    assert_eq!(with_file.body().text.as_deref(), Some("See file"));
    assert_eq!(file_names(&with_file), ["a.pdf"]);

    let just_text = message(&plain("Just text"));
    let expected = Body { html: None, text: Some("Just text".to_owned()), attachments: Vec::new() };
    assert_eq!(ParsedMessage::parse(just_text.as_bytes()).body(), &expected);
}

/// An image shown in place gets a `cid:` URL its id can't break out of.
#[test]
fn content_ids_are_escaped_in_urls() {
    assert_eq!(cid_url("2C1F@apple.com"), "2C1F@apple.com");
    assert_eq!(cid_url("a\"b c<d>%"), "a%22b%20c%3Cd%3E%25");
}

fn invoice() -> String {
    part(
        "Content-Type: application/pdf; name=invoice.pdf\nContent-Disposition: attachment; filename=invoice.pdf\n\
         Content-Transfer-Encoding: base64",
        "JVBERi0xLjQK",
    )
}

/// Billing systems, forums and PHP scripts put the files of a message among its versions
/// (`multipart/alternative`), where no reader takes them for one: they are files.
#[test]
fn files_sent_among_the_versions_are_files() {
    for parts in [
        vec![plain("Your invoice"), html("<p>Your invoice</p>"), invoice()],
        vec![plain("Your invoice"), invoice()],
        vec![invoice()],
    ] {
        let source = message(&multipart("alternative", &parts, ""));
        assert_eq!(file_names(&ParsedMessage::parse(source.as_bytes())), ["invoice.pdf"], "{} parts", parts.len());
    }
}

/// The same senders put the page's pictures there too: the page shows them.
#[test]
fn pictures_sent_among_the_versions_show_in_the_page() {
    let logo = part(
        "Content-Type: image/png; name=logo.png\nContent-ID: <logo@x>\nContent-Transfer-Encoding: base64",
        "iVBORw0K",
    );
    let source =
        message(&multipart("alternative", &[plain("Hi"), html(r#"<p>Hi <img src="cid:logo@x"></p>"#), logo], ""));
    let message = ParsedMessage::parse(source.as_bytes());
    let content = message.content();
    assert_eq!(content.body.images.iter().map(|i| i.content_id.as_str()).collect::<Vec<_>>(), ["logo@x"]);
}

/// A picture placed among the words of the version not shown is still the message's.
#[test]
fn a_picture_in_the_version_not_shown_is_a_file() {
    let source = message(&multipart(
        "alternative",
        &[multipart("mixed", &[plain("Hi"), photo(None)], ""), html("<p>Hi</p>")],
        "",
    ));
    assert_eq!(file_names(&ParsedMessage::parse(source.as_bytes())), ["IMG_0001.jpg"]);
}

/// Mailers that name the parts of the text itself still send a message to read.
#[test]
fn text_whose_parts_are_named_is_still_the_message() {
    let named_html = part("Content-Type: text/html; charset=utf-8; name=\"mail.html\"", "<p>Hi</p>");
    let named_text = part("Content-Type: text/plain; charset=utf-8; name=\"mail.txt\"", "Hi");
    for root in [multipart("alternative", &[named_text, named_html.clone()], ""), named_html] {
        let source = message(&root);
        let message = ParsedMessage::parse(source.as_bytes());
        assert_eq!(message.body().html.as_deref(), Some("<p>Hi</p>"));
    }
}

/// `related` whose page isn't first, and says so in no `start`: the page shows all the same.
#[test]
fn related_shows_its_page_when_a_picture_comes_first() {
    let logo = part(
        "Content-Type: image/png; name=logo.png\nContent-ID: <logo@x>\nContent-Transfer-Encoding: base64",
        "iVBORw0K",
    );
    let source = message(&multipart("related", &[logo, html(r#"<p>Hi <img src="cid:logo@x"></p>"#)], ""));
    let message = ParsedMessage::parse(source.as_bytes());
    assert_eq!(message.body().html.as_deref(), Some(r#"<p>Hi <img src="cid:logo@x"></p>"#));
    assert!(message.attachments().is_empty());
}

/// A multipart that splits into nothing (no boundary, or one its body never has) says what it says as text.
#[test]
fn a_multipart_that_cannot_be_split_reads_as_text() {
    for content_type in ["multipart/mixed", "multipart/mixed; boundary=\"never\""] {
        let source = format!("Subject: s\r\nContent-Type: {content_type}\r\n\r\nPlease call me back.\r\n");
        let message = ParsedMessage::parse(source.as_bytes());
        let text = message.body().text.as_deref().unwrap_or_default();
        assert!(text.contains("Please call me back."), "{content_type}: {:?}", message.body());
    }
}

/// A script that names its inner and outer multipart alike closes the inner one first: what follows is still the message's.
#[test]
fn files_after_an_inner_multipart_of_the_same_boundary_are_kept() {
    let source = "Subject: s\r\nContent-Type: multipart/mixed; boundary=\"b\"\r\n\r\n\
                  --b\r\nContent-Type: multipart/alternative; boundary=\"b\"\r\n\r\n\
                  --b\r\nContent-Type: text/plain\r\n\r\nHello\r\n--b\r\nContent-Type: text/html\r\n\r\n<p>Hello</p>\r\n--b--\r\n\r\n\
                  --b\r\nContent-Type: application/pdf; name=invoice.pdf\r\n\r\n%PDF-\r\n--b--\r\n";
    assert_eq!(file_names(&ParsedMessage::parse(source.as_bytes())), ["invoice.pdf"]);
}
