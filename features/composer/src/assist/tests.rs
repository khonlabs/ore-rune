use ore_ai::{AskId, Change, Failure, Language, Offer, Rewrite, Task};
use ore_core::{AccountEdit, Answer, Prefill, SenderAlias, fixture};
use rune::{Key, Runtime};

use super::*;
use crate::tests::{Host, click, command, message, only, read_original, settle, texts, type_text, window, writing_new};
use crate::{Request, open};

const FIRST: AskId = AskId(1);

fn job(before: &str, target: Range<usize>) -> Job {
    Job { ask: FIRST, kind: Kind::Write, target, before: before.to_owned() }
}

fn came(answer: Result<&str, Failure>, body: &str) -> Event {
    Event::Came { ask: FIRST, answer: answer.map(str::to_owned), body: body.to_owned() }
}

#[test]
fn an_answer_goes_in_only_while_the_message_is_as_it_was_asked_about() {
    let mut phase = Phase::Working(job("notes", 0..5));
    let (effect, changed) = step(&mut phase, came(Ok("```\nHello there.\n```"), "notes"));
    assert_eq!(effect, Effect::Put { target: 0..5, text: "Hello there.".to_owned() }, "tidied");
    assert!(changed);
    assert_eq!(phase, Phase::Open);

    let mut phase = Phase::Working(job("notes", 0..5));
    assert_eq!(step(&mut phase, came(Ok("Hello there."), "notes, more")).0, Effect::None);
    assert_eq!(phase, Phase::Failed(Problem::Changed));
}

#[test]
fn a_blank_answer_or_a_failure_says_why_and_any_other_answer_is_let_go() {
    let mut phase = Phase::Working(job("", 0..0));
    step(&mut phase, came(Ok("  \n"), ""));
    assert_eq!(phase, Phase::Failed(Problem::Failed(Failure::Empty)));

    let mut phase = Phase::Working(job("", 0..0));
    step(&mut phase, came(Err(Failure::NoKey), ""));
    assert_eq!(phase, Phase::Failed(Problem::Failed(Failure::NoKey)));

    let mut phase = Phase::Working(job("", 0..0));
    let stale = Event::Came { ask: AskId(7), answer: Ok("Late".to_owned()), body: String::new() };
    assert_eq!(step(&mut phase, stale), (Effect::None, false));
    assert!(matches!(phase, Phase::Working(_)));
}

#[test]
fn stopping_or_closing_lets_the_answer_go() {
    let mut phase = Phase::Working(job("", 0..0));
    assert_eq!(step(&mut phase, Event::Stop), (Effect::None, true));
    assert_eq!(phase, Phase::Open);
    assert_eq!(step(&mut phase, came(Ok("Late"), "")), (Effect::None, false));

    let mut phase = Phase::Working(job("", 0..0));
    step(&mut phase, Event::Toggle);
    assert_eq!(phase, Phase::Closed);
    assert_eq!(step(&mut phase, Event::Sent(job("", 0..0))), (Effect::None, false), "nothing asked while closed");
}

#[test]
fn a_rewrite_leaves_out_the_space_around_what_it_rewrites() {
    assert_eq!(trimmed("  Hi there \n\n-- ", 0..12), Some(2..10));
    assert_eq!(trimmed(" \n ", 0..3), None);
}

/// A new message with the assistant as `offer` says.
fn new_message(offer: Offer) -> Runtime<Host> {
    let mut rt = writing_new();
    rt.state.assistant = crate::tests::offering(offer);
    rt.invalidate();
    settle(&mut rt);
    rt
}

/// A new message from the work account, which signs its mail, the assistant ready.
fn new_work_message() -> Runtime<Host> {
    let mut rt = window();
    rt.state.assistant = crate::tests::offering(Offer::Ready);
    let from = Request::New(Box::new(Prefill { account: Some(fixture::WORK), ..Prefill::default() }));
    rt.update(|host, _| assert!(open(host, from)));
    rt.invalidate();
    settle(&mut rt);
    rt
}

/// The one composer open.
fn composer(rt: &Runtime<Host>) -> ComposerId {
    let [composer] = rt.state.dock.composers() else { panic!("one composer") };
    composer.id
}

fn writing_mut(rt: &mut Runtime<Host>) -> &mut Writing {
    let id = composer(rt);
    rt.state.dock.writing_mut(id).expect("writing")
}

/// Writes `text` as the person's own, ahead of the signature, as typing it would.
fn write_own(rt: &mut Runtime<Host>, text: &str) {
    let writing = writing_mut(rt);
    let at = writing.draft.own_text_end();
    let body = writing.edit_mut(Field::Body);
    body.set_caret(at);
    body.insert(text);
    writing.typed(Field::Body, 0.0);
    rt.invalidate();
    settle(rt);
}

fn tell(rt: &mut Runtime<Host>, instructions: &str) {
    writing_mut(rt).assist.instructions.replace_text(instructions.to_owned());
    rt.invalidate();
    settle(rt);
}

fn answer(rt: &mut Runtime<Host>, ask: AskId, answer: Result<&str, Failure>) -> bool {
    let mut changed = false;
    rt.update(|host, _| changed = assisted(host, ask, answer.map(str::to_owned), 0.0));
    settle(rt);
    changed
}

#[test]
fn no_provider_no_button() {
    let rt = new_message(Offer::Off);
    assert!(rt.find("composer-1-assist").is_none());
}

#[test]
fn an_assistant_not_yet_set_up_sends_the_person_to_settings() {
    let mut rt = new_message(Offer::Unready);
    click(&mut rt, "composer-1-assist");
    assert_eq!(rt.state.set_up, 1);
    assert!(rt.find("composer-1-assist-bar").is_none());
}

#[test]
fn write_asks_as_the_person_told_it_and_puts_the_answer_in_as_one_step() {
    let mut rt = new_work_message();
    click(&mut rt, "composer-1-assist");
    assert!(rt.find("composer-1-assist-bar").is_some());
    tell(&mut rt, "Ask Ploy to lunch on Friday");
    click(&mut rt, "composer-1-assist-write");

    let [Task::Write { instructions, context }] = rt.state.tasks.as_slice() else { panic!("{:?}", rt.state.tasks) };
    assert_eq!(instructions, "Ask Ploy to lunch on Friday");
    assert!(context.signs, "the account signs its mail");
    assert!(context.draft.is_empty() && context.quoted.is_empty());
    assert!(only(&rt).assist.is_working());
    assert!(rt.find("composer-1-assist-working").is_some());

    assert!(answer(&mut rt, FIRST, Ok("Hi Ploy,\n\nLunch on Friday?")));
    assert!(only(&rt).assist.instructions.text.is_empty(), "done, they aren't told again");
    let writing = only(&rt);
    assert!(writing.draft.text.starts_with("Hi Ploy,\n\nLunch on Friday?"), "{:?}", writing.draft.text);
    assert!(writing.draft.text.ends_with("Nok\nOre team"), "the signature stays");
    assert_eq!(writing.edit(Field::Body).selected(), "Hi Ploy,\n\nLunch on Friday?", "what came is selected");

    writing_mut(&mut rt).focus(Field::Body);
    rt.invalidate();
    settle(&mut rt);
    command(&mut rt, Key::Command('z'), false, false);
    assert!(!only(&rt).edit(Field::Body).text.contains("Lunch"), "⌘Z takes it back at once");
}

#[test]
fn write_is_off_with_nothing_to_write_from() {
    let mut rt = new_message(Offer::Ready);
    click(&mut rt, "composer-1-assist");
    click(&mut rt, "composer-1-assist-write");
    assert!(rt.state.tasks.is_empty());
    write_own(&mut rt, "lunch fri? 12:30, the usual place");
    click(&mut rt, "composer-1-assist-write");
    let [Task::Write { context, .. }] = rt.state.tasks.as_slice() else { panic!("{:?}", rt.state.tasks) };
    assert_eq!(context.draft, "lunch fri? 12:30, the usual place", "written from the person's notes");
}

#[test]
fn return_writes_no_more_than_the_button_it_stands_for() {
    let mut rt = new_message(Offer::Ready);
    click(&mut rt, "composer-1-assist");
    rt.key(rune::KeyEvent { key: Key::Enter, mods: rune::Mods::default() });
    settle(&mut rt);
    assert!(rt.state.tasks.is_empty(), "there is nothing to write from");
    assert_eq!(only(&rt).assist.phase, Phase::Open);

    crate::tests::type_text(&mut rt, "Say hi");
    rt.key(rune::KeyEvent { key: Key::Enter, mods: rune::Mods::default() });
    settle(&mut rt);
    assert_eq!(rt.state.tasks.len(), 1);
}

#[test]
fn what_the_person_told_it_is_there_to_tell_again_when_nothing_came_of_it() {
    let mut rt = new_message(Offer::Ready);
    click(&mut rt, "composer-1-assist");
    tell(&mut rt, "Ask Ploy to lunch on Friday, the usual place");
    let told = |rt: &Runtime<Host>| only(rt).assist.instructions.text.clone();

    click(&mut rt, "composer-1-assist-write");
    answer(&mut rt, FIRST, Err(Failure::Busy(String::new())));
    click(&mut rt, "composer-1-assist-dismiss");
    assert_eq!(told(&rt), "Ask Ploy to lunch on Friday, the usual place", "the provider was busy");

    click(&mut rt, "composer-1-assist-write");
    click(&mut rt, "composer-1-assist-stop");
    assert_eq!(told(&rt), "Ask Ploy to lunch on Friday, the usual place", "they stopped it");
}

#[test]
fn a_rewrite_leaves_what_the_person_was_about_to_tell_it() {
    let mut rt = new_message(Offer::Ready);
    write_own(&mut rt, "hey can u send the deck by fri");
    click(&mut rt, "composer-1-assist");
    tell(&mut rt, "Then ask about lunch");
    click(&mut rt, "composer-1-assist-rewrite");
    click(&mut rt, "composer-1-assist-rewrite-formal");
    assert!(answer(&mut rt, FIRST, Ok("Could you send the deck by Friday?")));
    assert_eq!(only(&rt).assist.instructions.text, "Then ask about lunch");
}

#[test]
fn a_rewrite_writes_the_persons_own_text_over() {
    let mut rt = new_message(Offer::Ready);
    write_own(&mut rt, "  hey can u send the deck by fri  ");
    click(&mut rt, "composer-1-assist");
    click(&mut rt, "composer-1-assist-rewrite");
    click(&mut rt, "composer-1-assist-rewrite-formal");
    let [Task::Rewrite { text, how, .. }] = rt.state.tasks.as_slice() else { panic!("{:?}", rt.state.tasks) };
    assert_eq!((text.as_str(), *how), ("hey can u send the deck by fri", Rewrite::Formal));

    assert!(answer(&mut rt, FIRST, Ok("Could you send the deck by Friday?")));
    assert!(only(&rt).draft.text.starts_with("  Could you send the deck by Friday?  "), "{:?}", only(&rt).draft.text);
}

#[test]
fn a_rewrite_puts_the_persons_text_into_a_language_picked_from_those_the_assistant_knows() {
    let mut rt = new_message(Offer::Ready);
    write_own(&mut rt, "Could you send the deck by Friday?");
    click(&mut rt, "composer-1-assist");
    click(&mut rt, "composer-1-assist-rewrite");
    assert!(rt.find("composer-1-assist-translate-ja").is_none(), "the languages wait for their row");
    assert!(rt.find("composer-1-assist-rewrite-translate-ja").is_none(), "a new message answers none");
    click(&mut rt, "composer-1-assist-translate");
    assert_eq!(only(&rt).assist.rewrites, Rewrites::Languages);
    assert!(texts(&rt).contains(&"日本語 · Japanese".to_owned()), "{:?}", texts(&rt));
    click(&mut rt, "composer-1-assist-translate-ja");
    let [Task::Rewrite { text, how, .. }] = rt.state.tasks.as_slice() else { panic!("{:?}", rt.state.tasks) };
    assert_eq!((text.as_str(), *how), ("Could you send the deck by Friday?", Rewrite::Translate(Language::Japanese)));
    assert_eq!(only(&rt).assist.rewrites, Rewrites::Closed, "asked, the menu closes");
    assert!(texts(&rt).contains(&"Translating…".to_owned()));

    assert!(answer(&mut rt, FIRST, Ok("金曜日までに資料を送っていただけますか？")));
    assert!(only(&rt).draft.text.starts_with("金曜日までに資料を送っていただけますか？"), "{:?}", only(&rt).draft.text);
}

#[test]
fn sound_like_me_is_offered_once_the_account_keeps_a_style_and_asks_by_it() {
    let mut rt = new_work_message();
    write_own(&mut rt, "hey can u send the deck by fri");
    click(&mut rt, "composer-1-assist");
    click(&mut rt, "composer-1-assist-rewrite");
    assert!(rt.find("composer-1-assist-rewrite-mystyle").is_none(), "no style kept, none to write in");

    let work = rt.state.store.account(fixture::WORK).unwrap().email.clone();
    rt.state.assistant.apply(Change::Style { address: work, guide: "- Brief, warm, signs off Nok".to_owned() });
    rt.invalidate();
    settle(&mut rt);
    assert!(texts(&rt).contains(&"Sound Like Me".to_owned()), "{:?}", texts(&rt));
    click(&mut rt, "composer-1-assist-rewrite-mystyle");
    let [Task::Rewrite { text, how, context }] = rt.state.tasks.as_slice() else { panic!("{:?}", rt.state.tasks) };
    assert_eq!((text.as_str(), *how), ("hey can u send the deck by fri", Rewrite::MyStyle));
    assert_eq!(context.style, "- Brief, warm, signs off Nok");
}

#[test]
fn a_style_is_the_accounts_whichever_of_its_addresses_the_message_goes_from() {
    let mut rt = new_work_message();
    let alias = SenderAlias::new("nok@alias.example");
    rt.state.store.edit_account(fixture::WORK, AccountEdit::Aliases(vec![alias])).unwrap();
    let work = rt.state.store.account(fixture::WORK).unwrap().clone();
    rt.state.assistant.apply(Change::Style { address: work.email.clone(), guide: "- Brief".to_owned() });
    writing_mut(&mut rt).send_from(&work, "nok@alias.example", 0.0);
    write_own(&mut rt, "Notes: ship Friday.");
    assert_eq!(only(&rt).draft.from, "nok@alias.example");
    click(&mut rt, "composer-1-assist");
    tell(&mut rt, "Say we ship on Friday");
    click(&mut rt, "composer-1-assist-write");
    let [Task::Write { context, .. }] = rt.state.tasks.as_slice() else { panic!("{:?}", rt.state.tasks) };
    assert_eq!(context.style, "- Brief");
    assert!(answer(&mut rt, FIRST, Ok("We ship on Friday.")));

    // Another account's mail is written its own way: with no guide, in none.
    let personal = rt.state.store.account(fixture::PERSONAL).unwrap().clone();
    let from = personal.email.clone();
    writing_mut(&mut rt).send_from(&personal, &from, 0.0);
    rt.invalidate();
    settle(&mut rt);
    click(&mut rt, "composer-1-assist-rewrite");
    assert!(rt.find("composer-1-assist-rewrite-mystyle").is_none());
}

#[test]
fn a_reply_offers_the_language_of_the_mail_it_answers_ahead_of_the_rest() {
    let mut rt = window();
    rt.state.assistant = crate::tests::offering(Offer::Ready);
    let lunch = message(&rt.state.store, "lunch@example.org");
    rt.update(|host, _| assert!(open(host, Request::Answer(lunch, Answer::Reply))));
    settle(&mut rt);
    let id = composer(&rt);
    rt.update(|host, _| read_original(host, id, "金曜日のお昼はご都合いかがでしょうか。".to_owned()));
    settle(&mut rt);
    write_own(&mut rt, "Friday works for me, the usual place at 12:30?");
    assert_eq!(likely_language(only(&rt)), Some(Language::Japanese));
    click(&mut rt, "composer-1-assist");
    click(&mut rt, "composer-1-assist-rewrite");
    assert!(texts(&rt).contains(&"Translate to Japanese".to_owned()), "{:?}", texts(&rt));
    click(&mut rt, "composer-1-assist-rewrite-translate-ja");
    let [Task::Rewrite { how, .. }] = rt.state.tasks.as_slice() else { panic!("{:?}", rt.state.tasks) };
    assert_eq!(*how, Rewrite::Translate(Language::Japanese));

    // Written in its language already, there is nothing to suggest.
    assert!(answer(&mut rt, FIRST, Ok("金曜日で大丈夫です。いつもの場所で12時半はいかがですか。")));
    assert_eq!(likely_language(only(&rt)), None);
}

#[test]
fn an_answer_to_a_message_changed_meanwhile_is_not_put_in() {
    let mut rt = new_message(Offer::Ready);
    write_own(&mut rt, "notes");
    click(&mut rt, "composer-1-assist");
    click(&mut rt, "composer-1-assist-rewrite");
    click(&mut rt, "composer-1-assist-rewrite-shorten");
    write_own(&mut rt, " and more");
    assert!(answer(&mut rt, FIRST, Ok("Short.")));
    assert!(only(&rt).draft.text.starts_with("notes and more"));
    assert!(rt.find("composer-1-assist-failed").is_some());
    click(&mut rt, "composer-1-assist-dismiss");
    assert_eq!(only(&rt).assist.phase, Phase::Open);
}

#[test]
fn a_failure_that_settings_set_right_offers_them() {
    let mut rt = new_message(Offer::Ready);
    click(&mut rt, "composer-1-assist");
    tell(&mut rt, "Say hi");
    click(&mut rt, "composer-1-assist-write");
    answer(&mut rt, FIRST, Err(Failure::KeyRefused("Invalid API key".to_owned())));
    assert!(texts(&rt).contains(&Failure::KeyRefused("Invalid API key".to_owned()).to_string()));
    click(&mut rt, "composer-1-assist-settings");
    assert_eq!(rt.state.set_up, 1);
}

#[test]
fn stop_lets_the_message_take_typing_again() {
    let mut rt = new_message(Offer::Ready);
    click(&mut rt, "composer-1-assist");
    tell(&mut rt, "Say hi");
    click(&mut rt, "composer-1-assist-write");
    click(&mut rt, "composer-1-assist-stop");
    assert!(!only(&rt).assist.is_working());
    assert!(!answer(&mut rt, FIRST, Ok("Hi")), "the answer is let go");
}

#[test]
fn a_reply_is_written_from_what_it_quotes_when_the_person_says_nothing() {
    let mut rt = window();
    rt.state.assistant = crate::tests::offering(Offer::Ready);
    let lunch = message(&rt.state.store, "lunch@example.org");
    rt.update(|host, _| assert!(open(host, Request::Answer(lunch, Answer::Reply))));
    settle(&mut rt);
    let id = composer(&rt);
    rt.update(|host, _| read_original(host, id, "Are you free for lunch on Friday?".to_owned()));
    settle(&mut rt);
    click(&mut rt, "composer-1-assist");
    click(&mut rt, "composer-1-assist-write");
    let [Task::Write { instructions, context }] = rt.state.tasks.as_slice() else { panic!("{:?}", rt.state.tasks) };
    assert!(instructions.is_empty());
    assert!(context.quoted.contains("Are you free for lunch on Friday?"), "{:?}", context.quoted);
    assert_eq!(context.subject, "Re: Lunch on Friday?");
    assert_eq!(context.writer, "Nok Chaiyo");
}

#[test]
fn command_j_opens_the_assistant_with_the_keyboard_in_it_and_closes_it_again() {
    let mut rt = new_message(Offer::Ready);
    command(&mut rt, Key::Command('j'), false, false);
    assert_eq!(only(&rt).assist.phase, Phase::Open);
    assert!(only(&rt).assist.instructions.focused, "ready to be told what to write");
    assert!(Field::ALL.into_iter().all(|field| !only(&rt).edit(field).focused));
    command(&mut rt, Key::Command('j'), false, false);
    assert_eq!(only(&rt).assist.phase, Phase::Closed);
    assert!(only(&rt).edit(Field::To).focused, "the keyboard back where it was");
}

#[test]
fn the_menu_bar_offers_write_with_ai_once_a_provider_is_chosen() {
    let offered = |rt: &Runtime<Host>| {
        crate::offers(&rt.state).iter().find(|offer| offer.command == crate::Command::Assist).unwrap().enabled
    };
    assert!(!offered(&new_message(Offer::Off)));
    assert!(offered(&new_message(Offer::Unready)));
    let mut rt = new_message(Offer::Ready);
    assert!(offered(&rt));
    rt.update(|host, _| assert!(crate::assist(host)));
    assert_eq!(only(&rt).assist.phase, Phase::Open);
}

#[test]
fn an_answer_cut_short_leaves_the_message_as_it_was() {
    let mut rt = new_message(Offer::Ready);
    write_own(&mut rt, "hey can u send the deck by fri, and the numbers");
    click(&mut rt, "composer-1-assist");
    click(&mut rt, "composer-1-assist-rewrite");
    click(&mut rt, "composer-1-assist-rewrite-formal");
    assert!(answer(&mut rt, FIRST, Err(Failure::CutShort("Could you send the".to_owned()))));
    assert!(only(&rt).draft.text.starts_with("hey can u send the deck by fri, and the numbers"));
    assert!(texts(&rt).iter().any(|text| text.contains("Your message is as it was")), "{:?}", texts(&rt));
}

#[test]
fn more_than_a_model_reads_at_once_isnt_written_over() {
    let mut rt = new_message(Offer::Ready);
    write_own(&mut rt, &"All of this matters. ".repeat(3_000));
    click(&mut rt, "composer-1-assist");
    click(&mut rt, "composer-1-assist-rewrite");
    click(&mut rt, "composer-1-assist-rewrite-shorten");
    assert!(rt.state.tasks.is_empty(), "what it wouldn't read would be lost");
    assert!(texts(&rt).iter().any(|text| text.contains("select part of it")), "{:?}", texts(&rt));
}

#[test]
fn a_rewrite_keeps_the_pictures_links_and_lists_it_writes_over_and_takes_back_as_one_step() {
    use ore_core::formatting::{Line, Mark, Marked};
    use ore_core::{Formatting, InlineImage};

    let text = "pls look at the plan\nlunch friday\n[image: cat.png]";
    let plan = Mark::Link("https://ore.example/plan".to_owned());
    let cat = Mark::Picture { id: "ore_1_d1".to_owned(), width: None };
    let was = Formatting {
        marks: vec![
            Marked { range: 12..20, mark: plan.clone() },
            Marked { range: 27..33, mark: Mark::Bold },
            Marked { range: 34..50, mark: cat.clone() },
        ],
        lines: vec![Line::Paragraph, Line::Bullet(0)],
    };
    let mut rt = new_message(Offer::Ready);
    let writing = writing_mut(&mut rt);
    *writing.edit_mut(Field::Body) = crate::formatting::edit(text, &was);
    let image =
        InlineImage { content_id: "ore_1_d1".to_owned(), mime_type: "image/png".to_owned(), data: b"cat"[..].into() };
    writing.draft.pictures.push(image);
    writing.typed(Field::Body, 0.0);
    writing.focus(Field::Body);
    rt.invalidate();
    settle(&mut rt);
    assert_eq!(only(&rt).draft.formatting, was);

    click(&mut rt, "composer-1-assist");
    click(&mut rt, "composer-1-assist-rewrite");
    click(&mut rt, "composer-1-assist-rewrite-formal");
    let [Task::Rewrite { text: read, .. }] = rt.state.tasks.as_slice() else { panic!("{:?}", rt.state.tasks) };
    assert_eq!(read, "pls look at [the plan](https://ore.example/plan)\nlunch friday\n[image: cat.png]");

    let formal = "Please review [our plan](https://ore.example/plan).\nLunch is on friday.\n[image: cat.png]";
    assert!(answer(&mut rt, FIRST, Ok(formal)));
    let draft = &only(&rt).draft;
    assert_eq!(draft.text, "Please review our plan.\nLunch is on friday.\n[image: cat.png]");
    let marks: Vec<_> = draft.formatting.marks.iter().map(|m| (&draft.text[m.range.clone()], &m.mark)).collect();
    assert_eq!(marks, [("our plan", &plan), ("friday", &Mark::Bold), ("[image: cat.png]", &cat)]);
    assert_eq!(draft.formatting.lines, [Line::Paragraph, Line::Bullet(0)]);
    assert_eq!(only(&rt).edit(Field::Body).selected().len(), draft.text.len(), "what came is selected");

    writing_mut(&mut rt).focus(Field::Body);
    rt.invalidate();
    settle(&mut rt);
    command(&mut rt, Key::Command('z'), false, false);
    assert_eq!((&only(&rt).draft.text[..], &only(&rt).draft.formatting), (text, &was), "one step");
}

#[test]
fn the_key_that_sends_has_the_assistant_write_while_the_person_tells_it_what_to() {
    let mut rt = new_message(Offer::Ready);
    type_text(&mut rt, "ploy@ore.example");
    command(&mut rt, Key::Command('4'), false, true);
    type_text(&mut rt, "Lunch");
    click(&mut rt, "composer-1-assist");
    type_text(&mut rt, "Ask about Friday");
    command(&mut rt, Key::Enter, false, false);
    assert!(rt.state.sent.is_empty(), "the message isn’t what the key was for");
    assert_eq!(rt.state.tasks.len(), 1, "it asks the assistant");

    // Pressed again as it writes, it says what the message waits for.
    command(&mut rt, Key::Enter, false, false);
    assert!(rt.state.sent.is_empty() && rt.state.tasks.len() == 1);
    assert!(texts(&rt).iter().any(|said| said.starts_with("The assistant is still writing. Send the message once")));
    click(&mut rt, "composer-1-alert-ok");
    answer(&mut rt, AskId(1), Ok("Is Friday good?"));
    writing_mut(&mut rt).focus(Field::Body);
    settle(&mut rt);
    command(&mut rt, Key::Enter, false, false);
    assert_eq!(rt.state.sent.len(), 1, "written, it goes");
}
