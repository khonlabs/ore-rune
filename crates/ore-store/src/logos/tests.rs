use std::sync::Arc;

use jiff::Timestamp;
use ore_core::avatar::Kept;

use crate::Database;

fn at(second: i64) -> Timestamp {
    Timestamp::from_second(1_797_000_000 + second).unwrap()
}

#[test]
fn what_was_learned_of_a_logo_is_kept_replaced_and_forgotten() {
    let mut database = Database::in_memory().unwrap();
    assert_eq!(database.logo("shop.example").unwrap(), None, "nothing learned yet");

    let logo = Kept { logo: Some(Arc::from(&b"\x89PNG"[..])), checked: at(0) };
    database.keep_logo("shop.example", &logo).unwrap();
    let lacking = Kept { logo: None, checked: at(1) };
    database.keep_logo("none.example", &lacking).unwrap();
    assert_eq!(database.logo("shop.example").unwrap(), Some(logo));
    assert_eq!(database.logo("none.example").unwrap(), Some(lacking), "a domain known to have none");

    let newer = Kept { logo: Some(Arc::from(&b"GIF89a"[..])), checked: at(60) };
    database.keep_logo("shop.example", &newer).unwrap();
    assert_eq!(database.logo("shop.example").unwrap(), Some(newer), "in place of what was");

    database.clear_logos().unwrap();
    assert_eq!(database.logo("shop.example").unwrap(), None);
    assert_eq!(database.logo("none.example").unwrap(), None);
}
