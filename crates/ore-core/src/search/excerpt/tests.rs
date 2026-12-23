use super::*;
use crate::search::Reach;

fn words(words: &[&str]) -> Vec<Needle> {
    words.iter().map(|w| Needle::new(w, Reach::Prefix).expect("a word")).collect()
}

#[test]
fn a_match_near_the_start_shows_the_text_from_its_start() {
    assert_eq!(excerpt(&words(&["budget"]), "The budget is attached.").as_deref(), Some("The budget is attached."));
}

#[test]
fn a_match_further_in_shows_a_few_words_before_it() {
    let text = "Thanks for the call this morning. As promised, the quarterly numbers are in.";
    assert_eq!(excerpt(&words(&["quarterly"]), text).as_deref(), Some("…As promised, the quarterly numbers are in."));
}

#[test]
fn the_first_of_several_words_decides_and_whitespace_runs_are_one_space() {
    let text = "Hi team,\n\n   Lunch is\ton me today.\r\nThe plan for Friday: lunch again.";
    assert_eq!(
        excerpt(&words(&["plan", "lunch"]), text).as_deref(),
        Some("Hi team, Lunch is on me today. The plan for Friday: lunch again.")
    );
}

#[test]
fn words_match_as_search_marks_them() {
    let text = "An explanation, at some length, before the café plans.";
    assert_eq!(excerpt(&words(&["plan"]), text).as_deref(), Some("…before the café plans."));
    assert_eq!(excerpt(&words(&["cafe"]), text).as_deref(), Some("…length, before the café plans."));
    assert_eq!(excerpt(&words(&["planet"]), text), None);
    assert_eq!(excerpt(&[], text), None);
}

/// Thai has no spaces to start at, so the excerpt starts inside a run of it, but never on a mark
/// that belongs to the letter before.
#[test]
fn thai_starts_inside_a_run_yet_never_on_a_mark_of_the_letter_before() {
    let text = format!("{}ประชุมผู้ถือหุ้น", "การนัดหมายผู้ถือหุ้นที่สำคัญ".repeat(3));
    let excerpt = excerpt(&words(&["ประชุม"]), &text).expect("the word is there");
    let shown = excerpt.strip_prefix('…').expect("it starts inside the text");
    assert!(shown.ends_with("ประชุมผู้ถือหุ้น"));
    assert_eq!(shown.graphemes(true).count(), LEAD + "ประชุมผู้ถือหุ้น".graphemes(true).count());
    let first = shown.chars().next().unwrap();
    assert!(!matches!(first, '\u{0E31}' | '\u{0E34}'..='\u{0E3A}' | '\u{0E47}'..='\u{0E4E}'), "{first:?}");
}

#[test]
fn a_long_text_is_cut_well_past_what_a_row_shows() {
    let text = format!("plan {}", "word ".repeat(100));
    let excerpt = excerpt(&words(&["plan"]), &text).unwrap();
    assert!((LENGTH - 5..=LENGTH).contains(&excerpt.chars().count()), "{}", excerpt.chars().count());
    assert!(excerpt.starts_with("plan word"));
}
