use super::*;

fn read(json: &str) -> Option<Cursor> {
    Cursor::of(&SyncCursor::new(format!("graph1:{json}")))
}

#[test]
fn how_far_a_folder_was_read_is_read_back_as_written() {
    let link = || "https://graph.microsoft.com/v1.0/next".to_owned();
    let phases = [
        Phase::Listing { left: 150 },
        Phase::FirstRound { link: None },
        Phase::FirstRound { link: Some(link()) },
        Phase::Sweeping { after: Some("m9".to_owned()), next: link() },
        Phase::Round { link: link() },
        Phase::Rounds { link: link() },
    ];
    for phase in phases {
        let cursor =
            Cursor { back: Some(1_796_600_000), phase, named: vec!["m1".to_owned()], telling: Telling::Drafts };
        assert_eq!(Cursor::of(&cursor.write()), Some(cursor));
    }
    assert_eq!(Cursor::of(&SyncCursor::new("imap1:9")), None);
}

/// What a folder was read to before an update still holds after it.
#[test]
fn a_cursor_an_ore_before_wrote_goes_on_from_where_it_was() {
    let rounds = read(r#"{"back":60,"phase":{"Rounds":{"link":"https://graph.microsoft.com/delta"}}}"#).unwrap();
    assert_eq!(
        rounds,
        Cursor {
            back: Some(60),
            phase: Phase::Rounds { link: "https://graph.microsoft.com/delta".to_owned() },
            named: Vec::new(),
            telling: Telling::Flags,
        }
    );
    assert!(rounds.has_caught_up());
    let sweeping = read(r#"{"back":60,"phase":{"Sweeping":{"after":null,"next":"https://graph.microsoft.com/d"}}}"#);
    assert!(sweeping.is_some_and(|cursor| !cursor.has_caught_up()));
    assert!(read(r#"{"back":null,"phase":{"Listing":{"left":200}}}"#).is_some());
}

#[test]
fn a_folder_with_messages_yet_to_be_asked_for_hasnt_caught_up() {
    let phase = Phase::Rounds { link: "https://graph.microsoft.com/delta".to_owned() };
    let read = Cursor { phase, ..Cursor::first() };
    assert!(read.has_caught_up());
    assert!(!Cursor { named: vec!["m1".to_owned()], ..read }.has_caught_up());
}
