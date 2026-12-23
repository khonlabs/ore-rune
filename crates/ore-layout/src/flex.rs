//! Boxes along a line, across the page or down it, that share the room it has (CSS Flexible Box
//! Layout).

use ore_core::document::{Axis, Cross, Extent, Flex, Frame, Justify, Length, Look, Overflow, Sides};

use crate::boxes::{Case, Edges, Size, Want, outer};
use crate::engine::{Engine, Laid, NEAR, Room, Setting};
use crate::placed::Placed;
use crate::thing::Thing;

/// One of the row's boxes.
struct Item<'d> {
    frame: &'d Frame,
    margin: Sides<f32>,
    /// Its length along the row before the row's room is shared, and what that is kept between.
    base: f32,
    least: f32,
    most: f32,
    /// What of that its frame and padding take, which never shrink.
    edges: f32,
    /// Its length along the row.
    length: f32,
    laid: Laid<'d>,
}

impl<'d> Item<'d> {
    fn look(&self) -> &'d Look {
        &self.frame.look
    }

    /// Its margins along the row, and across it.
    fn margins(&self, axis: Axis) -> [f32; 2] {
        let across = self.margin.left + self.margin.right;
        let down = self.margin.top + self.margin.bottom;
        match axis {
            Axis::Across => [across, down],
            Axis::Down => [down, across],
        }
    }

    /// How many of its margins at the start and the end along the row take what is left.
    fn autos(&self, axis: Axis) -> [bool; 2] {
        let margin = self.look().margin.map(|margin| margin.is_auto());
        match axis {
            Axis::Across => [margin.left, margin.right],
            Axis::Down => [margin.top, margin.bottom],
        }
    }
}

impl<'d> Engine<'d, '_> {
    pub fn flex(&self, flex: &'d Flex, size: Size, room: Room, setting: Setting) -> Laid<'d> {
        let look = &flex.look;
        let case = Case::of(look, size, room);
        let inner = case.room();
        let mut order: Vec<&'d Frame> = flex.items.iter().filter(|item| !item.look.is_placed()).collect();
        order.sort_by_key(|item| item.look.share.order);
        let mut content = match flex.axis {
            Axis::Across => self.across(flex, &order, inner, case.least_inside(), setting),
            Axis::Down => self.down(flex, &order, inner, case.least_inside(), setting),
        };
        for item in flex.items.iter().filter(|item| item.look.is_placed()) {
            content.placed.push(Placed { thing: Thing::Frame(item), at: [0.0; 2], setting });
        }
        let height = case.tall(content.size[1]);
        let mut laid = self.enclose(look, None, &case, height, content);
        laid.last = laid.first;
        laid
    }

    /// The row's boxes one beside another, on as many lines as they need.
    fn across(&self, flex: &Flex, order: &[&'d Frame], inner: Room, least: f32, setting: Setting) -> Laid<'d> {
        let gap = flex.gap.across.get();
        let mut lines: Vec<Vec<Item<'d>>> = Vec::new();
        let mut filled = 0.0;
        for frame in order {
            let item = self.row_item(frame, inner);
            let outer = item.length + item.margins(Axis::Across)[0];
            let fits = filled + gap + outer <= inner.width + NEAR;
            match lines.last_mut() {
                Some(line) if !(flex.wrap || self.gives && !fits && self.is_crowded(order, inner)) || fits => {
                    filled += gap + outer;
                    line.push(item);
                }
                _ => {
                    filled = outer;
                    lines.push(vec![item]);
                }
            }
        }
        let is_one = lines.len() == 1;
        let mut heights = Vec::with_capacity(lines.len());
        for line in &mut lines {
            stretch(line, inner.width, gap, Axis::Across);
            for item in line.iter_mut() {
                let size = Size { width: item.length, height: None };
                item.laid = self.lay(Thing::Frame(item.frame), size, inner, setting, None);
            }
            let (above, below) = baselines(line, flex.cross);
            let tall = line.iter().map(|item| item.laid.size[1] + item.margins(Axis::Across)[1]).fold(0.0, f32::max);
            heights.push(tall.max(above + below));
        }
        // A row as tall as its page says shares that between its lines.
        let gaps = flex.gap.down.get() * heights.len().saturating_sub(1) as f32;
        let whole = inner.height.unwrap_or(least);
        let left = whole - gaps - heights.iter().sum::<f32>();
        if is_one && inner.height.is_some() {
            heights.iter_mut().for_each(|height| *height = whole);
        } else if left > 0.0 {
            let count = heights.len() as f32;
            heights.iter_mut().for_each(|height| *height += left / count);
        }

        let is_reversed = flex.reversed != setting.is_right_to_left();
        let mut content = Laid::default();
        let mut top = 0.0;
        for (mut line, height) in lines.into_iter().zip(heights) {
            let (above, _) = baselines(&line, flex.cross);
            let places = justified(&line, inner.width, gap, flex.justify, Axis::Across);
            let tall = Room { width: inner.width, height: inner.height };
            for (item, at) in line.iter_mut().zip(places) {
                let down = self.set_across(item, flex.cross, height, above, tall, setting);
                let width = item.length;
                let left = if is_reversed { inner.width - at - width } else { at };
                content.add(std::mem::take(&mut item.laid), [left, top + down]);
            }
            top += height + flex.gap.down.get();
        }
        let gap_after = if order.is_empty() { 0.0 } else { flex.gap.down.get() };
        content.size = [inner.width, (top - gap_after).max(0.0)];
        content
    }

    /// Whether a row that must stay on one line can't, even with each of its boxes as narrow as it
    /// gets.
    fn is_crowded(&self, order: &[&'d Frame], inner: Room) -> bool {
        let least: f32 = order.iter().map(|frame| self.asks_around(Thing::Frame(frame)).least).sum();
        least > inner.width + NEAR
    }

    /// One of the boxes of a row across the page, before the row's room is shared.
    fn row_item(&self, frame: &'d Frame, inner: Room) -> Item<'d> {
        let thing = Thing::Frame(frame);
        let look = &frame.look;
        let margin = look.margin.map(|margin| margin.of(inner.width));
        let edges = Edges::of(look, inner.width).across();
        let across = |length: Length| outer(length.of(inner.width), look.sizing, edges);
        let give = |width: f32| if self.gives { width.min(inner.width - margin.left - margin.right) } else { width };
        let asked = self.asks_inside(thing);
        let set = look.width.and_then(Extent::length).map(across);
        let base = match (look.share.basis, set) {
            (Some(basis), _) => across(basis),
            (None, Some(width)) => width,
            (None, None) => self.asks(thing).most,
        };
        // No narrower than what is in it, unless it cuts that off.
        let held = if look.overflow == Overflow::Shows { asked.least.min(set.unwrap_or(f32::MAX)) } else { edges };
        let most = look.max_width.map_or(f32::MAX, across);
        let least = look.min_width.map_or(held.min(most), across);
        let most = most.max(least);
        let base = give(base);
        Item { frame, margin, base, least, most, edges, length: base.clamp(least, most), laid: Laid::default() }
    }

    /// Sets `item` across a row line `height` tall: how far down it.
    fn set_across(
        &self,
        item: &mut Item<'d>,
        cross: Cross,
        height: f32,
        above: f32,
        room: Room,
        setting: Setting,
    ) -> f32 {
        let look = item.look();
        let own = item.laid.size[1];
        let margins = item.margin.top + item.margin.bottom;
        let left = height - own - margins;
        let auto = [look.margin.top.is_auto(), look.margin.bottom.is_auto()];
        if auto != [false; 2] {
            return match auto {
                [true, true] => (left / 2.0).max(0.0),
                [true, false] => left.max(0.0),
                _ => 0.0,
            } + item.margin.top;
        }
        let cross = look.share.cross.unwrap_or(cross);
        if cross == Cross::Stretch && look.height.is_none() && left > NEAR {
            let tall = Case::of(look, Size { width: item.length, height: None }, room).tall(height);
            self.stretched(item, tall.min(height - margins), room, setting);
        }
        item.margin.top
            + match cross {
                Cross::Stretch | Cross::Start => 0.0,
                Cross::Center => left / 2.0,
                Cross::End => left,
                Cross::Baseline => above - item.margin.top - item.laid.first.unwrap_or(own),
            }
    }

    /// Makes `item` `height` tall, what is in it laid out again where it goes by that.
    fn stretched(&self, item: &mut Item<'d>, height: f32, room: Room, setting: Setting) {
        if self.may_go_again() {
            let size = Size { width: item.length, height: Some(height) };
            item.laid = self.lay(Thing::Frame(item.frame), size, room, setting, None);
        }
    }

    /// The row's boxes one under another.
    fn down(&self, flex: &Flex, order: &[&'d Frame], inner: Room, least: f32, setting: Setting) -> Laid<'d> {
        let gap = flex.gap.down.get();
        let mut items: Vec<Item<'d>> =
            order.iter().map(|frame| self.column_item(frame, flex.cross, inner, setting)).collect();
        // As tall as its page says, or as its boxes come to.
        let asked: f32 = items.iter().map(|item| item.length + item.margins(Axis::Down)[0]).sum();
        let gaps = gap * items.len().saturating_sub(1) as f32;
        let whole = inner.height.unwrap_or((asked + gaps).max(least));
        stretch(&mut items, whole, gap, Axis::Down);
        for item in &mut items {
            if (item.length - item.laid.size[1]).abs() > NEAR {
                let width = item.laid.size[0];
                if self.may_go_again() {
                    let size = Size { width, height: Some(item.length) };
                    item.laid = self.lay(Thing::Frame(item.frame), size, inner, setting, None);
                }
            }
        }
        let places = justified(&items, whole, gap, flex.justify, Axis::Down);
        let mut content = Laid::default();
        for (item, at) in items.iter_mut().zip(places) {
            let look = item.look();
            let width = item.laid.size[0];
            let left = inner.width - width - item.margin.left - item.margin.right;
            let cross = look.share.cross.unwrap_or(flex.cross);
            let from = match ([look.margin.left.is_auto(), look.margin.right.is_auto()], cross) {
                ([true, true], _) | ([false, false], Cross::Center) => left / 2.0,
                ([true, false], _) | ([false, false], Cross::End) => left,
                _ => 0.0,
            };
            let from = if setting.is_right_to_left() { left - from } else { from };
            let top = if flex.reversed { whole - at - item.length } else { at };
            content.add(std::mem::take(&mut item.laid), [from + item.margin.left, top]);
        }
        content.size = [inner.width, whole];
        content
    }

    /// One of the boxes of a row down the page, laid out as wide as it is.
    fn column_item(&self, frame: &'d Frame, cross: Cross, inner: Room, setting: Setting) -> Item<'d> {
        let thing = Thing::Frame(frame);
        let look = &frame.look;
        let margin = look.margin.map(|margin| margin.of(inner.width));
        let free = inner.width - margin.left - margin.right;
        let fills = look.share.cross.unwrap_or(cross) == Cross::Stretch
            && !look.margin.left.is_auto()
            && !look.margin.right.is_auto();
        let width = self.width(thing, inner, free, if fills { Want::Fill } else { Want::Fit });
        let laid = self.lay(thing, Size { width, height: None }, inner, setting, None);
        let edges = Edges::of(look, inner.width).down();
        let down = |length: Length| {
            let height = length.fixed().or_else(|| inner.height.map(|height| length.of(height)));
            height.map(|height| outer(height, look.sizing, edges))
        };
        let own = laid.size[1];
        // No shorter than what is in it, unless it cuts that off.
        let held = if look.overflow == Overflow::Shows { own } else { edges };
        let most = look.max_height.and_then(down).unwrap_or(f32::MAX);
        let least = look.min_height.and_then(down).unwrap_or(held.min(most));
        let most = most.max(least);
        let base = look.share.basis.and_then(down).unwrap_or(own);
        Item { frame, margin, base, least, most, edges, length: base.clamp(least, most), laid }
    }
}

/// Shares the `whole` of a line between `items`: what it leaves over by how much each grows, or what
/// it lacks by how much each shrinks (CSS Flexbox §9.7).
fn stretch(items: &mut [Item<'_>], whole: f32, gap: f32, axis: Axis) {
    let around: f32 =
        items.iter().map(|item| item.margins(axis)[0]).sum::<f32>() + gap * items.len().saturating_sub(1) as f32;
    let room = whole - around;
    let grows = items.iter().map(|item| item.length).sum::<f32>() < room;
    let weight = |item: &Item<'_>| {
        let share = item.frame.look.share;
        if grows { f32::from(share.grow) } else { f32::from(share.shrink) * (item.base - item.edges).max(0.0) }
    };
    let part = |item: &Item<'_>| {
        let share = item.frame.look.share;
        f32::from(if grows { share.grow } else { share.shrink }) / 100.0
    };
    let mut frozen: Vec<bool> = items
        .iter()
        .map(|item| weight(item) == 0.0 || if grows { item.base > item.length } else { item.base < item.length })
        .collect();
    let free = |items: &[Item<'_>], frozen: &[bool]| {
        let taken = items.iter().zip(frozen).map(|(item, frozen)| if *frozen { item.length } else { item.base });
        room - taken.sum::<f32>()
    };
    let first = free(items, &frozen);
    while frozen.contains(&false) {
        let mut left = free(items, &frozen);
        let open = || items.iter().zip(&frozen).filter(|(_, frozen)| !**frozen).map(|(item, _)| item);
        // Boxes that ask for less than all of it together get no more than they ask for.
        let parts: f32 = open().map(part).sum();
        if parts < 1.0 && (first * parts).abs() < left.abs() {
            left = first * parts;
        }
        let weights: f32 = open().map(weight).sum();
        let mut over = 0.0;
        let targets: Vec<Option<(f32, f32)>> = items
            .iter()
            .zip(&frozen)
            .map(|(item, frozen)| {
                (!frozen).then(|| {
                    let target = item.base + left * weight(item) / weights;
                    let kept = target.clamp(item.least, item.most);
                    over += kept - target;
                    (target, kept)
                })
            })
            .collect();
        for ((item, frozen), target) in items.iter_mut().zip(&mut frozen).zip(targets) {
            let Some((target, kept)) = target else { continue };
            item.length = kept;
            // Those kept from where they would go are done; all are once nothing is over.
            *frozen = if over > NEAR {
                kept > target
            } else if over < -NEAR {
                kept < target
            } else {
                true
            };
        }
    }
}

/// Where each of `items` starts along a line `whole` long.
fn justified(items: &[Item<'_>], whole: f32, gap: f32, justify: Justify, axis: Axis) -> Vec<f32> {
    let lengths: f32 = items.iter().map(|item| item.length + item.margins(axis)[0]).sum();
    let left = whole - lengths - gap * items.len().saturating_sub(1) as f32;
    let autos = items.iter().flat_map(|item| item.autos(axis)).filter(|auto| *auto).count();
    let auto = if autos > 0 { left.max(0.0) / autos as f32 } else { 0.0 };
    let count = items.len() as f32;
    let (first, between) = match justify {
        _ if autos > 0 => (0.0, 0.0),
        Justify::Start => (0.0, 0.0),
        Justify::Center => (left / 2.0, 0.0),
        Justify::End => (left, 0.0),
        _ if left <= 0.0 => (0.0, 0.0),
        Justify::Between if items.len() > 1 => (0.0, left / (count - 1.0)),
        Justify::Between => (0.0, 0.0),
        Justify::Around => (left / count / 2.0, left / count),
        Justify::Evenly => (left / (count + 1.0), left / (count + 1.0)),
    };
    let mut next = first;
    items
        .iter()
        .map(|item| {
            let [before, after] = item.autos(axis).map(|is_auto| if is_auto { auto } else { 0.0 });
            let start = match axis {
                Axis::Across => item.margin.left,
                Axis::Down => item.margin.top,
            };
            let at = next + before + start;
            next += before + after + item.length + item.margins(axis)[0] + gap + between;
            at
        })
        .collect()
}

/// How far the boxes of `line` that stand by their first lines of text reach above those and below.
fn baselines(line: &[Item<'_>], cross: Cross) -> (f32, f32) {
    let by_line = line.iter().filter(|item| item.look().share.cross.unwrap_or(cross) == Cross::Baseline);
    by_line.fold((0.0, 0.0), |(above, below), item| {
        let height = item.laid.size[1];
        let first = item.laid.first.unwrap_or(height);
        (f32::max(above, item.margin.top + first), f32::max(below, height - first + item.margin.bottom))
    })
}
