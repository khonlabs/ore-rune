//! The autopilot's page: what it can be asked to look for, how the run goes, and what it
//! suggests, a section to each thing to do, its conversations ticked until the person unticks
//! them.

use ore_ai::Offer;
use ore_ai::autopilot::Advice;
use ore_core::later::Snooze;
use ore_ui::face::Face;
use ore_ui::surface::{self, LINE};
use ore_ui::{Scheme, display, format, icons, space};
use rune::{Align, El, Icon, Key, KeyEvent, ScrollSpec, Tx, col, el, icon, row, text};
use rune_kit::{Button, ButtonVariant, Checkbox, ControlSize, IconButton, IconButtonVariant, Kit, Loader, TextArea};

use crate::run::{Event, Proposal, Run};
use crate::{AutopilotHost, begin, carry_out, conversations, sources, step};

/// The widest the page's column runs.
const MEASURE: f32 = 80.0 * space::GRID;
/// The widest what it says in the middle of the pane runs.
const SAYS: f32 = 44.0 * space::GRID;
/// The most lines the field grows to before it scrolls.
const MOST_LINES: usize = 4;
/// How tall an errand's row is.
const ERRAND: f32 = 5.0 * space::GRID;
/// How large a sender's face is.
const FACE: f32 = 3.0 * space::GRID;

/// What there is to have it look for with one press.
struct Ready {
    key: &'static str,
    title: &'static str,
    glyph: &'static Icon,
    /// What its press asks.
    asks: &'static str,
}

const ERRANDS: [Ready; 3] = [
    Ready {
        key: "autopilot-tidy",
        title: "Tidy my inbox",
        glyph: &icons::ARCHIVE,
        asks: "Tidy my inbox: what is done with can be archived, and what only informs me marked read.",
    },
    Ready {
        key: "autopilot-answers",
        title: "Find what waits for my answer",
        glyph: &icons::REPLY,
        asks: "Find the conversations where a person waits for my answer. Suggest reply for those, and nothing else.",
    },
    Ready {
        key: "autopilot-follow-ups",
        title: "Plan my follow-ups",
        glyph: &icons::CLOCK,
        asks: "Find what I need to come back to, by its deadlines and dates: suggest when each should return to my \
               inbox, and flag what matters most.",
    },
];

pub(crate) fn view<H: AutopilotHost>(host: &H, scheme: &Scheme) -> El {
    let k = &scheme.kit;
    let pane = col().key("autopilot").w_full().h_full().min_h(0.0).items_center();
    if host.assistant().offer() != Offer::Ready {
        return pane.child(unready::<H>(k));
    }
    match &host.autopilot().run {
        Run::Idle => pane.child(offers(host, scheme)).child(field(host, scheme)),
        Run::Reading(going) => {
            let count = counted(going.conversations.len(), "conversation");
            pane.child(reading::<H>(&going.errand, &count, k))
        }
        Run::Proposed(proposals) if proposals.is_empty() => {
            let says = said(k, "Nothing to suggest", "None of it seems to ask anything of you.");
            pane.child(middle(says.child(again::<H>("Start Over", k))))
        }
        Run::Proposed(proposals) => pane.child(proposed(host, proposals, scheme)).child(approval(host, k)),
        Run::Done { did, left, replies } => pane.child(done(host, [*did, *left], replies, scheme)),
        Run::Failed { errand, why } => {
            let retry = errand.clone();
            let retry = Button::new("Try Again")
                .control_size(ControlSize::Small)
                .on_press(move |host: &mut H| begin(host, &retry))
                .build(k)
                .key("autopilot-retry");
            let says = said(k, "That came to nothing", &why.to_string());
            pane.child(middle(says.child(row().gap(space::SM).child(again::<H>("Start Over", k)).child(retry))))
        }
    }
}

/// `content` in the middle of the pane, which scrolls where it is too short for it.
fn middle(content: El) -> El {
    let held = col().w_full().grow(1.0).center().px(space::LG).py(space::LG).child(content);
    col().w_full().grow(1.0).min_h(0.0).scroll(ScrollSpec::default()).child(held)
}

/// A title over a line or two, what comes after them to follow.
fn said(k: &Kit, title: &str, detail: &str) -> El {
    col().max_w(SAYS).gap(space::MD).items_center().child(
        col()
            .gap(space::XS)
            .items_center()
            .child(text(title.to_owned()).font(display::heading(k)).color(k.c.text_base).align(Align::Center))
            .child(text(detail.to_owned()).font(k.ty.ui).color(k.c.text_muted).wrap().align(Align::Center)),
    )
}

/// What the pane says while the assistant isn't set up.
fn unready<H: AutopilotHost>(k: &Kit) -> El {
    let settings = Button::new("Open Settings")
        .control_size(ControlSize::Small)
        .on_press(|host: &mut H| host.set_up_assistant())
        .build(k)
        .key("autopilot-settings");
    middle(said(k, "The assistant isn’t set up", "Choose a provider, a key and a model in Settings.").child(settings))
}

/// The button that puts it all aside to begin anew.
fn again<H: AutopilotHost>(says: &str, k: &Kit) -> El {
    Button::new(says)
        .variant(ButtonVariant::GhostMuted)
        .control_size(ControlSize::Small)
        .on_press(|host: &mut H| {
            step(host, Event::Leave);
            host.autopilot_mut().field.focused = true;
        })
        .build(k)
        .key("autopilot-again")
}

/// What it does, and the errands a press away.
fn offers<H: AutopilotHost>(host: &H, scheme: &Scheme) -> El {
    let k = &scheme.kit;
    let reads = sources(host);
    let title = reads.first().map(|source| source.title(host.store()));
    let (head, detail) = match (reads.len(), title) {
        (0, _) | (_, None) => ("Your inbox is empty", "There is nothing to go through.".to_owned()),
        (count, Some(title)) => {
            let what = match count {
                1 if host.autopilot().about.is_empty() => "the newest conversations in your inbox".to_owned(),
                1 => format!("“{title}”"),
                more => format!("the {more} things you added"),
            };
            let detail = format!(
                "Autopilot reads {what} and suggests what to do with each. Nothing happens until you approve it."
            );
            ("What should I look for?", detail)
        }
    };
    let errands = (!reads.is_empty()).then(|| {
        col().w_full().gap(space::XS).children(ERRANDS.iter().map(|errand| {
            row()
                .key(errand.key)
                .w_full()
                .h(ERRAND)
                .px(space::MD)
                .gap(space::SM + space::XS)
                .center_y()
                .radius(k.radius.md)
                .continuous_corners()
                .fill(k.c.hover)
                .hover(k.c.pressed)
                .press_scale(PRESSED)
                .motion(k.motion.control)
                .role("button")
                .label(errand.title)
                .child(icon(errand.glyph, space::MD).color(k.c.icon_muted))
                .child(text(errand.title).font(k.ty.ui_medium).color(k.c.text_base).truncate().shrink().min_w(0.0))
                .on_press(move |host: &mut H| begin(host, errand.asks))
        }))
    });
    middle(said(k, head, &detail).w_full().children(errands))
}

/// How much an errand gives under the pointer.
const PRESSED: f32 = 0.98;

/// Where the person says what to look for themselves.
fn field<H: AutopilotHost>(host: &H, scheme: &Scheme) -> El {
    let k = &scheme.kit;
    let autopilot = host.autopilot();
    let go = IconButton::new(&icons::ASK)
        .variant(IconButtonVariant::GhostMuted)
        .control_size(ControlSize::Small)
        .label("Go")
        .help("Go through the mail for this")
        .disabled(autopilot.field.text.trim().is_empty())
        .on_press(|host: &mut H| begin_typed(host))
        .build(k)
        .key("autopilot-go");
    let area = TextArea::new(&autopilot.field)
        .plain()
        .auto_grow(1, MOST_LINES)
        .width(None)
        .label("What the autopilot looks for")
        .placeholder("Or say what to look for…")
        .trailing(go)
        .on_edit(|host: &mut H| &mut host.autopilot_mut().field)
        .on_submit(|host: &mut H, _: &mut Tx| begin_typed(host))
        .on_key(|host: &mut H, event: &KeyEvent, _: &mut Tx| {
            let leaves = event.key == Key::Escape;
            if leaves {
                host.autopilot_mut().field.focused = false;
            }
            leaves
        })
        .build(k)
        .key("autopilot-field");
    let framed = surface::raised(k, col().w_full().max_w(MEASURE).px(space::SM).child(area));
    let reads = sources(host);
    let store = host.store();
    let count =
        conversations(store, reads.iter().flat_map(|it| it.found(store, format::now(), &format::zone()).messages))
            .len();
    let who = host.assistant().ready().map(|ready| ready.provider.who());
    let sends = match (count, who) {
        (0, _) | (_, None) => String::new(),
        (count, Some(who)) => format!("{} go to {who}", counted(count, "conversation")),
    };
    col()
        .w_full()
        .px(space::MD)
        .pb(space::SM)
        .gap(space::SM)
        .items_center()
        .child(framed)
        .child(text(sends).key("autopilot-sends").font(k.ty.small).color(k.c.text_faint).truncate())
}

fn begin_typed<H: AutopilotHost>(host: &mut H) {
    let typed = host.autopilot().field.text.clone();
    begin(host, &typed);
}

/// The run, while the model reads.
fn reading<H: AutopilotHost>(errand: &str, count: &str, k: &Kit) -> El {
    let stop = Button::new("Stop")
        .variant(ButtonVariant::GhostMuted)
        .control_size(ControlSize::Small)
        .on_press(|host: &mut H| step(host, Event::Leave))
        .build(k)
        .key("autopilot-stop");
    let going = row()
        .key("autopilot-reading")
        .gap(space::SM)
        .center_y()
        .role("status")
        .child(Loader::new().size(space::MD).color(k.c.icon_muted).build(k))
        .child(text(format!("Going through {count}…")).font(k.ty.ui_medium).color(k.c.text_base));
    let asked = ERRANDS.iter().find(|ready| ready.asks == errand).map_or(errand, |ready| ready.title);
    let asked = text(asked.to_owned()).font(k.ty.ui).color(k.c.text_muted).wrap().align(Align::Center);
    middle(col().max_w(SAYS).gap(space::MD).items_center().child(going).child(asked).child(stop))
}

/// What is suggested, a section to each thing to do.
fn proposed<H: AutopilotHost>(host: &H, proposals: &[Proposal], scheme: &Scheme) -> El {
    let sections = Advice::ALL.into_iter().filter_map(|advice| section(host, advice, proposals, scheme));
    page(col().w_full().gap(space::LG).children(sections))
}

fn page(content: El) -> El {
    let held = col().w_full().max_w(MEASURE).px(space::MD).py(space::MD).child(content);
    let page = col().w_full().items_center().child(held);
    col().key("autopilot-page").w_full().grow(1.0).min_h(0.0).scroll(ScrollSpec::default()).child(page)
}

/// One thing to do, and the conversations it is suggested for; none where it is for none that is
/// there still.
fn section<H: AutopilotHost>(host: &H, advice: Advice, proposals: &[Proposal], scheme: &Scheme) -> Option<El> {
    let k = &scheme.kit;
    let of: Vec<&Proposal> = (proposals.iter())
        .filter(|proposal| proposal.advice == advice && host.store().message(proposal.message).is_some())
        .collect();
    if of.is_empty() {
        return None;
    }
    let approved = of.iter().filter(|proposal| proposal.approved).count();
    let all = (advice != Advice::Reply).then(|| {
        Checkbox::new(approved == of.len())
            .indeterminate(approved > 0 && approved < of.len())
            .label(format!("All to {}", title(advice)))
            .hide_label()
            .on_toggle(move |host: &mut H| {
                let approved = host.autopilot().run.proposals().iter().any(|it| it.advice == advice && !it.approved);
                step(host, Event::ApproveAll { advice, approved });
            })
            .build(k)
            .key(format!("autopilot-all-{}", slug(advice)))
    });
    let head = row()
        .w_full()
        .px(space::SM)
        .pb(space::XS)
        .gap(space::SM)
        .center_y()
        .children(all)
        .child(icon(glyph(advice), space::MD).color(k.c.icon_muted))
        .child(text(title(advice)).font(k.ty.ui_medium).color(k.c.text_base))
        .child(text(of.len().to_string()).font(k.ty.small).color(k.c.text_faint));
    let rows = of.into_iter().filter_map(|proposal| line(host, proposal, scheme));
    Some(
        col()
            .key(format!("autopilot-{}", slug(advice)))
            .w_full()
            .role("group")
            .label(title(advice))
            .child(head)
            .children(rows),
    )
}

/// One conversation: whose it is, what it is about, and why this is suggested. A press opens it.
fn line<H: AutopilotHost>(host: &H, proposal: &Proposal, scheme: &Scheme) -> Option<El> {
    let k = &scheme.kit;
    let (id, approved) = (proposal.message, proposal.approved);
    let message = host.store().message(id)?;
    let from = &message.from;
    let initials = from.initials();
    let face =
        Face::new(&initials).tint(scheme.tint_of(&from.email)).logo(host.logo(&from.email)).size(FACE).build(scheme);
    let about = format!("{} · {}", from.display_name(), message.display_subject());
    let tick = (proposal.advice != Advice::Reply).then(|| {
        Checkbox::new(approved)
            .label(format!("{}: {about}", title(proposal.advice)))
            .hide_label()
            .on_toggle(move |host: &mut H| step(host, Event::Approve { message: id, approved: !approved }))
            .build(k)
            .key(format!("autopilot-approve-{}", id.0))
    });
    let draft = (proposal.advice == Advice::Reply).then(|| {
        Button::new("Draft Reply")
            .variant(ButtonVariant::Outline)
            .control_size(ControlSize::Small)
            .help("Have the assistant draft an answer for you to read over")
            .on_press(move |host: &mut H| host.reply(id))
            .build(k)
            .key(format!("autopilot-reply-{}", id.0))
    });
    let says = col()
        .grow(1.0)
        .min_w(0.0)
        .child(
            row()
                .w_full()
                .gap(space::SM)
                .child(
                    text(from.display_name().to_owned())
                        .font(k.ty.ui_medium)
                        .color(k.c.text_base)
                        .truncate()
                        .max_w(WHO),
                )
                .child(
                    text(message.display_subject().to_owned())
                        .font(k.ty.ui)
                        .color(k.c.text_muted)
                        .truncate()
                        .grow(1.0)
                        .min_w(0.0),
                ),
        )
        .children(
            (!proposal.why.is_empty())
                .then(|| text(proposal.why.clone()).font(k.ty.small).color(k.c.text_muted).wrap()),
        );
    let opens = row()
        .key(format!("autopilot-open-{}", id.0))
        .grow(1.0)
        .min_w(0.0)
        .gap(space::SM)
        .center_y()
        .role("button")
        .label(format!("Open {about}"))
        .child(face)
        .child(says)
        .on_press(move |host: &mut H| host.open(id));
    Some(
        row()
            .key(format!("autopilot-row-{}", id.0))
            .w_full()
            .px(space::SM)
            .py(space::SM)
            .gap(space::SM)
            .center_y()
            .radius(k.radius.md)
            .continuous_corners()
            .hover(k.c.hover)
            .motion(k.motion.control)
            .children(tick)
            .child(opens)
            .children(draft),
    )
}

/// The widest a sender's name runs before its subject.
const WHO: f32 = 20.0 * space::GRID;

/// The bar under what is suggested: the one press that does it.
fn approval<H: AutopilotHost>(host: &H, k: &Kit) -> El {
    let run = &host.autopilot().run;
    let approved = run.approved().count();
    let approvable = run.proposals().iter().any(|proposal| proposal.advice != Advice::Reply);
    let approve = approvable.then(|| {
        let says = if approved == 0 { "Approve".to_owned() } else { format!("Approve {approved}") };
        Button::new(says)
            .variant(ButtonVariant::Submit)
            .control_size(ControlSize::Small)
            .help("Do what is ticked: ⌘Z takes it back")
            .disabled(approved == 0)
            .on_press(|host: &mut H| carry_out(host))
            .build(k)
            .key("autopilot-approve")
    });
    col().w_full().items_center().child(el().w_full().h(LINE).fill(surface::hairline(k))).child(
        row()
            .w_full()
            .max_w(MEASURE)
            .px(space::MD)
            .py(space::SM)
            .gap(space::SM)
            .center_y()
            .child(again::<H>("Start Over", k))
            .child(el().grow(1.0))
            .children(approve),
    )
}

/// What came of it, `did` conversations changed and `left` as they were, and what waits for the
/// person still.
fn done<H: AutopilotHost>(host: &H, [did, left]: [usize; 2], replies: &[Proposal], scheme: &Scheme) -> El {
    let k = &scheme.kit;
    let waiting = section(host, Advice::Reply, replies, scheme);
    let left = (left > 0).then(|| format!("{} had nothing left to change.", counted(left, "conversation")));
    let says = [
        (did > 0).then(|| "Undo takes it back.".to_owned()),
        left.or_else(|| (did == 0).then(|| "Nothing was changed.".to_owned())),
        waiting.is_some().then(|| "The rest is yours to answer.".to_owned()),
    ];
    let detail = says.into_iter().flatten().collect::<Vec<_>>().join(" ");
    let says = said(
        k,
        &if did == 0 { "Done".to_owned() } else { format!("Done with {}", counted(did, "conversation")) },
        &detail,
    );
    let says = says.key("autopilot-done").role("status").child(again::<H>("Look for Something Else", k));
    match waiting {
        None => middle(says),
        Some(waiting) => page(
            col().w_full().gap(space::XL).child(col().w_full().pt(space::XL).items_center().child(says)).child(waiting),
        ),
    }
}

fn title(advice: Advice) -> &'static str {
    match advice {
        Advice::Reply => "Waiting for your answer",
        Advice::Flag => "Flag",
        Advice::Later(Snooze::LaterToday) => "Back later today",
        Advice::Later(Snooze::Tomorrow) => "Back tomorrow",
        Advice::Later(Snooze::ThisWeekend) => "Back this weekend",
        Advice::Later(Snooze::NextWeek) => "Back next week",
        Advice::Read => "Mark as read",
        Advice::Archive => "Archive",
    }
}

fn glyph(advice: Advice) -> &'static Icon {
    match advice {
        Advice::Reply => &icons::REPLY,
        Advice::Flag => &icons::FLAG,
        Advice::Later(_) => &icons::CLOCK,
        Advice::Read => &icons::MAIL,
        Advice::Archive => &icons::ARCHIVE,
    }
}

/// What `advice` is keyed by.
fn slug(advice: Advice) -> &'static str {
    match advice {
        Advice::Reply => "replies",
        Advice::Flag => "flag",
        Advice::Later(Snooze::LaterToday) => "today",
        Advice::Later(Snooze::Tomorrow) => "tomorrow",
        Advice::Later(Snooze::ThisWeekend) => "weekend",
        Advice::Later(Snooze::NextWeek) => "week",
        Advice::Read => "read",
        Advice::Archive => "archive",
    }
}

/// "1 conversation", "3 conversations".
fn counted(count: usize, what: &str) -> String {
    if count == 1 { format!("1 {what}") } else { format!("{count} {what}s") }
}
