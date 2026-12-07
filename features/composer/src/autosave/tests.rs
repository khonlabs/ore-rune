use super::*;

#[test]
fn a_draft_is_kept_once_typing_pauses() {
    let mut saving = Saving::default();
    assert_eq!(saving.step(Event::Edited { now: 10.0 }), Effect::None);
    assert_eq!(saving.due(), Some(10.0 + PAUSE));
    assert_eq!(saving.step(Event::Tick { now: 10.2 }), Effect::None, "not yet");
    assert_eq!(saving.step(Event::Edited { now: 10.3 }), Effect::None);
    assert_eq!(saving.due(), Some(10.3 + PAUSE), "each edit waits again");
    assert_eq!(saving.step(Event::Tick { now: 10.3 + PAUSE }), Effect::Save);
    assert_eq!((saving, saving.due()), (Saving::Saved, None));
    assert_eq!(saving.step(Event::Tick { now: 20.0 }), Effect::None, "kept once");
}

#[test]
fn typing_on_and_on_is_kept_every_few_seconds() {
    let mut saving = Saving::default();
    let mut now = 0.0;
    assert_eq!(saving.step(Event::Edited { now }), Effect::None);
    while now < LONGEST {
        now += 0.25;
        assert_eq!(saving.step(Event::Edited { now }), Effect::None);
    }
    assert_eq!(saving.due(), Some(LONGEST), "however close the edits come");
    assert_eq!(saving.step(Event::Tick { now: LONGEST }), Effect::Save);
}

#[test]
fn leaving_keeps_what_is_not_kept_yet() {
    let mut saving = Saving::default();
    assert_eq!(saving.step(Event::Leave), Effect::None, "nothing to keep");
    assert_eq!(saving.step(Event::Edited { now: 1.0 }), Effect::None);
    assert_eq!(saving.step(Event::Leave), Effect::Save);
    assert_eq!(saving, Saving::Saved);
}
