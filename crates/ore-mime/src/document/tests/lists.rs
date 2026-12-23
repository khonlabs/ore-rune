//! How lists are read: their markers, their numbers and how far in they stand.

use super::*;

#[test]
fn lists_number_and_nest() {
    assert_eq!(
        outline("<ul><li>One</li><li>Two<ol start=\"3\"><li>Three</li></ol></li><li></li></ul>"),
        "bullets\n  item\n    p: One\n  item\n    p: Two\n    numbers from 3\n      item\n        p: Three\n  item"
    );
    // Items without end tags end where the next starts.
    assert_eq!(outline("<ol><li>a<li>b</ol>"), "numbers from 1\n  item\n    p: a\n  item\n    p: b");
    // An item outside a list is a line.
    assert_eq!(outline("<li>a</li><li>b</li>"), "p: a⏎b");
}

#[test]
fn a_list_keeps_its_markers_and_an_item_its_number() {
    assert_eq!(
        outline("<ol type=a start=3><li>a</li><li value=7>b</li><li style=\"list-style-type:upper-roman\">c</li></ol>"),
        "numbers from 3\n  item LowerLetter\n    p: a\n  item LowerLetter no. 7\n    p: b\n  item UpperRoman\n    p: c"
    );
    assert_eq!(
        outline("<ul style=\"list-style:square inside\"><li>a</li></ul>"),
        "bullets\n  item Square inside\n    p: a"
    );
}

#[test]
fn a_list_stands_in_as_far_as_its_page_sets_it() {
    let list = |style: &str| outline(&format!("<ul style=\"{style}\"><li>a</li></ul>"));
    assert_eq!(list(""), "bullets\n  item\n    p: a", "as far as the reader sets one in");
    assert_eq!(list("padding-left:20px"), "bullets indent 20\n  item\n    p: a");
    assert_eq!(list("margin:0;padding:0;list-style:none"), "bullets indent 0\n  item Nothing\n    p: a");
    assert_eq!(list("margin-left:25px"), "bullets{margin 0 0 0 25} indent 40\n  item\n    p: a");
}

#[test]
fn the_room_between_items_is_the_margins_that_meet_there() {
    assert_eq!(
        outline("<ul><li><p>a</p></li><li style=\"margin-top:20px\">b</li></ul>"),
        "bullets\n  item below ¶\n    p: a\n  item above space 20\n    p: b"
    );
    // Those at its ends are the list's own.
    assert_eq!(
        outline("x<ul style=\"margin:0\"><li><p>a</p></li></ul>y"),
        "p: x\n¶\nbullets indent 40\n  item\n    p: a\n¶\np: y"
    );
}

#[test]
fn what_stands_loose_in_a_list_is_under_its_last_item() {
    assert_eq!(
        outline("<ul>text<li>a</li><ul><li>nested</li></ul></ul>"),
        "bullets\n  item Nothing\n    p: text\n  item\n    p: a\n    bullets\n      item\n        p: nested"
    );
    assert_eq!(
        outline("<ul><li>a</li><div style=\"display:table-cell\">b</div></ul>"),
        "bullets\n  item\n    p: a\n    table of 1\n      td baseline(p: b)"
    );
}
