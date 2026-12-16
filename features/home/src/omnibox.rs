//! The field home is about, on a card of its own: what is typed, what it could mean, and under
//! them what goes along with a question, the way to dictate, and the button that sends it.

use ore_ai::Offer;
use ore_core::{Message, Scope};
use ore_ui::face::Face;
use ore_ui::surface::{self, LINE};
use ore_ui::{Contrast, Scheme, format, icons, space};
use rune::{El, Icon, KeyEvent, Transition, Tx, col, el, icon, row, text};
use rune_kit::{ControlSize, IconButton, IconButtonVariant, Kit, Popover, TextArea, TextAreaMetrics};

use crate::asking::{Asking, Event, Suggestion};
use crate::{HomeHost, Open, adding, asking};

/// The field's key.
pub const FIELD: &str = "home-field";
/// The most lines the field grows to before it scrolls.
const MOST_LINES: usize = 6;
/// How tall a suggestion's row is.
const ROW: f32 = 4.5 * space::GRID;
/// How wide what says how to dictate is.
const DICTATION: f32 = 30.0 * space::GRID;

pub(crate) fn view<H: HomeHost>(host: &H, scheme: &Scheme, layer: &mut Vec<El>) -> El {
    let k = &scheme.kit;
    let offered = suggestions(host, scheme).map(|rows| {
        let line = el().w_full().h(LINE).fill(surface::hairline(k));
        col().w_full().child(line).child(rows).instant_changes().transition(Transition::none())
    });
    // What is typed is answered at once, and the room for the answers opens over the foot, which
    // rides its edge.
    let room = el().key("home-room").w_full().clip_soft(0.0).child_exit(Transition::none()).children(offered);
    let foot = row()
        .key("home-foot")
        .w_full()
        .px(space::SM + space::XS)
        .pb(space::SM + space::XS)
        .gap(space::SM)
        .center_y()
        .children((host.offer() != Offer::Off).then(|| adding::button(host, scheme, layer)))
        .child(
            row()
                .key("home-attached")
                .grow(1.0)
                .min_w(0.0)
                .gap(space::XS)
                .center_y()
                .role("list")
                .label("What you ask about")
                .children(adding::chips(host, k)),
        )
        .children(dictation(host, k, layer))
        .child(send_button(host, k));
    let card = col().key("home-omnibox").w_full().child(field(host, k)).child(room).child(foot);
    let card = surface::raised(k, card);
    if scheme.contrast == Contrast::Increased { card.border(LINE, k.c.border_base) } else { card }
}

/// What the person types: Return takes the suggestion highlighted, ⇧Return starts a new line.
fn field<H: HomeHost>(host: &H, k: &Kit) -> El {
    let placeholder = if host.offer() == Offer::Off { "Search your mail…" } else { "Ask anything…" };
    // Larger than a form's: it is what the page is for.
    let mut large = k.clone();
    let style = k.ty.body;
    large.metrics.text_area = Some(TextAreaMetrics { style, padding: space::SM });
    let area = TextArea::new(&host.home().field)
        .plain()
        .auto_grow(1, MOST_LINES)
        .width(None)
        .label("Ask anything, or search your mail")
        .placeholder(placeholder)
        .on_edit(|host: &mut H| &mut host.home_mut().field)
        .on_change(|host: &mut H, _: &mut Tx| asking::typed(host))
        .on_submit(|host: &mut H, _: &mut Tx| asking::choose(host, None))
        .on_key(|host: &mut H, event: &KeyEvent, _: &mut Tx| asking::key(host, event))
        .build(&large)
        .key(FIELD);
    let glass = icon(&icons::SEARCH, space::MD).color(k.c.icon_muted).a11y_hidden();
    // Level with the first line, however many there are.
    let glass = el().h(style.line_height + 2.0 * space::SM).center().child(glass);
    row()
        .key("home-line")
        .w_full()
        .pl(space::MD)
        .pr(space::SM)
        .pt(space::SM)
        .pb(space::SM)
        .child(glass)
        .child(el().grow(1.0).min_w(0.0).child(area))
}

/// What the words could mean, a row each; none while nothing is typed.
fn suggestions<H: HomeHost>(host: &H, scheme: &Scheme) -> Option<El> {
    let Asking::Offering { offered, active } = &host.home().asking else { return None };
    let rows =
        offered.iter().enumerate().map(|(at, &suggestion)| suggested(host, at, suggestion, at == *active, scheme));
    Some(col().key("home-suggestions").w_full().padding(space::SM).role("listbox").label("Suggestions").children(rows))
}

/// What a suggestion's row says.
struct Said {
    mark: El,
    title: String,
    detail: String,
}

impl Said {
    fn of<H: HomeHost>(host: &H, suggestion: Suggestion, scheme: &Scheme) -> Self {
        let k = &scheme.kit;
        let typed = || host.home().field.text.trim().replace('\n', " ");
        let glyph = |glyph: &'static Icon| icon(glyph, space::MD).color(k.c.icon_muted);
        let ready = host.offer() == Offer::Ready;
        match suggestion {
            Suggestion::Ask => Self {
                mark: glyph(&icons::SPARKLES),
                title: typed(),
                detail: if ready { "Ask the assistant" } else { "Set up the assistant to ask" }.to_owned(),
            },
            Suggestion::Search => {
                Self { mark: glyph(&icons::SEARCH), title: typed(), detail: "Search your mail".to_owned() }
            }
            Suggestion::Mailbox(scope) => Self {
                mark: glyph(if scope == Scope::AllInboxes { &icons::INBOX } else { &icons::FOLDER }),
                title: host.store().title(scope).to_owned(),
                detail: account_of(host, scope),
            },
            Suggestion::Conversation(message) => match host.store().message(message) {
                Some(message) => Self {
                    mark: face(host, message, scheme),
                    title: message.display_subject().to_owned(),
                    detail: format!(
                        "{} · {}",
                        message.from.display_name(),
                        format::short_date(message.received, format::now())
                    ),
                },
                None => Self { mark: glyph(&icons::MAIL), title: String::new(), detail: String::new() },
            },
        }
    }
}

/// Whose mailbox `scope` is: every account's, for a view across them.
fn account_of<H: HomeHost>(host: &H, scope: Scope) -> String {
    let store = host.store();
    let Scope::Mailbox(mailbox) = scope else { return "Every account".to_owned() };
    let account = store.mailbox(mailbox).and_then(|mailbox| store.account(mailbox.account));
    account.map(|account| account.title().to_owned()).unwrap_or_default()
}

fn face<H: HomeHost>(host: &H, message: &Message, scheme: &Scheme) -> El {
    let from = &message.from;
    let initials = from.initials();
    let face = Face::new(&initials).tint(scheme.tint_of(&from.email)).logo(host.logo(&from.email));
    face.size(space::MD).build(scheme)
}

fn suggested<H: HomeHost>(host: &H, at: usize, suggestion: Suggestion, active: bool, scheme: &Scheme) -> El {
    let k = &scheme.kit;
    let Said { mark, title, detail } = Said::of(host, suggestion, scheme);
    let label = format!("{title}, {detail}");
    let title = text(title).font(k.ty.ui).color(k.c.text_base).truncate().shrink().min_w(0.0);
    let detail = text(detail).font(k.ty.small).color(k.c.text_muted).truncate();
    let mut line = row()
        .key(format!("home-suggestion-{at}"))
        .w_full()
        .h(ROW)
        .px(space::SM)
        .gap(space::SM)
        .center_y()
        .radius(k.radius.sm)
        .continuous_corners()
        .role("option")
        .label(label)
        .a11y_selected(active)
        .focusable(false)
        .preserve_focus_on_press(true)
        .child(mark)
        .child(title)
        .child(el().grow(1.0))
        .child(detail)
        .on_hover(move |host: &mut H| {
            asking::step(&mut host.home_mut().asking, Event::Highlight(at));
        })
        .on_press(move |host: &mut H| asking::choose(host, Some(at)));
    if active {
        line = line.fill(k.c.pressed);
    }
    line
}

/// The button that sends what is typed: ink once there is something to send.
fn send_button<H: HomeHost>(host: &H, k: &Kit) -> El {
    let empty = host.home().field.text.trim().is_empty();
    let label = if host.offer() == Offer::Off { "Search" } else { "Ask" };
    IconButton::new(if host.offer() == Offer::Off { &icons::SEARCH } else { &icons::ASK })
        .variant(if empty { IconButtonVariant::Neutral } else { IconButtonVariant::Submit })
        .control_size(ControlSize::Regular)
        .label(label)
        .help(label)
        .disabled(empty)
        .on_press(|host: &mut H| asking::send(host))
        .build(k)
        .key("home-send")
}

/// How the person starts their system's dictation, which types where the keyboard is: its own menu
/// item or key. None where it has no such thing.
const DICTATES: Option<&str> = if cfg!(target_os = "macos") {
    Some("Choose Edit › Start Dictation, or press the microphone key, and speak. What you say is typed here.")
} else if cfg!(target_os = "windows") {
    Some("Press Windows-H and speak. What you say is typed here.")
} else {
    None
};

/// The button that puts the keyboard in the field and starts the system's dictation there, or says
/// how the person does, over it in `layer`, where Ore can't. The system has the microphone: Ore
/// never listens.
fn dictation<H: HomeHost>(host: &H, k: &Kit, layer: &mut Vec<El>) -> Option<El> {
    let says = DICTATES?;
    let open = host.home().open == Open::Dictation;
    let button = IconButton::new(&icons::MICROPHONE)
        .variant(IconButtonVariant::GhostMuted)
        .control_size(ControlSize::Regular)
        .label("Dictate")
        .help("Dictate")
        .on_press(move |host: &mut H| {
            let home = host.home_mut();
            home.open = Open::Nothing;
            home.field.focused = true;
            if !open && !host.dictate() {
                crate::explain_dictation(host);
            }
        })
        .build(k)
        .key("home-dictate");
    let says = text(says).font(k.ty.small).color(k.c.text_muted).wrap().w_full();
    let popover = Popover::new("home-dictation")
        .label("How to dictate")
        .trigger(button)
        .open(open)
        .on_close(|host: &mut H| host.home_mut().open = Open::Nothing)
        .width(DICTATION)
        .child(says);
    Some(popover.build(k, layer))
}
