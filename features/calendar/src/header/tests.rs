use super::*;

/// What the title needs, and how wide the tabs stand, in the tests below.
const TITLE: f32 = 120.0;
const TABS: f32 = 300.0;

#[test]
fn the_views_stand_as_tabs_until_the_header_is_first_laid_out() {
    assert_eq!(Views::fitting(None, TITLE, TABS), Views::Tabs);
}

#[test]
fn the_views_stand_as_tabs_while_the_title_has_room_beside_them_to_read_whole() {
    assert_eq!(Views::fitting(Some(TITLE + TABS + 40.0), TITLE, TABS), Views::Tabs);
    assert_eq!(Views::fitting(Some(TITLE + TABS), TITLE, TABS), Views::Tabs, "just room");
    assert_eq!(Views::fitting(Some(TITLE + TABS - 0.25), TITLE, TABS), Views::Tabs, "as layout rounds");
}

#[test]
fn the_views_fold_into_a_menu_before_the_title_is_cut_short() {
    assert_eq!(Views::fitting(Some(TITLE + TABS - 1.0), TITLE, TABS), Views::Menu);
    assert_eq!(Views::fitting(Some(TABS), TITLE, TABS), Views::Menu);
}
