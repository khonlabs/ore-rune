//! Mailboxes and mail as awkward as people and programs make them.

use std::fmt::Write as _;

/// Mailboxes: the levels each is made at, as written on the wire, and what they read.
pub(super) const NAMES: &[(&[&str], &[&str])] = &[
    (&["Quo\"ted"], &["Quo\"ted"]),
    (&["Back\\slash"], &["Back\\slash"]),
    (&["A&-B"], &["A&B"]),
    (&["100%"], &["100%"]),
    (&["Star*s"], &["Star*s"]),
    (&["&DgcOMg4ZDkEOJQ4wDkAOBw40Dhk-"], &["งานและเงิน"]),
    (&["&2DzfiQ- party"], &["🎉 party"]),
    (&["a b  c"], &["a b  c"]),
    (&["(paren)"], &["(paren)"]),
    (&["{5}"], &["{5}"]),
    (&["[Gmail]"], &["[Gmail]"]),
    (&["~home"], &["~home"]),
    (&["#news"], &["#news"]),
    (&["NIL"], &["NIL"]),
    (&["INBOX2"], &["INBOX2"]),
    (&["colon:1:2"], &["colon:1:2"]),
    (&["it's"], &["it's"]),
    (&["plus+"], &["plus+"]),
    (&["semi;colon"], &["semi;colon"]),
    (
        &["deep", "2", "3", "4", "5", "6", "7", "8", "9", "ten"],
        &["deep", "2", "3", "4", "5", "6", "7", "8", "9", "ten"],
    ),
    (&["Noselect", "child"], &["Noselect", "child"]),
];

/// Messages, each with what is awkward in it.
pub(in crate::imap) fn mail() -> Vec<(&'static str, Vec<u8>)> {
    let text = |source: &str| source.replace('\n', "\r\n").into_bytes();
    let mut long = String::from("From: Ann <ann@example.com>\nSubject: A long header\n");
    for n in 0..20_000 {
        writeln!(long, "X-Filler-{n}: {}", "x".repeat(80)).unwrap();
    }
    long += "Message-ID: <long@example.com>\n\nAfter two megabytes of header.\n";
    let mut many = String::from("From: Ann <ann@example.com>\nSubject: To everyone\nTo: ");
    for n in 0..10_000 {
        write!(many, "Person {n} <person{n}@example.com>,\n ").unwrap();
    }
    many += "last@example.com\n\nHello all.\n";
    let mut deep = String::from("From: Ann <ann@example.com>\nSubject: Deep\n");
    for n in 0..40 {
        write!(deep, "Content-Type: multipart/mixed; boundary=\"b{n}\"\n\n--b{n}\n").unwrap();
    }
    deep += "Content-Type: text/plain\n\nAt the bottom.\n";
    for n in (0..40).rev() {
        writeln!(deep, "--b{n}--").unwrap();
    }
    let forwarded = |inner: &str| {
        format!(
            "From: Ann <ann@example.com>\nSubject: Fwd\nContent-Type: multipart/mixed; boundary=out\n\n\
             --out\nContent-Type: text/plain\n\nSee below.\n--out\nContent-Type: message/rfc822\n\n{inner}\n--out--\n"
        )
    };
    let once = forwarded("From: Bob <bob@example.com>\nSubject: The first\n\nWhat Bob said.\n");
    let twice = forwarded(&once.replace("=out", "=in").replace("--out", "--in"));
    vec![
        ("no header", text("\nOnly a body.\n")),
        ("no body", text("From: Ann <ann@example.com>\nSubject: No body\n\n")),
        ("no blank line", text("From: Ann <ann@example.com>\nSubject: No blank line\n")),
        ("a body of words alone", text("This is no header at all\nNor is this.\n")),
        ("no date", text("From: Ann <ann@example.com>\nSubject: No date\n\nHello.\n")),
        (
            "8-bit headers",
            text("From: Zoë <zoe@example.com>\nSubject: สวัสดี ครับ\nDate: Tue, 1 Jan 2030 09:00:00 +0000\n\nHi.\n"),
        ),
        ("TIS-620 headers", {
            let mut source = b"From: Ann <ann@example.com>\r\nSubject: ".to_vec();
            source.extend([0xca, 0xc7, 0xd1, 0xca, 0xb4, 0xd5]);
            source.extend(b"\r\nContent-Type: text/plain; charset=tis-620\r\n\r\n");
            source.extend([0xca, 0xc7, 0xd1, 0xca, 0xb4, 0xd5]);
            source.extend(b"\r\n");
            source
        }),
        ("a 2 MB header", text(&long)),
        ("ten thousand recipients", text(&many)),
        ("a message in a message", text(&once)),
        ("a message in a message in a message", text(&twice)),
        ("parts forty deep", text(&deep)),
        (
            "a boundary that never comes",
            text("From: a@example.com\nSubject: Never\nContent-Type: multipart/mixed; boundary=never\n\nWords.\n"),
        ),
        (
            "a multipart without a boundary",
            text("From: a@example.com\nSubject: Unbound\nContent-Type: multipart/mixed\n\nWords.\n"),
        ),
        (
            "a multipart never closed",
            text(
                "From: a@example.com\nSubject: Open\nContent-Type: multipart/mixed; boundary=b\n\n--b\n\
                 Content-Type: text/plain\n\nFirst.\n--b\nContent-Type: application/pdf; name=a.pdf\n\
                 Content-Transfer-Encoding: base64\n\nJVBERi0=\n",
            ),
        ),
        (
            "an empty multipart",
            text("From: a@example.com\nSubject: Empty\nContent-Type: multipart/mixed; boundary=b\n\n--b--\n"),
        ),
        ("a type of nonsense", text("From: a@example.com\nSubject: Nonsense\nContent-Type: ;;; what\n\nWords.\n")),
        (
            "an empty type",
            text("From: a@example.com\nSubject: Untyped\nContent-Type:\nContent-Transfer-Encoding:\n\nWords.\n"),
        ),
        (
            "a file alone",
            text(
                "From: a@example.com\nSubject: A file\nContent-Type: application/pdf; name=\"report \\\"1\\\".pdf\"\n\
                 Content-Disposition: attachment; filename=\"report \\\"1\\\".pdf\"\nContent-Transfer-Encoding: base64\n\n\
                 JVBERi0xLjQK\n",
            ),
        ),
        (
            "files named every way",
            text(
                "From: a@example.com\nSubject: Names\nContent-Type: multipart/mixed; boundary=b\n\n\
                 --b\nContent-Type: text/html\n\n<p>Hello <b>you</b></p>\n\
                 --b\nContent-Type: application/pdf\nContent-Disposition: attachment;\n \
                 filename*0*=UTF-8''%E0%B8%AA%E0%B8%A7;\n filename*1=\".pdf\"\n\nx\n\
                 --b\nContent-Type: application/pdf; name=\"=?utf-8?B?4Liq4Lin4LmI4LiZLnBkZg==?=\"\n\nx\n\
                 --b\nContent-Type: image/png; name=\"ส่วน.png\"\nContent-ID: <a@b>\nContent-Disposition: inline\n\nx\n\
                 --b--\n",
            ),
        ),
        (
            "a picture in its words",
            text(
                "From: a@example.com\nSubject: Related\nContent-Type: multipart/related; boundary=r; start=\"<h@x>\"\n\n\
                 --r\nContent-Type: image/png\nContent-ID: <p@x>\nContent-Transfer-Encoding: base64\n\niVBORw0=\n\
                 --r\nContent-Type: multipart/alternative; boundary=a\nContent-ID: <h@x>\n\n\
                 --a\nContent-Type: text/plain\n\nPlain.\n--a\nContent-Type: text/html\n\n<img src=\"cid:p@x\">\n--a--\n\
                 --r--\n",
            ),
        ),
        (
            "bare line feeds",
            b"From: a@example.com\nSubject: Bare\nMessage-ID: <bare@x>\n\nLine one.\nLine two.\n".to_vec(),
        ),
        ("a NUL", b"From: a@example.com\r\nSubject: Nul\r\n\r\nBefore\0after.\r\n".to_vec()),
        (
            "a folded everything",
            text("From:\n Ann\n <ann@example.com>\nSubject:\n One\n\t two\nMessage-ID:\n <folded@x>\n\nHi.\n"),
        ),
        ("nothing", Vec::new()),
        (
            "two of each field",
            text(
                "From: a@example.com\nFrom: b@example.com\nSubject: One\nSubject: Two\nTo: c@example.com\nTo: d@example.com\n\nHi.\n",
            ),
        ),
        (
            "literal look-alikes",
            text("From: a@example.com\nSubject: Ends with {12}\nMessage-ID: <{3}>\n\nAnd so does this {5}\n"),
        ),
        ("a closing parenthesis", text("From: \")\" <a@example.com>\nSubject: ) FLAGS (\\Seen)\n\n)\n")),
    ]
}

/// Messages to search, each by its subject: words in the charsets and encodings mail comes in, a mail
/// server's name and a signature in the header of each, and files.
pub(super) fn mail_to_find() -> Vec<Vec<u8>> {
    let message = |head: &str, body: &[u8]| {
        let sent_by = "Received: from mail.google.example by mx\r\nDKIM-Signature: v=1; d=google.example; b=x9SCBq\r\n";
        let mut source = format!("{sent_by}To: Me <me@example.com>\r\n{}\r\n", head.replace('\n', "\r\n")).into_bytes();
        source.extend(body);
        source
    };
    let encoded = "Content-Transfer-Encoding: base64";
    vec![
        // "ค่าไฟ" (electricity), and "ยอดชำระ" (what is to be paid) within.
        message(
            &format!(
                "From: Ploy <ploy@example.com>\nSubject: =?utf-8?B?4LiE4LmI4Liy4LmE4Lif?=\n\
                 Content-Type: text/plain; charset=utf-8\n{encoded}\n"
            ),
            b"4Lii4Lit4LiU4LiK4Liz4Lij4Liw\r\n",
        ),
        // "ค่าน้ำ" (water), in the charset of older Thai mail.
        message(
            "From: Ploy <ploy@example.com>\nSubject: =?tis-620?B?pOjSuenT?=\nContent-Type: text/plain; charset=tis-620\n",
            b"\xa2\xcd\xba\xa4\xd8\xb3\r\n",
        ),
        message(
            "From: =?utf-8?Q?Caf=C3=A9_M=C3=BCller?= <cafe@example.com>\nSubject: Table\n\
             Content-Type: text/plain; charset=utf-8\nContent-Transfer-Encoding: quoted-printable\n",
            b"Your reserva=\r\ntion for two.\r\n",
        ),
        message(
            "From: Ploy <ploy@example.com>\nCc: Ann <ann@example.com>\nSubject: Files\n\
             Content-Type: multipart/mixed; boundary=b\n",
            b"--b\r\nContent-Type: text/plain\r\n\r\nSee them.\r\n--b\r\nContent-Type: application/pdf\r\n\
              Content-Disposition: attachment; filename=budget.pdf\r\n\r\n%PDF\r\n--b--\r\n",
        ),
    ]
}
