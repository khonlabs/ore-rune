//! The rail down the window's leading edge, beside the page: the window's way about. On it floats
//! the dock, a place for each view across the accounts ([`sidebar::places`]), then the mailboxes,
//! which call the sidebar up over the page where every account's own are, then the calendar. The
//! one the window shows is in ink. At the rail's foot, quiet: the way to add an account, and the
//! gear that opens Settings.

use ore_feature_accounts as accounts;
use ore_feature_outbox as outbox;
use ore_feature_settings as settings;
use ore_feature_sidebar as sidebar;
use ore_ui::{Scheme, icons, space, surface, widgets};
use rune::{El, col, el};
use rune_kit::Kit;

use super::room;
use crate::App;
use crate::app::Half;

/// How wide the rail is: the dock and the room round it, on the 8 pt grid.
pub(super) const WIDTH: f32 = surface::DOCK + space::LG;

/// The rail: the dock in the middle of what the window's controls leave of it, `lights` points
/// down from its top on a Mac, and the quiet buttons at its foot. Where nothing is, it drags the
/// window, as a title bar does.
pub(super) fn view(s: &App, scheme: &Scheme, lights: f32) -> El {
    let k = &scheme.kit;
    let mail = s.half == Half::Mail;
    let places = col()
        .children(sidebar::places(s, scheme, mail))
        .child(rule(k))
        .child(mailboxes(s, scheme))
        .child(rule(k))
        .child(calendar(s, k));
    let dock = surface::dock(k, places).key("dock").role("toolbar").label("Places");
    let foot = col()
        .key("rail-foot")
        .gap(space::XS)
        .items_center()
        .child(accounts::button::<App>(scheme))
        .child(settings::button::<App>(scheme));
    let room = || el().grow(1.0).min_h(space::SM).a11y_hidden();
    col()
        .key("rail")
        .w(WIDTH)
        .h_full()
        .min_h(0.0)
        .pt(lights)
        .pb(space::MD)
        .items_center()
        .window_drag()
        .child(room())
        .child(dock)
        .child(room())
        .child(foot)
}

/// What the place of the accounts' own mailboxes is called, and what while something waits there.
const MAILBOXES: &str = "Mailboxes";
pub(crate) const MAILBOXES_WAITING: &str = "Mailboxes, something waits";

/// A hairline between the dock's kinds of place.
fn rule(k: &Kit) -> El {
    el().w(space::LG).h(surface::LINE).my(space::XS).fill(surface::hairline(k)).a11y_hidden()
}

/// The place of every account's own mailboxes: the sidebar, called up over the page and sent
/// away again; from the calendar, the mail as it was left, its sidebar called up. In ink while
/// the open scope is one of them, and marked while something waits in the sidebar that the dock
/// doesn't show: an account that asks for the person, mail in the Outbox, or a newer Ore.
fn mailboxes(s: &App, scheme: &Scheme) -> El {
    let k = &scheme.kit;
    let shown = s.half == Half::Mail && !sidebar::has_place(s.scope);
    let waits =
        sidebar::waits(s) || !outbox::waiting(&s.store).is_empty() || settings::update_button(s, scheme).is_some();
    // The dot at its corner is for the eye; its name carries it for assistive technology.
    let name = if waits { MAILBOXES_WAITING } else { MAILBOXES };
    let button = widgets::place(&icons::FOLDER, MAILBOXES, shown)
        .label(name)
        .on_press(|s: &mut App| {
            if s.half == Half::Mail {
                room::toggle(s);
            } else {
                s.show_half(Half::Mail);
                room::show(s);
            }
        })
        .build(k)
        .key("place-mailboxes");
    widgets::marked(k, button, waits).key("place-mailboxes-marked")
}

/// The calendar's place, in ink while the window shows it.
fn calendar(s: &App, k: &Kit) -> El {
    let shown = s.half == Half::Calendar;
    widgets::place(&icons::CALENDAR, Half::Calendar.title(), shown)
        .on_press(|s: &mut App| s.show_half(Half::Calendar))
        .build(k)
        .key("place-calendar")
}
