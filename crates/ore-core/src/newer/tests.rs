use super::*;

#[test]
fn each_way_reads_back_by_the_name_it_is_kept_under() {
    for reveal in Reveal::ALL {
        assert_eq!(Reveal::named(reveal.name()), Some(reveal));
    }
    assert_eq!(Reveal::named("jump"), None);
}

#[test]
fn a_button_is_the_default_as_it_moves_nothing_the_person_reads() {
    assert_eq!(Reveal::default(), Reveal::Button);
}
