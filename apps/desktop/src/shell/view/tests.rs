use rune::{Pick, Runtime};

use crate::App;
use crate::app::Half;
use crate::testing::{demo, settle, tap_tab, window};

fn rect(rt: &Runtime<App>, key: &str) -> [f32; 4] {
    rt.presented(key).unwrap_or_else(|| panic!("{key} is drawn")).0
}

#[test]
fn the_wash_lies_along_the_top_of_the_surface_from_behind_the_toolbar() {
    let (mut rt, woken) = window(demo());
    settle(&mut rt, &woken);

    let [x, y, w, h] = rect(&rt, "wash");
    let [toolbar_x, toolbar_y, toolbar_w, _] = rect(&rt, "toolbar");
    assert_eq!([x, y, w], [toolbar_x, toolbar_y, toolbar_w]);
    assert_eq!(h, ore_ui::wash::DEPTH);

    // The toolbar's controls draw over it.
    let [x, y, w, h] = rect(&rt, "halves");
    let drawn = rt.element_at(x + w / 2.0, y + h / 2.0).expect("something is drawn there");
    assert!(drawn.path().contains("halves"), "{drawn:?}");
}

#[test]
fn what_lies_over_the_wash_still_takes_presses() {
    let (mut rt, woken) = window(demo());
    settle(&mut rt, &woken);

    let [x, y, w, h] = rect(&rt, "message-search");
    let field =
        rt.element_at_with(x + w / 2.0, y + h / 2.0, Pick::new().interactive(true)).expect("the field is there");
    assert!(field.path().contains("message-search"), "{field:?}");

    tap_tab(&mut rt, "Calendar");
    assert_eq!(rt.state.half, Half::Calendar);
}
