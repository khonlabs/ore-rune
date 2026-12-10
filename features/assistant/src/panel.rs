//! The panel beside the mail: its name, beside the chats kept and the button that begins a new
//! one, over the mail and the files the chat reads, what was said, and the field the person asks
//! in, over which provider and model answer.

use ore_ai::{GivenFile, Group, Offer, Provider, Setup, Source};
use ore_core::MailStore;
use ore_ui::{Scheme, format, icons, space};
use rune::{El, Icon, Key, KeyEvent, Tx, col, el, icon, row, text};
use rune_kit::{Button, ButtonVariant, ControlSize, IconButton, IconButtonVariant, Kit, TextArea};

use crate::chat::Chat;
use crate::{AssistantHost, add_source, adding, ask_typed, begin_again, close, history, stop, take_out, taking, turns};

/// The key of the field the person asks in.
pub(crate) const FIELD: &str = "assistant-field";

/// How wide the panel is, in points: a comfortable line of an answer.
pub const WIDTH: f32 = 45.0 * space::GRID;

/// The most lines the field grows to as the person types, before it scrolls.
const MOST_LINES: usize = 8;

/// The most characters of a file's name on the button that adds it: a longer one keeps its start
/// and its end, which says what kind of file it is.
const LONGEST_NAME: usize = 28;

/// What a chip says of what the chat reads.
struct Held {
    title: String,
    /// What follows the title: how much of it is read.
    detail: String,
    /// The same in full, for the chip's label and its help.
    said: String,
}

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
        .child(header(host, chat, k, layer))
        .children(history::deleting_all(host, k));
    let pane = match (host.assistant().offer(), chat) {
        (Offer::Ready, Some(chat)) => {
            adding::view::<H>(chat, k, layer);
            let chatting = pane
                .child(sources(host, chat, k))
                .child(turns::view(host, chat, scheme, layer))
                .child(field::<H>(chat, k))
                .child(foot(host.assistant(), k));
            taking::target(host, chatting, k)
        }
        _ => pane.child(unready::<H>(k)),
    };
    Some(pane)
}

/// The panel's name, the button that lists the chats kept, the one that begins a new chat once
/// anything was asked in this one, and the one that closes the panel.
fn header<H: AssistantHost>(host: &H, chat: Option<&Chat>, k: &Kit, layer: &mut Vec<El>) -> El {
    let title = row()
        .gap(space::SM)
        .center_y()
        .grow(1.0)
        .min_w(0.0)
        .child(icon(&icons::SPARKLES, 16.0).color(k.c.icon_muted))
        .child(text("Assistant").font(k.ty.ui_medium).color(k.c.text_base).role("heading"));
    let mut tools = row().gap(space::XS).center_y().children(history::button(host, k, layer));
    if chat.is_some_and(|chat| !chat.exchanges().is_empty() || chat.phase != crate::chat::Phase::Idle) {
        tools = tools.child(
            IconButton::new(&icons::COMPOSE)
                .variant(IconButtonVariant::GhostMuted)
                .control_size(ControlSize::Small)
                .label("New Chat")
                .help("Begin a new chat about this mail")
                .on_press(|host: &mut H| begin_again(host))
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

/// What the chat reads, a chip to each source, mail or file: all that a question takes along.
/// After them, what is worth adding with one press, and the button that begins a mention for
/// anything else.
fn sources<H: AssistantHost>(host: &H, chat: &Chat, k: &Kit) -> El {
    let store = host.store();
    let reading = chat.reading(store);
    let read = chat.sources();
    // Each source of mail has its group, in their order; a file has none.
    let mut groups = reading.groups.iter();
    let chips: Vec<El> = (read.iter().enumerate())
        .filter_map(|(at, source)| {
            let held = match source {
                Source::File { .. } => {
                    Held::file(source.title(store), reading.files.iter().find(|file| file.source() == *source))
                }
                _ => Held::mail(groups.next()?),
            };
            Some(chip::<H>(at, adding::glyph(source), &held, chat.is_added(at), k))
        })
        .collect();
    let suggested = chat.suggested(store);
    let suggestions = suggested.iter().enumerate().map(|(at, source)| suggestion::<H>(at, source, store, k));
    // The sign that begins a mention in the field is the button's own: it types one.
    let sign = k.ty.ui_compact;
    let add = IconButton::from_el_with(move |ink| text("@").font(sign).color(ink))
        .variant(IconButtonVariant::GhostMuted)
        .control_size(ControlSize::Mini)
        .label("Add Mail or Files")
        .help("Add to what you ask about: a person’s mail, a conversation, what a search finds, or a file (@)")
        .on_press(|host: &mut H| adding::begin(host, ""))
        .build(k)
        .key("assistant-add");
    let mut held = row()
        .key("assistant-sources")
        .w_full()
        .px(space::MD)
        .pb(space::SM)
        .gap(space::XS)
        .center_y()
        .flex_wrap()
        .role("list")
        .label("What the assistant reads");
    if read.is_empty() {
        held = held.child(
            text("No message is chosen: ask anything, or add mail to ask about.")
                .key("assistant-no-mail")
                .font(k.ty.small)
                .color(k.c.text_muted)
                .wrap()
                .grow(1.0)
                .min_w(0.0),
        );
    }
    held.children(chips).children(suggestions).child(add)
}

impl Held {
    /// A source of mail: how many of its messages are read, of how many where the newest alone
    /// are.
    fn mail(group: &Group) -> Self {
        let (detail, said) = match (group.given, group.of) {
            (1, 1) => ("1".to_owned(), "1 message".to_owned()),
            (given, of) if given == of => (of.to_string(), format!("{of} messages")),
            (given, of) => (format!("{given} of {of}"), format!("the newest {given} of {of} messages")),
        };
        Self { title: group.title.clone(), detail, said: format!("The assistant reads {said}") }
    }

    /// The file called `title`: how large it is where a question takes it along (`given`), else
    /// that none does.
    fn file(title: String, given: Option<&GivenFile>) -> Self {
        match given {
            Some(file) => {
                let size = format::file_size(file.size);
                Self { title, said: format!("The assistant reads this file, {size}"), detail: size }
            }
            None => Self {
                title,
                detail: "not read".to_owned(),
                said: "The assistant can’t read this file: it is gone from your mail, or there is no room for it \
                       beside the other files"
                    .to_owned(),
            },
        }
    }
}

/// One source: what it is, and how much of it is read. One the person added has a button that
/// takes it out.
fn chip<H: AssistantHost>(at: usize, glyph: &'static Icon, held: &Held, added: bool, k: &Kit) -> El {
    let Held { title, detail, said } = held;
    let mut chip = row()
        .key(format!("assistant-source-{at}"))
        .min_w(0.0)
        .shrink()
        .gap(space::XS)
        .center_y()
        .pl(space::SM)
        .pr(if added { space::XS } else { space::SM })
        .py(space::XS)
        .radius(k.radius.lg)
        .border(1.0, k.c.border_muted)
        .role("listitem")
        .label(format!("{title}, {detail}"))
        .help(said.clone())
        .child(icon(glyph, 12.0).color(k.c.icon_muted))
        .child(text(title.clone()).font(k.ty.small).color(k.c.text_base).truncate().shrink().min_w(0.0))
        .child(text(detail.clone()).font(k.ty.small).color(k.c.text_muted));
    if added {
        chip = chip.child(
            IconButton::new(&icons::CLOSE)
                .variant(IconButtonVariant::GhostMuted)
                .control_size(ControlSize::Mini)
                .label(format!("Remove {title}"))
                .help("Stop reading this")
                .on_press(move |host: &mut H| take_out(host, at))
                .build(k)
                .key(format!("assistant-source-{at}-remove")),
        );
    }
    chip
}

/// What the chat suggests adding, mail or a file: one press has it read that too.
fn suggestion<H: AssistantHost>(at: usize, source: &Source, store: &MailStore, k: &Kit) -> El {
    let adds = source.clone();
    let title = source.title(store);
    // A file's name can run long; its help says it whole.
    let (says, help) = match source {
        Source::File { .. } => (shortened(&title), format!("Have the assistant read the file {title} too")),
        _ => (title, "Have the assistant read this too".to_owned()),
    };
    Button::new(says)
        .variant(ButtonVariant::GhostMuted)
        .control_size(ControlSize::Mini)
        .icon(&icons::ADD)
        .help(help)
        .on_press(move |host: &mut H| add_source(host, adds.clone()))
        .build(k)
        .key(format!("assistant-suggest-{at}"))
}

/// `name` within [`LONGEST_NAME`] characters: whole, or its start and its end around a mark.
fn shortened(name: &str) -> String {
    let count = name.chars().count();
    if count <= LONGEST_NAME {
        return name.to_owned();
    }
    let tail = LONGEST_NAME / 3;
    let head = LONGEST_NAME - tail - 1;
    let start: String = name.chars().take(head).collect();
    let end: String = name.chars().skip(count - tail).collect();
    format!("{start}…{end}")
}

/// Where the person asks: Return asks, ⇧Return starts a new line, and Escape stops an answer on
/// its way, or else closes the panel. While an answer is on its way its button stops it. An `@`
/// begins a mention, which adds mail to what the chat reads ([`adding`]).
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
    let placeholder = if chat.sources().is_empty() { "Ask anything, @ to add mail" } else { "Ask about this mail" };
    let area = TextArea::new(&chat.field)
        .plain()
        .auto_grow(1, MOST_LINES)
        .width(None)
        .label("Ask the assistant")
        .placeholder(placeholder)
        .trailing(action)
        .on_edit_opt(|host: &mut H| host.panel_mut().shown_chat_mut().map(|chat| &mut chat.field))
        .on_change(|host: &mut H, _: &mut Tx| adding::suggest(host))
        .on_submit(|host: &mut H, _: &mut Tx| ask_typed(host))
        .on_key(|host: &mut H, event: &KeyEvent, _: &mut Tx| {
            // A mention's list has the arrows, Return and Escape while it shows.
            if adding::key(host, event) {
                return true;
            }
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
        .key(FIELD);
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

#[cfg(test)]
mod tests;
