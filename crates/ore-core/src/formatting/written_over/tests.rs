use super::*;

const PLAN: &str = "https://ore.example/plan";

/// `text` with each of `marks` over the first place it says those words.
fn marked(text: &str, marks: &[(&str, Mark)]) -> Formatting {
    let over = |(words, mark): &(&str, Mark)| {
        let start = text.find(words).unwrap_or_else(|| panic!("{words:?} in {text:?}"));
        Marked { range: start..start + words.len(), mark: mark.clone() }
    };
    Formatting { marks: marks.iter().map(over).collect(), lines: Vec::new() }
}

fn link(address: &str) -> Mark {
    Mark::Link(address.to_owned())
}

fn picture(id: &str) -> Mark {
    Mark::Picture { id: id.to_owned(), width: None }
}

/// What `answer` over all of `text` reads as, and the words each mark is over in it.
fn over(text: &str, formatting: &Formatting, answer: &str) -> (String, Vec<(String, Mark)>) {
    let (after, formatted) = formatting.written_over(text, 0..text.len(), answer);
    let marks = formatted.marks.iter().map(|marked| (after[marked.range.clone()].to_owned(), marked.mark.clone()));
    let marks = marks.collect();
    (after, marks)
}

#[test]
fn a_link_goes_out_with_its_address_and_comes_back_over_whatever_words_it_has_now() {
    let text = "pls see the plan, or ore.example";
    let formatting = marked(text, &[("the plan", link(PLAN)), ("ore.example", link("https://ore.example"))]);
    assert_eq!(
        formatting.marked_up(text, 0..text.len()),
        "pls see [the plan](https://ore.example/plan), or ore.example",
        "one that says where it leads is as it reads"
    );
    let answer = "ดู[แผนงาน](https://ore.example/plan) หรือ ore.example";
    let (after, marks) = over(text, &formatting, answer);
    assert_eq!(after, "ดูแผนงาน หรือ ore.example");
    assert_eq!(marks, [("แผนงาน".to_owned(), link(PLAN)), ("ore.example".to_owned(), link("https://ore.example"))]);
}

#[test]
fn brackets_the_person_wrote_and_addresses_not_theirs_stay_as_they_read() {
    let text = "[draft] the plan";
    let formatting = marked(text, &[("the plan", link(PLAN))]);
    let answer = "[draft] see [it](https://elsewhere.example) and ](https://ore.example/plan)";
    let (after, marks) = over(text, &formatting, answer);
    assert_eq!(after, answer);
    assert!(marks.is_empty());
}

#[test]
fn a_picture_keeps_its_place_or_stands_after_the_text_that_left_it_out() {
    let text = "Look:\n[image: cat.png]\n[image: cat.png]";
    let mut formatting = Formatting::default();
    for (id, start) in [("a", 6), ("b", 23)] {
        formatting.marks.push(Marked { range: start..start + 16, mark: picture(id) });
    }
    let name = "[image: cat.png]".to_owned();
    let (after, marks) = over(text, &formatting, "Look at these:\n[image: cat.png]\n[image: cat.png]");
    assert_eq!(after, "Look at these:\n[image: cat.png]\n[image: cat.png]");
    assert_eq!(marks, [(name.clone(), picture("a")), (name.clone(), picture("b"))]);

    let (after, marks) = over(text, &formatting, "Look at it: [image: cat.png]");
    assert_eq!(after, "Look at it: [image: cat.png]\n[image: cat.png]");
    assert_eq!(marks, [(name.clone(), picture("a")), (name, picture("b"))]);
}

#[test]
fn a_picture_under_a_link_keeps_both() {
    let text = "Visit [image: logo.png] today";
    let formatting = marked(text, &[("[image: logo.png]", picture("logo")), ("[image: logo.png]", link(PLAN))]);
    let read = formatting.marked_up(text, 0..text.len());
    assert_eq!(read, "Visit [[image: logo.png]](https://ore.example/plan) today");
    let (after, marks) = over(text, &formatting, &read);
    assert_eq!(after, text);
    assert_eq!(marks.len(), 2);
    assert!(marks.iter().all(|(words, _)| words == "[image: logo.png]"), "{marks:?}");
}

#[test]
fn other_marks_follow_the_words_they_were_over() {
    let text = "it starts friday, the art is due Friday";
    let formatting = marked(text, &[("Friday", Mark::Bold), ("art", Mark::Italic)]);
    let formatting = Formatting {
        // "art" on its own, not in "starts".
        marks: vec![formatting.marks[0].clone(), Marked { range: 22..25, mark: Mark::Italic }],
        ..formatting
    };
    let (after, marks) = over(text, &formatting, "It starts on Friday, and the art is due on Friday.");
    let at = |mark: &Mark| marks.iter().filter(|(_, m)| m == mark).map(|(words, _)| words.as_str()).collect::<Vec<_>>();
    assert_eq!((at(&Mark::Bold), at(&Mark::Italic)), (vec!["Friday"], vec!["art"]));
    let (_, formatted) = formatting.written_over(text, 0..text.len(), &after);
    assert!(formatted.marks.iter().any(|m| m.mark == Mark::Italic && after[..m.range.start].ends_with("the ")));

    let (_, marks) = over(text, &formatting, "Everything is due by the end of the week.");
    assert!(marks.is_empty(), "gone with their words");
}

#[test]
fn a_mark_over_all_of_it_or_over_a_whole_line_stays_over_that() {
    let text = "hi ploy\n\nsee you friday";
    let blue = Mark::Color("#1a73e8".to_owned());
    let formatting = Formatting {
        marks: vec![Marked { range: 0..text.len(), mark: blue.clone() }, Marked { range: 0..7, mark: Mark::Bold }],
        ..Formatting::default()
    };
    let (_, marks) = over(text, &formatting, "Dear Ploy,\n\nSee you on Friday.");
    assert_eq!(
        marks,
        [
            ("Dear Ploy,".to_owned(), blue.clone()),
            ("See you on Friday.".to_owned(), blue),
            ("Dear Ploy,".to_owned(), Mark::Bold)
        ]
    );
}

#[test]
fn lines_are_what_they_were_where_as_many_come_back_or_all_were_alike() {
    let text = "Agenda\nlunch\nplan";
    let lines = vec![Line::Paragraph, Line::Bullet(0), Line::Bullet(0)];
    let formatting = Formatting { lines: lines.clone(), ..Formatting::default() };
    let kept = |range: Range<usize>, answer: &str| formatting.written_over(text, range, answer).1.lines;
    assert_eq!(kept(0..text.len(), "The agenda\nLunch\nThe plan"), lines);
    assert_eq!(kept(7..text.len(), "Lunch\nThe plan\nQuestions"), [Line::Bullet(0); 3], "the list alone");
    assert_eq!(kept(0..text.len(), "We have lunch, then the plan."), [], "nothing left to tell which was which");
}

#[test]
fn part_of_a_text_is_written_over_by_what_is_over_that_part() {
    let text = "Hello Ploy, see the plan soon";
    let formatting = marked(text, &[("Hello Ploy", Mark::Bold), ("the plan", link(PLAN))]);
    let range = 12..text.len();
    assert_eq!(formatting.marked_up(text, range.clone()), "see [the plan](https://ore.example/plan) soon");
    let (after, formatted) = formatting.written_over(text, range, "have a look at [it](https://ore.example/plan) soon");
    assert_eq!(after, "have a look at it soon");
    assert_eq!(formatted.marks, [Marked { range: 15..17, mark: link(PLAN) }]);
}

#[test]
fn words_put_among_marked_ones_in_place_of_none_are_plain() {
    let text = "the plan";
    let formatting = marked(text, &[("the plan", Mark::Bold)]);
    assert_eq!(formatting.marked_up(text, 4..4), "");
    assert_eq!(formatting.written_over(text, 4..4, "new "), ("new ".to_owned(), Formatting::default()));
}
