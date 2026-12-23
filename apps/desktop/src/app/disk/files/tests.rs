use super::*;
use crate::app::files::why;

#[test]
fn a_full_disk_is_said_in_words_whichever_step_found_it() {
    let full = || io::Error::from(io::ErrorKind::StorageFull);
    assert_eq!(why(&as_said(ore_store::Error::Output(full()))), why(&full()));
    let damaged = ore_store::Error::Corrupt("a page is gone".to_owned());
    assert!(why(&as_said(damaged)).contains("a page is gone"), "what is wrong with the mail is said as it is");
}
