use super::*;

const ASK: AskId = AskId(7);

/// When everything here happens.
const NOW: Timestamp = Timestamp::UNIX_EPOCH;

/// The question's machine, moved on at [`NOW`].
fn step(phase: &mut Phase, event: Event) -> (Effect, bool) {
    super::step(phase, event, NOW)
}

fn asked(question: &str) -> Phase {
    let mut phase = Phase::Idle;
    assert_eq!(step(&mut phase, Event::Asked { ask: ASK, question: question.to_owned() }), (Effect::None, true));
    phase
}

fn answering(question: &str, left_out: usize) -> Phase {
    let mut phase = asked(question);
    assert_eq!(step(&mut phase, Event::Sent { ask: ASK, left_out }), (Effect::None, true));
    phase
}

fn written(phase: &Phase) -> &str {
    match phase {
        Phase::Asking(Asking { stage: Stage::Answering { answer, .. }, .. }) => answer.written(),
        other => panic!("an answer being written, not {other:?}"),
    }
}

/// `question` answered with `answer`, [`NOW`].
fn exchange(question: &str, answer: &str, left_out: usize) -> Exchange {
    Exchange { question: question.to_owned(), answer: Answer::new(answer.to_owned()), left_out, at: NOW }
}

#[test]
fn a_question_reads_its_mail_then_goes_to_the_model() {
    let mut phase = asked("When do we meet?");
    assert!(matches!(&phase, Phase::Asking(Asking { stage: Stage::Reading, .. })));
    // What the model writes before the question went is nobody's.
    assert_eq!(step(&mut phase, Event::Wrote { ask: ASK, more: "On".to_owned() }), (Effect::None, false));
    assert_eq!(step(&mut phase, Event::Sent { ask: ASK, left_out: 2 }), (Effect::None, true));
    assert_eq!(written(&phase), "");
    assert_eq!(step(&mut phase, Event::Sent { ask: ASK, left_out: 0 }), (Effect::None, false), "it goes once");
}

#[test]
fn an_answer_shows_as_it_is_written_and_is_kept_once_whole() {
    let mut phase = answering("When do we meet?", 3);
    assert_eq!(step(&mut phase, Event::Wrote { ask: ASK, more: "On Fri".to_owned() }), (Effect::None, true));
    assert_eq!(step(&mut phase, Event::Wrote { ask: ASK, more: "day [2].".to_owned() }), (Effect::None, true));
    assert_eq!(written(&phase), "On Friday [2].");
    // More that changes nothing of what shows draws nothing.
    assert_eq!(step(&mut phase, Event::Wrote { ask: ASK, more: String::new() }), (Effect::None, false));

    let whole = "On Friday at ten [2].".to_owned();
    let (effect, changed) = step(&mut phase, Event::Came { ask: ASK, answer: Ok(whole.clone()) });
    assert!(changed);
    assert_eq!(effect, Effect::Keep(exchange("When do we meet?", &whole, 3)));
    assert_eq!(phase, Phase::Idle);
}

#[test]
fn only_its_own_request_moves_a_question_on() {
    let mut phase = answering("When?", 0);
    let other = AskId(8);
    assert_eq!(step(&mut phase, Event::Wrote { ask: other, more: "x".to_owned() }), (Effect::None, false));
    assert_eq!(step(&mut phase, Event::Came { ask: other, answer: Ok("x".to_owned()) }), (Effect::None, false));
    assert_eq!(written(&phase), "");
    // Nothing is asked over a question on its way.
    assert_eq!(step(&mut phase, Event::Asked { ask: other, question: "Why?".to_owned() }), (Effect::None, false));
}

#[test]
fn a_failure_keeps_the_question_to_ask_again() {
    let mut phase = answering("When?", 0);
    let why = Failure::Busy("try later".to_owned());
    assert_eq!(step(&mut phase, Event::Came { ask: ASK, answer: Err(why.clone()) }), (Effect::None, true));
    assert_eq!(phase, Phase::Failed { question: "When?".to_owned(), why });
    // Asking again starts over from the failure.
    assert_eq!(step(&mut phase, Event::Asked { ask: AskId(9), question: "When?".to_owned() }), (Effect::None, true));
    assert!(matches!(phase, Phase::Asking(_)));
}

#[test]
fn an_answer_that_says_nothing_is_a_failure() {
    let mut phase = answering("When?", 0);
    assert_eq!(step(&mut phase, Event::Came { ask: ASK, answer: Ok("  \n".to_owned()) }), (Effect::None, true));
    assert_eq!(phase, Phase::Failed { question: "When?".to_owned(), why: Failure::Empty });
}

#[test]
fn stopping_keeps_what_was_written_or_puts_the_question_back() {
    let mut phase = answering("When?", 1);
    step(&mut phase, Event::Wrote { ask: ASK, more: "On Friday".to_owned() });
    let (effect, changed) = step(&mut phase, Event::Stop);
    assert!(changed);
    assert_eq!(effect, Effect::StopAndKeep { ask: ASK, exchange: exchange("When?", "On Friday", 1) });
    assert_eq!(phase, Phase::Idle);

    for mut unwritten in [asked("When?"), answering("When?", 0)] {
        let (effect, _) = step(&mut unwritten, Event::Stop);
        assert_eq!(effect, Effect::StopAndRestore { ask: ASK, question: "When?".to_owned() });
        assert_eq!(unwritten, Phase::Idle);
    }
    assert_eq!(step(&mut Phase::Idle, Event::Stop), (Effect::None, false), "nothing to stop");
}

#[test]
fn a_chat_keeps_its_exchanges_and_tells_the_model_what_was_said() {
    let mut chat = Chat::new(ChatId(1), None);
    assert!(chat.is_untouched());
    chat.step(Event::Asked { ask: ASK, question: "When?".to_owned() }, NOW);
    assert!(chat.waiting() == Some(ASK) && !chat.is_untouched());
    chat.step(Event::Sent { ask: ASK, left_out: 0 }, NOW);
    assert_eq!(chat.step(Event::Came { ask: ASK, answer: Ok("On Friday.".to_owned()) }, NOW), (None, true));
    assert!(!chat.is_asking());
    assert_eq!(
        chat.turns("Where?"),
        [Turn::person("When?"), Turn::model("On Friday."), Turn::person("Where?")],
        "oldest first, the new question last"
    );
    let again = chat.begun_again(ChatId(2));
    assert!(again.is_untouched());
    assert_eq!((again.id(), again.about()), (ChatId(2), chat.about()));
}

#[test]
fn a_question_stopped_unanswered_goes_back_into_an_empty_field() {
    let mut chat = Chat::new(ChatId(1), None);
    chat.step(Event::Asked { ask: ASK, question: "When?".to_owned() }, NOW);
    assert_eq!(chat.step(Event::Stop, NOW), (Some(ASK), true));
    assert_eq!(chat.field.text, "When?");
    assert!(chat.exchanges().is_empty());

    // What the person typed meanwhile is the newer, and stays.
    chat.field.replace_text("Where?".to_owned());
    chat.step(Event::Asked { ask: AskId(8), question: "When?".to_owned() }, NOW);
    assert_eq!(chat.step(Event::Stop, NOW), (Some(AskId(8)), true));
    assert_eq!(chat.field.text, "Where?");
}
