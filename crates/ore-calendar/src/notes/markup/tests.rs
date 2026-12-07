use super::*;

fn tag(name: &str, closing: bool, attributes: &'static str) -> Piece<'static> {
    Piece::Tag(Tag { name: name.to_owned(), closing, attributes })
}

fn pieces(notes: &str) -> Vec<Piece<'_>> {
    Pieces::new(notes).collect()
}

#[test]
fn notes_are_cut_into_words_and_tags() {
    assert_eq!(
        pieces("A <b>bold</b><br/>line"),
        [
            Piece::Words("A "),
            tag("b", false, ""),
            Piece::Words("bold"),
            tag("b", true, ""),
            tag("br", false, "/"),
            Piece::Words("line"),
        ]
    );
    assert_eq!(pieces("<P CLASS=x>"), [tag("p", false, " CLASS=x")], "names in lowercase");
    assert_eq!(
        pieces("x<!-- a > b -->y<!DOCTYPE html>"),
        [Piece::Words("x"), Piece::Aside, Piece::Words("y"), Piece::Aside]
    );
}

#[test]
fn a_less_than_that_starts_no_tag_is_words() {
    for notes in ["x < 5 and y > 3", "Bob <bob@example.com>", "Join <https://x.example/a>", "I <3 it", "<ไทย>", "a <b"]
    {
        assert_eq!(pieces(notes), [Piece::Words(notes)], "{notes}");
        assert!(!has_markup(notes), "{notes}");
    }
    assert_eq!(
        pieces("a < b <i>c</i>"),
        [Piece::Words("a < b "), tag("i", false, ""), Piece::Words("c"), tag("i", true, "")]
    );
}

#[test]
fn attributes_are_read_with_their_quotes_and_references() {
    let [Piece::Tag(link)] = &pieces("<a title='a > b' HREF=\"https://x.example/?a=1&amp;b=2\" data-x>")[..] else {
        panic!("one tag")
    };
    assert_eq!(link.attribute("href").as_deref(), Some("https://x.example/?a=1&b=2"));
    assert_eq!(link.attribute("title").as_deref(), Some("a > b"), "a > in quotes is part of the value");
    assert_eq!(link.attribute("data-x").as_deref(), Some(""));
    assert_eq!(link.attribute("rel"), None);
    let [Piece::Tag(list)] = &pieces("<ol start=3>")[..] else { panic!("one tag") };
    assert_eq!(list.attribute("start").as_deref(), Some("3"));
}

#[test]
fn a_tag_the_notes_end_inside_reaches_their_end() {
    assert_eq!(pieces("x<a href='y>z"), [Piece::Words("x"), tag("a", false, " href='y>z")]);
    assert_eq!(pieces("x<!-- never closed"), [Piece::Words("x"), Piece::Aside]);
}

#[test]
fn the_words_of_scripts_styles_and_titles_are_skipped() {
    assert_eq!(
        pieces("<style>p { x: 1 }</STYLE>a<script>if (a < b) {}</script >b"),
        [
            tag("style", false, ""),
            tag("style", true, ""),
            Piece::Words("a"),
            tag("script", false, ""),
            tag("script", true, " "),
            Piece::Words("b")
        ]
    );
    assert_eq!(pieces("<title>never closed"), [tag("title", false, "")]);
}

#[test]
fn references_read_as_their_characters() {
    assert_eq!(decode("Plain"), "Plain");
    assert_eq!(
        decode("Tom &amp; Jerry &lt;3 &quot;hi&quot; &#39;x&#39; a&nbsp;b"),
        "Tom & Jerry <3 \"hi\" 'x' a\u{a0}b"
    );
    assert_eq!(decode("caf&#233; &#xE9;t&eacute;"), "café ét&eacute;", "numbered; unknown names stay");
    assert_eq!(decode("a && b"), "a && b");
    assert_eq!(decode("&#0;&#x110000;"), "&#0;&#x110000;", "nothing a person reads");
    assert_eq!(decode("ราคา &ไทย"), "ราคา &ไทย", "an & before letters many bytes long");
}

#[test]
fn crafted_notes_are_read_in_one_pass() {
    let notes = "<a x='".repeat(50_000);
    assert_eq!(Pieces::new(&notes).count(), 1);
    let notes = "<".repeat(200_000) + ">";
    assert_eq!(Pieces::new(&notes).count(), 1);
    let notes = "<b".repeat(100_000);
    assert_eq!(Pieces::new(&notes).count(), 1);
}
