//! What was said in a chat, oldest first, the newest kept in view: each question, and under it
//! the model's answer in the blocks it wrote, the emails it wrote as drafts, and each message it
//! cites a press away. A chat nothing was asked in offers what to ask first; a question on its
//! way says how far it has come, and one that came to nothing says why.

use ore_ai::{Block, Exchange, Failure, Part, Reply, Source, Starter, Text, cites};
use ore_core::{MailStore, MessageId};
use ore_ui::{Scheme, icons, space, widgets};
use rune::{El, Link, LinkPaint, ScrollSpec, Span, TextStyle, Tx, col, rich, row, text};
use rune_kit::{Button, ButtonVariant, ControlSize, IconButton, IconButtonVariant, Kit, Loader};

use crate::chat::{Asking, Chat, Phase, Stage};
use crate::draft::{self, DraftAt};
use crate::panel::MEASURE;
use crate::{AssistantHost, ask_again, start};

pub(crate) fn view<H: AssistantHost>(host: &H, chat: &Chat, scheme: &Scheme, layer: &mut Vec<El>) -> El {
    let k = &scheme.kit;
    let shown = Shown { host, chat, k };
    let mut said = col().w_full().max_w(MEASURE).px(space::MD).py(space::MD).gap(space::MD);
    for (at, exchange) in chat.exchanges().iter().enumerate() {
        said = said.child(question(at, &exchange.question, k)).child(shown.answer(at, exchange, layer));
    }
    let next = chat.exchanges().len();
    said = match &chat.phase {
        Phase::Idle if chat.exchanges().is_empty() => said.children(starters(host, chat, k)),
        Phase::Idle => said,
        Phase::Asking(asking) => said.child(question(next, &asking.question, k)).child(shown.coming(asking, layer)),
        Phase::Failed { question: asked, why } => said.child(question(next, asked, k)).child(failed::<H>(why, k)),
    };
    col()
        .key(format!("assistant-chat-{}", chat.id().0))
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .items_center()
        .scroll(ScrollSpec::stick_bottom())
        .role("log")
        .label("Chat")
        .child(said)
}

/// What the person asked, on their side of the chat.
fn question(at: usize, asked: &str, k: &Kit) -> El {
    let said = widgets::selectable(k, text(asked.to_owned()).font(k.ty.ui).color(k.c.text_base).wrap());
    let bubble = col()
        .key(format!("assistant-question-{at}"))
        .min_w(0.0)
        .shrink()
        .px(space::MD)
        .py(space::SM)
        .radius(k.radius.lg)
        .fill(k.c.layer_01)
        .child(said);
    row().w_full().justify_end().pl(space::LG).child(bubble)
}

/// What an empty chat offers to ask, one press each: those that fit what it is about.
fn starters<H: AssistantHost>(host: &H, chat: &Chat, k: &Kit) -> Option<El> {
    let offered: &[Starter] = match chat.about() {
        Some(Source::Conversation(_)) => &Starter::ALL,
        Some(Source::Messages { .. } | Source::Person(_) | Source::Search(_) | Source::File { .. }) => {
            &[Starter::Summarize, Starter::Todo]
        }
        None => return None,
    };
    let language = host.reads_in();
    let buttons = offered.iter().map(|&starter| {
        Button::new(starter.title(language))
            .variant(ButtonVariant::Outline)
            .control_size(ControlSize::Small)
            .on_press(move |host: &mut H| start(host, starter))
            .build(k)
            .key(format!("assistant-starter-{starter:?}").to_lowercase())
    });
    Some(col().key("assistant-starters").w_full().gap(space::SM).items_start().children(buttons))
}

/// Why the question came to nothing, and what the person can do: ask again, or set the assistant
/// right.
fn failed<H: AssistantHost>(why: &Failure, k: &Kit) -> El {
    let mut actions = row().gap(space::SM);
    if why.needs_setup() {
        actions = actions.child(
            Button::new("Open Settings")
                .control_size(ControlSize::Small)
                .on_press(|host: &mut H| host.set_up_assistant())
                .build(k)
                .key("assistant-failed-settings"),
        );
    }
    actions = actions.child(
        Button::new("Try Again")
            .variant(ButtonVariant::GhostMuted)
            .control_size(ControlSize::Small)
            .on_press(|host: &mut H| ask_again(host))
            .build(k)
            .key("assistant-again"),
    );
    col()
        .key("assistant-failed")
        .w_full()
        .gap(space::SM)
        .role("alert")
        .child(text(why.to_string()).font(k.ty.ui).color(k.c.text_muted).wrap())
        .child(actions)
}

/// A line that says the assistant is at work.
fn working(words: String, k: &Kit) -> El {
    row()
        .key("assistant-working")
        .gap(space::SM)
        .center_y()
        .role("status")
        .child(Loader::new().size(space::MD).color(k.c.icon_faint).build(k))
        .child(text(words).font(k.ty.ui).color(k.c.text_muted))
}

/// A chat being shown: what its answers are drawn with.
struct Shown<'a, H> {
    host: &'a H,
    chat: &'a Chat,
    k: &'a Kit,
}

impl<H: AssistantHost> Shown<'_, H> {
    /// The answer to question `at`: what the model said, its drafts, then the button that copies
    /// it, and a word on the mail it wasn't given where there was too much.
    fn answer(&self, at: usize, exchange: &Exchange, layer: &mut Vec<El>) -> El {
        let k = self.k;
        let plain = exchange.answer.reply().plain();
        let copy = IconButton::new(&icons::DUPLICATE)
            .variant(IconButtonVariant::GhostMuted)
            .control_size(ControlSize::Small)
            .label("Copy Answer")
            .help("Copy the answer")
            .on_press(move |_: &mut H, tx: &mut Tx| tx.copy(plain.clone()))
            .build(k)
            .key(format!("assistant-answer-{at}-copy"));
        let mut foot = row().w_full().gap(space::SM).center_y().child(copy);
        if exchange.left_out > 0 {
            let older = if exchange.left_out == 1 {
                "1 older message".to_owned()
            } else {
                format!("{} older messages", exchange.left_out)
            };
            foot = foot.child(
                text(format!("{older} didn’t fit and went unread."))
                    .key(format!("assistant-answer-{at}-left-out"))
                    .font(k.ty.small)
                    .color(k.c.text_faint)
                    .wrap()
                    .grow(1.0)
                    .min_w(0.0),
            );
        }
        col()
            .key(format!("assistant-answer-{at}"))
            .w_full()
            .gap(space::SM)
            .children(self.parts(Some(at), exchange.answer.reply(), layer))
            .child(foot)
    }

    /// The answer on its way: how far the host has come with it, then what the model has written
    /// so far.
    fn coming(&self, asking: &Asking, layer: &mut Vec<El>) -> El {
        let held = col().key("assistant-coming").w_full().gap(space::SM);
        match &asking.stage {
            Stage::Reading => {
                let count = self.chat.reading(self.host.store()).messages().count();
                let words = match count {
                    0 => "Thinking…".to_owned(),
                    1 => "Reading 1 message…".to_owned(),
                    count => format!("Reading {count} messages…"),
                };
                held.child(working(words, self.k))
            }
            Stage::Answering { answer, .. } if answer.reply().is_empty() => {
                held.child(working("Thinking…".to_owned(), self.k))
            }
            Stage::Answering { answer, .. } => held.children(self.parts(None, answer.reply(), layer)),
        }
    }

    /// `reply`'s parts, in the answer to question `at`, or in the one still coming.
    fn parts(&self, at: Option<usize>, reply: &Reply, layer: &mut Vec<El>) -> Vec<El> {
        reply
            .parts()
            .iter()
            .enumerate()
            .map(|(part, found)| match found {
                Part::Said(said) => self.blocks(said),
                Part::Draft(body) => {
                    let at = at.map(|exchange| DraftAt { exchange, part });
                    draft::card(self.host, self.chat, at, body, self.k, layer)
                }
            })
            .collect()
    }

    /// What the model said, block by block.
    fn blocks(&self, said: &Text) -> El {
        let k = self.k;
        let shown = said.blocks().iter().map(|block| match block {
            Block::Paragraph(words) => self.words(words, k.ty.ui),
            // Set apart from what comes before it.
            Block::Heading(words) => self.words(words, k.ty.ui_medium).role("heading").pt(space::XS),
            Block::Item { number, text: words } => {
                let mark = number.map_or_else(|| "•".to_owned(), |number| format!("{number}."));
                row()
                    .w_full()
                    .gap(space::SM)
                    .child(text(mark).font(k.ty.ui).color(k.c.text_muted))
                    .child(self.words(words, k.ty.ui).grow(1.0).min_w(0.0))
            }
        });
        col().w_full().gap(space::XS).children(shown)
    }

    /// `words` as the person can select them, each message they cite by its number a press away
    /// from the reader, while the chat knows the number and the message is still there.
    fn words(&self, words: &str, font: TextStyle) -> El {
        let k = self.k;
        let store = self.host.store();
        let cited: Vec<_> = cites(words)
            .into_iter()
            .filter_map(|(range, number)| Some((range, number, self.cited(store, number)?)))
            .collect();
        if cited.is_empty() {
            return widgets::selectable(k, text(words.to_owned()).font(font).color(k.c.text_base).wrap());
        }
        let spans = cited
            .iter()
            .map(|(range, ..)| Span::new(range.start, range.end).color(k.c.text_muted).bg(k.c.layer_01, space::XS))
            .collect();
        let mut shown = widgets::selectable(k, rich(words.to_owned(), spans)).font(font).color(k.c.text_base);
        for (range, number, message) in cited {
            let help = store
                .message(message)
                .map(|message| format!("{}: {}", message.from.display_name(), message.display_subject()));
            shown = shown.link(
                Link::new(range, number.to_string())
                    .label(format!("Message {number}"))
                    .help(help.unwrap_or_default())
                    .hover(LinkPaint::new().color(k.c.text_base).bg(k.c.layer_02)),
            );
        }
        shown.on_link(|host: &mut H, id: &str, _: &mut Tx| {
            let cited = id.parse().ok().and_then(|number| {
                let chat = host.panel().shown_chat()?;
                chat.kept().numbers.message(number).filter(|&message| host.store().message(message).is_some())
            });
            if let Some(message) = cited {
                crate::visit(host, message);
            }
        })
    }

    /// The message the chat cites as `number`, while it is still in `store`.
    fn cited(&self, store: &MailStore, number: u32) -> Option<MessageId> {
        self.chat.kept().numbers.message(number).filter(|&message| store.message(message).is_some())
    }
}
