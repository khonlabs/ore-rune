use super::*;
use crate::Block;

fn said(text: &str) -> Part {
    Part::Said(Text::parse(text))
}

#[test]
fn an_answer_without_an_email_is_what_it_says() {
    let reply = Reply::parse("Charles asks to meet on Tuesday [1].\n\n- Bring the specs\n- Reply by Friday");
    assert_eq!(reply.parts().len(), 1);
    let Part::Said(text) = &reply.parts()[0] else { panic!("said") };
    assert_eq!(text.blocks().len(), 3);
    assert_eq!(text.blocks()[1], Block::Item { number: None, text: "Bring the specs".to_owned() });
    assert_eq!(reply.drafts().count(), 0);
}

#[test]
fn an_email_is_set_apart_as_a_draft() {
    let reply =
        Reply::parse("Here is a reply:\n\n<email>\nHi Charles,\n\nTuesday works.\n\nAda\n</email>\n\nWant it shorter?");
    assert_eq!(
        reply.parts(),
        [
            said("Here is a reply:"),
            Part::Draft("Hi Charles,\n\nTuesday works.\n\nAda".to_owned()),
            said("Want it shorter?"),
        ]
    );
    assert_eq!(reply.drafts().collect::<Vec<_>>(), ["Hi Charles,\n\nTuesday works.\n\nAda"]);
    assert_eq!(reply.plain(), "Here is a reply:\n\nHi Charles,\n\nTuesday works.\n\nAda\n\nWant it shorter?");
}

#[test]
fn an_answer_may_hold_several_emails() {
    let reply = Reply::parse("<EMAIL>Short one.</EMAIL>\nOr:\n<email>A longer one.</email>");
    assert_eq!(reply.drafts().collect::<Vec<_>>(), ["Short one.", "A longer one."]);
    assert_eq!(reply.parts().len(), 3);
}

#[test]
fn an_email_still_being_written_is_a_draft_already() {
    let reply = Reply::parse("Sure:\n\n<email>\nHi Charles,\n\nTues");
    assert_eq!(reply.parts(), [said("Sure:"), Part::Draft("Hi Charles,\n\nTues".to_owned())]);
}

#[test]
fn a_tag_half_written_shows_as_nothing() {
    for cut in ["Sure:\n\n<", "Sure:\n\n<em", "Sure:\n\n<email"] {
        assert_eq!(Reply::parse(cut).parts(), [said("Sure:")], "{cut}");
    }
    let closing = Reply::parse("<email>Hi there</ema");
    assert_eq!(closing.parts(), [Part::Draft("Hi there".to_owned())]);
    // A lone angle bracket that starts no tag is the model's own.
    assert_eq!(Reply::parse("x < y").parts(), [said("x < y")]);
    assert_eq!(Reply::parse("a <b").parts(), [said("a <b")]);
}

#[test]
fn a_draft_loses_what_wraps_it() {
    let reply = Reply::parse("<email>\nSubject: Re: Tuesday\n\nHi Charles,\nYes.\n</email>");
    assert_eq!(reply.parts(), [Part::Draft("Hi Charles,\nYes.".to_owned())]);
    assert!(Reply::parse("<email>  </email>").is_empty());
}

#[test]
fn reasoning_written_out_first_is_left_out() {
    assert_eq!(Reply::parse("<think>Let me see.</think>Tuesday.").parts(), [said("Tuesday.")]);
    assert!(Reply::parse("<think>Still thinking").is_empty());
}

#[test]
fn citations_are_found_where_they_stand() {
    let text = "Charles asks to meet [1], and Ploy agrees [12].";
    let found = cites(text);
    assert_eq!(found.len(), 2);
    assert_eq!((&text[found[0].0.clone()], found[0].1), ("[1]", 1));
    assert_eq!((&text[found[1].0.clone()], found[1].1), ("[12]", 12));
}

#[test]
fn several_cited_at_once_are_each_their_own() {
    let text = "Both say so [2, 5].";
    let found = cites(text);
    assert_eq!(found.len(), 2);
    assert_eq!((&text[found[0].0.clone()], found[0].1), ("2", 2));
    assert_eq!((&text[found[1].0.clone()], found[1].1), ("5", 5));
}

#[test]
fn brackets_that_cite_nothing_are_left_alone() {
    assert!(cites("See [the notes] and [x1], or [] and [ ]").is_empty());
    assert!(cites("An open [3 without its end").is_empty());
    assert!(cites("[12345] is no message").is_empty());
    let nested = cites("[see [4]]");
    assert_eq!(nested.len(), 1);
    assert_eq!(nested[0].1, 4);
}
