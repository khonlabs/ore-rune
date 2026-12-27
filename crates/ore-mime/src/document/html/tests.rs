//! What Ore leaves out of a page that a browser shows, as the reader notes it.

use super::document;
use crate::document::{MAX_IMAGES, MAX_NESTING};

fn is_partial(html: &str) -> bool {
    document(html).is_partial()
}

#[test]
fn a_page_read_whole_leaves_nothing_out() {
    for page in [
        r#"<style>.card { background: #fff; border-radius: 8px; padding: 16px }</style>
        <table width="600" align="center"><tr><td class="card"><h1>Welcome</h1>
        <p style="color: #333; text-shadow: none">Thanks for joining.</p><img src="cid:logo" width="120"></td></tr></table>"#,
        "Hello,<br>Lunch at noon?",
        r#"<div style="position: absolute; top: 0">Sale</div>"#,
        r#"<style>.g { display: grid; grid-template-columns: 1fr 1fr }</style><div class="g">a</div>"#,
        r#"<div style="background: linear-gradient(#f80, #f08); color: #fff">Hi</div>"#,
        r#"<style>.tilted { transform: rotate(4deg) }</style><p>No element of its own has it</p>"#,
        r#"<div style="display: none; transform: rotate(4deg)">Hidden</div><p>Hi</p>"#,
    ] {
        assert!(!is_partial(page), "{page}");
    }
}

#[test]
fn an_effect_ore_does_not_draw_leaves_something_out_in_whichever_reading_has_it() {
    assert!(is_partial(r#"<p style="-webkit-transform: rotate(4deg)">Sale</p>"#));
    assert!(is_partial(r#"<img src="cid:logo" style="filter: grayscale(1)">"#));
    assert!(is_partial(r#"<style>p::before { content: "New"; writing-mode: vertical-rl }</style><p>Hi</p>"#));
    let narrow = "<style>@media (max-width: 480px) { p { columns: 2 } }</style><p>Hi</p>";
    assert!(is_partial(narrow), "a narrow window's alone has it");
}

#[test]
fn a_page_too_large_leaves_the_rest_of_it_out() {
    let pictures = |many: usize| (0..many).map(|n| format!(r#"<img src="cid:p{n}" width="40">"#)).collect::<String>();
    assert!(is_partial(&pictures(MAX_IMAGES + 1)));
    assert!(!is_partial(&pictures(MAX_IMAGES)));

    let boxed = |depth: usize| {
        let open = r#"<div style="border: 1px solid #ccc">"#.repeat(depth);
        format!("{open}Deep{}", "</div>".repeat(depth))
    };
    assert!(is_partial(&boxed(MAX_NESTING + 2)));
    assert!(!is_partial(&boxed(MAX_NESTING)));

    // Each of its rules tried against each of its elements spends the budget of matching them.
    let rules = "div { color: #333 } ".repeat(2100);
    assert!(is_partial(&format!("<style>{rules}</style>{}", "<div>Hi</div>".repeat(2100))));
}
