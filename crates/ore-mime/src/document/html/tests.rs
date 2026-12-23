//! What Ore leaves out of a page too large to read whole, as the reader notes it.

use ore_core::document::Approximation::{self, *};
use ore_core::document::Approximations;

use super::document;
use crate::document::{MAX_IMAGES, MAX_NESTING};

/// What is left out of `html`.
fn approximations(html: &str) -> Approximations {
    document(html).approximations()
}

fn only(kind: Approximation) -> Approximations {
    [kind].into_iter().collect()
}

#[test]
fn a_page_read_whole_leaves_nothing_out() {
    let pages = [
        r#"<style>.card { background: #fff; border-radius: 8px; padding: 16px }</style>
        <table width="600" align="center"><tr><td class="card"><h1>Welcome</h1>
        <p style="color: #333">Thanks for joining.</p><img src="cid:logo" width="120" align="middle"></td></tr></table>"#,
        "Hello,<br>Lunch at noon?",
        r#"<div style="position: absolute; top: 0">Sale</div>"#,
        r#"<table align="left" width="280"><tr><td>One</td></tr></table>"#,
        r#"<style>.g { display: grid; grid-template-columns: 1fr 1fr }</style><div class="g">a</div>"#,
        r#"<div style="background: linear-gradient(#f80, #f08); color: #fff">Hi</div>"#,
    ];
    for page in pages {
        assert!(approximations(page).is_empty(), "{page}");
    }
}

#[test]
fn what_is_left_out_of_any_reading_is_noted() {
    let deep = r#"<div style="border: 1px solid #ccc">"#.repeat(MAX_NESTING + 2);
    let page = format!(
        "<style>.deep {{ display: none }} @media (max-width: 480px) {{ .deep {{ display: block }} }}</style>
         <div class=\"deep\">{deep}Hi"
    );
    assert_eq!(approximations(&page), only(NestingCut), "a narrow window's alone shows it");
}

#[test]
fn what_ore_leaves_out_of_a_page_too_large_is_noted() {
    let pictures: String = (0..=MAX_IMAGES).map(|n| format!(r#"<img src="cid:p{n}" width="40">"#)).collect();
    assert_eq!(approximations(&pictures), only(PicturesCut));
    let within: String = (0..MAX_IMAGES).map(|n| format!(r#"<img src="cid:p{n}" width="40">"#)).collect();
    assert!(approximations(&within).is_empty());

    let boxed = |depth: usize| {
        let open = r#"<div style="border: 1px solid #ccc">"#.repeat(depth);
        format!("{open}Deep{}", "</div>".repeat(depth))
    };
    assert_eq!(approximations(&boxed(MAX_NESTING + 2)), only(NestingCut));
    assert!(approximations(&boxed(MAX_NESTING)).is_empty());

    // Each of its rules tried against each of its elements spends the budget of matching them.
    let rules = "div { color: #333 } ".repeat(2100);
    let page = format!("<style>{rules}</style>{}", "<div>Hi</div>".repeat(2100));
    assert_eq!(approximations(&page), only(StylesCut));
}
