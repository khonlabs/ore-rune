use super::*;
use crate::document::css::declarations;

/// What an element declaring `own` inherits and sets, inside one that has `around`.
fn inside(around: &Variables, own: &str) -> Variables {
    let mut variables = around.clone();
    variables.extend(&[], &declarations(own));
    variables
}

fn page(own: &str) -> Variables {
    inside(&Variables::default(), own)
}

#[test]
fn a_property_is_inherited_until_it_is_set_again() {
    let around = page("--brand: #1a73e8; --Brand: teal; --button: 1px solid var(--brand)");
    assert_eq!(around.resolve("var(--button)").as_deref(), Some("1px solid #1a73e8"));
    assert_eq!(around.resolve("0 VAR( --Brand ) 0").as_deref(), Some("0 teal 0"), "a name's case counts");
    let within = inside(&around, "--brand: red !important; --brand: blue");
    assert_eq!(within.resolve("var(--button)").as_deref(), Some("1px solid red"));
    assert_eq!(around.resolve("var(--brand)").as_deref(), Some("#1a73e8"), "it is the element's own");
}

#[test]
fn a_property_that_is_not_set_leaves_what_it_falls_back_to() {
    let variables = page("--brand: red; --cycle: var(--other); --other: var(--cycle, blue)");
    assert_eq!(variables.resolve("var(--none, rgb(1, 2, 3))").as_deref(), Some("rgb(1, 2, 3)"));
    assert_eq!(variables.resolve("var(--none, var(--brand))").as_deref(), Some("red"));
    assert_eq!(variables.resolve("var(--none,) 1px").as_deref(), Some(" 1px"));
    assert_eq!(variables.resolve("var(--cycle)").as_deref(), Some("blue"));
    assert_eq!(variables.resolve("var(--none)"), None, "no value at all");
    assert_eq!(variables.resolve("'var(--none)' my-var(--none)").as_deref(), Some("'var(--none)' my-var(--none)"));
}

#[test]
fn a_property_that_names_itself_has_what_it_inherits() {
    let around = page("--stack: Arial");
    assert_eq!(
        inside(&around, "--stack: Inter, var(--stack)").resolve("var(--stack)").as_deref(),
        Some("Inter, Arial")
    );
    assert_eq!(page("--stack: Inter, var(--stack)").resolve("var(--stack, serif)").as_deref(), Some("serif"));
}

#[test]
fn what_comes_to_more_than_any_value_is_none() {
    let twice = |n: usize| format!("--p{n}: var(--p{0}) var(--p{0}); ", n + 1);
    let doubled = page(&((0..7).map(twice).collect::<String>() + "--p7: " + &"x".repeat(40)));
    assert_eq!(doubled.resolve("var(--p1)").map(|value| value.len()), Some(64 * 41 - 1));
    assert_eq!(doubled.resolve("var(--p0)"), None);
}
