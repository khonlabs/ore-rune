use super::*;

const FIRST: AskId = AskId(1);
const SECOND: AskId = AskId(2);

#[test]
fn an_answer_to_the_request_awaited_is_kept() {
    let mut asking = Asking::default();
    assert!(asking.step(Event::Sent(FIRST)));
    assert!(asking.is_waiting());
    assert!(asking.step(Event::Came(FIRST, Ok("Done".to_owned()))));
    assert_eq!(asking.answer().map(String::as_str), Some("Done"));
}

#[test]
fn a_failure_to_the_request_awaited_is_kept() {
    let mut asking: Asking<String> = Asking::Waiting(FIRST);
    assert!(asking.step(Event::Came(FIRST, Err(Failure::Empty))));
    assert_eq!(asking, Asking::Failed(Failure::Empty));
    assert_eq!(asking.answer(), None);
}

#[test]
fn an_answer_to_a_request_asked_over_changes_nothing() {
    let mut asking = Asking::Waiting(FIRST);
    assert!(asking.step(Event::Sent(SECOND)));
    assert!(!asking.step(Event::Came(FIRST, Ok("Late".to_owned()))));
    assert!(asking.waits_for(SECOND));
    assert!(!asking.waits_for(FIRST));
}

#[test]
fn an_answer_after_stopping_changes_nothing() {
    let mut asking = Asking::Waiting(FIRST);
    assert!(asking.step(Event::Stop));
    assert_eq!(asking, Asking::Idle);
    assert!(!asking.step(Event::Came(FIRST, Ok("Late".to_owned()))));
    assert_eq!(asking, Asking::Idle);
}

#[test]
fn stopping_when_idle_changes_nothing() {
    let mut asking: Asking<String> = Asking::Idle;
    assert!(!asking.step(Event::Stop));
}

#[test]
fn stopping_puts_an_answer_aside() {
    let mut asking = Asking::Answered(vec!["gpt".to_owned()]);
    assert!(asking.step(Event::Stop));
    assert_eq!(asking, Asking::Idle);
}
