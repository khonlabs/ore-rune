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

#[test]
fn with_nowhere_to_keep_it_a_change_waits_for_somewhere() {
    let mut saving = Saving::default();
    assert_eq!(saving.step(Event::SomewhereToKeep), Effect::None, "nothing to keep");
    assert_eq!(saving.step(Event::Edited { now: 1.0 }), Effect::None);
    assert_eq!(saving.step(Event::SomewhereToKeep), Effect::None, "typing is still waited for");
    assert_eq!(saving.step(Event::Leave), Effect::Save);
    assert_eq!(saving.step(Event::NowhereToKeep), Effect::None);
    assert_eq!((saving, saving.due()), (Saving::Unkept, None), "no moment is worth trying again at");
    assert_eq!(saving.step(Event::SomewhereToKeep), Effect::Save);
    assert_eq!(saving, Saving::Saved);
}

#[test]
fn a_change_to_what_is_kept_nowhere_is_tried_again_as_any_is() {
    let mut saving = Saving::Unkept;
    assert_eq!(saving.step(Event::Edited { now: 2.0 }), Effect::None);
    assert_eq!(saving.due(), Some(2.0 + PAUSE), "it may go from an account that keeps drafts now");
    assert_eq!(saving.step(Event::Tick { now: 2.0 + PAUSE }), Effect::Save);
}
