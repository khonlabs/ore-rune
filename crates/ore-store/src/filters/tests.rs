use ore_core::MailboxId;
use ore_core::filter::{Actions, Criteria, Filter};

use super::{column, read};

#[test]
fn filters_read_back_as_they_were_kept() {
    let filters = vec![
        Filter {
            criteria: Criteria { from: "ploy@ore.example".to_owned(), has_attachment: true, ..Criteria::default() },
            actions: Actions { skip_inbox: true, label: Some(MailboxId(7)), ..Actions::default() },
        },
        Filter {
            criteria: Criteria {
                words: "\"weekly digest\"".to_owned(),
                without: "urgent".to_owned(),
                ..Criteria::default()
            },
            actions: Actions { mark_read: true, star: true, delete: true, ..Actions::default() },
        },
    ];
    assert_eq!(read(&column(&filters)).unwrap(), filters);
    assert_eq!(read(&column(&[])).unwrap(), []);
    assert_eq!(column(&[Filter::default()]), "[{}]", "a field at its zero value is left out");
}

#[test]
fn a_column_no_ore_writes_is_corrupt() {
    for column in ["{}", "[1]", "[{\"label\":\"x\"}]", "[{\"star\":1}]", "not json"] {
        assert!(read(column).is_err(), "{column}");
    }
}
