use super::*;

#[test]
fn where_a_search_stopped_is_read_back_as_written_by_its_kind_of_session_alone() {
    let places = vec![
        Place { mailbox: None, page: None, covered: 0 },
        Place { mailbox: Some("Label_1".to_owned()), page: Some("1844".to_owned()), covered: 12 },
    ];
    assert_eq!(read_token(&write_token(&places).unwrap()), Ok(places));
    assert_eq!(write_token::<Place>(&[]), None);
    for garbled in ["page 2", r#"[{"mailbox":"INBOX","validity":1,"below":2}]"#, r#"[{"mailbox":1}]"#] {
        let read = read_token::<Place>(&SearchToken::new(garbled));
        assert!(matches!(read, Err(ServerError::Garbled(_))), "{garbled}");
    }
}
