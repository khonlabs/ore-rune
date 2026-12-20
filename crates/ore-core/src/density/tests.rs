use super::*;

#[test]
fn each_density_reads_back_by_the_name_it_is_kept_under() {
    for density in Density::ALL {
        assert_eq!(Density::named(density.name()), Some(density));
    }
    assert_eq!(Density::named("cozy"), None);
}

#[test]
fn rows_show_in_full_until_the_person_chooses_otherwise() {
    assert_eq!(Density::default(), Density::Full);
}
