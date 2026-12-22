use super::*;

#[test]
fn formatting_reads_back_as_it_was_kept() {
    let formatting = Formatting {
        marks: vec![
            Marked { range: 0..5, mark: Mark::Bold },
            Marked { range: 2..9, mark: Mark::Link("https://ore.example/plan?a=1\nb".to_owned()) },
            Marked { range: 10..14, mark: Mark::Color("#d93025".to_owned()) },
        ],
        lines: vec![Line::Paragraph, Line::Bullet(0), Line::Continued, Line::Numbered(2), Line::Quote],
    };
    let kept = column(&formatting).expect("it formats something");
    assert_eq!(read(Some(kept)).unwrap(), formatting);
}

#[test]
fn formatting_that_formats_nothing_keeps_nothing() {
    assert_eq!(column(&Formatting::default()), None);
    assert_eq!(read(None).unwrap(), Formatting::default());
}

#[test]
fn what_was_not_kept_so_is_corrupt() {
    assert!(read(Some(list(&["x".to_owned()]))).is_err());
    assert!(read(Some(list(&["p".to_owned(), list(&["5".to_owned(), "2".to_owned(), "bold".to_owned()])]))).is_err());
    assert!(read(Some(list(&["p".to_owned(), list(&["0".to_owned(), "2".to_owned(), "link".to_owned()])]))).is_err());
}
