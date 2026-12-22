use super::*;

const ONE: OutboxId = OutboxId(1);
const TWO: OutboxId = OutboxId(2);
const PLAN: Listed = Listed::Message(ONE);
const NOTES: Listed = Listed::Message(TWO);
const DRAFT: Listed = Listed::Draft(MessageId(7));

/// `listed` waits, all of it for the person.
fn waiting(listed: &[Listed]) -> Event<'_> {
    Event::Waiting { any: !listed.is_empty(), open_to_change: listed }
}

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
    let asking = Outbox::Asking(Question::Discard(PLAN));
    assert_eq!(after(Outbox::Open, Event::Ask(Question::Discard(PLAN))), (asking, Effect::None));
    assert_eq!(after(asking, Event::Confirm), (Outbox::Open, Effect::Discard(PLAN)));
    assert_eq!(after(asking, Event::Cancel), (Outbox::Open, Effect::None));
    assert_eq!(after(asking, Event::Dismiss), (Outbox::Open, Effect::None), "Escape closes the question alone");

    let again = Outbox::Asking(Question::SendAgain(TWO));
    assert_eq!(after(again, Event::Confirm), (Outbox::Open, Effect::SendAgain(TWO)));

    let draft = Outbox::Asking(Question::Discard(DRAFT));
    assert_eq!(after(draft, Event::Confirm), (Outbox::Open, Effect::Discard(DRAFT)));
}

#[test]
fn going_elsewhere_closes_the_list() {
    assert_eq!(after(Outbox::Open, Event::Leave), (Outbox::Closed, Effect::None));
    assert_eq!(after(Outbox::Asking(Question::Discard(PLAN)), Event::Leave), (Outbox::Closed, Effect::None));
}

#[test]
fn the_list_closes_once_nothing_waits() {
    for outbox in [Outbox::Closed, Outbox::Open, Outbox::Asking(Question::Discard(PLAN))] {
        assert_eq!(after(outbox, waiting(&[])), (Outbox::Closed, Effect::None), "{outbox:?}");
    }
}

#[test]
fn a_question_about_a_message_gone_meanwhile_closes() {
    let asking = Outbox::Asking(Question::SendAgain(ONE));
    assert_eq!(after(asking, waiting(&[PLAN, NOTES])), (asking, Effect::None));
    assert_eq!(after(asking, waiting(&[NOTES])), (Outbox::Open, Effect::None));
    assert_eq!(after(Outbox::Open, waiting(&[NOTES])), (Outbox::Open, Effect::None));
}

#[test]
fn a_question_about_a_message_on_its_way_again_closes_and_the_list_stays() {
    for question in [Question::Discard(PLAN), Question::SendAgain(ONE)] {
        let trying = Event::Waiting { any: true, open_to_change: &[] };
        assert_eq!(after(Outbox::Asking(question), trying), (Outbox::Open, Effect::None), "{question:?}");
        assert_eq!(after(Outbox::Open, trying), (Outbox::Open, Effect::None));
    }
}

#[test]
fn a_question_about_a_draft_gone_meanwhile_closes() {
    let asking = Outbox::Asking(Question::Discard(DRAFT));
    assert_eq!(after(asking, waiting(&[PLAN, DRAFT])), (asking, Effect::None));
    // A message and a draft are told apart, whatever their numbers.
    assert_eq!(after(asking, waiting(&[Listed::Message(OutboxId(7))])), (Outbox::Open, Effect::None));
}

#[test]
fn events_that_mean_nothing_where_they_come_change_nothing() {
    assert_eq!(after(Outbox::Closed, Event::Confirm), (Outbox::Closed, Effect::None));
    assert_eq!(after(Outbox::Closed, Event::Ask(Question::Discard(PLAN))), (Outbox::Closed, Effect::None));
    assert_eq!(after(Outbox::Open, Event::Confirm), (Outbox::Open, Effect::None));
    let asking = Outbox::Asking(Question::Discard(PLAN));
    assert_eq!(after(asking, Event::Toggle), (asking, Effect::None), "the question is answered first");
    assert_eq!(after(asking, Event::Ask(Question::Discard(NOTES))), (asking, Effect::None));
}
