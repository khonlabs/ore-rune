use super::*;

fn marked(range: Range<usize>, mark: Mark) -> Marked {
    Marked { range, mark }
}

#[test]
fn formatting_that_formats_nothing_is_plain() {
    assert!(Formatting::default().is_plain());
    assert!(Formatting { marks: Vec::new(), lines: vec![Line::Paragraph; 3] }.is_plain());
    assert!(!Formatting { marks: vec![marked(0..2, Mark::Bold)], lines: Vec::new() }.is_plain());
    assert!(!Formatting { marks: Vec::new(), lines: vec![Line::Paragraph, Line::Quote] }.is_plain());
}

#[test]
fn a_replaced_run_moves_the_marks_after_it_and_keeps_what_is_left_of_those_across_it() {
    let before = "Hi Nok,\n\n-- \nAnan";
    let mut formatting = Formatting {
        marks: vec![marked(0..2, Mark::Bold), marked(5..13, Mark::Italic), marked(13..17, Mark::Underline)],
        lines: Vec::new(),
    };
    // The signature, "-- \nAnan", becomes "-- \nAnan Thongdee\nKhon Labs".
    formatting.replace(before, 9..17, "-- \nAnan Thongdee\nKhon Labs");
    assert_eq!(
        formatting.marks,
        [marked(0..2, Mark::Bold), marked(5..9, Mark::Italic)],
        "what was over the signature went with it"
    );

    let mut formatting = Formatting { marks: vec![marked(10..14, Mark::Bold)], lines: Vec::new() };
    formatting.replace("Hi Nok, see you", 0..2, "Hello");
    assert_eq!(formatting.marks, [marked(13..17, Mark::Bold)], "moved by what changed before it");
}

#[test]
fn a_replaced_run_takes_its_lines_and_brings_paragraphs() {
    let before = "One\nTwo\nThree";
    let mut formatting = Formatting { marks: Vec::new(), lines: vec![Line::Bullet(0), Line::Bullet(0), Line::Quote] };
    formatting.replace(before, 3..7, "");
    assert_eq!(formatting.lines, [Line::Bullet(0), Line::Quote], "\"Two\"'s line went, its words joined to One");

    let mut formatting = Formatting { marks: Vec::new(), lines: vec![Line::Bullet(0), Line::Quote] };
    formatting.replace("One\nTwo", 3..3, "\nand a half");
    assert_eq!(formatting.lines, [Line::Bullet(0), Line::Paragraph, Line::Quote]);
}

#[test]
fn plain_text_marks_lists_and_quotes_as_mail_in_plain_text_does() {
    let text = "Agenda\nDesign\nColours\nType\nShip\n\nAs Ploy said\nship it";
    let lines = vec![
        Line::Paragraph,
        Line::Numbered(0),
        Line::Bullet(1),
        Line::Bullet(1),
        Line::Numbered(0),
        Line::Paragraph,
        Line::Quote,
        Line::Quote,
    ];
    let formatting = Formatting { marks: vec![marked(0..6, Mark::Bold)], lines };
    assert_eq!(
        formatting.plain(text),
        "Agenda\n1. Design\n  * Colours\n  * Type\n2. Ship\n\n> As Ploy said\n> ship it"
    );
    assert_eq!(Formatting::default().plain("Hi"), "Hi");
}
