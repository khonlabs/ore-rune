//! The picture the person picked in a message, as Gmail offers to change one: a ring round it, a handle at
//! each corner to pull it larger or smaller by, and under it the sizes it can be, and a way to take it
//! out. It is picked by a press on it, or by selecting it with the keyboard, and is so for as long as it
//! alone is what the message has selected ([`Writing::picked`]): there is nothing else to keep in step.
//!
//! They lie over the message where its layout put the picture, so they scroll with it.

use ore_ui::{Scheme, space, surface};
use rune::{Align, Cursor, Cx, Drag, El, InputPress, Phase, Side, Tx, el, row};
use rune_kit::{Button, ButtonVariant, ControlSize, Kit};

use crate::ComposerHost;
use crate::dock::{ComposerId, Seat};
use crate::fields;
use crate::pictures::{best_fit, shown_size, within};
use crate::writing::{Field, Picked, Writing};

/// How wide and tall a picture is at the most at Small, in points.
const SMALL: u32 = 160;
/// How narrow a picture can be pulled, in points: its handles still stand apart.
const LEAST: f32 = 4.0 * space::SM;
/// The line round the picture picked.
const RING: f32 = 2.0;
/// How wide and tall a handle is seen, and how much room there is to take hold of it.
const HANDLE: f32 = space::SM;
const HOLD: f32 = 2.0 * HANDLE;

/// A corner of a picture: whether it is on its right, and at its foot.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Corner {
    right: bool,
    foot: bool,
}

impl Corner {
    const ALL: [Self; 4] = [
        Self { right: false, foot: false },
        Self { right: true, foot: false },
        Self { right: false, foot: true },
        Self { right: true, foot: true },
    ];

    fn name(self) -> &'static str {
        match (self.foot, self.right) {
            (false, false) => "top-left",
            (false, true) => "top-right",
            (true, false) => "bottom-left",
            (true, true) => "bottom-right",
        }
    }

    fn cursor(self) -> Cursor {
        if self.right == self.foot { Cursor::ResizeNwse } else { Cursor::ResizeNesw }
    }

    /// How much wider a picture `width` by `height` is pulled by this corner going `x` across and `y` down: as
    /// far as that is along the line from its middle to the corner, for it to keep its shape.
    fn widens(self, [width, height]: [f32; 2], [x, y]: [f32; 2]) -> f32 {
        let across = if self.right { x } else { -x };
        let down = if self.foot { y } else { -y };
        width * (across * width + down * height) / (width * width + height * height)
    }
}

/// Whether the person holds the picture picked by a corner, to give it another size.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) enum Sizing {
    #[default]
    Still,
    /// It showed `from` wide and tall as they took hold of it, and shows `width` wide now.
    Held { from: [f32; 2], width: f32 },
}

/// What the person does with a corner.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Event {
    /// They took hold of it, the picture showing so wide and tall.
    Took([f32; 2]),
    /// It is so far across and down from where they did, in a message `column` wide.
    Pulled { corner: Corner, by: [f32; 2], column: f32 },
    /// They let go of it.
    LetGo,
    /// The pull came to nothing: Escape, say.
    Cancelled,
}

impl Sizing {
    /// How wide the picture held shows meanwhile.
    pub(crate) fn width(&self) -> Option<f32> {
        match self {
            Self::Still => None,
            Self::Held { width, .. } => Some(*width),
        }
    }

    /// Moves on by `event`. Gives how wide the picture is to be from then on, once they let go of it
    /// having pulled it anywhere.
    fn step(&mut self, event: Event) -> Option<u32> {
        match (*self, event) {
            (_, Event::Took(from)) => {
                *self = Self::Held { from, width: from[0] };
                None
            }
            (Self::Held { from, .. }, Event::Pulled { corner, by, column }) => {
                let width = from[0] + corner.widens(from, by);
                *self = Self::Held { from, width: width.clamp(LEAST.min(from[0]), column.max(from[0])).round() };
                None
            }
            (Self::Held { from, width }, Event::LetGo) => {
                *self = Self::Still;
                ((width - from[0]).abs() >= 1.0).then_some(width as u32)
            }
            (Self::Held { .. }, Event::Cancelled) => {
                *self = Self::Still;
                None
            }
            (Self::Still, Event::Pulled { .. } | Event::LetGo | Event::Cancelled) => None,
        }
    }
}

/// `message`, the element of what composer `id` writes, with what goes round the picture picked in it.
pub(crate) fn over<H: ComposerHost>(message: El, id: ComposerId, writing: &Writing, scheme: &Scheme) -> El {
    let round = writing.picked().filter(|_| writing.holds_still()).map(|_| {
        let scheme = scheme.clone();
        // The picture takes its size at once, as words do: what goes round it glides nowhere either.
        writing
            .round
            .view(id.key("picked-over"), move |host: &H, cx: &mut Cx<H>| {
                round(host, id, &scheme, cx).unwrap_or_else(el)
            })
            .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
            .instant_changes()
    });
    el().key(id.key("words")).w_full().child(message).children(round)
}

/// What goes round the picture picked in composer `id`'s message: nothing while the keyboard is elsewhere.
fn round<H: ComposerHost>(host: &H, id: ComposerId, scheme: &Scheme, cx: &mut Cx<H>) -> Option<El> {
    let k = &scheme.kit;
    let writing = host.dock().writing(id)?;
    let picked = writing.picked()?;
    let column = writing.column?;
    // In the corner the message scrolls by itself, over the composer's foot; in a conversation the window
    // does for the page that scrolls it, which ends where the window does.
    let page = (host.dock().composer(id)?.seat == Seat::Corner).then(|| id.key("page"));
    // Asked for together: one asked for only once another has come would be answered a change later.
    let words = cx.window_layout(&id.key("words"));
    let selected = cx.field_selection_bounds(&id.key(fields::key(Field::Body)));
    let sheet = page.as_deref().map_or_else(|| Some(cx.visible_viewport()), |page| cx.window_layout(page));
    let ([left, top, ..], [x, y, _, height], [_, ceiling, _, tall]) = (words?, selected?, sheet?);
    let width = writing.sizing.width().or(picked.width.map(|width| width as f32));
    let shown = shown_size(picked.own, width, column);
    // Its line may be taller than it is, a taller one standing there too, but goes no lower.
    let at = [x - left, y - top + height - shown[1]];
    let ring = el()
        .key(id.key("picked"))
        .absolute(at[0], at[1])
        .size(shown[0], shown[1])
        .outline(RING, 0.0, k.c.border_focus)
        .children(Corner::ALL.map(|corner| handle::<H>(id, corner, shown, column, k)));
    if writing.sizing != Sizing::Still {
        return Some(el().w_full().h_full().child(ring));
    }
    let (foot, floor) = (y + height, ceiling + tall);
    let bar = Lies::of([foot - shown[1], foot], [ceiling, floor]).map(|lies| {
        let (beside, side) = match lies {
            Lies::Under => ("picked", Side::Bottom),
            Lies::Within => ("picked-seen", Side::Top),
            Lies::Above => ("picked", Side::Top),
        };
        let bar = bar::<H>(id, &picked, k).anchored(id.key(beside), side, Align::Center, space::SM);
        match page {
            Some(page) => bar.anchored_in(page),
            None => bar,
        }
    });
    let seen_to = shown[1] - (foot - floor).max(0.0);
    let seen_to = el().key(id.key("picked-seen")).absolute(0.0, seen_to).size(shown[0], 0.0);
    Some(el().w_full().h_full().child(ring.child(seen_to)).children(bar))
}

/// Where the bar of a picture picked lies, for all of it to be seen.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Lies {
    /// Under the picture, as in Gmail.
    Under,
    /// On the picture, at the foot of what is seen of it: there is no room under that.
    Within,
    /// Over the picture, which is too small to lie on.
    Above,
}

impl Lies {
    /// The room the bar takes, with that round it.
    const ROOM: f32 = surface::CLUSTER + 2.0 * space::SM;

    /// Where it lies for a picture from `top` to `foot`, on a page seen from `ceiling` to `floor`: nowhere
    /// while the picture is all under that.
    fn of([top, foot]: [f32; 2], [ceiling, floor]: [f32; 2]) -> Option<Self> {
        if top >= floor {
            None
        } else if foot + Self::ROOM <= floor {
            Some(Self::Under)
        } else if foot.min(floor) - top.max(ceiling) >= Self::ROOM {
            Some(Self::Within)
        } else {
            Some(Self::Above)
        }
    }
}

/// The handle at `corner` of the picture picked, which shows `shown` wide and tall.
fn handle<H: ComposerHost>(id: ComposerId, corner: Corner, shown: [f32; 2], column: f32, k: &Kit) -> El {
    let at = |far: bool, side: f32| if far { side - HOLD / 2.0 } else { -HOLD / 2.0 };
    let dot = el().size(HANDLE, HANDLE).radius(HANDLE / 2.0).fill(k.c.bg_accent).border(surface::LINE, k.c.knob_on);
    el().key(id.key(&format!("picked-{}", corner.name())))
        .absolute(at(corner.right, shown[0]), at(corner.foot, shown[1]))
        .size(HOLD, HOLD)
        .center()
        .cursor(corner.cursor())
        .child(dot)
        .on_drag(move |host: &mut H, drag: &mut Drag, tx: &mut Tx| {
            let event = match drag.phase {
                Phase::Down => Event::Took(shown),
                Phase::Move => Event::Pulled { corner, by: [drag.dx, drag.dy], column },
                Phase::Up if drag.cancelled() => Event::Cancelled,
                Phase::Up => Event::LetGo,
            };
            let Some(writing) = host.dock_mut().writing_mut(id) else { return };
            if let Some(width) = writing.sizing.step(event) {
                writing.resize_picked(Some(width), tx.clock());
            }
        })
}

/// The sizes the picture picked can be, and what takes it out: those that would make it larger than
/// it is are left out.
fn bar<H: ComposerHost>(id: ComposerId, picked: &Picked, k: &Kit) -> El {
    let button = |name: &str, label: &str, pressed: Option<bool>| {
        let button = Button::new(label).variant(ButtonVariant::GhostMuted).control_size(ControlSize::Small);
        let button = match pressed {
            Some(pressed) => button.pressed(pressed),
            None => button,
        };
        (id.key(&format!("picture-{name}")), button)
    };
    let sized = |name: &str, label: &str, width: Option<u32>| {
        let (key, button) = button(name, label, Some(picked.width == width));
        button
            .on_press(move |host: &mut H, tx: &mut Tx| {
                if let Some(writing) = host.dock_mut().writing_mut(id) {
                    writing.resize_picked(width, tx.clock());
                }
            })
            .build(k)
            .key(key)
    };
    let small = within(picked.own, SMALL).map(|width| sized("small", "Small", Some(width)));
    let best = best_fit(picked.own).map(|width| sized("best-fit", "Best Fit", Some(width)));
    let (key, remove) = button("remove", "Remove", None);
    let remove = remove
        .on_press(move |host: &mut H, tx: &mut Tx| {
            if let Some(writing) = host.dock_mut().writing_mut(id) {
                writing.remove_picked(tx.clock());
            }
        })
        .build(k)
        .key(key);
    let controls = row()
        .gap(space::XS)
        .children(small)
        .children(best)
        .child(sized("original", "Original Size", None))
        .child(el().w(surface::LINE).h(space::MD).fill(k.c.border_muted))
        .child(remove);
    surface::cluster(k, controls).key(id.key("picture-bar"))
}

/// Picks the picture of composer `id`'s message pressed on, if one is: false for the press to do what it
/// does among words.
pub(crate) fn pressed<H: ComposerHost>(host: &mut H, id: ComposerId, press: &InputPress) -> bool {
    let mods = press.mods();
    let Some(at) = press.glyph_offset().filter(|_| !(mods.shift || mods.cmd || mods.ctrl)) else { return false };
    if !host.dock_mut().writing_mut(id).is_some_and(|writing| writing.pick(at)) {
        return false;
    }
    if host.dock().front() != Some(id) {
        host.dock_mut().bring_forward(id);
    }
    true
}

#[cfg(test)]
mod tests;
