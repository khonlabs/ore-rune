use super::*;

#[test]
fn a_name_taken_already_gets_a_number_before_its_extension() {
    assert_eq!(numbered("Plan.pdf", 1, LONGEST_NAME), "Plan.pdf");
    assert_eq!(numbered("Plan.pdf", 2, LONGEST_NAME), "Plan (2).pdf");
    assert_eq!(numbered("notes", 11, LONGEST_NAME), "notes (11)");
    assert_eq!(numbered(".profile", 2, LONGEST_NAME), ".profile (2)");
    assert_eq!(numbered("1. What we agreed on Friday", 2, LONGEST_NAME), "1. What we agreed on Friday (2)");
}

#[test]
fn a_name_with_no_room_is_cut_short_and_keeps_its_number_and_extension() {
    let long = format!("{} budget.xlsx", "a".repeat(200));
    assert_eq!(numbered(&long, 1, 40), format!("{}.xlsx", "a".repeat(35)));
    assert_eq!(numbered(&long, 2, 40), format!("{} (2).xlsx", "a".repeat(31)));
    assert_eq!(numbered("a b.txt", 1, 6), "a.txt", "no space is left at the cut");
}

#[test]
fn a_name_as_long_as_can_be_still_takes_a_number() {
    let name = |letter: &str| format!("{}.pdf", letter.repeat((LONGEST_NAME - 4) / length(letter)));
    for longest in [name("a"), name("ก"), name("🎉")] {
        assert_eq!(numbered(&longest, 1, LONGEST_NAME), longest);
        let second = numbered(&longest, 2, LONGEST_NAME);
        assert!(second.ends_with(" (2).pdf"), "{second}");
        assert!((LONGEST_NAME - 4..=LONGEST_NAME).contains(&length(&second)), "cut by no more than it must be");
    }
}
