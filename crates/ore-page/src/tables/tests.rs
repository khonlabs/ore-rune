use rune::GridTrack;

use super::ColSpec;
use super::solve_tracks;
use crate::boxes::Sizing;

#[test]
fn columns_take_the_widths_their_page_gave_them() {
    let px = |px: f32| ColSpec { min: 0.0, max: px, px: Some(px), percent: None, holds: true };
    let percent = |percent: f32| ColSpec { min: 0.0, max: 0.0, px: None, percent: Some(percent / 100.0), holds: true };
    let held = |min: f32, max: f32| ColSpec { min, max, px: None, percent: None, holds: true };
    let empty = ColSpec::default();
    let (fixed, share) = (GridTrack::fixed, GridTrack::new);
    let fill = Sizing::Fill { most: None };

    // Every column sized: they share the table in proportion, a percentage that share of it.
    assert_eq!(solve_tracks(&[px(100.0), px(300.0)], fill, None), [share(0.0, 100.0), share(0.0, 300.0)]);
    assert_eq!(solve_tracks(&[px(200.0), percent(50.0)], fill, Some(900.0)), [share(0.0, 200.0), share(0.0, 200.0)]);

    // An unset column takes what the others leave of a table whose width the page set.
    assert_eq!(
        solve_tracks(&[px(100.0), held(20.0, 80.0), percent(25.0)], fill, Some(400.0)),
        [share(0.0, 100.0), share(20.0, 200.0), share(0.0, 100.0)]
    );

    // Columns that ask for more than there is: the unset one takes what a sized one does.
    assert_eq!(
        solve_tracks(&[px(300.0), px(300.0), held(20.0, 80.0)], fill, Some(400.0)),
        [share(0.0, 300.0), share(0.0, 300.0), share(20.0, 300.0)]
    );

    // Of a width the page's widths don't give in points, a column in points is that many, and
    // the others share the table in percent of it, as the page wrote them.
    assert_eq!(
        solve_tracks(&[px(8.0), held(10.0, 40.0), px(8.0)], fill, None),
        [fixed(8.0), share(10.0, 100.0), fixed(8.0)]
    );
    assert_eq!(solve_tracks(&[percent(25.0), held(10.0, 40.0)], fill, None), [share(0.0, 25.0), share(10.0, 75.0)]);

    // Empty columns beside a column that holds content get no room of their own; alone they share it.
    assert_eq!(
        solve_tracks(&[empty, px(44.0), px(24.0), px(44.0), empty], fill, Some(512.0)),
        [share(0.0, 200.0), share(0.0, 44.0), share(0.0, 24.0), share(0.0, 44.0), share(0.0, 200.0)]
    );
    assert_eq!(
        solve_tracks(&[empty, held(10.0, 40.0), empty], fill, None),
        [fixed(0.0), share(10.0, 100.0), fixed(0.0)]
    );

    // Several unset columns that hold content share the table proportionally by their measured
    // max-content widths, never shrinking below their min-content floors (nor dropping % cols).
    assert_eq!(
        solve_tracks(&[held(30.0, 60.0), px(13.0), held(50.0, 180.0)], fill, Some(400.0)),
        [share(30.0, 96.75), share(0.0, 13.0), share(50.0, 290.25)]
    );

    // Greedy percentage column (`<td width="100%">`) beside auto columns: auto columns shrink-wrap
    // to their content floors while the 100% column takes all remaining room.
    assert_eq!(
        solve_tracks(&[held(20.0, 20.0), percent(100.0), held(40.0, 40.0)], fill, None),
        [fixed(20.0), share(0.0, 100.0), fixed(40.0)]
    );

    // `<td width="1">Status</td>` cannot shrink below its unbreakable word floor (`min: 48.0`).
    let tiny_px = ColSpec { min: 48.0, max: 48.0, px: Some(1.0), percent: None, holds: true };
    assert_eq!(solve_tracks(&[tiny_px, held(30.0, 200.0)], fill, None), [fixed(48.0), share(30.0, 100.0)]);
}
