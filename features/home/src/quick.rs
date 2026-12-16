//! What there is to begin from home, a glyph and its name each: the assistant's chat, a message, a
//! note, an event, the autopilot. With a conversation added to the question, what can be done
//! about that one instead.

use ore_ai::{Offer, Source};
use ore_core::MessageId;
use ore_core::later::Snooze;
use ore_ui::{Scheme, display, format, icons, space};
use rune::{El, Icon, Tx, col, el, icon, row, text};
use rune_kit::{Kit, Menu, MenuItem};

use crate::{HomeHost, Open};

/// Something to begin.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Quick {
    /// The assistant's chat.
    Chat,
    /// A new message.
    Compose,
    Note,
    /// An event in the calendar.
    Schedule,
    /// The autopilot, on the inbox or on the conversation added.
    Autopilot,
    /// What the conversation added says.
    Summarize,
    /// An answer to it, written by the assistant for the person to read over.
    Reply,
    /// Having it come back to the inbox later.
    FollowUp,
}

impl Quick {
    /// What there is with nothing added, and with one conversation added.
    const ANYTHING: [Self; 5] = [Self::Chat, Self::Compose, Self::Note, Self::Schedule, Self::Autopilot];
    const CONVERSATION: [Self; 4] = [Self::Summarize, Self::Reply, Self::FollowUp, Self::Autopilot];

    fn title(self) -> &'static str {
        match self {
            Self::Chat => "Chat",
            Self::Compose => "Compose",
            Self::Note => "Note",
            Self::Schedule => "Schedule",
            Self::Autopilot => "Autopilot",
            Self::Summarize => "Summarize",
            Self::Reply => "Reply with AI",
            Self::FollowUp => "Follow Up",
        }
    }

    fn help(self) -> &'static str {
        match self {
            Self::Chat => "Ask the assistant about your mail",
            Self::Compose => "Write a new message",
            Self::Note => "Jot something down",
            Self::Schedule => "Add an event to your calendar",
            Self::Autopilot => "Have the assistant suggest what to do with your mail, for you to approve",
            Self::Summarize => "Have the assistant say what this conversation comes to",
            Self::Reply => "Have the assistant draft an answer for you to read over",
            Self::FollowUp => "Have this conversation come back to your inbox later",
        }
    }

    fn glyph(self) -> &'static Icon {
        match self {
            Self::Chat => &icons::CHAT,
            Self::Compose | Self::Reply => &icons::COMPOSE,
            Self::Note => &icons::NOTE,
            Self::Schedule => &icons::CALENDAR,
            Self::Autopilot => &icons::AUTOPILOT,
            Self::Summarize => &icons::SPARKLES,
            Self::FollowUp => &icons::CLOCK,
        }
    }

    /// Whether the assistant does it: there is none of it without one.
    fn asks(self) -> bool {
        matches!(self, Self::Chat | Self::Autopilot | Self::Summarize | Self::Reply)
    }

    fn key(self) -> &'static str {
        match self {
            Self::Chat => "home-chat",
            Self::Compose => "home-compose",
            Self::Note => "home-note",
            Self::Schedule => "home-schedule",
            Self::Autopilot => "home-autopilot",
            Self::Summarize => "home-summarize",
            Self::Reply => "home-reply",
            Self::FollowUp => "home-follow-up",
        }
    }
}

/// How wide a button is, its name on one line under its tile; and the tile.
const BUTTON: f32 = 11.0 * space::GRID;
const TILE: f32 = 6.0 * space::GRID;

/// The row of them, the times to follow up in `layer`.
pub(crate) fn view<H: HomeHost>(host: &H, scheme: &Scheme, layer: &mut Vec<El>) -> El {
    let about = host.home().conversation();
    let all: &[Quick] = if about.is_some() { &Quick::CONVERSATION } else { &Quick::ANYTHING };
    let offered = all.iter().copied().filter(|quick| host.offer() != Offer::Off || !quick.asks());
    let mut buttons: Vec<El> = Vec::new();
    for quick in offered {
        buttons.push(match (quick, about) {
            (Quick::FollowUp, Some(message)) => follow_up(host, message, &scheme.kit, layer),
            _ => button(quick, &scheme.kit).on_press(move |host: &mut H| {
                let (_, about) = host.home_mut().take();
                host.begin(quick, about);
            }),
        });
    }
    row().key("home-quick").w_full().justify_center().flex_wrap().gaps(space::SM, space::XS).children(buttons)
}

fn button(quick: Quick, k: &Kit) -> El {
    let tile = el()
        .size(TILE, TILE)
        .center()
        .radius(k.radius.md)
        .continuous_corners()
        .fill(k.c.hover)
        .child(icon(quick.glyph(), 20.0).color(k.c.icon_base));
    let beta = (quick == Quick::Autopilot).then(|| {
        let height = k.text_size(14.0);
        // Over the tile's corner, set apart from it in the ink's own colour.
        let badge = row().h(height).px(space::XS).center().radius(height / 2.0).fill(k.c.text_base);
        let says = text("BETA").font(rune::TextStyle { size: 8.0, ..display::eyebrow(k) }).color(k.c.bg_base);
        badge.child(says).absolute(TILE - 2.0 * space::GRID, -space::XS)
    });
    let name = text(quick.title()).font(k.ty.small).color(k.c.text_muted);
    let described = if quick == Quick::Autopilot { "Autopilot, beta" } else { quick.title() };
    col()
        .key(quick.key())
        .w(BUTTON)
        .py(space::SM)
        .gap(space::SM)
        .items_center()
        .radius(k.radius.md)
        .continuous_corners()
        .hover(k.c.hover)
        .press_scale(PRESSED)
        .motion(k.motion.control)
        .role("button")
        .label(described)
        .help(quick.help())
        .child(el().size(TILE, TILE).child(tile).children(beta))
        .child(name)
}

/// How much a button gives under the pointer.
const PRESSED: f32 = 0.96;

/// Follow Up, its times in `layer`: those mail is snoozed until.
fn follow_up<H: HomeHost>(host: &H, message: MessageId, k: &Kit, layer: &mut Vec<El>) -> El {
    let trigger = button(Quick::FollowUp, k).on_press(|host: &mut H| host.home_mut().open = Open::FollowUp);
    let mut menu = Menu::new("home-follow-up-menu")
        .label("Follow up")
        .group_label("Back in your inbox")
        .trigger(trigger)
        .open(host.home().open == Open::FollowUp)
        .on_close(|host: &mut H| host.home_mut().open = Open::Nothing);
    let now = format::now();
    for (at, (snooze, until)) in Snooze::offered(now, &format::zone()).into_iter().enumerate() {
        menu = menu.item(
            MenuItem::new(snooze.title())
                .key(format!("home-follow-up-{at}"))
                .description(format::coming(until, now))
                .on_select_tx(move |host: &mut H, tx: &mut Tx| {
                    host.home_mut().attached.retain(|source| *source != Source::Conversation(message));
                    host.home_mut().open = Open::Nothing;
                    host.follow_up(message, until, tx);
                }),
        );
    }
    menu.build(k, layer)
}
