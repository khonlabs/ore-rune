//! The hero: the one number the page is about, how much of the scope waits to be read and from
//! how many people, beside the week's mail as a chart, then the counts of what the scope holds.
//! One line of it across a wide page; the counts step under the figure where the page is narrow.

use std::f32::consts::PI;

use ore_core::glance::{Days, Glance};
use ore_ui::{Scheme, display, icons, space, surface};
use rune::{El, Gradient, Icon, col, el, icon, row, text};
use rune_kit::Kit;

use crate::{OverviewHost, week};

/// How far the glow behind the figure reaches, and how strong it is where it starts.
const GLOW: f32 = 56.0 * space::GRID;
const GLOW_STRENGTH: f32 = 0.26;

/// The mark that says nothing waits, and the disc it stands on.
const MARK: f32 = 3.0 * space::GRID;
const MARK_DISC: f32 = 8.0 * space::GRID;

/// How tall the rule between two counts is.
const RULE: f32 = 4.0 * space::GRID;
/// The narrowest the figure's side and the counts' get before one steps under the other.
const FIGURE_LEAST: f32 = 44.0 * space::GRID;
const COUNTS_LEAST: f32 = 40.0 * space::GRID;

pub(crate) fn view<H: OverviewHost>(host: &H, glance: &Glance, days: Days, scheme: &Scheme) -> El {
    let k = &scheme.kit;
    let title = host.store().title(host.scope());
    let place =
        text(title.to_uppercase()).key("overview-where").font(display::eyebrow(k)).color(k.c.text_muted).truncate();
    let figure = if glance.is_caught_up() { caught_up(k) } else { waiting(glance, scheme) };
    let says = col().grow(1.0).min_w(0.0).gap(space::SM).child(place).child(figure);
    let leading = row()
        .grow(1.0)
        .flex_basis(FIGURE_LEAST)
        .min_w(0.0)
        .gap(space::LG)
        .items_end()
        .child(says)
        .child(week::view(glance, days, scheme));
    let rule = || el().w(1.0).h(RULE).fill(surface::hairline(k)).a11y_hidden();
    let counts = row()
        .key("overview-counts")
        .grow(1.0)
        .flex_basis(COUNTS_LEAST)
        .min_w(0.0)
        .center_y()
        .child(count(k, "overview-today", &icons::CLOCK, glance.today(), "Today"))
        .child(rule())
        .child(count(k, "overview-flagged", &icons::FLAG, glance.flagged, "Flagged"))
        .child(rule())
        .child(count(k, "overview-files", &icons::PAPERCLIP, glance.with_files, "With files"))
        .child(rule())
        .child(count(k, "overview-total", &icons::MAIL, glance.total, "Messages"));
    // The signal glows out of the corner the figure stands in, while anything waits.
    let [warm, cool] = scheme.ring;
    let glow = if glance.is_caught_up() { k.c.text_faint } else { warm };
    let card = row()
        .key("overview-hero")
        .w_full()
        .padding(space::LG)
        .gap(space::LG)
        .flex_wrap()
        .items_end()
        .child(leading)
        .child(counts);
    surface::card(k, card).radius(k.radius.lg).radial_gradient(
        [0.0, 0.0],
        GLOW,
        [(0.0, k.alpha(glow, GLOW_STRENGTH)), (0.55, k.alpha(cool, GLOW_STRENGTH / 3.0)), (1.0, k.alpha(cool, 0.0))],
    )
}

/// The figure, in the signal's own colours, beside what it counts and who it is from.
fn waiting(glance: &Glance, scheme: &Scheme) -> El {
    let k = &scheme.kit;
    let [top, foot] = scheme.ring;
    let figure = text(glance.unread.to_string())
        .key("overview-unread")
        .font(display::hero(k))
        .color(top)
        .text_gradient(Gradient::linear(PI, [(0.0, top), (1.0, foot)]));
    let from = match glance.writers.len() {
        1 => "from 1 person".to_owned(),
        people => format!("from {people} people"),
    };
    let says = col()
        .pb(space::SM)
        .child(text("unread".to_owned()).font(display::figure(k)).color(k.c.text_base))
        .child(text(from).key("overview-from").font(k.ty.ui).color(k.c.text_muted).truncate());
    row().w_full().gap(space::MD).items_end().child(figure).child(says.grow(1.0).min_w(0.0))
}

/// That nothing waits, beside a mark that says so before the words do.
fn caught_up(k: &Kit) -> El {
    let mark = el()
        .size(MARK_DISC, MARK_DISC)
        .radius(MARK_DISC / 2.0)
        .fill(k.c.layer_02)
        .center()
        .a11y_hidden()
        .child(icon(&icons::CHECK, MARK).color(k.c.icon_base));
    let says = col()
        .child(text("All caught up".to_owned()).key("overview-caught-up").font(display::figure(k)).color(k.c.text_base))
        .child(text("Nothing here waits to be read".to_owned()).font(k.ty.ui).color(k.c.text_muted).truncate());
    row().w_full().gap(space::MD).center_y().child(mark).child(says.grow(1.0).min_w(0.0))
}

/// One count of the scope's mail: the figure over what it counts, a glyph beside that.
fn count(k: &Kit, key: &'static str, glyph: &'static Icon, count: usize, counts: &str) -> El {
    let label = row()
        .gap(space::XS)
        .center_y()
        .child(icon(glyph, 12.0).color(k.c.icon_faint))
        .child(text(counts.to_owned()).font(k.ty.small).color(k.c.text_muted).truncate());
    col()
        .key(key)
        .grow(1.0)
        .flex_basis(0.0)
        .min_w(0.0)
        .px(space::MD)
        .gap(space::XS)
        .label(format!("{count} {counts}"))
        .child(text(count.to_string()).font(display::figure(k)).color(k.c.text_base))
        .child(label)
}
