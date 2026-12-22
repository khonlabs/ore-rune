use super::*;
use crate::part;

#[test]
fn a_paragraph_cut_after_its_spaces_is_one_line_again() {
    let text = "It was a bright cold day \r\nin April, and the clocks \r\nwere striking.\r\n\r\nWinston\r\n";
    assert_eq!(
        paragraphs(text, Cut::AfterSpace),
        "It was a bright cold day in April, and the clocks were striking.\n\nWinston\n"
    );
}

#[test]
fn quotes_go_on_only_as_deep_as_they_are() {
    let text = "> Shall we \n> meet?\n>> On \n>> Friday \n> then \nYes \n>\n> ok";
    assert_eq!(paragraphs(text, Cut::AfterSpace), "> Shall we meet?\n>> On Friday \n> then \nYes \n>\n> ok");
}

#[test]
fn a_line_written_behind_a_space_reads_as_it_was() {
    assert_eq!(
        paragraphs(" > not a quote\n From here\n  two in", Cut::AfterSpace),
        "> not a quote\nFrom here\n two in"
    );
}

#[test]
fn a_signature_stands_on_its_own() {
    assert_eq!(paragraphs("Bye \n-- \nPloy \nOre", Cut::AfterSpace), "Bye \n-- \nPloy Ore");
}

#[test]
fn a_space_added_at_a_cut_goes_with_it() {
    assert_eq!(paragraphs("สวัสดี \nครับ  \nผม", Cut::Anywhere), "สวัสดีครับ ผม");
}

#[test]
fn only_a_part_that_says_so_is_put_back_together() {
    let text = |headers: &str| part::parse(format!("{headers}\r\n\r\none \r\ntwo").as_bytes()).text().unwrap();
    assert_eq!(text("Content-Type: text/plain; charset=utf-8; format=Flowed; delsp=yes"), "onetwo");
    assert_eq!(text("Content-Type: text/plain; format=flowed"), "one two");
    assert_eq!(text("Content-Type: text/plain"), "one \r\ntwo");
    assert_eq!(text("Content-Type: text/html; format=flowed"), "one \r\ntwo");
}
