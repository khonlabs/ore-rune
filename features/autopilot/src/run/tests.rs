use super::*;

const LUNCH: MessageId = MessageId(1);
const BILL: MessageId = MessageId(2);
const NEWS: MessageId = MessageId(3);

fn proposal(message: MessageId, advice: Advice) -> Proposal {
    Proposal { message, conversation: vec![message], advice, why: String::new(), approved: advice != Advice::Reply }
}

fn going(ask: u64) -> Going {
    let conversations = [LUNCH, BILL, NEWS].map(|message| vec![message]).to_vec();
    Going { ask: AskId(ask), errand: "Tidy up".to_owned(), numbers: Numbers::default(), conversations }
}

/// A run with an answer, a flag and two to archive to look over.
fn proposed() -> Run {
    let mut run = Run::Reading(going(1));
    let proposals = vec![proposal(LUNCH, Advice::Reply), proposal(BILL, Advice::Flag), proposal(NEWS, Advice::Archive)];
    assert_eq!(step(&mut run, Event::Came { ask: AskId(1), proposed: Ok(proposals) }), Effect::None);
    run
}

/// The messages of what the person would have done.
fn approved(run: &Run) -> Vec<MessageId> {
    run.approved().map(|proposal| proposal.message).collect()
}

#[test]
fn what_is_done_is_told_with_what_stayed_as_it_was_and_what_waits_for_the_person() {
    let mut run = proposed();
    assert_eq!(approved(&run), [BILL, NEWS]);
    step(&mut run, Event::CarriedOut { did: 1 });
    let done = Run::Done { did: 1, left: 1, replies: vec![proposal(LUNCH, Advice::Reply)] };
    assert_eq!(run, done);
    assert_eq!(approved(&run), [], "once is all");
    step(&mut run, Event::CarriedOut { did: 2 });
    assert_eq!(run, done);
}

#[test]
fn what_the_person_turns_down_isnt_approved() {
    let mut run = proposed();
    step(&mut run, Event::Approve { message: NEWS, approved: false });
    assert_eq!(approved(&run), [BILL]);
}

#[test]
fn an_answer_is_never_the_autopilots_to_approve() {
    let mut run = proposed();
    step(&mut run, Event::Approve { message: LUNCH, approved: true });
    step(&mut run, Event::ApproveAll { advice: Advice::Reply, approved: true });
    assert_eq!(approved(&run), [BILL, NEWS]);
}

#[test]
fn all_of_a_kind_are_turned_down_together_and_the_rest_stay() {
    let mut run = proposed();
    step(&mut run, Event::ApproveAll { advice: Advice::Archive, approved: false });
    assert_eq!(approved(&run), [BILL]);
    step(&mut run, Event::ApproveAll { advice: Advice::Archive, approved: true });
    assert_eq!(approved(&run), [BILL, NEWS]);
}

#[test]
fn stopping_tells_the_host_and_an_answer_that_comes_later_changes_nothing() {
    let mut run = Run::Reading(going(1));
    assert_eq!(step(&mut run, Event::Leave), Effect::Stop(AskId(1)));
    step(&mut run, Event::Came { ask: AskId(1), proposed: Ok(vec![proposal(NEWS, Advice::Archive)]) });
    assert_eq!(run, Run::Idle);

    let mut run = Run::Reading(going(2));
    step(&mut run, Event::Came { ask: AskId(1), proposed: Ok(Vec::new()) });
    assert_eq!(run, Run::Reading(going(2)), "nor does one to an errand before");
}

#[test]
fn an_errand_that_fails_is_there_to_try_again() {
    let mut run = Run::Reading(going(1));
    let why = Failure::Unreachable("No connection.".to_owned());
    step(&mut run, Event::Came { ask: AskId(1), proposed: Err(why.clone()) });
    assert_eq!(run, Run::Failed { errand: "Tidy up".to_owned(), why });
}
