use super::*;

const ONE: OutboxId = OutboxId(1);
const TWO: OutboxId = OutboxId(2);

fn after(mut outbox: Outbox, event: Event<'_>) -> (Outbox, Effect) {
    let effect = step(&mut outbox, event);
    (outbox, effect)
}

#[test]
fn the_button_opens_and_closes_the_list() {
    assert_eq!(after(Outbox::Closed, Event::Toggle), (Outbox::Open, Effect::None));
    assert_eq!(after(Outbox::Open, Event::Toggle), (Outbox::Closed, Effect::None));
    assert_eq!(after(Outbox::Open, Event::Dismiss), (Outbox::Closed, Effect::None));
}

#[test]
fn a_question_asks_first_and_does_only_once_answered_yes() {
    let asking = Outbox::Asking(Question::Discard(ONE));
    assert_eq!(after(Outbox::Open, Event::Ask(Question::Discard(ONE))), (asking, Effect::None));
    assert_eq!(after(asking, Event::Confirm), (Outbox::Open, Effect::Discard(ONE)));
    assert_eq!(after(asking, Event::Cancel), (Outbox::Open, Effect::None));
    assert_eq!(after(asking, Event::Dismiss), (Outbox::Open, Effect::None), "Escape closes the question alone");

    let again = Outbox::Asking(Question::SendAgain(TWO));
    assert_eq!(after(again, Event::Confirm), (Outbox::Open, Effect::SendAgain(TWO)));
}

#[test]
fn going_elsewhere_closes_the_list() {
    assert_eq!(after(Outbox::Open, Event::Leave), (Outbox::Closed, Effect::None));
    assert_eq!(after(Outbox::Asking(Question::Discard(ONE)), Event::Leave), (Outbox::Closed, Effect::None));
}

#[test]
fn the_list_closes_once_nothing_waits() {
    for outbox in [Outbox::Closed, Outbox::Open, Outbox::Asking(Question::Discard(ONE))] {
        assert_eq!(after(outbox, Event::Waiting(&[])), (Outbox::Closed, Effect::None), "{outbox:?}");
    }
}

#[test]
fn a_question_about_a_message_gone_meanwhile_closes() {
    let asking = Outbox::Asking(Question::SendAgain(ONE));
    assert_eq!(after(asking, Event::Waiting(&[ONE, TWO])), (asking, Effect::None));
    assert_eq!(after(asking, Event::Waiting(&[TWO])), (Outbox::Open, Effect::None));
    assert_eq!(after(Outbox::Open, Event::Waiting(&[TWO])), (Outbox::Open, Effect::None));
}

#[test]
fn events_that_mean_nothing_where_they_come_change_nothing() {
    assert_eq!(after(Outbox::Closed, Event::Confirm), (Outbox::Closed, Effect::None));
    assert_eq!(after(Outbox::Closed, Event::Ask(Question::Discard(ONE))), (Outbox::Closed, Effect::None));
    assert_eq!(after(Outbox::Open, Event::Confirm), (Outbox::Open, Effect::None));
    let asking = Outbox::Asking(Question::Discard(ONE));
    assert_eq!(after(asking, Event::Toggle), (asking, Effect::None), "the question is answered first");
    assert_eq!(after(asking, Event::Ask(Question::Discard(TWO))), (asking, Effect::None));
}
