use ore_core::{Category, SortedSender};

use super::{column, read};

#[test]
fn sorted_senders_read_back_as_they_were_kept() {
    let sorted = vec![
        SortedSender { email: "deals@shop.example".to_owned(), category: Category::Promotions },
        SortedSender { email: "friend@news.example".to_owned(), category: Category::Primary },
    ];
    assert_eq!(read(&column(&sorted)).unwrap(), sorted);
    assert_eq!(read(&column(&[])).unwrap(), []);
}

#[test]
fn a_column_no_ore_writes_is_corrupt() {
    for column in [
        "{}",
        "[1]",
        "[{\"email\":\"a@b.example\"}]",
        "[{\"email\":\"a@b.example\",\"category\":\"spam\"}]",
        "[{\"category\":\"social\"}]",
        "not json",
    ] {
        assert!(read(column).is_err(), "{column}");
    }
}
