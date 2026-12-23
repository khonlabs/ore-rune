use super::*;

#[test]
fn pictures_on_the_web_load_unasked_only_when_chosen_and_never_in_junk() {
    assert_eq!(RemoteContent::default(), RemoteContent::Ask);
    assert!(!RemoteContent::Ask.loads_unasked(false));
    assert!(!RemoteContent::Ask.loads_unasked(true));
    assert!(RemoteContent::Load.loads_unasked(false));
    assert!(!RemoteContent::Load.loads_unasked(true));
}
