use super::*;

#[test]
fn what_a_draft_lacks_reads_back_as_written() {
    let named = Missing::Named(vec!["plan.pdf".to_owned(), "a\n\\ file:b".to_owned(), String::new()]);
    for text in [false, true] {
        for files in [Missing::Nothing, named.clone(), Missing::Unnamed] {
            let written = LeftOut { text, files };
            let column = column(&written);
            assert_eq!(column.is_none(), written.is_nothing(), "nothing takes no room: {written:?}");
            assert_eq!(read(column).unwrap(), written);
        }
    }
}

#[test]
fn a_draft_lacking_what_no_ore_knows_is_refused() {
    assert!(matches!(read(Some(list(&["pictures"]))), Err(Error::Corrupt(_))));
}
