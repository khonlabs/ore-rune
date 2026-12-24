use ore_ai::{AskId, Change, Failure, Language, Offer, Text};
use ore_core::chat::ConversationView;
use ore_core::document::{Block as Paragraph, Text as Words};
use ore_core::{Document, MessageId, Scope, ServerError, fixture};
use rune::{PointerPress, Runtime};

use super::*;
use crate::tests::{Host, reading, settle, texts};
use crate::{menu, shown as bodies_shown};

const FIRST: AskId = AskId(1);
const TO: Language = Language::English;

fn said_in(text: &str, to: Language) -> Said {
    Said { text: Text::parse(text), to }
}

#[test]
fn a_translation_waits_for_its_body_then_asks_once() {
    let mut state = Translation::None;
    assert_eq!(step(&mut state, Event::Settled), (Effect::None, false), "none asked");
    assert_eq!(step(&mut state, Event::Asked(TO)), (Effect::None, true));
    assert_eq!(state, Translation::Gathering(TO));
    assert_eq!(step(&mut state, Event::Asked(Language::Thai)), (Effect::None, false), "one is on its way");
    assert_eq!(step(&mut state, Event::Settled), (Effect::Ask(TO), false));
    assert_eq!(step(&mut state, Event::Sent(FIRST)), (Effect::None, true));
    assert_eq!(state, Translation::Asking { ask: FIRST, to: TO });
    assert_eq!(step(&mut state, Event::Settled), (Effect::None, false), "once");
}

#[test]
fn the_answer_awaited_shows_and_any_other_is_let_go() {
    let mut state = Translation::Asking { ask: FIRST, to: TO };
    assert_eq!(step(&mut state, Event::Came(AskId(9), Ok("Stale".to_owned()))), (Effect::None, false));
    assert_eq!(step(&mut state, Event::Came(FIRST, Ok("Round two is up.".to_owned()))), (Effect::None, true));
    assert_eq!(state, Translation::Translated(said_in("Round two is up.", TO)));

    let mut blank = Translation::Asking { ask: FIRST, to: TO };
    step(&mut blank, Event::Came(FIRST, Ok("  ".to_owned())));
    assert_eq!(blank, Translation::Failed { why: Failure::Empty, to: TO });
    let mut refused = Translation::Asking { ask: FIRST, to: TO };
    step(&mut refused, Event::Came(FIRST, Err(Failure::NoKey)));
    assert_eq!(refused, Translation::Failed { why: Failure::NoKey, to: TO });
}

#[test]
fn the_translation_and_the_original_switch_without_asking_again() {
    let kept = said_in("Round two is up.", TO);
    let mut state = Translation::Translated(kept.clone());
    assert_eq!(step(&mut state, Event::Turned), (Effect::None, true));
    assert_eq!(state, Translation::Original(kept.clone()));
    assert_eq!(step(&mut state, Event::Turned), (Effect::None, true));
    assert_eq!(state, Translation::Translated(kept.clone()));

    // Asked for again in the language it is kept in, it is there already.
    step(&mut state, Event::Turned);
    assert_eq!(step(&mut state, Event::Asked(TO)), (Effect::None, true));
    assert_eq!(state, Translation::Translated(kept));
    // In another, it is asked for anew.
    assert_eq!(step(&mut state, Event::Asked(Language::Japanese)), (Effect::None, true));
    assert_eq!(state, Translation::Gathering(Language::Japanese));
}

#[test]
fn closing_lets_a_translation_go_and_leaving_only_one_still_waiting_for_its_body() {
    for standing in [
        Translation::Gathering(TO),
        Translation::Asking { ask: FIRST, to: TO },
        Translation::Failed { why: Failure::Empty, to: TO },
    ] {
        let mut state = standing;
        assert_eq!(step(&mut state, Event::Closed), (Effect::None, true));
        assert_eq!(state, Translation::None);
    }
    let mut waiting = Translation::Gathering(TO);
    assert_eq!(step(&mut waiting, Event::Left), (Effect::None, true));
    assert_eq!(waiting, Translation::None);
    for standing in [Translation::Asking { ask: FIRST, to: TO }, Translation::Translated(said_in("Hello.", TO))] {
        let mut state = standing.clone();
        assert_eq!(step(&mut state, Event::Left), (Effect::None, false));
        assert_eq!(state, standing, "what was asked, or came, is kept");
    }
}

#[test]
fn the_newest_translations_are_kept_and_those_on_their_way_never_dropped() {
    let mut translations = Translations::default();
    let coming = MessageId(1);
    translations.step(coming, Event::Asked(TO));
    for n in 0..MOST as u64 + 5 {
        let message = MessageId(100 + n);
        translations.step(message, Event::Asked(TO));
        translations.step(message, Event::Settled);
        translations.step(message, Event::Sent(AskId(n + 10)));
        translations.step(message, Event::Came(AskId(n + 10), Ok("Hello.".to_owned())));
    }
    assert_eq!(translations.of.len(), MOST);
    assert_eq!(translations.of(coming), &Translation::Gathering(TO), "still awaited");
    assert_eq!(translations.of(MessageId(100)), &Translation::None, "the oldest that came went");
    assert!(matches!(translations.of(MessageId(100 + MOST as u64 + 4)), Translation::Translated(_)));

    translations.leave();
    assert_eq!(translations.of(coming), &Translation::None);
    assert_eq!(translations.of.len(), MOST - 1);
}

/// The demo's conversation about the Reader's design, which Ploy writes in Thai and the person
/// answers, its newest message open and read, the assistant as `offer` says and the person
/// reading in `reads_in`. Its messages, oldest first: Ploy's, the person's, Ploy's.
fn design(offer: Offer, reads_in: Language) -> (Runtime<Host>, MessageId, Vec<MessageId>) {
    let store = fixture::demo();
    let open = store.messages_in(Scope::Mailbox(fixture::WORK_INBOX))[0];
    let conversation = store.conversation(open);
    let mut rt = reading(store, Scope::Mailbox(fixture::WORK_INBOX), open, body("รอบสองมาแล้วค่ะ"));
    rt.state.assistant = crate::tests::offering(offer);
    rt.state.assistant.apply(Change::Language(Some(reads_in)));
    rt.invalidate();
    settle(&mut rt);
    (rt, open, conversation)
}

fn body(fresh: &str) -> Document {
    Document::new(vec![Paragraph::Paragraph(Words::plain(fresh))], Vec::new())
}

fn poll_now(rt: &mut Runtime<Host>) -> bool {
    let mut changed = false;
    rt.update(|host, _| changed = poll(host));
    settle(rt);
    changed
}

/// The command that translates the open conversation, and whether it did anything.
fn translate_now(rt: &mut Runtime<Host>) -> bool {
    let mut did = false;
    rt.update(|host, _| did = translate_conversation(host));
    settle(rt);
    did
}

fn click(rt: &mut Runtime<Host>, key: &str) {
    rt.click(key);
    settle(rt);
}

fn shows(rt: &Runtime<Host>, key: &str) -> bool {
    rt.elements().into_iter().any(|element| !element.exiting && element.key.as_deref() == Some(key))
}

fn says(rt: &Runtime<Host>, words: &str) -> bool {
    texts(rt).iter().any(|text| text.contains(words))
}

/// Picks Translate, or what it reads as, from the More menu of `message`'s card.
fn translate_message(rt: &mut Runtime<Host>, message: MessageId) {
    click(rt, &format!("reader-message-{}-more", message.0));
    click(rt, "reader-menu-translate");
}

/// The model's answer to the `n`th translation the host was asked for.
fn answer(rt: &mut Runtime<Host>, n: usize, answer: Result<&str, Failure>) {
    let answer = answer.map(str::to_owned);
    rt.update(|host, _| assert!(translated(host, AskId(1001 + n as u64), answer)));
    settle(rt);
}

#[test]
fn no_provider_no_way_to_translate() {
    let (mut rt, open, _) = design(Offer::Off, TO);
    assert!(!shows(&rt, "reader-translate"));
    click(&mut rt, &format!("reader-message-{}-more", open.0));
    assert!(shows(&rt, "reader-menu-forward"), "its menu is open");
    assert!(!shows(&rt, "reader-menu-translate"));
}

#[test]
fn an_assistant_not_yet_set_up_sends_the_person_to_settings() {
    let (mut rt, open, _) = design(Offer::Unready, TO);
    translate_message(&mut rt, open);
    assert_eq!(rt.state.set_up, 1);
    click(&mut rt, "reader-translate");
    assert_eq!(rt.state.set_up, 2);
    assert!(rt.state.translating.is_empty());
    assert_eq!(rt.state.reader.translations.of(open), &Translation::None);
}

#[test]
fn a_message_reads_in_the_persons_language_in_place_and_gives_its_own_words_back() {
    let (mut rt, open, _) = design(Offer::Ready, TO);
    translate_message(&mut rt, open);
    assert_eq!(rt.state.translating, [("รอบสองมาแล้วค่ะ".to_owned(), TO)], "what it says itself, at once");
    assert!(says(&rt, "Translating to English…"));
    assert!(says(&rt, "รอบสองมาแล้วค่ะ"), "its own words show meanwhile");

    answer(&mut rt, 0, Ok("Round two is up.\n\n- Spacing is on the grid"));
    assert!(says(&rt, "Translated to English"));
    assert!(says(&rt, "Round two is up.") && says(&rt, "Spacing is on the grid"));
    assert!(!says(&rt, "รอบสองมาแล้วค่ะ"), "in place of its own words");

    click(&mut rt, &format!("reader-translation-{}-original", open.0));
    assert!(says(&rt, "รอบสองมาแล้วค่ะ") && !says(&rt, "Round two is up."));
    assert!(says(&rt, "Translation to English hidden"));
    click(&mut rt, &format!("reader-translation-{}-translation", open.0));
    assert!(says(&rt, "Round two is up."));
    // Its menu does the same, and nothing is asked twice.
    translate_message(&mut rt, open);
    assert!(says(&rt, "รอบสองมาแล้วค่ะ"));
    translate_message(&mut rt, open);
    assert!(says(&rt, "Round two is up."));
    assert_eq!(rt.state.translating.len(), 1);
}

#[test]
fn the_conversation_is_translated_where_it_is_someone_elses_and_not_in_the_persons_language() {
    let (mut rt, open, conversation) = design(Offer::Ready, TO);
    let [first, own, last] = conversation[..] else { panic!("three messages: {conversation:?}") };
    assert_eq!(last, open);
    assert_eq!(whole(&rt.state, open), Whole::Offered);
    click(&mut rt, "reader-translate");
    assert_eq!(rt.state.translating.len(), 1, "the open message's body is here");
    assert!(bodies_shown(&rt.state).contains(&first), "the closed one's is asked for");
    assert!(!bodies_shown(&rt.state).contains(&own), "the person's own isn't");
    assert_eq!(whole(&rt.state, open), Whole::Coming);
    assert!(!translate_now(&mut rt), "pressed again while it comes, nothing more is asked");

    rt.update(|host, _| {
        host.bodies.insert(first, Some(body("ร่างแรกค่ะ")));
    });
    assert!(poll_now(&mut rt));
    assert_eq!(rt.state.translating[1], ("ร่างแรกค่ะ".to_owned(), TO));
    assert!(!poll_now(&mut rt), "each once");
    answer(&mut rt, 0, Ok("Round two is up."));
    assert_eq!(whole(&rt.state, open), Whole::Coming);
    answer(&mut rt, 1, Ok("Here is the first draft."));
    assert_eq!(whole(&rt.state, open), Whole::Translated);
    assert!(says(&rt, "Here is the first draft."), "a closed message says how it starts, translated");
    assert_eq!(rt.state.reader.translations.of(own), &Translation::None);

    // Pressed again, every message says its own words; and again, the translations kept show.
    click(&mut rt, "reader-translate");
    assert!(matches!(rt.state.reader.translations.of(first), Translation::Original(_)));
    assert!(says(&rt, "รอบสองมาแล้วค่ะ"));
    assert_eq!(whole(&rt.state, open), Whole::Offered);
    click(&mut rt, "reader-translate");
    assert_eq!(whole(&rt.state, open), Whole::Translated);
    assert_eq!(rt.state.translating.len(), 2, "nothing asked again");
}

#[test]
fn a_conversation_already_in_the_persons_language_offers_no_translation_of_the_whole() {
    let (mut rt, open, _) = design(Offer::Ready, Language::Thai);
    assert_eq!(whole(&rt.state, open), Whole::Nothing);
    assert!(!shows(&rt, "reader-translate"));
    assert!(!translate_now(&mut rt));
    // One message still translates when the person asks for it by name.
    translate_message(&mut rt, open);
    assert_eq!(rt.state.translating, [("รอบสองมาแล้วค่ะ".to_owned(), Language::Thai)]);
}

#[test]
fn a_failure_says_why_and_is_tried_again_or_put_away() {
    let (mut rt, open, _) = design(Offer::Ready, TO);
    let id = open.0;
    translate_message(&mut rt, open);
    let why = Failure::KeyRefused("Invalid API key".to_owned());
    answer(&mut rt, 0, Err(why.clone()));
    assert!(says(&rt, &why.to_string()), "{:?}", texts(&rt));
    assert!(says(&rt, "รอบสองมาแล้วค่ะ"), "its own words stay");
    click(&mut rt, &format!("reader-translation-{id}-settings"));
    assert_eq!(rt.state.set_up, 1);
    click(&mut rt, &format!("reader-translation-{id}-again"));
    assert_eq!(rt.state.translating.len(), 2);
    answer(&mut rt, 1, Err(Failure::Empty));
    assert!(!shows(&rt, &format!("reader-translation-{id}-settings")), "nothing to set right");
    click(&mut rt, &format!("reader-translation-{id}-dismiss"));
    assert!(!shows(&rt, &format!("reader-translation-{id}")));
}

#[test]
fn stopping_lets_the_answer_go() {
    let (mut rt, open, _) = design(Offer::Ready, TO);
    translate_message(&mut rt, open);
    click(&mut rt, &format!("reader-translation-{}-stop", open.0));
    assert_eq!(rt.state.reader.translations.of(open), &Translation::None);
    rt.update(|host, _| assert!(!translated(host, AskId(1001), Ok("Late.".to_owned()))));
}

#[test]
fn leaving_the_conversation_keeps_what_was_translated_and_drops_what_still_waited() {
    let (mut rt, open, conversation) = design(Offer::Ready, TO);
    click(&mut rt, "reader-translate");
    answer(&mut rt, 0, Ok("Round two is up."));
    assert_eq!(rt.state.reader.translations.of(conversation[0]), &Translation::Gathering(TO));
    rt.state.reader.leave();
    assert_eq!(rt.state.reader.translations.of(conversation[0]), &Translation::None);
    assert!(matches!(rt.state.reader.translations.of(open), Translation::Translated(_)));
}

#[test]
fn a_bubble_translates_from_its_menu() {
    let (mut rt, open, _) = design(Offer::Ready, TO);
    rt.update(|host, _| host.conversation_view = ConversationView::Chat);
    settle(&mut rt);
    rt.update(|host, _| menu::open_on_message(host, open, None, PointerPress { x: 200.0, y: 120.0 }));
    settle(&mut rt);
    assert!(says(&rt, "Translate to English"));
    click(&mut rt, "reader-menu-translate");
    assert!(!rt.state.reader.is_asking(), "the menu closed");
    assert_eq!(rt.state.translating.len(), 1);
    answer(&mut rt, 0, Ok("Round two is up."));
    assert!(says(&rt, "Round two is up.") && !says(&rt, "รอบสองมาแล้วค่ะ"));

    rt.update(|host, _| menu::open_on_message(host, open, None, PointerPress { x: 200.0, y: 120.0 }));
    settle(&mut rt);
    assert!(says(&rt, "Show Original"));
    click(&mut rt, "reader-menu-translate");
    assert!(says(&rt, "รอบสองมาแล้วค่ะ"));
}

/// Come back to where the server is out of reach, say, the body long let go.
#[test]
fn a_translation_shows_under_why_its_body_cant_be_had_in_either_view() {
    let (mut rt, open, _) = design(Offer::Ready, TO);
    translate_message(&mut rt, open);
    answer(&mut rt, 0, Ok("Round two is up."));
    rt.update(|host, _| {
        host.bodies.clear();
        host.failed.insert(open, ServerError::Unavailable("No connection.".to_owned()));
    });
    for view in [ConversationView::Thread, ConversationView::Chat] {
        rt.update(|host, _| host.conversation_view = view);
        settle(&mut rt);
        assert!(shows(&rt, &format!("reader-download-again-{}", open.0)), "{view:?}");
        assert!(says(&rt, "Round two is up."), "{view:?}");
        assert!(!shows(&rt, &format!("reader-preview-{}", open.0)), "{view:?}");
    }
}
