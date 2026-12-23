use jiff::Timestamp;

use super::{Effect, Event, Stage, step};

fn at(seconds: i64) -> Timestamp {
    Timestamp::from_second(1_800_000_000 + seconds).unwrap()
}

#[test]
fn a_request_is_asked_once_it_is_due() {
    let mut stage = Stage::first(at(5));
    assert_eq!(step(&mut stage, Event::Tick(at(4))), Effect::None);
    assert_eq!(stage.due(), Some(at(5)));

    assert_eq!(step(&mut stage, Event::Tick(at(5))), Effect::Ask);
    assert_eq!(stage, Stage::Asked { since: at(5), tries: 1 });
    assert_eq!(stage.due(), None, "asked, it waits for the answer");
    assert_eq!(step(&mut stage, Event::Tick(at(9))), Effect::None, "and isn't asked twice");
}

#[test]
fn a_try_that_fails_for_a_reason_that_passes_is_made_again_later_each_time() {
    let mut stage = Stage::first(at(0));
    step(&mut stage, Event::Tick(at(0)));
    assert_eq!(step(&mut stage, Event::Later(at(1))), Effect::Changed);
    assert_eq!(stage, Stage::Due { at: at(16), tries: 1 });

    step(&mut stage, Event::Tick(at(16)));
    step(&mut stage, Event::Later(at(17)));
    assert_eq!(stage, Stage::Due { at: at(47), tries: 2 });
    assert_eq!(step(&mut stage, Event::Later(at(18))), Effect::None, "only an answer awaited fails");
}

#[test]
fn the_way_open_again_asks_at_once_what_waited() {
    let mut stage = Stage::Due { at: at(600), tries: 4 };
    assert_eq!(step(&mut stage, Event::Hurry(at(30))), Effect::Changed);
    assert_eq!(stage, Stage::Due { at: at(30), tries: 4 });
    assert_eq!(step(&mut stage, Event::Hurry(at(40))), Effect::None, "already due");

    let mut asked = Stage::Asked { since: at(30), tries: 5 };
    assert_eq!(step(&mut asked, Event::Hurry(at(40))), Effect::None);
}

#[test]
fn a_try_on_its_way_when_ore_closed_is_made_again_at_once() {
    assert_eq!(Stage::Asked { since: at(3), tries: 2 }.reopened(), Stage::Due { at: at(3), tries: 2 });
    let due = Stage::Due { at: at(90), tries: 1 };
    assert_eq!(due.reopened(), due);
    assert_eq!(due.tries(), 1);
}

#[test]
fn a_change_made_again_waits_longer_unless_asked_already() {
    let mut stage = Stage::first(at(5));
    assert_eq!(step(&mut stage, Event::Again(at(8))), Effect::Changed);
    assert_eq!(stage, Stage::Due { at: at(8), tries: 0 }, "a run of changes goes as one");
    assert_eq!(step(&mut stage, Event::Again(at(6))), Effect::None, "and never goes sooner for one more");

    let mut failed = Stage::Due { at: at(60), tries: 2 };
    assert_eq!(step(&mut failed, Event::Again(at(10))), Effect::None, "it still waits out its try");
    assert_eq!(failed, Stage::Due { at: at(60), tries: 2 });

    let mut asked = Stage::Asked { since: at(30), tries: 1 };
    assert_eq!(step(&mut asked, Event::Again(at(40))), Effect::None, "what was asked is asked as it was");
}
