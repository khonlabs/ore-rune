//! What a page's drawing comes near rather than lays out as a browser does, as the reader notes it.

use ore_core::document::Approximation::{self, *};
use ore_core::document::Approximations;

use super::document;
use crate::document::{MAX_IMAGES, MAX_NESTING};

/// What drawing `html` comes near.
fn approximations(html: &str) -> Approximations {
    document(html).approximations()
}

fn only(kind: Approximation) -> Approximations {
    [kind].into_iter().collect()
}

#[test]
fn a_page_drawn_as_it_asks_comes_near_in_nothing() {
    let page = r#"<style>.card { background: #fff; border-radius: 8px; padding: 16px }</style>
        <table width="600" align="center"><tr><td class="card"><h1>Welcome</h1>
        <p style="color: #333">Thanks for joining.</p><img src="cid:logo" width="120" align="middle"></td></tr></table>"#;
    assert!(approximations(page).is_empty());
    assert!(approximations("Hello,<br>Lunch at noon?").is_empty());
}

#[test]
fn boxes_placed_by_coordinates_floated_or_on_a_grid_are_noted() {
    let cases = [
        (r#"<div style="position: absolute; top: 0">Sale</div>"#, Positioned),
        (r#"<div style="position: fixed">Sale</div>"#, Positioned),
        (r#"<div style="float: left; width: 50%">One</div><div>Two</div>"#, Floated),
        (r#"<table align="left" width="280"><tr><td>One</td></tr></table>"#, Floated),
        (r#"<table align="right" width="280"><tr><td>Two</td></tr></table>"#, Floated),
        (r#"<p><img src="cid:a" align="left" width="80">Words beside it.</p>"#, Floated),
        (r#"<style>.g { display: grid; grid-template-columns: 1fr 1fr }</style><div class="g">a</div>"#, Grid),
        (r#"<div style="background: linear-gradient(#f80, #f08); color: #fff">Hi</div>"#, Gradient),
        (r#"<table><tr><td style="background-image: radial-gradient(#fff, #000)">Hi</td></tr></table>"#, Gradient),
    ];
    for (page, kind) in cases {
        assert_eq!(approximations(page), only(kind), "{page}");
    }
}

#[test]
fn what_the_cascade_undoes_or_hides_is_not_noted() {
    let undone = r#"<style>.x { position: absolute; float: left; display: grid }</style>
        <div class="x" style="position: static; float: none; display: block; width: 40%">Hi</div>"#;
    assert!(approximations(undone).is_empty(), "its own style wins");
    let hidden = r#"<div style="display: none"><div style="display: grid">Hi</div></div>"#;
    assert!(approximations(hidden).is_empty(), "nothing of it shows");
    let across = r#"<table align="left" width="100%"><tr><td>Hi</td></tr></table>"#;
    assert!(approximations(across).is_empty(), "a box floated across the whole sits on lines of its own");
    let relative = r#"<div style="position: relative">Hi</div>"#;
    assert!(approximations(relative).is_empty(), "set where it flows");
    let plain_fill = r#"<div style="background: #f80 url(cid:wave) no-repeat">Hi</div>"#;
    assert!(approximations(plain_fill).is_empty(), "one colour and a picture");
}

#[test]
fn a_page_read_in_both_schemes_comes_near_in_what_either_reading_does() {
    let page = r#"<meta name="color-scheme" content="light dark">
        <style>@media (prefers-color-scheme: dark) { .hero { background: linear-gradient(#000, #333) } }</style>
        <div class="hero">Hi</div>"#;
    assert_eq!(approximations(page), only(Gradient));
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
