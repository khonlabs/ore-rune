use std::sync::Arc;

use ore_net::Method;
use serde_json::json;

use super::*;
use crate::dice::Dice;
use crate::gmail::api::cost;
use crate::gmail::testing::{Break, Gmail, note};
use crate::google::testing::tokens;
use crate::quota::testing::Stopwatch;

/// `message` handed to `gmail` as a draft, which keeps it byte for byte, each request at its place
/// meeting the next of `breaks`: what it came to, and how long each wait was.
fn hand_over(
    gmail: &Arc<Gmail>,
    message: &Built,
    breaks: impl IntoIterator<Item = Break>,
) -> (Result<Vec<u8>, SendError>, Vec<Duration>) {
    let timer = Stopwatch::new();
    let api = Api::new(gmail.clone(), tokens(gmail.clone()), timer.clone());
    gmail.break_uploads(breaks);
    let answered = upload(&api, "/drafts", &json!({}), message, cost::NEW_DRAFT);
    gmail.heal();
    (answered, timer.waits())
}

/// What each request at an upload's place said it carries, and how much it did.
fn puts(gmail: &Gmail) -> Vec<(Option<String>, usize)> {
    let puts = gmail.asked().into_iter().filter(|request| request.method == Method::Put);
    puts.map(|request| {
        let range = request.headers.into_iter().find(|(name, _)| *name == "Content-Range");
        (range.map(|(_, range)| range), request.body.len())
    })
    .collect()
}

/// Every message Gmail has, as it has it.
fn kept(gmail: &Gmail) -> Vec<Vec<u8>> {
    gmail.ids().iter().map(|id| gmail.source_of(id).unwrap()).collect()
}

fn unavailable(answered: &Result<Vec<u8>, SendError>) -> bool {
    matches!(answered, Err(SendError::TurnedBack(ServerError::Unavailable(_))))
}

fn uncertain(answered: &Result<Vec<u8>, SendError>) -> bool {
    matches!(answered, Err(SendError::Uncertain(_)))
}

#[test]
fn a_message_goes_whole_in_one_request_when_nothing_breaks() {
    let gmail = Gmail::new();
    let message = note("me@gmail.com");
    let (answered, waits) = hand_over(&gmail, &message, []);
    answered.unwrap();
    assert_eq!(kept(&gmail), [message.bytes()]);
    assert_eq!((puts(&gmail), waits), (vec![(None, message.size())], vec![]));
}

#[test]
fn a_message_that_breaks_off_goes_on_from_where_gmail_has_it() {
    let gmail = Gmail::new();
    let message = note("me@gmail.com");
    let (answered, waits) = hand_over(&gmail, &message, [Break::After(40)]);
    answered.unwrap();
    assert_eq!(kept(&gmail), [message.bytes()]);
    let size = message.size();
    let range = |range: String| Some(range);
    assert_eq!(
        puts(&gmail),
        [
            (None, size),
            (range(format!("bytes */{size}")), 0),
            (range(format!("bytes 40-{}/{size}", size - 1)), size - 40),
        ]
    );
    assert_eq!(waits, WAITS[..1]);
}

#[test]
fn a_message_gmail_did_with_what_it_was_to_is_known_to_have_gone() {
    let message = note("me@gmail.com");
    for broken in [Break::After(usize::MAX), Break::DoneWith(500), Break::DoneWith(503)] {
        let gmail = Gmail::new();
        let (answered, _) = hand_over(&gmail, &message, [broken.clone(), Break::With(502), Break::Unreachable]);
        assert!(answered.is_ok(), "{broken:?}: {answered:?}");
        assert_eq!(kept(&gmail).len(), 1, "{broken:?}");
    }
}

#[test]
fn a_message_gmail_never_tells_of_may_have_gone_when_it_had_it_and_no_other_does() {
    let message = note("me@gmail.com");
    let gmail = Gmail::new();
    let silent = || std::iter::repeat_n(Break::Unreachable, WAITS.len());
    let (answered, waits) = hand_over(&gmail, &message, std::iter::once(Break::After(usize::MAX)).chain(silent()));
    assert!(uncertain(&answered), "{answered:?}");
    assert_eq!(waits, WAITS);

    let (answered, _) = hand_over(&gmail, &message, std::iter::once(Break::Unreachable).chain(silent()));
    assert!(unavailable(&answered), "nothing of it got there: {answered:?}");

    let (answered, _) = hand_over(&gmail, &message, [Break::After(usize::MAX), Break::Forgotten]);
    assert!(uncertain(&answered), "nowhere left to ask: {answered:?}");
    let (answered, _) =
        hand_over(&gmail, &message, [Break::After(9), Break::After(0), Break::After(0), Break::Forgotten]);
    assert!(uncertain(&answered), "{answered:?}");
}

#[test]
fn an_upload_gmail_let_go_of_is_begun_again_later() {
    let gmail = Gmail::new();
    let (answered, _) = hand_over(&gmail, &note("me@gmail.com"), [Break::After(9)]);
    answered.unwrap();
    let mut state = State::Putting { from: 9, tries: 1 };
    let Effect::Finish(answered) = step(&mut state, Answer::Gone, 100) else { panic!("{state:?}") };
    assert!(matches!(answered, Err(Stopped::Lost(_))), "{answered:?}");
}

#[test]
fn a_message_gmail_has_whole_and_does_nothing_with_yet_may_go() {
    let mut state = State::Putting { from: 0, tries: 0 };
    for wait in WAITS {
        assert_eq!(step(&mut state, Answer::UpTo(100), 100), Effect::Ask(wait));
    }
    let Effect::Finish(answered) = step(&mut state, Answer::UpTo(100), 100) else { panic!("{state:?}") };
    assert!(matches!(answered, Err(Stopped::Failed(SendError::Uncertain(_)))), "{answered:?}");
}

#[test]
fn an_upload_ends_whatever_gmail_answers() {
    let answers = |dice: &mut Dice| match dice.below(6) {
        0 => Answer::Gone,
        1 => Answer::TurnedDown(ServerError::Refused("No.".to_owned())),
        2 => Answer::Failed(SendError::Uncertain("Lost.".to_owned())),
        3 => Answer::Failed(SendError::TurnedBack(ServerError::Unavailable("Down.".to_owned()))),
        _ => Answer::UpTo(dice.below(12)),
    };
    for seed in 1..2_000 {
        let mut dice = Dice::of(seed);
        let mut state = State::Putting { from: 0, tries: 0 };
        let steps = std::iter::repeat_with(|| step(&mut state, answers(&mut dice), 10));
        let steps = steps.take_while(|effect| !matches!(effect, Effect::Finish(_))).take(1_000).count();
        assert!(steps < 10 * (2 * WAITS.len() + 1), "seed {seed}: {steps} steps");
    }
}

/// A message tried until Gmail took it, through connections that break anywhere, is there once for
/// each time Ore couldn't say, and once more: never where Ore said that it didn't go, or went.
#[test]
fn a_message_never_goes_when_ore_says_it_didnt() {
    let message = note("me@gmail.com");
    let (mut went_on, mut in_doubt) = (0, 0);
    for seed in 1..400 {
        let mut dice = Dice::of(seed);
        let gmail = Gmail::new();
        let mut there = 0;
        loop {
            let count = dice.below(12);
            let breaks: Vec<Break> = std::iter::repeat_with(|| match dice.below(9) {
                0..=2 => Break::After(dice.below(message.size() + 1)),
                3 => Break::After(usize::MAX),
                4 => Break::With(503),
                5 => Break::DoneWith(500),
                6 | 7 => Break::Unreachable,
                _ => Break::Forgotten,
            })
            .take(count)
            .collect();
            let (answered, _) = hand_over(&gmail, &message, breaks.clone());
            let now = kept(&gmail);
            assert!(now.iter().all(|source| *source == message.bytes()), "seed {seed}: {breaks:?}");
            let more = now.len() - there;
            there = now.len();
            match &answered {
                Ok(_) => {
                    assert_eq!(more, 1, "seed {seed}: {breaks:?}");
                    went_on += usize::from(!breaks.is_empty());
                    break;
                }
                Err(SendError::TurnedBack(_)) => assert_eq!(more, 0, "seed {seed}: {answered:?} after {breaks:?}"),
                Err(SendError::Uncertain(_)) => {
                    assert!(more <= 1, "seed {seed}: {breaks:?}");
                    in_doubt += 1;
                }
            }
        }
    }
    assert!(went_on > 100 && in_doubt > 20, "{went_on} went on, {in_doubt} in doubt");
}
