use super::{Event, Keeping, LONGEST, PAUSE, step};

#[test]
fn a_note_is_kept_once_its_writing_pauses() {
    let mut keeping = Keeping::default();
    assert!(!step(&mut keeping, Event::Looked { now: 1.0 }), "nothing changed");
    assert!(!step(&mut keeping, Event::Written { now: 1.0 }));
    assert!(!step(&mut keeping, Event::Written { now: 1.5 }));
    assert!(!step(&mut keeping, Event::Looked { now: 1.0 + PAUSE }), "it was written in since");
    assert!(step(&mut keeping, Event::Looked { now: 1.5 + PAUSE }));
    assert_eq!(keeping, Keeping::Kept);
}

#[test]
fn one_written_in_without_a_pause_is_kept_in_the_end() {
    let mut keeping = Keeping::default();
    let mut now = 0.0;
    while now < LONGEST {
        step(&mut keeping, Event::Written { now });
        now += PAUSE / 2.0;
    }
    assert!(step(&mut keeping, Event::Looked { now: LONGEST }));
}

#[test]
fn one_left_is_kept_at_once() {
    let mut keeping = Keeping::default();
    assert!(!step(&mut keeping, Event::Left), "it was kept already");
    step(&mut keeping, Event::Written { now: 0.0 });
    assert!(step(&mut keeping, Event::Left));
}
