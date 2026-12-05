//! `mailto:` links come from web pages, documents and other apps, so some are hostile: they may
//! only fill in a composer, never start a header, attach a file or slip in a recipient the person
//! can't see.

use super::*;

fn prefill(link: &str) -> Prefill {
    parse(link).unwrap_or_else(|| panic!("{link} is a mailto link"))
}

fn emails(list: &[Address]) -> Vec<&str> {
    list.iter().map(|address| address.email.as_str()).collect()
}

/// No control character, in any field a header or SMTP command could be built from.
fn is_one_line(text: &str) -> bool {
    !text.chars().any(breaks_line)
}

#[test]
fn an_empty_link_is_a_blank_message() {
    for link in ["mailto:", "MAILTO:", "  mailto:  ", "mailto:?"] {
        assert_eq!(prefill(link), Prefill::default(), "{link}");
    }
}

#[test]
fn links_of_other_schemes_are_not_mailto() {
    for link in ["", "https://example.com/?to=a@x.com", "mailtoo:a@x.com", "a@x.com", "x-mailto:a@x.com", "mailt"] {
        assert_eq!(parse(link), None, "{link}");
    }
}

#[test]
fn reads_every_field() {
    let prefill = prefill("mailto:a@x.com,b@y.com?cc=c@x.com&bcc=d@x.com&subject=Hello&body=Hi%20there");
    assert_eq!(emails(&prefill.to), ["a@x.com", "b@y.com"]);
    assert_eq!(emails(&prefill.cc), ["c@x.com"]);
    assert_eq!(emails(&prefill.bcc), ["d@x.com"]);
    assert_eq!((prefill.subject.as_str(), prefill.body.as_str()), ("Hello", "Hi there"));
    assert_eq!(prefill.account, None);

    let without_path = self::prefill("mailto:?to=a@x.com&subject=Hi");
    assert_eq!((emails(&without_path.to), without_path.subject.as_str()), (vec!["a@x.com"], "Hi"));
}

#[test]
fn field_names_ignore_case() {
    let prefill = prefill("mailto:a@x.com?SUBJECT=Hi&Cc=c@x.com&BCC=d@x.com&Body=Text&TO=b@x.com");
    assert_eq!(emails(&prefill.to), ["a@x.com", "b@x.com"]);
    assert_eq!((emails(&prefill.cc), emails(&prefill.bcc)), (vec!["c@x.com"], vec!["d@x.com"]));
    assert_eq!((prefill.subject.as_str(), prefill.body.as_str()), ("Hi", "Text"));
}

#[test]
fn repeated_fields_add_up_and_a_repeated_subject_keeps_the_first() {
    let prefill = prefill("mailto:a@x.com?to=b@y.com&to=c@z.com,d@z.com&cc=e@x.com&cc=f@x.com&bcc=g@x.com&bcc=h@x.com");
    assert_eq!(emails(&prefill.to), ["a@x.com", "b@y.com", "c@z.com", "d@z.com"]);
    assert_eq!(emails(&prefill.cc), ["e@x.com", "f@x.com"]);
    assert_eq!(emails(&prefill.bcc), ["g@x.com", "h@x.com"]);
    let first = self::prefill("mailto:?subject=One&subject=Two&body=First&body=Second");
    assert_eq!((first.subject.as_str(), first.body.as_str()), ("One", "First"));
}

#[test]
fn the_shape_of_a_link_is_read_leniently() {
    // A fragment is ignored, slashes after the scheme are tolerated, fields without a value are skipped.
    let fragment = prefill("mailto:a@x.com?subject=Hi#ignored");
    assert_eq!((emails(&fragment.to), fragment.subject.as_str()), (vec!["a@x.com"], "Hi"));
    assert_eq!(emails(&prefill("mailto://a@x.com").to), ["a@x.com"]);
    let valueless = prefill("mailto:a@x.com?subject&body=Text&&cc");
    assert_eq!((valueless.subject.as_str(), valueless.body.as_str()), ("", "Text"));
    assert!(valueless.cc.is_empty());
}

#[test]
fn percent_decodes_utf8() {
    let prefill = prefill(
        "mailto:a@x.com?subject=Caf%C3%A9%20%E2%82%AC&body=%E0%B8%AA%E0%B8%A7%E0%B8%B1%E0%B8%AA%E0%B8%94%E0%B8%B5",
    );
    assert_eq!((prefill.subject.as_str(), prefill.body.as_str()), ("Café €", "สวัสดี"));
    // An encoded at sign still makes an address.
    assert_eq!(emails(&self::prefill("mailto:a%40x.com").to), ["a@x.com"]);
}

#[test]
fn a_plus_stays_a_plus() {
    let prefill = prefill("mailto:a+tag@x.com?subject=a+b%2Bc&body=1+1");
    assert_eq!(emails(&prefill.to), ["a+tag@x.com"]);
    assert_eq!((prefill.subject.as_str(), prefill.body.as_str()), ("a+b+c", "1+1"));
}

#[test]
fn malformed_escapes_stay_as_written_and_bad_bytes_are_replaced() {
    let malformed = prefill("mailto:?subject=100%&body=%zz%4");
    assert_eq!((malformed.subject.as_str(), malformed.body.as_str()), ("100%", "%zz%4"));
    let bad = prefill("mailto:?subject=a%FFb&body=%C3");
    assert_eq!((bad.subject.as_str(), bad.body.as_str()), ("a\u{FFFD}b", "\u{FFFD}"));
}

#[test]
fn body_line_breaks_become_lf_and_controls_go_but_the_tab() {
    assert_eq!(
        prefill("mailto:?body=one%0D%0Atwo%0Dthree%0Afour%0D%0A%0D%0Afive").body,
        "one\ntwo\nthree\nfour\n\nfive"
    );
    assert_eq!(prefill("mailto:?body=a%00b%07c%09d%1Be%7F").body, "abc\tde");
    assert_eq!(prefill("mailto:?body=a%E2%80%A8b%C2%85c").body, "a\nbc");
}

#[test]
fn only_plain_addresses_are_recipients() {
    assert_eq!(emails(&prefill("mailto:nope,a@x.com,@x.com,a@,a@@x.com,%20,b@y.com").to), ["a@x.com", "b@y.com"]);
    // Spaces around an address are trimmed.
    assert_eq!(emails(&prefill("mailto:%20a@x.com%20?cc=%20c@x.com%0A").to), ["a@x.com"]);
    // Inside angle brackets a comma doesn't split, so the composer would read these as two people later.
    for link in
        ["mailto:%3Ca@x.com,b@y.com%3E", "mailto:%3Ca@x.com;b@y.com%3E", "mailto:a%22b@x.com", "mailto:a@x.com%5C"]
    {
        assert!(prefill(link).to.is_empty(), "{link}");
    }
}

#[test]
fn a_display_name_form_keeps_the_name() {
    assert_eq!(prefill("mailto:Jane%20Doe%20%3Cjane@x.com%3E").to, [Address::new("Jane Doe", "jane@x.com")]);
    assert_eq!(
        prefill("mailto:%22Doe%2C%20Jane%22%20%3Cjane@x.com%3E,b@y.com").to,
        [Address::new("Doe, Jane", "jane@x.com"), Address::email("b@y.com")]
    );
    // A comment is the name, not part of the address.
    assert_eq!(prefill("mailto:jane@x.com%20(Jane%20Doe)").to, [Address::new("Jane Doe", "jane@x.com")]);
}

#[test]
fn a_line_break_in_the_subject_cannot_start_a_header() {
    let prefill = prefill("mailto:a@x.com?subject=Hi%0D%0ABcc:%20spy@evil.com%0D%0A%0D%0Abody");
    assert!(is_one_line(&prefill.subject) && prefill.subject.starts_with("Hi"));
    assert!(prefill.bcc.is_empty() && prefill.cc.is_empty());
    assert_eq!(emails(&prefill.to), ["a@x.com"]);
    assert_eq!(self::prefill("mailto:?subject=a%0Db%0Ac%00d%E2%80%A8e%C2%85f%09g").subject, "a b c d e f g");
}

#[test]
fn a_line_break_in_a_recipient_field_drops_that_field() {
    let in_path = prefill("mailto:a@x.com%0d%0aBcc:spy@evil.com");
    assert!(in_path.to.is_empty() && in_path.bcc.is_empty());
    let in_to = prefill("mailto:a@x.com?to=b@y.com%0D%0ABcc:%20spy@evil.com&to=c@z.com");
    assert_eq!(emails(&in_to.to), ["a@x.com", "c@z.com"]);
    assert!(in_to.bcc.is_empty());
    let in_cc = prefill("mailto:a@x.com?cc=c@x.com%0ABcc:spy@evil.com");
    assert!(in_cc.cc.is_empty() && in_cc.bcc.is_empty());
    assert!(prefill("mailto:a@x.com?bcc=d@x.com%0D%0AReply-To:%20spy@evil.com").bcc.is_empty());
    let in_name = prefill("mailto:Name%0D%0ABcc:%20spy@evil.com%20%3Ca@x.com%3E");
    assert!(in_name.to.is_empty() && in_name.bcc.is_empty());
    for escape in ["%0D", "%0A", "%00", "%1B", "%7F", "%C2%85", "%E2%80%A8", "%E2%80%A9", "%09"] {
        let prefill = prefill(&format!("mailto:a{escape}@x.com,b@y.com?cc=c@x.com{escape}d@x.com"));
        assert!(prefill.to.is_empty() && prefill.cc.is_empty(), "{escape}");
    }
}

#[test]
fn no_recipient_or_subject_keeps_a_control() {
    let links = [
        "mailto:a@x.com%0D%0Ab@y.com?subject=%0D%0A&cc=%0D&bcc=%0A",
        "mailto:%0D%0A?to=%0D%0A&subject=%0D%0AX:%20y",
        "mailto:a@x.com?subject=%E2%80%A8x&cc=%C2%85",
    ];
    for link in links {
        let prefill = prefill(link);
        let recipients = prefill.to.iter().chain(&prefill.cc).chain(&prefill.bcc);
        assert!(recipients.clone().all(|a| is_one_line(&a.email) && is_one_line(&a.name)), "{link}");
        assert!(is_one_line(&prefill.subject), "{link}");
    }
}

#[test]
fn attachments_and_other_fields_are_never_honoured() {
    let attach = prefill(
        "mailto:a@x.com?attach=/etc/passwd&attachment=%2FUsers%2Fme%2Fsecret.pdf&Attach=file:///etc/hosts\
         &ATTACHMENT=~/.ssh/id_ed25519&subject=Hi",
    );
    assert_eq!(attach, Prefill { to: vec![Address::email("a@x.com")], subject: "Hi".to_owned(), ..Prefill::default() });
    let unknown = prefill(
        "mailto:a@x.com?in-reply-to=%3Cid@x.com%3E&references=%3Cid@x.com%3E&reply-to=spy@evil.com&from=boss@x.com\
         &x-foo=1&content-type=text/html",
    );
    assert_eq!(unknown, Prefill { to: vec![Address::email("a@x.com")], ..Prefill::default() });
}

/// The composer shows its Bcc row whenever it has one, so the person sees who is blind-copied
/// before sending.
#[test]
fn a_hidden_recipient_still_shows_as_bcc() {
    assert_eq!(emails(&prefill("mailto:a@x.com?bcc=hidden@x.com").bcc), ["hidden@x.com"]);
}
