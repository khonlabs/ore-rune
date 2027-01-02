use super::*;

/// Pictures that came while more are on their way, those that came last, and neither.
const CAME: (bool, bool) = (true, true);
const LAST: (bool, bool) = (true, false);
const NOTHING: (bool, bool) = (false, true);

/// When, in milliseconds, the pages are drawn with what each of `steps` brought then.
fn drawn(steps: &[(u64, (bool, bool))]) -> Vec<u64> {
    let start = rune::time::now();
    let mut pace = Pace::Drawn { at: start };
    let at = |ms: u64| start + Duration::from_millis(ms);
    steps.iter().filter(|(ms, (came, more))| pace.step(*came, *more, at(*ms))).map(|(ms, _)| *ms).collect()
}

#[test]
fn the_first_picture_is_drawn_as_it_comes_and_those_close_behind_it_together() {
    assert_eq!(drawn(&[(1000, CAME), (1010, CAME), (1050, CAME), (1100, NOTHING), (1120, CAME)]), [1000, 1100]);
}

#[test]
fn the_last_picture_waits_for_none() {
    assert_eq!(drawn(&[(1000, CAME), (1010, CAME), (1020, LAST)]), [1000, 1020]);
}

#[test]
fn nothing_is_drawn_while_nothing_comes() {
    assert!(drawn(&[(1000, NOTHING), (2000, NOTHING)]).is_empty());
}

#[test]
fn the_window_looks_again_when_pictures_wait_and_not_otherwise() {
    let start = rune::time::now();
    let mut pace = Pace::Drawn { at: start };
    assert_eq!(pace.next_due(), None);
    assert!(!pace.step(true, true, start + Duration::from_millis(40)));
    assert_eq!(pace.next_due(), Some(start + TOGETHER), "however many come meanwhile");
    assert!(pace.step(false, true, start + TOGETHER));
    assert_eq!(pace.next_due(), None);
}
