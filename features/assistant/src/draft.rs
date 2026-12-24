//! An email the model wrote, as a card in its answer: what it says, and the ways to use it. The
//! one that fits best is its button: into the message being written while one is, else a reply
//! to the message the chat is about, else a new message. The others are in a menu beside it.
//! Whichever the person picks, the text goes to a composer, where they read it over and send it.

use ore_ai::{Part, Source};
use ore_ui::{icons, space, widgets};
use rune::{El, Tx, col, icon, row, text};
use rune_kit::{Button, ButtonVariant, ControlSize, IconButton, IconButtonVariant, Kit, Menu, MenuItem};

use crate::chat::Chat;
use crate::{Aside, AssistantHost, Drafted};

/// Where a draft is in the chat that shows: the exchange whose answer holds it, and its place
/// among that answer's parts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct DraftAt {
    pub(crate) exchange: usize,
    pub(crate) part: usize,
}

impl DraftAt {
    fn key(self, part: &str) -> String {
        format!("assistant-draft-{}-{}{part}", self.exchange, self.part)
    }
}

impl Drafted {
    /// What its button says.
    fn title(self) -> &'static str {
        match self {
            Self::Insert => "Insert",
            Self::Reply(_) => "Reply",
            Self::ReplyAll(_) => "Reply All",
            Self::New => "New Message",
        }
    }

    /// What it does, for its tooltip.
    fn help(self) -> &'static str {
        match self {
            Self::Insert => "Put this in the message you are writing",
            Self::Reply(_) => "Reply with this",
            Self::ReplyAll(_) => "Reply to everyone with this",
            Self::New => "Start a new message with this",
        }
    }

    fn key(self) -> &'static str {
        match self {
            Self::Insert => "-insert",
            Self::Reply(_) => "-reply",
            Self::ReplyAll(_) => "-reply-all",
            Self::New => "-new",
        }
    }
}

/// The ways a draft of `chat` can be used now, the one that fits best first.
pub(crate) fn ways<H: AssistantHost>(host: &H, chat: &Chat) -> Vec<Drafted> {
    let mut ways = Vec::new();
    if host.can_insert() {
        ways.push(Drafted::Insert);
    }
    let store = host.store();
    if let Some(&Source::Conversation(open)) = chat.about()
        && store.message(open).is_some()
        && !store.is_draft(open)
    {
        ways.extend([Drafted::Reply(open), Drafted::ReplyAll(open)]);
    }
    ways.push(Drafted::New);
    ways
}

/// Uses the draft at `at` in the chat that shows as `how` says, at `now` on the window's clock.
fn use_draft<H: AssistantHost>(host: &mut H, at: DraftAt, how: Drafted, now: f64) {
    let panel = host.panel_mut();
    panel.aside = Aside::Nothing;
    let draft = panel
        .shown_chat()
        .and_then(|chat| chat.exchanges().get(at.exchange))
        .and_then(|exchange| exchange.answer.reply().parts().get(at.part));
    if let Some(Part::Draft(body)) = draft {
        let body = body.clone();
        host.write(how, body, now);
    }
}

/// The draft at `at` saying `body`. One still being written (`at` none) offers nothing yet.
pub(crate) fn card<H: AssistantHost>(
    host: &H,
    chat: &Chat,
    at: Option<DraftAt>,
    body: &str,
    k: &Kit,
    layer: &mut Vec<El>,
) -> El {
    let title = row()
        .gap(space::XS)
        .center_y()
        .child(icon(&icons::EDIT, 12.0).color(k.c.icon_muted))
        .child(text("Draft").font(k.ty.small_medium).color(k.c.text_muted));
    let said = widgets::selectable(k, text(body.to_owned()).font(k.ty.ui).color(k.c.text_base).wrap());
    let card = col()
        .w_full()
        .gap(space::SM)
        .padding(space::MD)
        .radius(k.radius.lg)
        .fill(k.c.bg_base)
        .border(1.0, k.c.border_muted)
        .role("group")
        .label("Draft")
        .child(title)
        .child(said);
    match at {
        Some(at) => card.key(at.key("")).child(actions(host, chat, at, body, k, layer)),
        None => card.key("assistant-draft-coming"),
    }
}

/// The ways to use the draft at `at`: the best as a button, the rest in a menu, then Copy.
fn actions<H: AssistantHost>(host: &H, chat: &Chat, at: DraftAt, body: &str, k: &Kit, layer: &mut Vec<El>) -> El {
    let ways = ways(host, chat);
    let mut actions = row().w_full().gap(space::SM).center_y();
    if let Some((&best, rest)) = ways.split_first() {
        actions = actions.child(
            Button::new(best.title())
                .variant(ButtonVariant::Submit)
                .control_size(ControlSize::Small)
                .help(best.help())
                .on_press(move |host: &mut H, tx: &mut Tx| use_draft(host, at, best, tx.clock()))
                .build(k)
                .key(at.key("-use")),
        );
        if !rest.is_empty() {
            actions = actions.child(more::<H>(host.panel().aside == Aside::Ways(at), at, rest, k, layer));
        }
    }
    let copied = body.to_owned();
    actions.child(rune::spacer()).child(
        IconButton::new(&icons::DUPLICATE)
            .variant(IconButtonVariant::GhostMuted)
            .control_size(ControlSize::Small)
            .label("Copy Draft")
            .help("Copy the draft")
            .on_press(move |_: &mut H, tx: &mut Tx| tx.copy(copied.clone()))
            .build(k)
            .key(at.key("-copy")),
    )
}

/// The menu of the other ways to use the draft at `at`.
fn more<H: AssistantHost>(open: bool, at: DraftAt, ways: &[Drafted], k: &Kit, layer: &mut Vec<El>) -> El {
    let trigger = IconButton::new(&icons::ELLIPSIS)
        .variant(IconButtonVariant::GhostMuted)
        .control_size(ControlSize::Small)
        .label("More Ways to Use the Draft")
        .help("More ways to use this draft")
        .expanded(open)
        .on_press(move |host: &mut H| host.panel_mut().aside = if open { Aside::Nothing } else { Aside::Ways(at) })
        .build(k)
        .key(at.key("-more"));
    let menu = Menu::new(at.key("-ways"))
        .label("Use the draft")
        .trigger(trigger)
        .open(open)
        .on_close(|host: &mut H| host.panel_mut().aside = Aside::Nothing);
    ways.iter()
        .map(|&how| {
            MenuItem::new(how.title())
                .key(at.key(how.key()))
                .on_select_tx(move |host: &mut H, tx: &mut Tx| use_draft(host, at, how, tx.clock()))
        })
        .fold(menu, Menu::item)
        .build(k, layer)
}
