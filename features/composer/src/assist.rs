//! The writing assistant, in a bar above a composer's actions: it writes the message as the person
//! tells it, a reply answering what it quotes when they tell it nothing, or writes what they wrote
//! over: improved, proofread, shorter, more formal, friendlier, as they themselves write once
//! Ore learned how, or in another language.
//!
//! It works on what is selected in the message, or else on the person's own text, above their
//! signature and what the message quotes. The message takes no typing while it works, and its
//! answer goes in as one step ⌘Z takes back. An answer to a message that changed meanwhile (moved
//! to another account, its signature swapped) is not put in, and says so.

use std::ops::Range;

use ore_ai::{AskId, Context, Failure, Language, Offer, Rewrite, Task, style, tidy};
use ore_ui::{icons, space, widgets};
use rune::{El, TextEdit, Tx, col, icon, row, text};
use rune_kit::{Button, ButtonVariant, ControlSize, Kit, Menu, MenuEntry, MenuItem, State, TextInput};

use crate::dock::{Composer, ComposerId};
use crate::writing::{Field, Writing};
use crate::{ComposerHost, files, keys};

/// The assistant of one composer.
#[derive(Debug, Default)]
pub(crate) struct Assist {
    /// What the person tells it to write.
    pub(crate) instructions: TextEdit,
    pub(crate) phase: Phase,
    rewrites: Rewrites,
}

/// How far the menu of rewrites is open.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Rewrites {
    #[default]
    Closed,
    Open,
    /// Open, the languages to translate into beside it.
    Languages,
}

/// Where the assistant stands.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) enum Phase {
    /// Its bar is closed.
    #[default]
    Closed,
    /// Its bar is open, for the person to ask.
    Open,
    /// It is working on what was asked.
    Working(Job),
    /// What was asked came to nothing, for this reason.
    Failed(Problem),
}

/// What the assistant is working on.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Job {
    /// The request it went as.
    pub(crate) ask: AskId,
    pub(crate) kind: Kind,
    /// Where its answer goes in the message.
    pub(crate) target: Range<usize>,
    /// The message as it was asked about: the answer goes in only while it still is.
    pub(crate) before: String,
}

/// What the person asked of the assistant.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Kind {
    Write,
    Rewrite(Rewrite),
}

/// Why what was asked came to nothing.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Problem {
    /// The provider gave no answer to use.
    Failed(Failure),
    /// The message changed while the assistant worked, so its answer wasn't put in.
    Changed,
}

/// What happens to the assistant.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Event {
    /// The person opened its bar, or closed it, stopping any work.
    Toggle,
    /// What was asked went to the provider.
    Sent(Job),
    /// The provider's answer to `ask` came, the message reading `body` now.
    Came { ask: AskId, answer: Result<String, Failure>, body: String },
    /// What was asked can't go to the provider, for this reason.
    Unasked(Failure),
    /// The person stopped waiting.
    Stop,
    /// The person put what went wrong aside.
    Dismiss,
}

/// What the caller does.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Effect {
    None,
    /// Put `text` in the message over `target`, as one step to take back.
    Put {
        target: Range<usize>,
        text: String,
    },
}

/// Moves `phase` on by `event`: the effect for the caller, and whether what shows changed.
pub(crate) fn step(phase: &mut Phase, event: Event) -> (Effect, bool) {
    match (&*phase, event) {
        (Phase::Closed, Event::Toggle) => {
            *phase = Phase::Open;
            (Effect::None, true)
        }
        (_, Event::Toggle) => {
            *phase = Phase::Closed;
            (Effect::None, true)
        }
        (Phase::Closed, Event::Sent(_) | Event::Unasked(_)) => (Effect::None, false),
        (_, Event::Sent(job)) => {
            *phase = Phase::Working(job);
            (Effect::None, true)
        }
        (Phase::Open | Phase::Failed(_), Event::Unasked(why)) => {
            *phase = Phase::Failed(Problem::Failed(why));
            (Effect::None, true)
        }
        (Phase::Working(job), Event::Came { ask, answer, body }) if job.ask == ask => {
            let (effect, next) = match answer.map(|answer| tidy(&answer)) {
                Ok(text) if text.is_empty() => (Effect::None, Phase::Failed(Problem::Failed(Failure::Empty))),
                Ok(text) if body == job.before => (Effect::Put { target: job.target.clone(), text }, Phase::Open),
                Ok(_) => (Effect::None, Phase::Failed(Problem::Changed)),
                Err(why) => (Effect::None, Phase::Failed(Problem::Failed(why))),
            };
            *phase = next;
            (effect, true)
        }
        (Phase::Working(_), Event::Stop) | (Phase::Failed(_), Event::Dismiss) => {
            *phase = Phase::Open;
            (Effect::None, true)
        }
        (_, Event::Came { .. } | Event::Unasked(_) | Event::Stop | Event::Dismiss) => (Effect::None, false),
    }
}

impl Assist {
    pub(crate) fn is_working(&self) -> bool {
        matches!(self.phase, Phase::Working(_))
    }

    /// Whether it holds anything of the person's own: what they told it to write, or are about to.
    pub(crate) fn holds_theirs(&self) -> bool {
        self.is_working() || !self.instructions.text.trim().is_empty()
    }

    /// Whether the person is telling it what to write: what they type is its own, and so is the key that
    /// sends.
    pub(crate) fn is_told(&self) -> bool {
        self.phase == Phase::Open && self.instructions.focused
    }

    /// Whether what it works on is to be written as the person told it to.
    fn writes(&self) -> bool {
        matches!(&self.phase, Phase::Working(job) if job.kind == Kind::Write)
    }

    /// Whether it waits for the answer to `ask`.
    fn waits_for(&self, ask: AskId) -> bool {
        matches!(&self.phase, Phase::Working(job) if job.ask == ask)
    }
}

/// The provider's answer to `ask`, something a composer's assistant asked, at `now`. True when a
/// composer changed: an answer none waits for, its composer closed or the person having stopped,
/// changes nothing.
pub fn assisted<H: ComposerHost>(host: &mut H, ask: AskId, answer: Result<String, Failure>, now: f64) -> bool {
    let waits = |composer: &&Composer| composer.writing().is_some_and(|writing| writing.assist.waits_for(ask));
    let Some(id) = host.dock().composers().iter().find(waits).map(|composer| composer.id) else { return false };
    let Some(writing) = host.dock_mut().writing_mut(id) else { return false };
    let body = writing.edit(Field::Body).text.clone();
    let told = writing.assist.writes();
    let (effect, changed) = step(&mut writing.assist.phase, Event::Came { ask, answer, body });
    if let Effect::Put { target, text } = effect {
        writing.write_over(target, &text, now);
        // Done as they said. Until then their words stay, to be told again should nothing come of them.
        if told {
            writing.assist.instructions.replace_text(String::new());
        }
    }
    // Pictures that came while it wrote waited for it.
    files::take_in(host, id, now);
    changed
}

/// Opens composer `id`'s assistant, the keyboard in what to tell it, or closes it, the keyboard
/// back where it was; an assistant not yet set up sends the person to Settings instead, and one
/// the person chose no provider for does nothing.
pub(crate) fn toggle<H: ComposerHost>(host: &mut H, id: ComposerId) {
    match host.assistant().offer() {
        Offer::Off => return,
        Offer::Unready => return host.set_up_assistant(),
        Offer::Ready => {}
    }
    let Some(writing) = host.dock_mut().writing_mut(id) else { return };
    step(&mut writing.assist.phase, Event::Toggle);
    writing.assist.rewrites = Rewrites::Closed;
    if writing.assist.phase == Phase::Closed {
        writing.refocus();
    } else {
        writing.blur();
        writing.assist.instructions.focused = true;
    }
}

/// Has the assistant of composer `id` write what the person told it, as Write does.
pub(crate) fn write<H: ComposerHost>(host: &mut H, id: ComposerId) {
    ask(host, id, Kind::Write);
}

/// Asks the assistant of composer `id` for `kind`: on what is selected in the message, or on the
/// person's own text. What is more than a model reads at once isn't asked for: written over, the
/// part it never read would be lost.
fn ask<H: ComposerHost>(host: &mut H, id: ComposerId, kind: Kind) {
    let Some(writing) = host.dock().writing(id) else { return };
    if writing.assist.is_working() || (kind == Kind::Write && !can_write(writing)) {
        return;
    }
    let Some(target) = target(writing, kind) else { return };
    let picked = writing.marked_up(target.clone());
    let context = context(host, writing, &picked);
    let task = match kind {
        Kind::Write => Task::Write { instructions: writing.assist.instructions.text.trim().to_owned(), context },
        Kind::Rewrite(how) => Task::Rewrite { text: picked, how, context },
    };
    let before = writing.edit(Field::Body).text.clone();
    let event = if task.reads_all_it_replaces() {
        Event::Sent(Job { ask: host.assist(task), kind, target, before })
    } else {
        Event::Unasked(Failure::TooLong(String::new()))
    };
    if let Some(assist) = assist_mut(host, id) {
        assist.rewrites = Rewrites::Closed;
        step(&mut assist.phase, event);
    }
}

/// Where in `writing`'s message the answer to `kind` goes: what is selected; else, to write, the
/// person's own text (or the caret where Ore can't tell it), and to rewrite, their own text once
/// there is some. A rewrite's place leaves out the space around what it rewrites.
pub(crate) fn target(writing: &Writing, kind: Kind) -> Option<Range<usize>> {
    let body = writing.edit(Field::Body);
    let (start, end) = body.range();
    let picked = if start < end { Some(start..end) } else { writing.draft.own_range() };
    match kind {
        Kind::Write => Some(picked.unwrap_or(start..start)),
        Kind::Rewrite(_) => picked.and_then(|range| trimmed(&body.text, range)),
    }
}

/// `range` of `text` without the space around what it holds; none when it holds only space.
fn trimmed(text: &str, range: Range<usize>) -> Option<Range<usize>> {
    let held = &text[range.clone()];
    let start = range.start + (held.len() - held.trim_start().len());
    let end = range.end - (held.len() - held.trim_end().len());
    (start < end).then_some(start..end)
}

/// What the model knows of the message `writing` writes, `notes` the text it works from.
fn context<H: ComposerHost>(host: &H, writing: &Writing, notes: &str) -> Context {
    let draft = &writing.draft;
    let writer =
        host.store().account(draft.account).map(|account| account.sender(&draft.from).name).unwrap_or_default();
    Context {
        writer,
        to: draft.to.clone(),
        subject: draft.subject.clone(),
        draft: notes.to_owned(),
        quoted: draft.quoted().into_owned(),
        signs: draft.signs(),
        style: style_of(host, writing).to_owned(),
    }
}

/// How the person writes from the account `writing`'s message goes from, as their style guide
/// says; empty while they keep none for it.
fn style_of<'a, H: ComposerHost>(host: &'a H, writing: &'a Writing) -> &'a str {
    host.assistant().style(style::kept_under(host.store(), &writing.draft.from))
}

/// The button among the composer's actions that opens its assistant; none while the person chose
/// no provider.
pub(crate) fn button<H: ComposerHost>(host: &H, id: ComposerId, writing: &Writing, k: &Kit) -> Option<El> {
    let help = match host.assistant().offer() {
        Offer::Off => return None,
        Offer::Unready => "Finish setting up AI in Settings to write with it",
        Offer::Ready => "Write with AI",
    };
    let open = writing.assist.phase != Phase::Closed;
    let mut button = widgets::quiet_button(&icons::SPARKLES, help)
        .label("Write with AI")
        .pressed(open)
        .on_press(move |host: &mut H| toggle(host, id));
    if let Some(hint) = host.keyboard().hint(&keys::ASSIST) {
        button = button.shortcut(hint);
    }
    Some(button.build(k).key(id.key("assist")))
}

/// The assistant's bar, above the composer's actions, while it is open.
pub(crate) fn bar<H: ComposerHost>(
    host: &H,
    id: ComposerId,
    writing: &Writing,
    k: &Kit,
    layer: &mut Vec<El>,
) -> Option<El> {
    let assist = &writing.assist;
    let content = match &assist.phase {
        Phase::Closed => return None,
        Phase::Open => asking(host, id, writing, k, layer),
        Phase::Working(job) => working::<H>(id, job.kind, k),
        Phase::Failed(problem) => failed::<H>(id, problem, k),
    };
    let bar = col()
        .key(id.key("assist-bar"))
        .w_full()
        .px(space::MD)
        .py(space::SM)
        .gap(space::SM)
        .fill(k.c.bg_base)
        .child(content);
    Some(col().w_full().child(rune::el().w_full().h(1.0).fill(k.c.border_muted)).child(bar))
}

/// What to write, and what to write over.
fn asking<H: ComposerHost>(host: &H, id: ComposerId, writing: &Writing, k: &Kit, layer: &mut Vec<El>) -> El {
    let placeholder =
        if answers(writing) { "Say what to reply, or leave empty to answer" } else { "Say what to write" };
    let field = TextInput::new(&writing.assist.instructions)
        .width(None)
        .label("What to write")
        .placeholder(placeholder)
        .leading_icon(&icons::SPARKLES)
        .on_edit_opt(move |host: &mut H| Some(&mut host.dock_mut().writing_mut(id)?.assist.instructions))
        .on_submit(move |host: &mut H, _: &mut Tx| write(host, id))
        .build(k)
        .key(id.key("assist-instructions"))
        .grow(1.0)
        .min_w(0.0);
    let mut button = Button::new("Write").variant(ButtonVariant::Submit).control_size(ControlSize::Small);
    if can_write(writing) {
        button = button.on_press(move |host: &mut H| write(host, id));
    } else {
        button = button.state(State::Disabled);
    }
    let rewrite = rewrites(host, id, writing, k, layer);
    row()
        .w_full()
        .gap(space::SM)
        .center_y()
        .child(field)
        .child(button.build(k).key(id.key("assist-write")))
        .child(rewrite)
}

/// The button that opens the menu of ways to write what the person wrote over: off while there is
/// nothing to.
fn rewrites<H: ComposerHost>(host: &H, id: ComposerId, writing: &Writing, k: &Kit, layer: &mut Vec<El>) -> El {
    let open = writing.assist.rewrites;
    let mut trigger = Button::new("Rewrite")
        .variant(ButtonVariant::GhostMuted)
        .control_size(ControlSize::Small)
        .trailing(icon(k.glyph.chevron_down, 12.0).color(k.c.icon_muted))
        .help("Write the selection, or your text, over");
    if target(writing, Kind::Rewrite(Rewrite::Improve)).is_some() {
        trigger = trigger.on_press(move |host: &mut H| {
            if let Some(assist) = assist_mut(host, id) {
                assist.rewrites = if open == Rewrites::Closed { Rewrites::Open } else { Rewrites::Closed };
            }
        });
    } else {
        trigger = trigger.state(State::Disabled);
    }
    let menu = Menu::new(id.key("assist-rewrites"))
        .label("Rewrite")
        .trigger(trigger.build(k).key(id.key("assist-rewrite")))
        .open(open != Rewrites::Closed)
        .on_close(move |host: &mut H| {
            if let Some(assist) = assist_mut(host, id) {
                assist.rewrites = Rewrites::Closed;
            }
        });
    // What it offers takes reading all the message quotes, so it is worked out only to be shown.
    let menu = if open == Rewrites::Closed { menu } else { ways(host, id, writing, menu) };
    menu.build(k, layer)
}

/// `menu` with the ways to write what the person wrote over: those Ore always offers, the
/// person's own once it keeps a guide to it for the account, and under them the languages to put
/// it into, the one the message most likely wants ahead of the rest.
fn ways<H: ComposerHost>(host: &H, id: ComposerId, writing: &Writing, menu: Menu) -> Menu {
    let rewrite = |how: Rewrite, key: String| {
        MenuItem::new(how.title()).key(id.key(&key)).on_select(move |host: &mut H| ask(host, id, Kind::Rewrite(how)))
    };
    let own = (!style_of(host, writing).is_empty()).then_some(Rewrite::MyStyle);
    let items = Rewrite::ALL.into_iter().chain(own);
    let items = items.map(|how| rewrite(how, format!("assist-rewrite-{how:?}").to_lowercase()));
    let mut menu = items.fold(menu, Menu::item).separator();
    if let Some(likely) = likely_language(writing) {
        menu = menu.item(rewrite(Rewrite::Translate(likely), format!("assist-rewrite-translate-{}", likely.code())));
    }
    let languages = Language::ALL.map(|language| {
        let how = Rewrite::Translate(language);
        MenuEntry::item(
            MenuItem::new(language.title())
                .key(id.key(&format!("assist-translate-{}", language.code())))
                .on_select(move |host: &mut H| ask(host, id, Kind::Rewrite(how))),
        )
    });
    let set_languages = move |host: &mut H, shown: bool| {
        if let Some(assist) = assist_mut(host, id) {
            assist.rewrites = match (assist.rewrites, shown) {
                (Rewrites::Closed, _) => Rewrites::Closed,
                (_, true) => Rewrites::Languages,
                (_, false) => Rewrites::Open,
            };
        }
    };
    let translate = MenuItem::new("Translate To")
        .key(id.key("assist-translate"))
        .submenu(languages.into(), writing.assist.rewrites == Rewrites::Languages)
        .on_submenu(set_languages)
        // A press opens it too, not only resting the pointer on it or the keys.
        .on_select(move |host: &mut H| set_languages(host, true));
    menu.item(translate)
}

/// The language `writing`'s message most likely wants to be in: that of the mail it answers,
/// while what the person wrote isn't plainly in it already.
fn likely_language(writing: &Writing) -> Option<Language> {
    let theirs = Language::of(&writing.draft.quoted())?;
    let own = target(writing, Kind::Rewrite(Rewrite::Improve)).map(|own| &writing.edit(Field::Body).text[own])?;
    (Language::of(own) != Some(theirs)).then_some(theirs)
}

fn working<H: ComposerHost>(id: ComposerId, kind: Kind, k: &Kit) -> El {
    let words = match kind {
        Kind::Write => "Writing…",
        Kind::Rewrite(Rewrite::Translate(_)) => "Translating…",
        Kind::Rewrite(_) => "Rewriting…",
    };
    let stop = Button::new("Stop")
        .variant(ButtonVariant::GhostMuted)
        .control_size(ControlSize::Small)
        .on_press(move |host: &mut H| {
            if let Some(assist) = assist_mut(host, id) {
                step(&mut assist.phase, Event::Stop);
            }
        })
        .build(k)
        .key(id.key("assist-stop"));
    row()
        .key(id.key("assist-working"))
        .w_full()
        .gap(space::SM)
        .center_y()
        .child(widgets::working(k, words).grow(1.0))
        .child(stop)
}

fn failed<H: ComposerHost>(id: ComposerId, problem: &Problem, k: &Kit) -> El {
    let words = match problem {
        Problem::Failed(why @ (Failure::CutShort(_) | Failure::TooLong(_))) => {
            format!("{why} Your message is as it was: select part of it to work on less at a time.")
        }
        Problem::Failed(why) => why.to_string(),
        Problem::Changed => "The message changed while the assistant was writing, so it left it as it was.".to_owned(),
    };
    let mut actions = row().gap(space::SM).center_y();
    if matches!(problem, Problem::Failed(why) if why.needs_setup()) {
        actions = actions.child(
            Button::new("Open Settings")
                .control_size(ControlSize::Small)
                .on_press(|host: &mut H| host.set_up_assistant())
                .build(k)
                .key(id.key("assist-settings")),
        );
    }
    actions = actions.child(
        Button::new("OK")
            .variant(ButtonVariant::GhostMuted)
            .control_size(ControlSize::Small)
            .on_press(move |host: &mut H| {
                if let Some(assist) = assist_mut(host, id) {
                    step(&mut assist.phase, Event::Dismiss);
                }
            })
            .build(k)
            .key(id.key("assist-dismiss")),
    );
    row()
        .w_full()
        .gap(space::SM)
        .center_y()
        .child(text(words).key(id.key("assist-failed")).font(k.ty.ui).color(k.c.warning.fg).wrap().grow(1.0).min_w(0.0))
        .child(actions)
}

/// Whether there is anything to write from: what the person said to write, what they reply to, or what
/// they wrote so far.
fn can_write(writing: &Writing) -> bool {
    !writing.assist.instructions.text.trim().is_empty() || answers(writing) || has_own_text(writing)
}

/// Whether the message answers or forwards another, for the model to work from.
fn answers(writing: &Writing) -> bool {
    writing.draft.enclosure.is_some() || !writing.draft.quoted().is_empty()
}

/// Whether the person has written anything of their own to write from.
fn has_own_text(writing: &Writing) -> bool {
    writing.draft.own_range().is_some_and(|own| !writing.draft.text[own].trim().is_empty())
}

fn assist_mut<H: ComposerHost>(host: &mut H, id: ComposerId) -> Option<&mut Assist> {
    host.dock_mut().writing_mut(id).map(|writing| &mut writing.assist)
}

#[cfg(test)]
mod tests;
