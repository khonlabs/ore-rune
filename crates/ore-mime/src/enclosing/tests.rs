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

#[test]
fn what_encloses_is_the_body_with_its_head_styles_without_scripts() {
    let page = "<!DOCTYPE html><html><head><title>Hi</title><style>p{color:red}</style><STYLE type=x>td{}</STYLE>\
                <script>alert(1)</script></head><BODY class=a><p>One</p><script src=x></script><p>Two</p>\
                <Script>evil()</SCRIPT ></body></html>";
    assert_eq!(enclosable(page), "<style>p{color:red}</style><STYLE type=x>td{}</STYLE><p>One</p><p>Two</p>");
}

#[test]
fn a_fragment_without_a_body_encloses_whole_and_an_open_script_runs_to_its_end() {
    assert_eq!(enclosable("<p>Hi</p><scripted>ok</scripted>"), "<p>Hi</p><scripted>ok</scripted>");
    assert_eq!(enclosable("<p>Hi</p><script>never closed"), "<p>Hi</p>");
}

#[test]
fn cid_addresses_name_their_pictures_as_ore_sends_them() {
    let page = "<img src=\"CID:Logo%40Shop.Example\"><img src='cid:<a b>'><p>cid: stays</p>";
    assert_eq!(enclosable(page), "<img src=\"cid:logo@shop.example\"><img src='cid:<a b>'><p>cid: stays</p>");
}
