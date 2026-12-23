//! How an element arranges the boxes in it, in a flexible row, on a grid or in a table, and what it
//! asks for as one of them.

use ore_core::document::{Axis, Columns, Cross, Justify, Length, MAX_SPAN, PictureFit, Track, TrackSize, Tracks};

use super::super::values::dimension;
use super::super::{Scale, function, number, split_outside, words};
use super::{Declared, Dimension};

/// The most columns or rows a grid names, however often it repeats them.
const MOST_TRACKS: usize = 64;

/// The lines of a grid an element stands between, along one of its axes, as declared.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Between {
    start: GridLine,
    end: GridLine,
}

/// One line of a grid, as an element names it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum GridLine {
    #[default]
    Auto,
    /// Counted from 1, or back from the last when negative.
    Line(i16),
    /// So many lines from the other.
    Span(u16),
}

impl GridLine {
    fn parse(value: &str) -> Option<Self> {
        let count = |word: &str| word.parse::<i16>().ok().filter(|line| *line != 0);
        match words(value).as_slice() {
            ["auto"] => Some(Self::Auto),
            ["span", lines] | [lines, "span"] => Some(Self::Span(count(lines)?.unsigned_abs())),
            [line] => count(line).map(Self::Line),
            _ => None,
        }
    }
}

impl Between {
    /// `start / end`, or a start alone.
    fn parse(value: &str) -> Option<Self> {
        let mut lines = split_outside(value, '/').map(GridLine::parse);
        let start = lines.next()??;
        let end = lines.next().unwrap_or(Some(GridLine::Auto))?;
        Some(Self { start, end })
    }

    /// The places between those lines on a grid that names `count` of them: `None` for one that
    /// says neither where nor how many. A grid that names none has as many as an element asks for.
    pub fn tracks(self, count: usize) -> Tracks {
        let last = i16::try_from(count).unwrap_or(i16::MAX).saturating_add(1);
        // A line counted back from the last is one counted from the first, where the last is known.
        let from_first = |line: i16| if line < 0 && count > 0 { last + 1 + line } else { line };
        let span = |lines: i16| lines.unsigned_abs().clamp(1, MAX_SPAN);
        match (self.start, self.end) {
            (GridLine::Line(start), GridLine::Line(end)) => {
                let (start, end) = (from_first(start), from_first(end));
                match (start > 0, end > 0) {
                    (true, true) => Tracks { from: Some(start.min(end)), span: span(end - start) },
                    // To the last line of a grid of as many as fit: over all of them.
                    (true, false) => Tracks { from: Some(start), span: MAX_SPAN },
                    _ => Tracks { from: Some(start), span: span(end - start) },
                }
            }
            (GridLine::Line(start), GridLine::Span(lines)) => Tracks { from: Some(from_first(start)), span: lines },
            (GridLine::Line(start), GridLine::Auto) => Tracks { from: Some(from_first(start)), span: 1 },
            (GridLine::Span(lines), GridLine::Line(end)) => {
                let from = from_first(end).saturating_sub_unsigned(lines);
                Tracks { from: Some(from).filter(|from| *from > 0), span: lines }
            }
            (GridLine::Auto, GridLine::Line(end)) => {
                Tracks { from: Some(from_first(end) - 1).filter(|n| *n > 0), span: 1 }
            }
            (GridLine::Span(lines), _) | (GridLine::Auto, GridLine::Span(lines)) => Tracks { from: None, span: lines },
            (GridLine::Auto, GridLine::Auto) => Tracks::default(),
        }
    }
}

/// The areas a grid names (`grid-template-areas`): what each of its places is called, row by row.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Areas(Vec<Vec<String>>);

impl Areas {
    /// Of the strings among `words`, each a row.
    fn of(words: &[&str]) -> Option<Self> {
        let row = |word: &&str| {
            let names = word.strip_prefix(['"', '\''])?.strip_suffix(['"', '\''])?;
            Some(names.split_ascii_whitespace().take(MOST_TRACKS).map(str::to_owned).collect())
        };
        let rows: Vec<Vec<String>> = words.iter().filter_map(row).take(MOST_TRACKS).collect();
        (!rows.is_empty()).then_some(Self(rows))
    }

    /// The columns and rows the area `name` takes up.
    pub fn place(&self, name: &str) -> Option<[Tracks; 2]> {
        let is_it = |cell: &String| cell == name;
        let top = self.0.iter().position(|row| row.iter().any(is_it))?;
        let bottom = self.0.iter().rposition(|row| row.iter().any(is_it))?;
        let left = self.0[top].iter().position(is_it)?;
        let right = self.0[top].iter().rposition(is_it)?;
        let tracks = |first: usize, last: usize| Tracks {
            from: i16::try_from(first + 1).ok(),
            span: u16::try_from(last - first + 1).unwrap_or(MAX_SPAN),
        };
        Some([tracks(left, right), tracks(top, bottom)])
    }
}

impl Declared {
    /// Applies `property`, whose value is `value` as written and `keyword` in lowercase, where it
    /// says how boxes are arranged: whether it does.
    pub(super) fn apply_arranging(&mut self, property: &str, value: &str, keyword: &str) -> bool {
        match property {
            "flex-direction" => self.axis = axis(keyword).or(self.axis),
            "flex-wrap" => self.wrap = wraps(keyword).or(self.wrap),
            "flex-flow" => {
                for word in words(keyword) {
                    self.axis = axis(word).or(self.axis);
                    self.wrap = wraps(word).or(self.wrap);
                }
            }
            "justify-content" => self.justify = justify(keyword).or(self.justify),
            "align-items" => self.cross = cross(keyword).or(self.cross),
            "justify-items" => self.across = cross(keyword).or(self.across),
            "place-items" => {
                let each: Vec<_> = words(keyword).into_iter().map(cross).collect();
                self.cross = each.first().copied().flatten().or(self.cross);
                self.across = each.last().copied().flatten().or(self.across);
            }
            "place-content" => {
                self.justify = words(keyword).last().and_then(|word| justify(word)).or(self.justify);
            }
            "align-self" | "place-self" => {
                let down = words(keyword).first().copied().unwrap_or_default();
                self.cross_self =
                    if down == "auto" { None } else { cross(keyword).or(cross(down)).or(self.cross_self) };
            }
            "gap" | "grid-gap" => {
                let each = words(keyword).into_iter().map(gap).collect::<Option<Vec<_>>>();
                match each.as_deref() {
                    Some(&[both]) => self.gap = [Some(both); 2],
                    Some(&[rows, columns]) => self.gap = [Some(rows), Some(columns)],
                    _ => {}
                }
            }
            "row-gap" | "grid-row-gap" => self.gap[0] = gap(keyword).or(self.gap[0]),
            "column-gap" | "grid-column-gap" => self.gap[1] = gap(keyword).or(self.gap[1]),
            "flex" => self.flex_shorthand(keyword),
            "flex-grow" => self.grow = part(keyword).or(self.grow),
            "flex-shrink" => self.shrink = part(keyword).or(self.shrink),
            "flex-basis" => self.basis = basis(keyword).or(self.basis),
            "order" => self.order = keyword.parse().ok().or(self.order),
            "grid-template-columns" => self.columns = columns(keyword).or(self.columns.take()),
            "grid-template-rows" => self.rows = tracks(keyword).or(self.rows.take()),
            "grid-template-areas" => self.areas = Areas::of(&words(value)),
            "grid-template" | "grid" => self.grid_template(value, keyword),
            "grid-column" => self.column = Between::parse(keyword).unwrap_or(self.column),
            "grid-row" => self.row = Between::parse(keyword).unwrap_or(self.row),
            "grid-column-start" => self.column.start = GridLine::parse(keyword).unwrap_or(self.column.start),
            "grid-column-end" => self.column.end = GridLine::parse(keyword).unwrap_or(self.column.end),
            "grid-row-start" => self.row.start = GridLine::parse(keyword).unwrap_or(self.row.start),
            "grid-row-end" => self.row.end = GridLine::parse(keyword).unwrap_or(self.row.end),
            "grid-area" => self.grid_area(value),
            "border-spacing" => {
                let each = words(keyword).into_iter().map(gap).collect::<Option<Vec<_>>>();
                match each.as_deref() {
                    Some(&[both]) => self.spacing = Some([both; 2]),
                    Some(&[across, down]) => self.spacing = Some([across, down]),
                    _ => {}
                }
            }
            "border-collapse" => {
                self.collapse = match keyword {
                    "collapse" => Some(true),
                    "separate" => Some(false),
                    _ => self.collapse,
                }
            }
            "table-layout" => {
                self.fixed = match keyword {
                    "fixed" => Some(true),
                    "auto" => Some(false),
                    _ => self.fixed,
                }
            }
            "object-fit" => {
                self.fit = match keyword {
                    "fill" => Some(PictureFit::Fill),
                    "contain" | "scale-down" => Some(PictureFit::Contain),
                    "cover" => Some(PictureFit::Cover),
                    "none" => Some(PictureFit::Own),
                    _ => self.fit,
                }
            }
            _ => return false,
        }
        true
    }

    /// `flex: grow [shrink] [basis]`, `auto` or `none`.
    fn flex_shorthand(&mut self, keyword: &str) {
        let (mut parts, mut basis) = (Vec::new(), None);
        let [grow, shrink, auto] = match keyword {
            "none" => [0.0, 0.0, 1.0],
            "auto" => [1.0, 1.0, 1.0],
            _ => {
                for word in words(keyword) {
                    match (part(word), self::basis(word)) {
                        (Some(part), _) if parts.len() < 2 => parts.push(part),
                        (_, Some(long)) if basis.is_none() => basis = Some(long),
                        _ => return,
                    }
                }
                [parts.first().copied().unwrap_or(1.0), parts.get(1).copied().unwrap_or(1.0), 0.0]
            }
        };
        let own = if auto > 0.0 { Dimension::Auto } else { Dimension::percent(0.0) };
        (self.grow, self.shrink, self.basis) = (Some(grow), Some(shrink), Some(basis.unwrap_or(own)));
    }

    /// `rows / columns`, a row's areas in quotes before its height.
    fn grid_template(&mut self, value: &str, keyword: &str) {
        let mut halves = split_outside(keyword, '/');
        let (rows, across) = (halves.next().unwrap_or_default(), halves.next());
        let areas = Areas::of(&words(split_outside(value, '/').next().unwrap_or_default()));
        let heights: Vec<&str> = words(rows).into_iter().filter(|word| !word.starts_with(['"', '\'', '['])).collect();
        self.rows = tracks(&heights.join(" "));
        self.columns = across.and_then(columns);
        self.areas = areas;
    }

    /// The name of an area, or `row-start / column-start / row-end / column-end`.
    fn grid_area(&mut self, value: &str) {
        let parts: Vec<&str> = split_outside(value, '/').map(str::trim).collect();
        if let &[name] = parts.as_slice()
            && GridLine::parse(name).is_none()
        {
            self.area = Some(name.to_owned());
            return;
        }
        let line = |place: usize| parts.get(place).and_then(|line| GridLine::parse(line)).unwrap_or_default();
        self.row = Between { start: line(0), end: line(2) };
        self.column = Between { start: line(1), end: line(3) };
    }
}

fn axis(keyword: &str) -> Option<(Axis, bool)> {
    match keyword {
        "row" => Some((Axis::Across, false)),
        "row-reverse" => Some((Axis::Across, true)),
        "column" => Some((Axis::Down, false)),
        "column-reverse" => Some((Axis::Down, true)),
        _ => None,
    }
}

fn wraps(keyword: &str) -> Option<bool> {
    match keyword {
        "wrap" | "wrap-reverse" => Some(true),
        "nowrap" => Some(false),
        _ => None,
    }
}

fn justify(keyword: &str) -> Option<Justify> {
    match keyword.trim_start_matches("safe ") {
        "flex-start" | "start" | "left" | "normal" | "stretch" => Some(Justify::Start),
        "center" => Some(Justify::Center),
        "flex-end" | "end" | "right" => Some(Justify::End),
        "space-between" => Some(Justify::Between),
        "space-around" => Some(Justify::Around),
        "space-evenly" => Some(Justify::Evenly),
        _ => None,
    }
}

fn cross(keyword: &str) -> Option<Cross> {
    match keyword.trim_start_matches("safe ") {
        "stretch" | "normal" => Some(Cross::Stretch),
        "flex-start" | "start" | "self-start" | "left" => Some(Cross::Start),
        "center" => Some(Cross::Center),
        "flex-end" | "end" | "self-end" | "right" => Some(Cross::End),
        "baseline" | "first baseline" => Some(Cross::Baseline),
        _ => None,
    }
}

fn gap(word: &str) -> Option<Dimension> {
    if word == "normal" {
        return Some(Dimension::ZERO);
    }
    dimension(word).filter(|gap| gap.is_length() && !gap.is_negative())
}

/// A part of the room a row leaves over or lacks.
fn part(word: &str) -> Option<f32> {
    number(word).filter(|part| *part >= 0.0)
}

fn basis(word: &str) -> Option<Dimension> {
    if word == "content" {
        return Some(Dimension::Auto);
    }
    dimension(word).filter(|basis| !basis.is_negative())
}

/// The columns a grid names, or as many of one width as fit.
fn columns(value: &str) -> Option<Columns> {
    if let Some((name, arguments)) = function(value)
        && name == "repeat"
        && let Some((count, track)) = arguments.split_once(',')
        && let fit @ ("auto-fill" | "auto-fit") = count.trim()
    {
        let &[track] = tracks(track)?.as_slice() else { return None };
        return Some(Columns::Repeated { track, fit: fit == "auto-fit" });
    }
    tracks(value).map(Columns::Named)
}

/// The columns or rows `value` lists: `200px 1fr repeat(2, minmax(0, 1fr))`. None for `none`.
fn tracks(value: &str) -> Option<Vec<Track>> {
    let mut all = Vec::new();
    for word in words(value).into_iter().filter(|word| *word != "none" && !word.starts_with('[')) {
        match function(word) {
            Some(("repeat", arguments)) => {
                let (count, repeated) = arguments.split_once(',')?;
                let repeated = tracks(repeated)?;
                // As many as fit, among others: one of them.
                let count = count.trim().parse().unwrap_or(1).min(MOST_TRACKS);
                (0..count).for_each(|_| all.extend(&repeated));
            }
            Some(("minmax", arguments)) => {
                let (least, most) = arguments.split_once(',')?;
                all.push(Track { least: track_size(least.trim())?, most: track_size(most.trim())? });
            }
            Some(("fit-content", most)) => {
                all.push(Track { least: TrackSize::Content, most: track_size(most.trim())? });
            }
            _ => all.push(track_size(word)?.into()),
        }
        all.truncate(MOST_TRACKS);
    }
    Some(all)
}

fn track_size(word: &str) -> Option<TrackSize> {
    if let Some(share) = word.strip_suffix("fr").and_then(number) {
        return (share >= 0.0).then(|| TrackSize::Share((share * 100.0).round().min(65_535.0) as u16));
    }
    Some(match dimension(word)? {
        Dimension::Auto | Dimension::Fit => TrackSize::Content,
        Dimension::Least => TrackSize::Least,
        Dimension::Most => TrackSize::Most,
        size => TrackSize::Length(size.length(Scale::ROOT).unwrap_or(Length::ZERO)),
    })
}
