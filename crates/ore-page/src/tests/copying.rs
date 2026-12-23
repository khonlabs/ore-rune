//! Selecting a page from top to bottom, and what that copies.

use super::*;

/// What selecting all of the page `html`, `width` points wide, copies.
fn all(html: &str, width: f32) -> String {
    let mut rt = Host::of(html).open(width);
    let [x, y, w, h] = keyed(&rt, "body").rect;
    let corner = (x + w - 0.5, y + h - 0.5);
    copied(&mut rt, (x + 0.5, y + 0.5), corner)
}

#[test]
fn a_page_copies_as_text_with_its_paragraphs_apart() {
    assert_eq!(
        all("<p>One</p><p>Two<br>lines</p><div>Three</div><div>Four</div>", 600.0),
        "One\n\nTwo\nlines\n\nThree\nFour"
    );
}

#[test]
fn a_line_that_ends_because_it_is_full_copies_on() {
    let text = "The quick brown fox jumps over the lazy dog and runs away";
    assert_eq!(all(&format!("<p>{text}</p>"), 150.0), text);
    // Nor does one that ends inside a word too long for it.
    let long = "https://x.example/".to_owned() + &"a".repeat(60);
    assert_eq!(all(&format!("<p>{long}</p>"), 150.0), long);
}

#[test]
fn a_lists_items_copy_with_what_stands_before_them() {
    assert_eq!(all("<ol start=3><li>One<li>Two</ol><ul><li>Three</ul>", 600.0), "3. One\n4. Two\n\n• Three");
}

#[test]
fn a_tables_cells_copy_in_columns_to_paste_into_a_sheet() {
    let html =
        "<table style=\"background:#eee\"><tr><td>Tea<td>120<tr><td style=padding:12px>Milk<td>45</table><p>Total</p>";
    assert_eq!(all(html, 600.0), "Tea\t120\nMilk\t45\n\nTotal");
}

/// What dragging from the start of `first` to the end of `last` copies on `html`.
fn across(html: &str, first: &str, last: &str) -> String {
    let mut rt = open(html);
    let (first, last) = (words(&rt, first).rect, words(&rt, last).rect);
    let middle = |rect: [f32; 4]| rect[1] + rect[3] / 2.0;
    copied(&mut rt, (first[0] + 1.0, middle(first)), (last[0] + last[2] - 1.0, middle(last)))
}

#[test]
fn what_stands_among_a_lines_words_copies_between_them() {
    let badge = "<span style=\"display:inline-block;padding:2px 8px;background:#1a7f37\">Open</span>";
    assert_eq!(
        across(&format!("<div>Pull request {badge} was merged</div>"), "Pull request ", " was merged"),
        "Pull request \tOpen\t was merged"
    );
    // Dragged back from it, too.
    assert_eq!(across(&format!("<div>Status {badge} now</div>"), "Status ", "Open"), "Status \tOpen");
}

#[test]
fn links_with_a_picture_between_them_copy_from_first_to_last() {
    let link = |words: &str| {
        format!("<a href=https://x.example style=\"display:inline-block;vertical-align:middle\">{words}</a>")
    };
    let dot = "<img src=https://x.example/dot.png width=4 height=4 style=\"margin:0 16px;vertical-align:middle\">";
    let foot =
        format!("<div style=text-align:center>{}{dot}{}{dot}{}</div>", link("Help"), link("Terms"), link("Privacy"));
    assert_eq!(across(&foot, "Help", "Privacy"), "Help\tTerms\tPrivacy");
}

#[test]
fn columns_set_as_boxes_in_a_line_copy_one_after_another() {
    let column = |words: &str| {
        format!("<div style=\"display:inline-block;width:50%;vertical-align:top\"><p>{words}<p>And more</div>")
    };
    let html = format!(
        "<div style=\"font-size:0\"><style>p{{font-size:14px}}</style>{}{}</div>",
        column("North"),
        column("South")
    );
    assert_eq!(all(&html, 600.0), "North\n\nAnd more\tSouth\n\nAnd more");
}
