use super::*;

#[test]
fn comments_come_apart_from_the_words_around_them() {
    let read = |text| {
        let (left, comments) = without_comments(text);
        (left.into_owned(), comments)
    };
    assert_eq!(read("a (one) b(two (and) \\) more)"), ("a   b ".to_owned(), vec!["one", "two (and) \\) more"]));
    assert_eq!(read(r#""(no) \" (no)" (yes)"#), (r#""(no) \" (no)"  "#.to_owned(), vec!["yes"]));
    for none in ["", "words", "(never closed (at) all", "closed) only", r#""(quoted)""#] {
        assert_eq!(read(none), (none.to_owned(), vec![]));
    }
}
