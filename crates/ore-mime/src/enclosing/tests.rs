use super::*;

fn enclosure(kind: Enclosed, html: Option<&str>) -> Enclosure {
    Enclosure {
        kind,
        head: "---------- Forwarded message ----------\nFrom: Rabbit <news@shop.example>".to_owned(),
        said: "Coupons inside".to_owned(),
        html: html.map(str::to_owned),
        images: Vec::new(),
    }
}

#[test]
fn a_forward_sets_the_original_under_its_block_as_gmail_does() {
    let html = html(
        &lines("Have a look\nhttps://x.example"),
        &enclosure(Enclosed::Forward, Some("<table><tr><td>Coupons</td></tr></table>")),
    );
    assert_eq!(
        html,
        "<div dir=\"auto\">Have a look<br><a href=\"https://x.example\">https://x.example</a></div><br>\
         <div class=\"gmail_quote\"><div dir=\"ltr\" class=\"gmail_attr\">---------- Forwarded message ----------<br>\
         From: Rabbit &lt;news@shop.example&gt;<br></div><br><br><table><tr><td>Coupons</td></tr></table></div>"
    );
}

#[test]
fn a_reply_quotes_the_original_beside_a_line_and_plain_text_goes_as_lines() {
    let mut quote = enclosure(Enclosed::Quote, None);
    quote.head = "On Fri, Ploy wrote:".to_owned();
    quote.said = "Lunch?\n<b>Noon</b>\n\n".to_owned();
    let html = html("Yes", &quote);
    assert!(html.contains("class=\"gmail_attr\">On Fri, Ploy wrote:<br></div><blockquote class=\"gmail_quote\""));
    assert!(html.ends_with(">Lunch?<br>&lt;b&gt;Noon&lt;/b&gt;</blockquote></div>"), "{html}");
}

#[test]
fn lines_keep_their_indentation_and_the_spaces_between_words() {
    assert_eq!(
        lines("Totals:\n  Tea    40\n  https://x.example  ok\n"),
        "Totals:<br>&nbsp; Tea&nbsp; &nbsp; 40<br>&nbsp; <a href=\"https://x.example\">https://x.example</a>&nbsp; ok"
    );
}

/// `document` as it goes inside another message, none of its pictures files.
fn enclosed(document: &str) -> String {
    enclosable(document, &HashSet::new()).expect("a page read whole")
}

#[test]
fn what_encloses_is_the_page_with_its_styles_kept_to_it_and_nothing_that_runs() {
    let page = "<!DOCTYPE html><html><head><title>Hi</title><style>p{color:red} body{margin:0}</style>\
                <STYLE type=x>td{color:blue}</STYLE><script>alert(1)</script></head><BODY class=a bgcolor=ffeedd>\
                <p>One</p><script src=x></script><p onclick=evil()>Two</p><Script>evil()</SCRIPT ></body></html>";
    assert_eq!(
        enclosed(page),
        "<style>\n.ore-enclosed-1 p { color: red }\n.ore-enclosed-1 > div { margin: 0 }\n</style>\
         <style>\n.ore-enclosed-1 td { color: blue }\n</style><div class=\"ore-enclosed-1\">\
         <div class=\"a\" style=\"background-color: rgb(255, 238, 221)\"><p>One</p><p>Two</p></div></div>"
    );
}

#[test]
fn a_page_without_styles_of_its_own_goes_as_it_is() {
    assert_eq!(enclosed("<p>Hi</p><scripted>ok</scripted>"), "<p>Hi</p>ok");
    assert_eq!(enclosed("<p>Hi</p><script>never closed"), "<p>Hi</p>");
    assert_eq!(enclosed("<html dir=rtl><body><p>שלום</p></body></html>"), "<div dir=\"rtl\"><p>שלום</p></div>");
}

#[test]
fn what_a_page_leaves_open_or_closes_twice_stays_inside_it() {
    for (page, inside) in [
        ("<p>Hi</p></div></blockquote></div>after", "<p>Hi</p>after"),
        ("<div><b>Open <!-- never closed", "<div><b>Open </b></div>"),
        ("<body>One</body></html><p>Two</p><body>Three", "One<p>Two</p>Three"),
        ("<table><tr><td>Cell", "<table><tbody><tr><td>Cell</td></tr></tbody></table>"),
        ("<!--[if mso]><style>p{}</style><![endif]--><p>Hi</p>", "<p>Hi</p>"),
    ] {
        assert_eq!(enclosed(page), inside, "{page}");
    }
}

#[test]
fn a_page_too_deep_to_read_whole_or_holding_nothing_goes_as_its_plain_text() {
    let deep = format!("{}Deep", "<div>".repeat(5000));
    assert_eq!(enclosable(&deep, &HashSet::new()), None);
    let photo = "<img src=\"cid:part-1@ore\" style=\"max-width: 100%\">";
    assert_eq!(enclosable(photo, &HashSet::from(["part-1@ore".to_owned()])), None, "nor one with nothing left in it");
}

#[test]
fn styles_of_messages_inside_one_another_stay_their_own() {
    let page = |styles: &str, body: &str| format!("<html><head>{styles}</head><body>{body}</body></html>");
    let first = enclosed(&page("<style>body{color:red}</style>", "First"));
    let (styles, body) = parted(&first);
    let second = enclosed(&page(styles, body));
    assert!(second.contains(".ore-enclosed-2 .ore-enclosed-1 > div { color: red }"), "{second}");
    assert!(second.contains("<div class=\"ore-enclosed-2\"><div><div class=\"ore-enclosed-1\"><div>First"), "{second}");
}

#[test]
fn styles_go_in_the_head_of_the_message_where_gmail_reads_them() {
    let styled = enclosed("<style>p{color:red}</style><p>Hi</p>");
    let html = html("Look", &enclosure(Enclosed::Forward, Some(&styled)));
    assert!(html.starts_with("<html><head><style>\n.ore-enclosed-1 p { color: red }\n</style></head><body><div dir="));
    assert!(html.ends_with("<div class=\"ore-enclosed-1\"><div><p>Hi</p></div></div></div></body></html>"), "{html}");
}

#[test]
fn a_sheet_for_some_screens_or_for_paper_stays_theirs() {
    let page = "<style media=\"screen and (max-width:480px)\">.wide{display:none}</style>\
                <style media=PRINT>p{color:red}</style><style media=\"all{}*\">p{color:blue}</style>\
                <style media=\" \">p{margin:0}</style><p>Hi</p>";
    assert_eq!(
        parted(&enclosed(page)).0,
        "<style>\n@media screen and (max-width:480px) {\n.ore-enclosed-1 .wide { display: none }\n}\n</style>\
         <style>\n@media PRINT {\n.ore-enclosed-1 p { color: red }\n}\n</style>\
         <style>\n.ore-enclosed-1 p { margin: 0 }\n</style>",
        "each on its own: Gmail drops a sheet it finds too long, with all that is in it"
    );
}

#[test]
fn a_box_stands_where_it_is_and_never_over_the_words_above_it() {
    let page = "<div style=\"position:absolute;top:0;color:red\">a</div><p style=\"margin:-300px 0 0\">b</p>\
                <p style=\"margin-top:calc(0px - 300px);margin-left:4px\">c</p>\
                <p style=\"-webkit-transform:translateY(-9em);transform:none;translate:0 -9em\">d</p>";
    assert_eq!(
        enclosed(page),
        "<div style=\"top: 0; color: red\">a</div><p>b</p><p style=\"margin-left: 4px\">c</p><p>d</p>"
    );
}

#[test]
fn styles_of_a_draft_kept_before_they_were_its_own_go_in_the_head_too() {
    let (styles, page) = parted("<style>p{}</style><STYLE type=x>td{}</STYLE ><p>Hi</p>");
    assert_eq!((styles, page), ("<style>p{}</style><STYLE type=x>td{}</STYLE >", "<p>Hi</p>"));
    assert_eq!(parted("<style>never closed"), ("", "<style>never closed"));
}

#[test]
fn cid_addresses_name_their_pictures_as_ore_sends_them_and_words_stay() {
    let page = "<img src=\"CID:Logo%40Shop.Example\"><img src='cid:a b%28c'><td background=cid:x><p>acid: CID:Stays</p>\
                <div style=\"background-image:url(cid:Hero)\"></div>";
    assert_eq!(
        enclosed(page),
        "<img src=\"cid:logo@shop.example\"><img src=\"cid:a=20b=28c\"><p>acid: CID:Stays</p>\
         <div style=\"background-image: url(&quot;cid:hero&quot;)\"></div>"
    );
}

#[test]
fn a_file_ore_shows_in_the_page_is_left_to_go_as_a_file() {
    let files = HashSet::from(["part-2@ore".to_owned(), "logo".to_owned()]);
    let page = "<p>Photos</p><img src=\"cid:part-2@ore\" style=\"max-width: 100%\"><img src=\"cid:logo\">";
    assert_eq!(
        enclosable(page, &files).unwrap(),
        "<p>Photos</p><img src=\"cid:logo\">",
        "one its sender's own page shows stays there, a file or not"
    );
}

#[test]
fn pictures_and_links_lead_where_their_sender_wrote_but_for_what_runs() {
    let page = "<a href=\"/there#x\" onclick=evil()>a</a><a href=\"java\tscript:evil()\">b</a>\
                <a href=\"data:text/html,x\">c</a><img src=\"https://x.example/a.png?b&amp;c\" usemap=\"#m\">\
                <img src=\"data:image/png;base64,iVBORw==\"><img>\
                <map name=m><area shape=rect coords=0,0,1,1 href=\"https://x.example\"></map>";
    assert_eq!(
        enclosed(page),
        "<a href=\"/there#x\">a</a><a>b</a><a>c</a><img src=\"https://x.example/a.png?b&amp;c\" usemap=\"#m\">\
         <img src=\"data:image/png;base64,iVBORw==\">\
         <map name=\"m\"><area shape=\"rect\" coords=\"0,0,1,1\" href=\"https://x.example\"></map>"
    );
}

#[test]
fn styles_for_the_dark_and_for_small_windows_are_left_to_whoever_shows_it() {
    let page = "<style>@media (prefers-color-scheme: dark) { p { color: #fff } }\
                @media (max-width: 600px) { .hero { height: 50vh } } @import url(x.css);</style><p>Hi</p>";
    let enclosed = enclosed(page);
    assert!(
        enclosed.contains("@media (prefers-color-scheme: dark) {\n.ore-enclosed-1 p { color: #fff }\n}"),
        "{enclosed}"
    );
    assert!(enclosed.contains(".ore-enclosed-1 .hero { height: 50vh }"), "{enclosed}");
    assert!(!enclosed.contains("import"));
}
