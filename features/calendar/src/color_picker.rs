//! Colours as dots to pick one from, the picked one ringed: an event's colour in its editor, a
//! calendar's in its settings. A colour of the calendar's own can lead those of its service's
//! palette. Each dot is as big a target as a small control and says its name on hover and to a
//! screen reader, the one the service's own pages give it ("Graphite"); the dots wrap onto as many
//! lines as the width takes.

use std::rc::Rc;

use ore_calendar::calendar::PaletteColor;
use ore_ui::space;
use rune::{Color, El, el, row};
use rune_kit::Kit;

use crate::look::swatch_tint;

/// How big each dot's target is: as big as a small control.
const TARGET: f32 = space::LG;
/// How big a dot is.
const DOT: f32 = space::MD;
/// How wide the ring around the picked dot is. It fills room its target keeps around every dot,
/// so picking one moves none.
const RING: f32 = 2.0;

/// What pressing a colour does with what it stands for: its id in the palette, or none for the
/// colour leading them.
type Pick<H> = Rc<dyn Fn(&mut H, Option<&str>)>;

/// The colours of a palette to pick one from, led by a colour of the calendar's own when there
/// is one.
pub(crate) struct ColorPicker<'a, H> {
    key: &'a str,
    lead: Option<(Color, &'static str)>,
    palette: Vec<PaletteColor<'a>>,
    picked: Option<&'a str>,
    pick: Option<Pick<H>>,
}

impl<'a, H: 'static> ColorPicker<'a, H> {
    /// `palette`'s colours, the one `picked` by its id ringed (none: the one leading them). Keyed
    /// `{key}-colors`, each dot `{key}-color-{id}`.
    pub(crate) fn new(key: &'a str, palette: Vec<PaletteColor<'a>>, picked: Option<&'a str>) -> Self {
        Self { key, lead: None, palette, picked, pick: None }
    }

    /// Leads the palette's colours with `tint`, named `name`: the calendar's own colour, which
    /// none of the palette's stands for. Keyed `{key}-color-own`.
    pub(crate) fn lead(mut self, tint: Color, name: &'static str) -> Self {
        self.lead = Some((tint, name));
        self
    }

    /// What pressing a colour does. Without it they show dimmed, not to be picked.
    pub(crate) fn on_pick(mut self, pick: impl Fn(&mut H, Option<&str>) + 'static) -> Self {
        self.pick = Some(Rc::new(pick));
        self
    }

    pub(crate) fn build(self, k: &Kit) -> El {
        let lead = self.lead.map(|(tint, name)| self.dot(k, None, tint, name.to_owned()));
        let palette = self.palette.iter().filter_map(|&PaletteColor { id, swatch, name }| {
            let tint = swatch_tint(swatch, k.dark)?;
            let name = name.map_or_else(|| format!("Color {id}"), str::to_owned);
            Some(self.dot(k, Some(id), tint, name))
        });
        let dots: Vec<El> = lead.into_iter().chain(palette).collect();
        row()
            .key(format!("{}-colors", self.key))
            .role("radiogroup")
            .label("Color")
            .focus_group()
            .w_full()
            .flex_wrap()
            .children(dots)
    }

    /// The dot of `tint`, named `name`, standing for `id`.
    fn dot(&self, k: &Kit, id: Option<&str>, tint: Color, name: String) -> El {
        let chosen = id == self.picked;
        let mut dot = el().size(DOT, DOT).radius(DOT / 2.0).fill(tint);
        if chosen {
            dot = dot.outline(RING, 0.0, k.c.text_base);
        }
        let target = el()
            .key(format!("{}-color-{}", self.key, id.unwrap_or("own")))
            .size(TARGET, TARGET)
            .radius(TARGET / 2.0)
            .center()
            .role("radio")
            .label(name.clone())
            .help(name)
            .checked(chosen)
            .child(dot);
        let Some(pick) = self.pick.clone() else { return k.disabled_dim(target.disabled(true), true) };
        let id = id.map(str::to_owned);
        k.interactive(target.focusable(true)).on_press(move |host: &mut H| pick(host, id.as_deref()))
    }
}

#[cfg(test)]
mod tests;
