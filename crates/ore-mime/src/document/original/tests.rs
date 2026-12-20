use ore_core::document::{ColorScheme, Href, ImageSource, SourceId};

use super::*;

/// Where these tests serve picture `id`.
fn address(id: SourceId) -> String {
    format!("ore-mail:picture/{}", id.0)
}

/// `html` made safe to read in the light, its pictures named from none.
fn safe(html: &str) -> Original {
    original(html, ColorScheme::Light, &[], address)
}

/// The whole of what `html` is made, styles and body.
fn written(html: &str) -> String {
    let page = safe(html);
    format!("{}{}", page.styles, page.body)
}

fn remote(address: &str) -> ImageSource {
    ImageSource::Remote(Href::image(address).expect("a picture's address"))
}

#[track_caller]
fn assert_left_out(written: &str, parts: &[&str]) {
    let lower = written.to_ascii_lowercase();
    for part in parts {
        assert!(!lower.contains(part), "{part:?} left in {written}");
    }
}

#[test]
fn what_would_run_embed_or_play_is_left_out_with_all_it_holds() {
    let page = written(
        r#"<body onload="steal()"><p onclick="steal()" onmouseover="steal()">Hello</p>
        <script>steal()</script><noscript>Turn on scripts</noscript><template><p>later</p></template>
        <iframe src="https://evil.example" srcdoc="<script>steal()</script>"></iframe>
        <object data="https://evil.example/x.swf"><param name="a" value="b"></object><embed src="x.swf">
        <svg onload="steal()"><script>steal()</script><foreignObject><p>inside</p></foreignObject>
        <use href="https://evil.example/s.svg#a"/></svg><math><mi>x</mi></math>
        <video autoplay src="https://evil.example/v.mp4"></video><audio autoplay src="a.mp3"></audio>
        <canvas></canvas><img src="cid:logo" onerror="steal()" width="20">
        <frameset><frame src="https://evil.example"></frameset><dialog open>Sign in again</dialog></body>"#,
    );
    assert_left_out(
        &page,
        &[
            "steal",
            "<script",
            "scripts",
            "later",
            "<iframe",
            "srcdoc",
            "evil.example",
            "<object",
            "<param",
            "<embed",
            "<svg",
            "inside",
            "<math",
            "<video",
            "<audio",
            "autoplay",
            "<canvas",
            "<frame",
            "<dialog",
            "sign in again",
            "onload",
            "onclick",
            "onmouseover",
            "onerror",
        ],
    );
    assert!(page.contains("<p>Hello</p>"), "{page}");
    assert!(page.contains(r#"<img src="ore-mail:picture/0" width="20">"#), "{page}");
}

#[test]
fn links_go_only_to_web_mail_and_phone_addresses() {
    let page = written(
        r##"<a href="javascript:steal()">a</a><a href="JaVa&#x09;ScRiPt:steal()">b</a><a href="vbscript:x">c</a>
        <a href="data:text/html,<script>steal()</script>">d</a><a href="/relative">e</a><a href="#top">f</a>
        <a href="https://shop.example/order?id=1&amp;n=2" target="_blank" rel="opener">g</a>
        <a href="mailto:help@shop.example">h</a><a href="tel:+66 2 123 4567">i</a>"##,
    );
    assert_left_out(&page, &["javascript", "script:", "vbscript", "data:", "relative", "#top", "target", "opener"]);
    for kept in [
        r#"<a href="https://shop.example/order?id=1&amp;n=2">g</a>"#,
        r#"<a href="mailto:help@shop.example">h</a>"#,
        r#"<a href="tel:+6621234567">i</a>"#,
        "<a>a</a>",
        "<a>f</a>",
    ] {
        assert!(page.contains(kept), "{kept} in {page}");
    }
}

#[test]
fn the_pages_head_says_nothing_but_its_styles() {
    let page = safe(
        r#"<html><head><title>Phish</title><base href="https://evil.example/"><meta http-equiv="refresh"
        content="0;url=https://evil.example"><link rel="stylesheet" href="https://evil.example/a.css">
        <link rel="preload" href="https://evil.example/b.png"><link rel="prefetch" href="https://evil.example/c">
        <style>p { color: #333 }</style></head><body><p>Hi</p><meta http-equiv="refresh" content="0"></body></html>"#,
    );
    assert_left_out(
        &format!("{}{}", page.styles, page.body),
        &["phish", "evil.example", "<base", "<meta", "<link", "refresh"],
    );
    assert_eq!(page.styles, "p { color: #333 }\n");
    assert_eq!(page.body, "<body><p>Hi</p></body>");
}

#[test]
fn pictures_are_named_by_their_place_among_the_drawings_sources() {
    let sources = [ImageSource::Attached("logo".to_owned()), remote("https://cdn.example/hero.png")];
    let page = original(
        r##"<style>.hero { background: #fff url("https://cdn.example/hero.png") no-repeat }
        .band { background-image: url(cid:logo) }</style>
        <table background="https://cdn.example/paper.png"><tr><td style="background: url('https://cdn.example/td.png')">
        <img src="https://cdn.example/hero.png" srcset="https://evil.example/2x.png 2x" usemap="#m" alt="Hero">
        <img src="cid:logo"><img src="https://cdn.example/new.png"><img src="/relative.png">
        <img src="https://cdn.example/new.png"></td></tr></table>"##,
        ColorScheme::Light,
        &sources,
        address,
    );
    let all = format!("{}{}", page.styles, page.body);
    assert_left_out(&all, &["cdn.example", "evil.example", "srcset", "usemap", "relative", "cid:"]);
    assert!(
        page.styles.contains(r#".hero { background: #fff url("ore-mail:picture/1") no-repeat }"#),
        "{}",
        page.styles
    );
    assert!(page.styles.contains(r#".band { background-image: url("ore-mail:picture/0") }"#), "{}", page.styles);
    for kept in [
        r#"<img src="ore-mail:picture/1" alt="Hero">"#,
        r#"<img src="ore-mail:picture/0">"#,
        r#"<img src="ore-mail:picture/4">"#,
        r#"<table background="ore-mail:picture/2">"#,
        r#"<td style="background: url(&quot;ore-mail:picture/3&quot;)">"#,
    ] {
        assert!(page.body.contains(kept), "{kept} in {}", page.body);
    }
    let mut named = sources.to_vec();
    named.extend(["paper", "td", "new"].map(|name| remote(&format!("https://cdn.example/{name}.png"))));
    assert_eq!(page.sources, named, "the drawing's first, at the same places");
    assert_eq!(page.body.matches("<img").count(), 4, "a picture that can't load shows nothing");
    assert_eq!(page.body.matches("picture/4").count(), 2, "a picture shown twice is named once");
}

#[test]
fn a_sheet_keeps_its_style_and_media_rules_and_what_only_styles_in_them() {
    let page = safe(
        r#"<style>
        @import url(https://evil.example/a.css);
        @font-face { font-family: Brand; src: url(https://evil.example/b.woff2) }
        @keyframes pulse { from { opacity: 0 } to { opacity: 1 } }
        @supports (display: grid) { .g { display: grid } }
        /* the button */ .btn, a.btn:hover { color: #fff; background: #f80; border-radius: 4px }
        @media screen and (max-width: 600px) { .col { width: 100% !important; display: block } }
        .x { behavior: url(x.htc); -moz-binding: url(x.xml#y); width: expression(alert(1)); color: red }
        .y { position: fixed; top: 0 } .s { position: sticky } .r { position: relative; top: 2px }
        .z { background-image: image-set("a.png" 1x); background: -webkit-image-set(url(a.png) 1x) }
        .t { background: url(https://track.example/open.gif) }
        .v { --brand: #f80; color: var(--brand) }
        .u { font-family: "Segoe UI", Roboto, sans-serif; cursor: url(https://evil.example/c.cur), auto }
        .w { content: "\"}</style><script>steal()</script>"; color: blue }
        </style>"#,
    );
    assert_left_out(
        &page.styles,
        &[
            "@import",
            "font-face",
            "brand;",
            "keyframes",
            "supports",
            "behavior",
            "binding",
            "expression",
            "fixed",
            "sticky",
            "image-set",
            "evil",
            "track.example",
            "steal",
            "<",
            "\\",
            "/*",
            "cursor",
        ],
    );
    for kept in [
        ".btn, a.btn:hover { color: #fff; background: #f80; border-radius: 4px }\n",
        "@media screen and (max-width: 600px) {\n.col { width: 100% !important; display: block }\n}\n",
        ".x { color: red }\n",
        ".y { top: 0 }\n",
        ".r { position: relative; top: 2px }\n",
        r#".t { background: url("ore-mail:picture/0") }"#,
        ".v { --brand: #f80; color: var(--brand) }\n",
        r#".u { font-family: "Segoe UI", Roboto, sans-serif }"#,
    ] {
        assert!(page.styles.contains(kept), "{kept:?} in {}", page.styles);
    }
    assert_eq!(page.sources, [remote("https://track.example/open.gif")], "loads only at its address");
    // The page's `</style>` ends its sheet, for a browser as for this reader: what follows is
    // the page's body, its script left out.
    assert_left_out(&page.body, &["<script", "steal"]);
}

#[test]
fn what_a_browser_could_read_otherwise_is_left_out_and_the_rest_kept_as_read() {
    let picture = r#"url("ore-mail:picture/0")"#;
    for (sheet, kept) in [
        (
            r#"a[title="x\"] { color: red } b { background: url(https://evil.example/a) }"#,
            format!("b {{ background: {picture} }}\n"),
        ),
        ("p { color: red; background: url(https://evil.example/a }", "p { color: red }\n".to_owned()),
        (
            "p { color: (red; } q { background: url(https://evil.example/a) }",
            format!("q {{ background: {picture} }}\n"),
        ),
        ("p { content: 'a\nb'; color: red }", "p { color: red }\n".to_owned()),
        ("p<q { color: red }", String::new()),
        ("p { color: red } @media (a<b) { p { color: blue } }", "p { color: red }\n".to_owned()),
    ] {
        assert_eq!(safe(&format!("<style>{sheet}</style>")).styles, kept, "{sheet}");
    }
}

#[test]
fn a_style_attribute_keeps_what_only_styles() {
    let page = written(
        r#"<div style="color: red; background: url(cid:logo) no-repeat; behavior: url(x); width: expression(1);
        /* note */ padding: 4px !important; position: fixed; x&quot;y: 1">Hi</div><p style="behavior: url(x)">Bye</p>"#,
    );
    assert!(
        page.contains(
            r#"<div style="color: red; background: url(&quot;ore-mail:picture/0&quot;) no-repeat; padding: 4px !important">"#
        ),
        "{page}"
    );
    assert!(page.contains("<p>Bye</p>"), "an attribute that keeps nothing is left out: {page}");
}

#[test]
fn forms_show_their_words_but_take_nothing_in() {
    let page = written(
        r#"<form action="https://evil.example/collect" method="post"><label for="n">Name</label>
        <input id="n" name="q" value="secret"><button formaction="https://evil.example">Send</button>
        <select><option>One</option></select><textarea>typed</textarea><output>out</output></form>"#,
    );
    assert_left_out(
        &page,
        &["<form", "action", "evil", "<input", "secret", "<select", "one", "<textarea", "typed", "out<"],
    );
    assert!(page.contains("Name") && page.contains("Send"), "{page}");
}

#[test]
fn elements_known_only_to_others_keep_what_they_hold() {
    let page = written(
        "<p>A<o:p>&nbsp;</o:p></p><custom-card>Card</custom-card><details><summary>More</summary>Detail</details>\
         <picture><source srcset=\"https://evil.example/w.webp\"><img src=\"cid:pic\"></picture><center>Mid</center>",
    );
    assert_left_out(&page, &["<o:p", "<custom-card", "<details", "<summary", "<picture", "<source", "evil"]);
    for kept in ["Card", "More", "Detail", r#"<img src="ore-mail:picture/0">"#, "<center>Mid</center>"] {
        assert!(page.contains(kept), "{kept} in {page}");
    }
}

#[test]
fn the_body_keeps_how_the_page_styles_it() {
    let page = safe(
        r##"<body bgcolor="#eeeeee" text="#333333" style="margin: 0" onload="x()" class="b" data-x="1">Hi</body>"##,
    );
    assert_eq!(page.body, r##"<body bgcolor="#eeeeee" text="#333333" style="margin: 0" class="b">Hi</body>"##);
    assert_eq!(safe("").body, "<body></body>");
}

#[test]
fn text_and_values_are_written_as_their_characters() {
    let page = written(
        r#"<p title="say &quot;hi&quot; &amp; <go>">1 &lt; 2 &amp;&amp; <b>3 &gt; 2</b></p><pre>

two lines</pre><table><tr><td colspan="2" aria-label="Total" data-track="x">฿1,200</td></tr></table>"#,
    );
    assert!(
        page.contains(r#"<p title="say &quot;hi&quot; &amp; &lt;go&gt;">1 &lt; 2 &amp;&amp; <b>3 &gt; 2</b></p>"#),
        "{page}"
    );
    assert!(page.contains("<pre>\n\ntwo lines</pre>"), "the blank line under its start stays: {page}");
    assert!(page.contains(r#"<td colspan="2" aria-label="Total">฿1,200</td>"#), "{page}");
}

#[test]
fn a_page_however_crafted_is_written_in_time_with_its_length() {
    let deep = format!("{}Deep{}", "<div><span>".repeat(20_000), "</span></div>".repeat(20_000));
    let page = safe(&deep);
    assert!(page.body.len() < deep.len(), "the parser reads as deep as a browser does");
    let urls: String = (0..20_000).map(|n| format!("url(cid:p{n}) ")).collect();
    let page = safe(&format!("<style>p {{ background: {urls} }}</style><p>Hi</p>"));
    assert!(page.styles.is_empty(), "a declaration drawing more than a page loads is left out");
    assert!(page.sources.is_empty(), "and names none of its pictures");
    let pictures: String = (0..MAX_IMAGES + 40).map(|n| format!(r#"<img src="cid:p{n}">"#)).collect();
    let page = safe(&pictures);
    assert_eq!(page.sources.len(), MAX_IMAGES, "as many pictures as a page loads, no more");
    assert_eq!(page.body.matches("<img").count(), MAX_IMAGES);
}

#[test]
fn the_sheet_is_read_in_the_scheme_ore_reads_the_page_in() {
    let sheet = "<style>p { color: #111 }
        @media (prefers-color-scheme: dark) { p { color: #eee } .logo { background: url(cid:dark) } }
        @media screen and (prefers-color-scheme: light) { p { color: #222 } }
        @media not all and (prefers-color-scheme: dark) { q { color: #333 } }
        @media (prefers-color-scheme: dark) and (max-width: 600px) { p { color: #999 } }
        @media (max-width: 600px) { .col { display: block } }</style>";
    let light = original(sheet, ColorScheme::Light, &[], address);
    assert_eq!(
        light.styles,
        "p { color: #111 }\np { color: #222 }\nq { color: #333 }\n\
         @media (max-width: 600px) {\n.col { display: block }\n}\n"
    );
    assert!(light.sources.is_empty(), "the other scheme's pictures aren't loaded: {:?}", light.sources);
    let dark = original(sheet, ColorScheme::Dark, &[], address);
    assert_eq!(
        dark.styles,
        "p { color: #111 }\np { color: #eee }\n.logo { background: url(\"ore-mail:picture/0\") }\n\
         @media (max-width: 600px) {\n.col { display: block }\n}\n"
    );
    assert_eq!(dark.sources, [ImageSource::Attached("dark".to_owned())]);
}

#[test]
fn lengths_of_the_views_height_are_left_out() {
    let page = written(
        r#"<style>.hero { min-height: 100vh; height: calc(50VH + 2px); padding: 2vmin; margin: .5svh }
        .w { width: 50vw; height: 120px; font-size: 3vmax } .h1vh { color: #1fvh } .t { content: "5vh" }</style>
        <div style="height: 100dvh; width: 80vw">Hi</div>"#,
    );
    assert_left_out(&page, &["100vh", "vh +", "vmin", "svh", "vmax", "dvh"]);
    for kept in [
        ".w { width: 50vw; height: 120px }",
        ".h1vh { color: #1fvh }",
        r#".t { content: "5vh" }"#,
        r#"<div style="width: 80vw">Hi</div>"#,
    ] {
        assert!(page.contains(kept), "{kept} in {page}");
    }
}

#[test]
fn a_declaration_left_out_names_none_of_its_pictures() {
    let page = safe(
        r#"<style>p { background: url(cid:a), url(/relative.png) } q<b { background: url(cid:b) }
        @media (x<y) { p { background: url(cid:c) } }</style><p style="background: url(cid:d) \">Hi</p>"#,
    );
    assert!(page.styles.is_empty() && page.sources.is_empty(), "{:?} {:?}", page.styles, page.sources);
}
