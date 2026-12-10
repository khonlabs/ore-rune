//! The panel beside the mail: its name over the mail the chat is about, what was said, and the
//! field the person asks in, over which provider and model answer.

use ore_ai::{Group, Offer, Provider, Setup};
use ore_ui::{Scheme, icons, space};
use rune::{El, Key, KeyEvent, Tx, col, el, icon, row, text};
use rune_kit::{Button, ButtonVariant, ControlSize, IconButton, IconButtonVariant, Kit, TextArea};

use crate::chat::Chat;
use crate::{AssistantHost, ask_typed, clear, close, stop, turns};

/// How wide the panel is, in points: a comfortable line of an answer.
pub const WIDTH: f32 = 45.0 * space::GRID;

/// The most lines the field grows to as the person types, before it scrolls.
const MOST_LINES: usize = 8;

pub(crate) fn view<H: AssistantHost>(host: &H, scheme: &Scheme, layer: &mut Vec<El>) -> Option<El> {
    let panel = host.panel();
    if !panel.open {
        return None;
    }
    let k = &scheme.kit;
    let chat = panel.shown_chat();
    let pane = col()
        .key("assistant")
        .w(WIDTH)
        .h_full()
        .min_h(0.0)
        .role("complementary")
        .label("Assistant")
        .child(header::<H>(chat, k));
    let pane = match (host.assistant().offer(), chat) {
        (Offer::Ready, Some(chat)) => pane
            .child(sources(host, chat, k))
            .child(turns::view(host, chat, scheme, layer))
            .child(field::<H>(chat, k))
            .child(foot(host.assistant(), k)),
        _ => pane.child(unready::<H>(k)),
    };
    Some(pane)
}

/// The panel's name, the button that starts the chat over once anything was asked in it, and the
/// one that closes the panel.
fn header<H: AssistantHost>(chat: Option<&Chat>, k: &Kit) -> El {
    let title = row()
        .gap(space::SM)
        .center_y()
        .grow(1.0)
        .min_w(0.0)
        .child(icon(&icons::SPARKLES, 16.0).color(k.c.icon_muted))
        .child(text("Assistant").font(k.ty.ui_medium).color(k.c.text_base).role("heading"));
    let mut tools = row().gap(space::XS).center_y();
    if chat.is_some_and(|chat| !chat.exchanges.is_empty() || chat.phase != crate::chat::Phase::Idle) {
        tools = tools.child(
            IconButton::new(&icons::COMPOSE)
                .variant(IconButtonVariant::GhostMuted)
                .control_size(ControlSize::Small)
                .label("New Chat")
                .help("Start this chat over")
                .on_press(|host: &mut H| clear(host))
                .build(k)
                .key("assistant-new"),
        );
    }
    tools = tools.child(
        IconButton::new(&icons::CLOSE)
            .variant(IconButtonVariant::GhostMuted)
            .control_size(ControlSize::Small)
            .label("Close Assistant")
            .help("Close the assistant")
            .on_press(|host: &mut H| close(host))
            .build(k)
            .key("assistant-close"),
    );
    row().w_full().px(space::MD).pt(space::MD).pb(space::SM).gap(space::SM).center_y().child(title).child(tools)
}

/// The mail the chat is about, a chip to each source: all that a question takes along.
fn sources<H: AssistantHost>(host: &H, chat: &Chat, k: &Kit) -> El {
    let reading = chat.reading(host.store());
    let chips: Vec<El> = reading.groups.iter().enumerate().map(|(at, group)| chip(at, group, k)).collect();
    let held = row().key("assistant-sources").w_full().px(space::MD).pb(space::SM).gap(space::XS).flex_wrap();
    if chips.is_empty() {
        return held.child(
            text("No message is chosen: ask anything, or choose one to ask about it.")
                .key("assistant-no-mail")
                .font(k.ty.small)
                .color(k.c.text_muted)
                .wrap(),
        );
    }
    held.role("list").label("Mail the assistant reads").children(chips)
}

/// One source: what it is, and how many of its messages are read, of how many where the newest
/// alone are.
fn chip(at: usize, group: &Group, k: &Kit) -> El {
    let read = group.messages.len();
    let count = if read == group.of { read.to_string() } else { format!("{read} of {}", group.of) };
    let said = match (read, group.of) {
        (1, 1) => "1 message".to_owned(),
        (read, of) if read == of => format!("{read} messages"),
        (read, of) => format!("the newest {read} of {of} messages"),
    };
    row()
        .key(format!("assistant-source-{at}"))
        .min_w(0.0)
        .shrink()
        .gap(space::XS)
        .center_y()
        .px(space::SM)
        .py(space::XS)
        .radius(k.radius.lg)
        .border(1.0, k.c.border_muted)
        .role("listitem")
        .label(format!("{}, {said}", group.title))
        .help(format!("The assistant reads {said}"))
        .child(icon(&icons::MAIL, 12.0).color(k.c.icon_muted))
        .child(text(group.title.clone()).font(k.ty.small).color(k.c.text_base).truncate().shrink().min_w(0.0))
        .child(text(count).font(k.ty.small).color(k.c.text_muted))
}

/// Where the person asks: Return asks, ⇧Return starts a new line, and Escape stops an answer on
/// its way, or else closes the panel. While an answer is on its way its button stops it.
fn field<H: AssistantHost>(chat: &Chat, k: &Kit) -> El {
    let asking = chat.is_asking();
    let action = if asking {
        Button::new("Stop")
            .variant(ButtonVariant::GhostMuted)
            .control_size(ControlSize::Small)
            .help("Stop answering")
            .on_press(|host: &mut H| stop(host))
            .build(k)
            .key("assistant-stop")
    } else {
        IconButton::new(&icons::SEND)
            .variant(IconButtonVariant::GhostMuted)
            .control_size(ControlSize::Small)
            .label("Ask")
            .help("Ask")
            .disabled(chat.field.text.trim().is_empty())
            .on_press(|host: &mut H| ask_typed(host))
            .build(k)
            .key("assistant-ask")
    };
    let placeholder = if chat.about.is_some() { "Ask about this mail" } else { "Ask anything" };
    let area = TextArea::new(&chat.field)
        .plain()
        .auto_grow(1, MOST_LINES)
        .width(None)
        .label("Ask the assistant")
        .placeholder(placeholder)
        .trailing(action)
        .on_edit_opt(|host: &mut H| host.panel_mut().shown_chat_mut().map(|chat| &mut chat.field))
        .on_submit(|host: &mut H, _: &mut Tx| ask_typed(host))
        .on_key(|host: &mut H, event: &KeyEvent, _: &mut Tx| {
            if event.key != Key::Escape {
                return false;
            }
            if host.panel().shown_chat().is_some_and(Chat::is_asking) {
                stop(host)
            } else {
                close(host)
            }
            true
        })
        .build(k)
        .key("assistant-field");
    let framed = col().w_full().radius(k.radius.lg).fill(k.c.bg_base).border(1.0, k.c.border_base).child(area);
    col().w_full().px(space::MD).pt(space::SM).child(framed)
}

/// Who answers: the provider and the model the person chose. A server of their own goes by its
/// model alone.
fn foot(setup: &Setup, k: &Kit) -> El {
    let who = match setup.ready() {
        Some(ready) if ready.provider == Provider::Compatible => ready.model,
        Some(ready) => format!("{} · {}", ready.provider.who(), ready.model),
        None => String::new(),
    };
    row()
        .w_full()
        .px(space::MD)
        .pt(space::XS)
        .pb(space::SM)
        .justify_center()
        .child(text(who).key("assistant-model").font(k.ty.small).color(k.c.text_faint).truncate().shrink().min_w(0.0))
}

/// What the panel says while the assistant isn't ready: the person took its key away, say, with
/// the panel open.
fn unready<H: AssistantHost>(k: &Kit) -> El {
    let settings = Button::new("Open Settings")
        .control_size(ControlSize::Small)
        .on_press(|host: &mut H| host.set_up_assistant())
        .build(k)
        .key("assistant-settings");
    col()
        .key("assistant-unready")
        .w_full()
        .grow(1.0)
        .center()
        .gap(space::MD)
        .padding(space::LG)
        .child(
            col()
                .gap(space::XS)
                .items_center()
                .child(text("The assistant isn’t set up").font(k.ty.body_medium).color(k.c.text_base))
                .child(
                    text("Choose a provider, a key and a model in Settings.")
                        .font(k.ty.small)
                        .color(k.c.text_muted)
                        .wrap()
                        .align(rune::Align::Center),
                ),
        )
        .child(el().child(settings))
}
