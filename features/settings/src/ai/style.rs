//! Writing Style: how the person writes from each account, for the assistant to write as they
//! do. A model learns it from the newest mail they sent from the account, when they ask
//! ([`SettingsHost::learn_style`]), and answers with a short guide: theirs to read, to change and
//! to remove, kept under the account's address ([`Change::Style`]). Nothing is learned unasked,
//! and the section says what learning sends, and to whom, before the person asks: should the
//! provider change meanwhile, or the account go, the learning stops ([`stop`]).

use ore_ai::{AskId, Change, Failure, Offer, Provider, style};
use ore_core::{Account, AccountId};
use ore_ui::settings::{caption, section, setting_with_detail};
use ore_ui::space;
use ore_ui::widgets::writing_area;
use rune::{El, TextEdit, Tx, col, row};
use rune_kit::{Button, ButtonVariant, ControlSize, Kit, Loader, State as Enabled};

use crate::SettingsHost;

/// How many lines of a guide show at once: about what a model writes.
const GUIDE_ROWS: usize = 8;

/// What the page holds of the styles.
#[derive(Clone, Debug, Default)]
pub(crate) struct Styles {
    learning: Learning,
    /// The guide open to read and change, if one is.
    editing: Option<Editing>,
}

/// An account's guide, open to read and change.
#[derive(Clone, Debug)]
struct Editing {
    account: AccountId,
    guide: TextEdit,
}

/// Learning how the person writes from one account.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
enum Learning {
    #[default]
    Idle,
    /// The mail it sent is being read, or the model is describing it, as request `ask`.
    Working { account: AccountId, ask: AskId },
    /// It came to nothing, for this reason.
    Failed { account: AccountId, why: Unlearned },
}

/// Why a style wasn't learned.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Unlearned {
    /// Too few of the messages sent say anything to learn from.
    TooFew,
    /// The provider gave no answer to use.
    Failed(Failure),
}

/// What happens to a style being learned.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Event {
    /// The person asked for `account`'s, which went as request `ask`.
    Asked { account: AccountId, ask: AskId },
    /// What came of request `ask`: the model's description, or why there is none.
    Came(AskId, Result<String, Unlearned>),
    /// The person stopped waiting, or put what went wrong aside; or what was asked has gone.
    Stop,
}

/// What the caller does.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Effect {
    None,
    /// Keep `guide` as how the person writes from `account`.
    Keep {
        account: AccountId,
        guide: String,
    },
    /// Stop request `ask`: nothing more of it is read or sent.
    Stop(AskId),
}

/// Moves `state` on by `event`: the effect for the caller, and whether what shows changed.
fn step(state: &mut Learning, event: Event) -> (Effect, bool) {
    match (&*state, event) {
        // One at a time: the one at work is waited for, or stopped, first.
        (Learning::Working { .. }, Event::Asked { .. }) => (Effect::None, false),
        (_, Event::Asked { account, ask }) => {
            *state = Learning::Working { account, ask };
            (Effect::None, true)
        }
        (&Learning::Working { account, ask: awaited }, Event::Came(ask, learned)) if awaited == ask => {
            let (effect, next) = match learned.map(|answer| style::guide(&answer)) {
                Ok(guide) if guide.is_empty() => {
                    (Effect::None, Learning::Failed { account, why: Unlearned::Failed(Failure::Empty) })
                }
                Ok(guide) => (Effect::Keep { account, guide }, Learning::Idle),
                Err(why) => (Effect::None, Learning::Failed { account, why }),
            };
            *state = next;
            (effect, true)
        }
        (&Learning::Working { ask, .. }, Event::Stop) => {
            *state = Learning::Idle;
            (Effect::Stop(ask), true)
        }
        (Learning::Failed { .. }, Event::Stop) => {
            *state = Learning::Idle;
            (Effect::None, true)
        }
        (_, Event::Came(..) | Event::Stop) => (Effect::None, false),
    }
}

impl Learning {
    /// The account whose style it is, at work or failed.
    fn account(&self) -> Option<AccountId> {
        match *self {
            Self::Idle => None,
            Self::Working { account, .. } | Self::Failed { account, .. } => Some(account),
        }
    }
}

impl Styles {
    /// Closes the guide open, as Settings closes: what was typed is kept already.
    pub(crate) fn close(&mut self) {
        self.editing = None;
    }

    fn is_working(&self) -> bool {
        matches!(self.learning, Learning::Working { .. })
    }

    /// The guide of `account` open, if it is the one.
    fn editing(&self, account: AccountId) -> Option<&Editing> {
        self.editing.as_ref().filter(|editing| editing.account == account)
    }
}

/// What came of request `ask`, a style being learned: the model's description, kept as the
/// account's guide and opened for the person to read unless they have another open, which they may
/// be writing in; or why there is none. True when the page changed: an answer no longer waited for
/// changes nothing.
pub fn style_learned<H: SettingsHost>(host: &mut H, ask: AskId, learned: Result<String, Unlearned>) -> bool {
    let (effect, changed) = step(&mut host.settings_mut().ai_mut().styles.learning, Event::Came(ask, learned));
    if let Effect::Keep { account, guide } = effect {
        keep(host, account, &guide);
        if host.settings().ai().styles.editing.is_none() {
            open(host, account);
        }
    }
    changed
}

/// Learns how the person writes from `account`, unless a style is being learned already. The guide
/// it has closes, if it is open: what is learned takes its place, and never under the person's hands.
pub fn learn_style<H: SettingsHost>(host: &mut H, account: AccountId) {
    if host.settings().ai().styles.is_working() {
        return;
    }
    let ask = host.learn_style(account);
    let styles = &mut host.settings_mut().ai_mut().styles;
    step(&mut styles.learning, Event::Asked { account, ask });
    if styles.editing(account).is_some() {
        styles.close();
    }
}

/// Forgets how the person writes from `account`, just removed, and stops learning it.
pub fn forget_style<H: SettingsHost>(host: &mut H, account: &Account) {
    let styles = &host.settings().ai().styles;
    if styles.learning.account() == Some(account.id) {
        stop(host);
    }
    host.change_ai(Change::Style { address: account.email.clone(), guide: String::new() });
}

/// Stops learning a style, or puts aside why it wasn't learned.
pub(super) fn stop<H: SettingsHost>(host: &mut H) {
    if let (Effect::Stop(ask), _) = step(&mut host.settings_mut().ai_mut().styles.learning, Event::Stop) {
        host.stop_learning(ask);
    }
}

/// Keeps `guide` as how the person writes from `account`; an empty one keeps none.
fn keep<H: SettingsHost>(host: &mut H, account: AccountId, guide: &str) {
    let Some(address) = host.store().account(account).map(|account| account.email.clone()) else { return };
    host.change_ai(Change::Style { address, guide: guide.to_owned() });
}

/// Opens `account`'s guide to read and change, as it is kept.
fn open<H: SettingsHost>(host: &mut H, account: AccountId) {
    let Some(owner) = host.store().account(account) else { return };
    let mut guide = TextEdit::default();
    guide.replace_text(host.ai_setup().style(&owner.email).to_owned());
    host.settings_mut().ai_mut().styles.editing = Some(Editing { account, guide });
}

/// Keeps the guide open as it reads now, each time it is typed in.
fn typed<H: SettingsHost>(host: &mut H) {
    let Some(editing) = &host.settings().ai().styles.editing else { return };
    let (account, guide) = (editing.account, editing.guide.text.clone());
    keep(host, account, &guide);
}

/// Forgets how the person writes from `account`, its guide closed.
fn remove<H: SettingsHost>(host: &mut H, account: AccountId) {
    keep(host, account, "");
    host.settings_mut().ai_mut().styles.close();
}

/// The styles' section: what learning one sends, and where, then each account with its guide.
pub(crate) fn view<H: SettingsHost>(host: &H, provider: Provider, k: &Kit) -> El {
    let mut rows = vec![about(provider, k)];
    rows.extend(host.store().accounts().iter().map(|account| account_rows(host, account, k)));
    section(k, "Writing Style", rows)
}

fn about(provider: Provider, k: &Kit) -> El {
    let words = format!(
        "Have the assistant write the way you do. To learn how, Ore sends {} the newest {} messages you sent from \
         an account, once, and keeps only the short guide it answers with: on this computer, yours to read and \
         change.",
        provider.who(),
        style::MOST_SAMPLES
    );
    setting_with_detail(k, "Sound like you", caption(k, words, false).key("settings-ai-style-about"), None)
}

/// `account`'s row: where its style stands, beside what the person can do about it; under it, its
/// guide while that is open.
fn account_rows<H: SettingsHost>(host: &H, account: &Account, k: &Kit) -> El {
    let id = account.id;
    let key = |part: &str| format!("settings-ai-style-{}-{part}", id.0);
    let styles = &host.settings().ai().styles;
    let learned = !host.ai_setup().style(&account.email).is_empty();
    let editing = styles.editing(id);
    let button = |label: &str| Button::new(label.to_owned()).control_size(ControlSize::Small);
    let learn = |label: &str, can: bool| {
        let learn = button(label).on_press(move |host: &mut H| learn_style(host, id));
        if can { learn } else { learn.state(Enabled::Disabled) }.build(k).key(key("learn"))
    };
    let can_learn = !styles.is_working()
        && host.ai_setup().offer() == Offer::Ready
        && style::sent(host.store(), id).len() >= style::FEWEST_SAMPLES;
    let (words, warns, controls): (String, bool, Vec<El>) = match &styles.learning {
        Learning::Working { account, .. } if *account == id => {
            let loader = Loader::new().size(space::MD).color(k.c.icon_faint).build(k);
            let stop = button("Stop").variant(ButtonVariant::GhostMuted).on_press(stop::<H>).build(k).key(key("stop"));
            ("Reading how you write in the mail you sent…".to_owned(), false, vec![loader, stop])
        }
        Learning::Failed { account, why } if *account == id => {
            let dismiss =
                button("OK").variant(ButtonVariant::GhostMuted).on_press(stop::<H>).build(k).key(key("dismiss"));
            (why.to_string(), true, vec![learn("Try Again", can_learn), dismiss])
        }
        _ if learned || editing.is_some() => {
            let edit = match editing {
                Some(_) => button("Done").on_press(|host: &mut H| host.settings_mut().ai_mut().styles.close()),
                None => button("Edit").on_press(move |host: &mut H| open(host, id)),
            };
            let words = if learned { "The assistant writes this way from this account." } else { "Not learned yet." };
            (words.to_owned(), false, vec![learn("Learn Again", can_learn), edit.build(k).key(key("edit"))])
        }
        _ => {
            let words = match host.ai_setup().offer() {
                Offer::Ready if can_learn || styles.is_working() => "Not learned yet.",
                Offer::Ready => "Too little mail sent from this account to learn from yet.",
                Offer::Off | Offer::Unready => "Finish setting up the assistant above to learn it.",
            };
            (words.to_owned(), false, vec![learn("Learn from Sent Mail", can_learn)])
        }
    };
    let controls = row().gap(space::SM).center_y().children(controls);
    let state = setting_with_detail(k, account.title(), caption(k, words, warns).key(key("state")), controls);
    col().w_full().child(state).children(editing.map(|editing| editor::<H>(editing, k)))
}

/// The guide open: its lines to change, and the way to keep none. It scrolls into view as it opens,
/// as it may under the last row of the panel that shows.
fn editor<H: SettingsHost>(editing: &Editing, k: &Kit) -> El {
    let id = editing.account;
    let area = writing_area(&editing.guide)
        .width(None)
        .rows(GUIDE_ROWS)
        .label("Writing style")
        .placeholder("- How you greet and sign off\n- How formal you are, how long you write")
        .on_edit_opt(|host: &mut H| {
            host.settings_mut().ai_mut().styles.editing.as_mut().map(|editing| &mut editing.guide)
        })
        .on_change(|host: &mut H, _: &mut Tx| typed(host))
        .build(k)
        .key(format!("settings-ai-style-{}-guide", id.0));
    let detail = "Yours to change: the assistant follows it whenever it writes from this account.";
    let remove = Button::new("Remove")
        .variant(ButtonVariant::Danger)
        .control_size(ControlSize::Small)
        .on_press(move |host: &mut H| remove(host, id))
        .build(k)
        .key(format!("settings-ai-style-{}-remove", id.0));
    let foot =
        row().w_full().gap(space::MD).center_y().child(caption(k, detail, false).grow(1.0).min_w(0.0)).child(remove);
    let key = format!("settings-ai-style-{}-editor", id.0);
    col()
        .w_full()
        .gap(space::SM)
        .px(space::MD)
        .pb(space::MD)
        .child(area)
        .child(foot)
        .key(key.clone())
        .on_mount(move |_: &mut H, tx: &mut Tx| tx.scroll_into_view(key.as_str()))
}

impl std::fmt::Display for Unlearned {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::TooFew => f.write_str("Too few of the messages sent from this account say enough to learn from."),
            Self::Failed(why) => why.fmt(f),
        }
    }
}

#[cfg(test)]
mod tests;
