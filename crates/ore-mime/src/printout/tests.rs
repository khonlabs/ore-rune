use std::sync::Arc;

use super::*;

fn printout(remote: [bool; 2]) -> Printout {
    let message = |from: &str, remote_images| Printed {
        from: from.to_owned(),
        date: "Thursday 10 December 2026, 09:30".to_owned(),
        to: "Ploy Srisuk <ploy@ore.example>".to_owned(),
        cc: String::new(),
        preview: "See you <there>".to_owned(),
        remote_images,
    };
    Printout {
        subject: "Plans & <dates>".to_owned(),
        account: "Nok <nok@demo.example>".to_owned(),
        messages: vec![message("Anan <anan@ore.example>", remote[0]), message("Mika <mika@ore.example>", remote[1])],
    }
}

#[test]
fn each_message_prints_under_who_sent_it_when_and_to_whom_its_words_escaped() {
    let bodies = [Some(Body::text("Hi <b>all</b>\nSee you")), None];
    let page = page(&printout([false, false]), &bodies, "n0nce");
    assert!(page.starts_with("<!DOCTYPE html>"));
    assert!(page.contains("<title>Plans &amp; &lt;dates&gt;</title>"));
    assert!(page.contains("Nok &lt;nok@demo.example&gt;"), "whose mail it is, at the top");
    assert!(page.contains("2 messages"));
    let anan = page.find("Anan &lt;anan@ore.example&gt;").unwrap();
    let mika = page.find("Mika &lt;mika@ore.example&gt;").unwrap();
    assert!(anan < mika, "oldest first");
    assert!(page.contains("To: Ploy Srisuk &lt;ploy@ore.example&gt;"));
    assert!(!page.contains("Cc:"), "no one had a copy");
    assert!(page.contains("Hi &lt;b&gt;all&lt;/b&gt;<br>See you"), "text as its lines");
    assert!(page.contains("See you &lt;there&gt;"), "a body not here by its preview");
}

#[test]
fn the_page_runs_only_its_own_script_and_loads_from_the_web_only_where_every_message_loads_it() {
    let html = "<html><head><style>p{color:red}</style><meta http-equiv=refresh content=\"0;url=https://x.example\"></head>\
                <body><script>steal()</script><p onclick=\"steal()\">Hi</p><img src=\"https://track.example/p.gif\"></body></html>";
    let bodies = [Some(Body { html: Some(html.to_owned()), ..Body::text("Hi") }), None];

    let page_of = |remote| page(&printout(remote), &bodies, "n0nce");
    let guarded = page_of([true, false]);
    assert!(guarded.contains("script-src 'nonce-n0nce'"), "an onclick doesn't run");
    assert!(guarded.contains("img-src data: ;"), "pictures on the web stay there: {guarded}");
    assert!(!guarded.contains("steal()</script>"), "the mail's script is gone");
    assert!(!guarded.contains("refresh"), "no meta sends the page elsewhere");
    assert!(guarded.contains("p{color:red}"), "its look is kept");
    assert!(guarded.contains("<script nonce=\"n0nce\">"), "the page asks to print");

    assert!(page_of([true, true]).contains("img-src data: https: http:;"));
}

#[test]
fn a_messages_own_pictures_go_inside_the_page() {
    let image = |id: &str, mime_type: &str| InlineImage {
        content_id: id.to_owned(),
        mime_type: mime_type.to_owned(),
        data: Arc::from(&b"\x89PNG"[..]),
    };
    let html = "<img src=\"cid:Logo@x\"><img src=\"cid:logo@x2\"><img src=\"cid:page\">";
    let body = Body {
        html: Some(html.to_owned()),
        images: vec![image("logo@x", "image/PNG"), image("page", "text/html")],
        ..Body::text("")
    };
    let page = page(&printout([false, false]), &[Some(body), None], "n");
    assert!(page.contains("<img src=\"data:image/png;base64,iVBORw==\">"), "{page}");
    assert!(page.contains("<img src=\"cid:logo@x2\">"), "one it doesn't carry stays as it was");
    assert!(page.contains("<img src=\"cid:page\">"), "nothing but a picture goes in as one");
}
