use ore_ai::{Offer, Provider};
use ore_core::fixture::{PERSONAL, WORK};
use rune::{Key, KeyEvent, Mods, Runtime};

use super::*;
use crate::Page;
use crate::ai::tests::{redraw, text_of, type_into};
use crate::tests::{Host, opened, pick, press, settle, shown};

const GUIDE: &str = "- Greets with \"Hi\" and the first name\n- Short sentences, signs off \"Nok\"";

/// Settings open on AI, a provider chosen but not yet set up.
fn chosen() -> Runtime<Host> {
    let mut rt = opened();
    pick(&mut rt, "AI");
    assert_eq!(rt.state.settings.page(), Some(Page::Ai));
    rt.state.ai.apply(Change::Provider(Some(Provider::Claude)));
    redraw(&mut rt);
    rt
}

/// Settings open on AI, the assistant set up.
fn set_up() -> Runtime<Host> {
    let mut rt = chosen();
    rt.state.ai.apply(Change::Key(Provider::Claude, true));
    rt.state.ai.apply(Change::Model(Provider::Claude, "claude-x".to_owned()));
    let setup = rt.state.ai.clone();
    rt.state.settings.ai_mut().load(&setup);
    assert_eq!(rt.state.ai.offer(), Offer::Ready);
    redraw(&mut rt);
    rt
}

/// The key of `part` of `account`'s row.
fn key(account: AccountId, part: &str) -> String {
    format!("settings-ai-style-{}-{part}", account.0)
}

/// Where `account`'s style stands, as its row says.
fn state(rt: &Runtime<Host>, account: AccountId) -> String {
    text_of(rt, &key(account, "state")).unwrap_or_else(|| panic!("{account:?} has a row"))
}

/// The address `account`'s style is kept under.
fn address(rt: &Runtime<Host>, account: AccountId) -> String {
    rt.state.store.account(account).unwrap().email.clone()
}

/// What `account`'s style is kept as.
fn kept(rt: &Runtime<Host>, account: AccountId) -> String {
    rt.state.ai.style(&address(rt, account)).to_owned()
}

/// Takes what came of request `ask` to the page, as the host does.
fn came(rt: &mut Runtime<Host>, ask: AskId, learned: Result<String, Unlearned>) -> bool {
    let changed = style_learned(&mut rt.state, ask, learned);
    redraw(rt);
    changed
}

#[test]
fn one_style_is_learned_at_a_time() {
    let mut state = Learning::Idle;
    assert_eq!(step(&mut state, Event::Asked { account: WORK, ask: AskId(1) }), (Effect::None, true));
    assert_eq!(state, Learning::Working { account: WORK, ask: AskId(1) });
    assert_eq!(step(&mut state, Event::Asked { account: PERSONAL, ask: AskId(2) }), (Effect::None, false));
    assert_eq!(state, Learning::Working { account: WORK, ask: AskId(1) }, "the first is waited for");
}

#[test]
fn the_answer_waited_for_becomes_the_guide_to_keep() {
    let mut state = Learning::Working { account: WORK, ask: AskId(1) };
    assert_eq!(step(&mut state, Event::Came(AskId(7), Ok(GUIDE.to_owned()))), (Effect::None, false), "another's");
    let answer = format!("```\n{GUIDE}\n```");
    let (effect, changed) = step(&mut state, Event::Came(AskId(1), Ok(answer)));
    assert_eq!(effect, Effect::Keep { account: WORK, guide: GUIDE.to_owned() });
    assert!(changed);
    assert_eq!(state, Learning::Idle);
    assert_eq!(step(&mut state, Event::Came(AskId(1), Ok(GUIDE.to_owned()))), (Effect::None, false), "once");
}

#[test]
fn an_answer_that_says_nothing_or_none_at_all_is_why_no_style_was_learned() {
    let mut state = Learning::Working { account: WORK, ask: AskId(1) };
    assert_eq!(step(&mut state, Event::Came(AskId(1), Ok("  \n".to_owned()))), (Effect::None, true));
    assert_eq!(state, Learning::Failed { account: WORK, why: Unlearned::Failed(Failure::Empty) });

    // Asking again takes its place; what went wrong with that one shows in turn.
    step(&mut state, Event::Asked { account: WORK, ask: AskId(2) });
    assert_eq!(step(&mut state, Event::Came(AskId(2), Err(Unlearned::TooFew))), (Effect::None, true));
    assert_eq!(state, Learning::Failed { account: WORK, why: Unlearned::TooFew });
    assert_eq!(step(&mut state, Event::Stop), (Effect::None, true), "put aside: no request is at work to stop");
    assert_eq!(state, Learning::Idle);
    assert_eq!(step(&mut state, Event::Stop), (Effect::None, false));
}

#[test]
fn stopping_lets_go_of_the_request_and_of_its_answer() {
    let mut state = Learning::Working { account: WORK, ask: AskId(3) };
    assert_eq!(step(&mut state, Event::Stop), (Effect::Stop(AskId(3)), true));
    assert_eq!(state, Learning::Idle);
    assert_eq!(step(&mut state, Event::Came(AskId(3), Ok(GUIDE.to_owned()))), (Effect::None, false));
    assert_eq!(state, Learning::Idle);
}

#[test]
fn the_section_says_what_learning_sends_before_anything_is_asked() {
    let rt = set_up();
    let about = text_of(&rt, "settings-ai-style-about").unwrap();
    assert!(about.contains("Ore sends Anthropic the newest 30 messages you sent"), "{about}");
    assert!(about.contains("keeps only the short guide"), "{about}");
    assert!(rt.state.styles_asked.is_empty());
}

#[test]
fn a_style_is_learned_only_once_the_assistant_is_set_up() {
    let mut rt = chosen();
    assert_eq!(state(&rt, WORK), "Finish setting up the assistant above to learn it.");
    press(&mut rt, &key(WORK, "learn"));
    assert!(rt.state.styles_asked.is_empty(), "the button waits for the set-up");
}

#[test]
fn an_account_that_sent_too_little_has_nothing_to_learn_from() {
    let mut rt = set_up();
    assert!(style::sent(&rt.state.store, PERSONAL).len() < style::FEWEST_SAMPLES, "the demo's own");
    assert_eq!(state(&rt, PERSONAL), "Too little mail sent from this account to learn from yet.");
    press(&mut rt, &key(PERSONAL, "learn"));
    assert!(rt.state.styles_asked.is_empty());
    assert_eq!(state(&rt, WORK), "Not learned yet.");
}

#[test]
fn learning_asks_for_the_accounts_style_and_says_it_is_at_work() {
    let mut rt = set_up();
    press(&mut rt, &key(WORK, "learn"));
    assert_eq!(rt.state.styles_asked, [WORK]);
    assert_eq!(rt.state.settings.ai().styles.learning, Learning::Working { account: WORK, ask: AskId(1) });
    assert_eq!(state(&rt, WORK), "Reading how you write in the mail you sent…");
    assert!(shown(&rt, &key(WORK, "stop")));
    assert!(!shown(&rt, &key(WORK, "learn")), "the one at work is waited for, or stopped");
}

#[test]
fn a_style_learned_is_kept_under_the_accounts_address_and_opens_to_read() {
    let mut rt = set_up();
    press(&mut rt, &key(WORK, "learn"));
    assert!(came(&mut rt, AskId(1), Ok(format!("Here it is:\n\n{GUIDE}"))));
    assert_eq!(kept(&rt, WORK), format!("Here it is:\n{GUIDE}"));
    assert_eq!(kept(&rt, PERSONAL), "", "each account writes its own way");
    assert_eq!(state(&rt, WORK), "The assistant writes this way from this account.");
    assert!(shown(&rt, &key(WORK, "guide")));
    assert_eq!(rt.state.settings.ai().styles.editing.as_ref().map(|editing| editing.account), Some(WORK));

    // Done puts the guide away; Edit brings it back as it is kept.
    press(&mut rt, &key(WORK, "edit"));
    assert!(!shown(&rt, &key(WORK, "guide")));
    press(&mut rt, &key(WORK, "edit"));
    let editing = rt.state.settings.ai().styles.editing.as_ref().unwrap();
    assert_eq!(editing.guide.text, kept(&rt, WORK));
}

#[test]
fn the_guide_is_the_persons_to_change_and_to_remove() {
    let mut rt = set_up();
    let work = address(&rt, WORK);
    rt.state.ai.apply(Change::Style { address: work, guide: "- Brief".to_owned() });
    redraw(&mut rt);
    press(&mut rt, &key(WORK, "edit"));
    type_into(&mut rt, &key(WORK, "guide"), ", never formal");
    rt.key(KeyEvent { key: Key::Enter, mods: Mods::default() });
    type_into(&mut rt, &key(WORK, "guide"), "- Warm");
    assert_eq!(kept(&rt, WORK), "- Brief, never formal\n- Warm", "kept as it is typed, a line each");

    press(&mut rt, &key(WORK, "remove"));
    assert_eq!(kept(&rt, WORK), "");
    assert!(!shown(&rt, &key(WORK, "guide")));
    assert_eq!(state(&rt, WORK), "Not learned yet.");
}

#[test]
fn stopping_tells_the_host_and_a_late_answer_changes_nothing() {
    let mut rt = set_up();
    press(&mut rt, &key(WORK, "learn"));
    press(&mut rt, &key(WORK, "stop"));
    assert_eq!(rt.state.stopped, [AskId(1)]);
    assert_eq!(state(&rt, WORK), "Not learned yet.");
    assert!(!came(&mut rt, AskId(1), Ok(GUIDE.to_owned())));
    assert_eq!(kept(&rt, WORK), "");
    assert!(!shown(&rt, &key(WORK, "guide")));
}

#[test]
fn what_went_wrong_shows_until_put_aside_or_tried_again() {
    let mut rt = set_up();
    press(&mut rt, &key(WORK, "learn"));
    assert!(came(&mut rt, AskId(1), Err(Unlearned::TooFew)));
    assert_eq!(state(&rt, WORK), "Too few of the messages sent from this account say enough to learn from.");
    assert_eq!(kept(&rt, WORK), "");

    press(&mut rt, &key(WORK, "learn"));
    assert_eq!(rt.state.styles_asked, [WORK, WORK], "Try Again asks again");
    assert!(came(&mut rt, AskId(2), Err(Unlearned::Failed(Failure::NoKey))));
    assert_eq!(state(&rt, WORK), Failure::NoKey.to_string());
    press(&mut rt, &key(WORK, "dismiss"));
    assert_eq!(state(&rt, WORK), "Not learned yet.");
    assert_eq!(rt.state.settings.ai().styles.learning, Learning::Idle);
}

#[test]
fn closing_settings_puts_the_guide_away_and_keeps_what_was_typed() {
    let mut rt = set_up();
    let work = address(&rt, WORK);
    rt.state.ai.apply(Change::Style { address: work, guide: "- Brief".to_owned() });
    redraw(&mut rt);
    press(&mut rt, &key(WORK, "edit"));
    type_into(&mut rt, &key(WORK, "guide"), " and warm");
    rt.state.settings.close();
    assert!(rt.state.settings.ai().styles.editing.is_none());
    assert_eq!(kept(&rt, WORK), "- Brief and warm");
}

/// Keeps `guide` as how the person writes from `account`, and opens it, as Edit does.
fn edit(rt: &mut Runtime<Host>, account: AccountId, guide: &str) {
    let address = address(rt, account);
    rt.state.ai.apply(Change::Style { address, guide: guide.to_owned() });
    redraw(rt);
    press(rt, &key(account, "edit"));
    assert!(shown(rt, &key(account, "guide")));
}

#[test]
fn a_style_learned_never_takes_the_place_of_a_guide_being_written() {
    let mut rt = set_up();
    press(&mut rt, &key(WORK, "learn"));
    edit(&mut rt, PERSONAL, "- Warm");
    type_into(&mut rt, &key(PERSONAL, "guide"), " and sh");
    assert!(came(&mut rt, AskId(1), Ok(GUIDE.to_owned())));
    assert_eq!(kept(&rt, WORK), GUIDE, "kept all the same");
    assert!(!shown(&rt, &key(WORK, "guide")), "for the person to open when they will");
    rt.key(KeyEvent { key: Key::Text("ort".to_owned()), mods: Mods::default() });
    settle(&mut rt);
    assert_eq!(kept(&rt, PERSONAL), "- Warm and short", "the keyboard stays where it was");
}

#[test]
fn learning_again_closes_the_accounts_guide_and_opens_the_one_learned() {
    let mut rt = set_up();
    edit(&mut rt, WORK, "- Formal");
    press(&mut rt, &key(WORK, "learn"));
    assert!(!shown(&rt, &key(WORK, "guide")), "nothing is written in what is about to be replaced");
    came(&mut rt, AskId(1), Ok(GUIDE.to_owned()));
    assert_eq!(rt.state.settings.ai().styles.editing(WORK).unwrap().guide.text, GUIDE);

    edit(&mut rt, PERSONAL, "- Warm");
    learn_style(&mut rt.state, WORK);
    redraw(&mut rt);
    assert!(shown(&rt, &key(PERSONAL, "guide")), "another account's stays open");
}

#[test]
fn a_guide_opens_in_sight() {
    let mut rt = set_up();
    press(&mut rt, &key(WORK, "learn"));
    came(&mut rt, AskId(1), Ok(GUIDE.to_owned()));
    let rect = |key: &str| crate::tests::element(&rt, |e| e.key.as_deref() == Some(key)).unwrap().rect;
    let ([_, top, _, height], [_, y, _, h]) = (rect("settings-page-ai"), rect(&key(WORK, "editor")));
    assert!(y >= top && y + h <= top + height, "{y} + {h} within {top} + {height}");
}

#[test]
fn an_account_removed_takes_its_style_and_the_learning_of_it_along() {
    let mut rt = set_up();
    for account in [WORK, PERSONAL] {
        let address = address(&rt, account);
        rt.state.ai.apply(Change::Style { address, guide: GUIDE.to_owned() });
    }
    learn_style(&mut rt.state, WORK);
    let account = |rt: &Runtime<Host>, id| rt.state.store.account(id).unwrap().clone();

    let personal = account(&rt, PERSONAL);
    forget_style(&mut rt.state, &personal);
    assert_eq!(kept(&rt, PERSONAL), "");
    assert_eq!(kept(&rt, WORK), GUIDE, "the other's stays");
    assert!(rt.state.stopped.is_empty(), "and goes on being learned");

    let work = account(&rt, WORK);
    forget_style(&mut rt.state, &work);
    assert!(rt.state.ai.styles().is_empty());
    assert_eq!(rt.state.stopped, [AskId(1)]);
    assert_eq!(rt.state.settings.ai().styles.learning, Learning::Idle);
}
