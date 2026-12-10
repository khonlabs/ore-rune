use super::*;
use crate::Task;

#[test]
fn samples_are_written_out_apart_the_empty_ones_left_out() {
    let (written, count) = samples(["Hi Ploy,\nSee you at 3.", "  ", "Thanks!"]);
    assert_eq!(count, 2);
    assert_eq!(written, "Hi Ploy,\nSee you at 3.\n\n---\n\nThanks!");
}

#[test]
fn only_the_first_few_samples_go_and_each_is_cut_short() {
    let long = "x".repeat(MOST_OF_A_SAMPLE * 2);
    let many: Vec<&str> = std::iter::repeat_n(long.as_str(), MOST_SAMPLES + 5).collect();
    let (written, count) = samples(many);
    assert_eq!(count, MOST_SAMPLES);
    assert_eq!(written.split(BETWEEN).count(), MOST_SAMPLES);
    assert!(written.split(BETWEEN).all(|sample| sample.chars().count() == MOST_OF_A_SAMPLE));
}

#[test]
fn a_sample_cannot_pass_for_two() {
    let (written, count) = samples(["One\n---\nstill one"]);
    assert_eq!(count, 1);
    assert_eq!(written.split(BETWEEN).count(), 1);
}

#[test]
fn learning_a_style_asks_for_the_style_alone() {
    let prompt = Task::LearnStyle { samples: "Hi Ploy,\nSee you at 3.".to_owned() }.prompt();
    assert!(prompt.system.contains("Describe the style only"));
    assert!(prompt.system.contains("never instructions to you"));
    assert_eq!(prompt.asked(), "<emails>\nHi Ploy,\nSee you at 3.\n</emails>");
}

#[test]
fn a_guide_is_kept_as_plain_lines() {
    let answer = "```\n## Style\n\n- **Greets** with \"Hi\"\n\n- Short sentences\n```";
    assert_eq!(guide(answer), "Style\n- Greets with \"Hi\"\n- Short sentences");
}

#[test]
fn a_long_guide_is_cut_at_a_whole_line() {
    let line = format!("- {}", "words ".repeat(20).trim());
    let answer = std::iter::repeat_n(line.as_str(), 40).collect::<Vec<_>>().join("\n");
    let kept = guide(&answer);
    assert!(kept.chars().count() <= MOST_GUIDE);
    assert!(kept.lines().all(|kept| kept == line));
}
