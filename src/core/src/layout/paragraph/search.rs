//! The break search: the stops of least total cost at which a [`Paragraph`] breaks into rows no
//! wider than the line, and where each row goes by the indentation attributes of the stop before
//! it (MathML 3, 3.2.5.2.3).

use std::collections::{HashMap, HashSet};

use super::{Anchor, Built, EMPTINESS, OVERFLOW, Paragraph, ROW_COST, Row, SLOP};
use crate::geometry::Point;
use crate::layout::Engine;
use crate::layout::lines::IndentAlign;

/// How many stops back from the farthest a row can reach are tried as its end. Fuller rows cost
/// less, so the best is among the nearest, and the search stays linear in the formula however
/// wide the line.
const WINDOW: usize = 48;

impl Paragraph {
    /// Breaks the row into rows no wider than `limit`, the first no wider than `first`, and places
    /// each by the indentation attributes of the stop before it.
    ///
    /// The breaks are those of least total cost: every forced break, and between them the cheapest
    /// stops that leave no row too wide. A row is too wide only when it is a single stretch between
    /// two stops that is wider than the line; it then gives up its indentation and overflows.
    /// `auto` is what `indentalign="auto"` means here: the alignment, and the indentation of rows
    /// after the first. `stack` has the font's ascent, descent and leading, with which an
    /// `indenttarget` is found only on a row above.
    pub(crate) fn rows(&self, limit: f64, first: f64, auto: (IndentAlign, f64), stack: Option<(f64, f64, f64)>, engine: &mut Engine) -> Vec<Row> {
        let mut search = Search::new(self, limit, first, auto, false);
        search.choose(engine);
        search.build(stack, engine)
    }

    /// As `rows`, but centered and right-aligned rows align within the widest row rather than the
    /// line, as a part that wraps inside a fraction or an enclosure does.
    pub(crate) fn rows_tight(&self, limit: f64, first: f64, auto: (IndentAlign, f64), stack: Option<(f64, f64, f64)>, engine: &mut Engine) -> Vec<Row> {
        let mut search = Search::new(self, limit, first, auto, true);
        search.choose(engine);
        search.build(stack, engine)
    }
}

/// The search for the best breaks, and the placement of the rows they make.
struct Search<'p> {
    p: &'p Paragraph,
    limit: f64,
    first: f64,
    auto: (IndentAlign, f64),
    /// Centered and right-aligned rows align within the widest row, not the line.
    tight: bool,
    best: Vec<f64>,
    previous: Vec<usize>,
    /// Of the row that ends at each stop on the best way there: its left edge and ink overhang.
    origins: Vec<f64>,
    lefts: Vec<f64>,
    advances: Vec<f64>,
    targets: Vec<Option<f64>>,
    output_baselines: Option<(Vec<f64>, Vec<f64>)>,
    unit_shifts: HashMap<usize, f64>,
    /// By the stop a row ends at, where it drew each `id`.
    placed: HashMap<usize, HashMap<String, Point>>,
    /// Binary lifting over the settled predecessor path: at most log2 of the stops' count probes
    /// to find the row an `indenttarget` is on.
    ancestors: Vec<Vec<usize>>,
}

impl<'p> Search<'p> {
    fn new(p: &'p Paragraph, limit: f64, first: f64, auto: (IndentAlign, f64), tight: bool) -> Self {
        let count = p.stops.len();
        let levels = if p.ids.is_empty() { 0 } else { ((usize::BITS - count.leading_zeros()) as usize).max(1) };
        Search {
            p,
            limit,
            first,
            auto,
            tight,
            best: vec![f64::INFINITY; count],
            previous: vec![0; count],
            origins: vec![0.0; count],
            lefts: vec![0.0; count],
            advances: vec![0.0; count],
            targets: vec![None; count],
            output_baselines: None,
            unit_shifts: HashMap::new(),
            placed: HashMap::new(),
            ancestors: vec![vec![0; count]; levels],
        }
    }

    fn room(&self, i: usize) -> f64 {
        if i == 0 { self.first } else { self.limit }
    }

    fn index_ancestors(&mut self, end: usize) {
        if self.ancestors.is_empty() {
            return;
        }
        self.ancestors[0][end] = self.previous[end];
        for level in 1..self.ancestors.len() {
            let above = self.ancestors[level - 1][end];
            self.ancestors[level][end] = self.ancestors[level - 1][above];
        }
    }

    /// Where the element an `indenttarget` names has its left edge, when it is on a row above the
    /// one that starts at stop `i`. The rows above are those of the best way to `i`, which is
    /// settled by the time rows from `i` are tried.
    fn target(&mut self, i: usize, id: Option<&String>) -> Option<f64> {
        let p = self.p;
        let id = id?;
        let anchor = p.ids.get(id)?;
        if anchor.unit >= p.stops[i].at {
            return None;
        }
        if let Some(known) = self.targets[i] {
            return Some(known);
        }
        let mut end = i;
        for level in (0..self.ancestors.len()).rev() {
            let above = self.ancestors[level][end];
            if p.stops[above].at > anchor.unit {
                end = above;
            }
        }
        let start = self.previous[end];
        let placed = self.placed.get(&end).and_then(|placed| placed.get(id)).copied();
        // Source order alone never makes a target eligible on a lower or equal output baseline.
        if let Some((earlier, receiving)) = &self.output_baselines {
            if earlier[end] + placed.map_or(anchor.y, |at| at.y) <= receiving[i] + SLOP {
                return None;
            }
        }
        let edge = self.origins[end] + placed.map_or_else(|| self.anchor_edge(anchor, start, end), |at| at.x);
        self.targets[i] = Some(edge);
        Some(edge)
    }

    /// An anchor's left edge in the row from stop `start` to `end`, from the row's left edge.
    fn anchor_edge(&self, anchor: &Anchor, start: usize, end: usize) -> f64 {
        let p = self.p;
        let rtl = p.right_to_left;
        // A wrapper beginning at a broken line loses its first operator's leading space with that
        // line. Its first fragment starts at the placed unit, not in spent space.
        let x = if !anchor.trims_leading {
            anchor.x
        } else if rtl {
            anchor.x.min(p.ends[end])
        } else if start > 0 && anchor.unit == p.stops[start].at {
            anchor.x.max(p.starts[start])
        } else {
            anchor.x
        };
        let edge_unit = if rtl { anchor.end_unit.unwrap_or(anchor.unit).min(p.stops[end].at - 1) } else { anchor.unit };
        let progression = p.stops[start].head_advance + x - p.starts[start] + self.unit_shifts.get(&edge_unit).copied().unwrap_or(0.0);
        self.lefts[end] + if rtl { self.advances[end] - progression } else { progression }
    }

    /// Where the row from stop `i` to `j` goes (MathML 3, 3.2.5.2.3): its left edge, how much of
    /// the line its indentation takes, and the alignment still to apply once the rows are known.
    fn place(&mut self, i: usize, j: usize, size: (f64, f64), room: f64) -> (f64, f64, IndentAlign) {
        // A row is placed by the attributes of the stop it starts at: those on an operator "control
        // linebreaking and indentation of the following line" (MathML 3, 3.1.7.1). The first row
        // has those the formula starts with, unless the stop it ends at gives it its own.
        let p = self.p;
        let (from, to) = (p.stops[i].point.style.clone(), p.stops[j].point.style.clone());
        let mut align = from.align;
        let mut shift = from.shift;
        if i == 0 {
            align = to.align_first.or(from.align_first).unwrap_or(align);
            shift = to.shift_first.or(from.shift_first).or(shift);
        } else if j == p.last() {
            align = from.align_last.unwrap_or(align);
            shift = from.shift_last.or(shift);
        }
        let mut x = shift.map_or(0.0, |shift| shift.resolve(room));
        if align == IndentAlign::Id {
            // An element that is not on a row above makes this `auto` (MathML 3, 3.2.5.2.3).
            match self.target(i, from.target.as_ref()) {
                Some(edge) => {
                    x += edge - size.1;
                    align = IndentAlign::Left;
                }
                None => align = IndentAlign::Auto,
            }
        }
        if align == IndentAlign::Auto {
            if shift.is_none() && i > 0 {
                x = self.auto.1;
            }
            align = self.auto.0;
        }
        if align != IndentAlign::Center && align != IndentAlign::Right {
            return (x.max(0.0), x.max(0.0), IndentAlign::Left);
        }
        // What a shift takes from the line: all of it on the right, and as much again on the left
        // of a centered row.
        let indent = if align == IndentAlign::Center { 2.0 * x.abs() } else { (-x).max(0.0) };
        if !room.is_finite() || self.tight {
            return (x, indent, align);
        }
        x += if align == IndentAlign::Center { (room - size.0) / 2.0 } else { room - size.0 };
        (x.min(room - size.0).max(0.0), indent, IndentAlign::Left)
    }

    /// Tries the row from stop `i` to `j` as the way to `j`; false when it does not fit.
    fn reach(&mut self, j: usize, i: usize, engine: &mut Engine) -> bool {
        let p = self.p;
        let room = self.room(i);
        let size = p.extent(i, j, engine);
        let (mut x, mut indent, _) = self.place(i, j, size, room);
        if indent + size.0 > room + SLOP {
            // Only a stretch that cannot break may be too wide. It gives up its indentation first.
            if j != i + 1 {
                return false;
            }
            indent = indent.min(room - size.0).max(0.0);
            x = x.min(room - size.0).max(0.0);
        }
        let mut cost = self.best[i] + ROW_COST;
        let over = indent + size.0 - room;
        if over > SLOP {
            cost += OVERFLOW + over;
        } else if j != p.last() && !p.stops[j].forced {
            // The last row, and one the author ended, may be as short as it is.
            cost += p.stops[j].penalty;
            if room.is_finite() && room > 0.0 {
                let unused = (room - indent - size.0).max(0.0) / room;
                cost += EMPTINESS * unused * unused;
            }
        }
        if cost < self.best[j] {
            self.best[j] = cost;
            self.previous[j] = i;
            self.origins[j] = x;
            self.lefts[j] = size.1;
            if p.right_to_left {
                self.advances[j] = p.stops[i].head_advance + p.ends[j] - p.starts[i] + p.stops[j].tail_advance;
            }
        }
        true
    }

    /// Finds the best breaks.
    fn choose(&mut self, engine: &mut Engine) {
        let p = self.p;
        let last = p.last();
        self.best[0] = 0.0;
        let whole = self.place(0, last, p.entire, self.first);
        if !p.forced && whole.1 + p.entire.0 <= self.first + SLOP {
            // Everything fits and nothing is forced: no search.
            self.previous[last] = 0;
            self.origins[last] = whole.0;
            if p.right_to_left {
                self.advances[last] = p.unbroken_advance;
            }
            return;
        }
        // The next forced break after each stop: no row runs past it.
        let mut forced = vec![last; p.stops.len()];
        for index in (0..last).rev() {
            forced[index] = if p.stops[index + 1].forced { index + 1 } else { forced[index + 1] };
        }
        for i in 0..last {
            if !self.best[i].is_finite() {
                continue;
            }
            self.index_ancestors(i);
            // The farthest stop the row from here can reach, its tail aside: the last before its
            // advance or ink has run past the line.
            let room = self.room(i);
            let start = &p.stops[i];
            let (mut low, mut high) = (i, forced[i]);
            while low < high {
                let middle = (low + high).div_ceil(2);
                let end = p.farthest.as_ref().map_or(p.ends[middle], |farthest| farthest.max(i + 1..middle + 1));
                let (first_unit, end_unit) = (start.at, p.stops[middle].at);
                let from = p.leftmost.as_ref().map_or(p.ink_from[first_unit], |leftmost| -leftmost.max(first_unit..end_unit));
                let to = p.rightmost.as_ref().map_or(p.ink_to[end_unit], |rightmost| rightmost.max(first_unit..end_unit));
                let left = 0f64.max(p.starts[i] - from - start.head_advance).max(start.head_left);
                let right = end.max(to).max(p.starts[i] - start.head_advance + start.head_ink);
                let measured = if p.contains_text(i, middle) { p.extent(i, middle, engine).0 } else { start.head_advance + right - p.starts[i] + left };
                if measured <= room + SLOP {
                    low = middle;
                } else {
                    high = middle - 1;
                }
            }
            let mut reached = false;
            let floor = i.max(low.saturating_sub(WINDOW));
            for j in (floor + 1..=low).rev() {
                if self.reach(j, i, engine) {
                    reached = true;
                }
            }
            // Nothing fits: the row holds one stretch and overflows.
            if !reached {
                self.reach(i + 1, i, engine);
            }
        }
    }

    /// The rows of the chosen breaks, each placed.
    fn build(&mut self, stack: Option<(f64, f64, f64)>, engine: &mut Engine) -> Vec<Row> {
        let p = self.p;
        let last = p.last();
        let mut ending = vec![last];
        while let Some(&end) = ending.last() {
            if end == 0 || ending.len() > p.stops.len() {
                break;
            }
            ending.push(self.previous[end]);
        }
        ending.reverse();
        // A pair crossing a chosen break keeps both its fences as they are.
        let mut output = vec![0; p.units.len()];
        for (index, pair) in ending.windows(2).enumerate() {
            for unit in &mut output[p.stops[pair[0]].at..p.stops[pair[1]].at] {
                *unit = index;
            }
        }
        let mut fences = HashSet::new();
        for &(open, close) in &p.pairs {
            if output[open] == output[close] {
                for unit in [open, close] {
                    if p.units[unit].content.fence_layout.is_some() {
                        fences.insert(unit);
                    }
                }
            }
        }
        for &end in &ending[1..] {
            self.index_ancestors(end);
        }
        self.targets.iter_mut().for_each(|target| *target = None);
        let mut rows: Vec<Row> = Vec::new();
        let mut pending = Vec::new();
        for pair in ending.windows(2) {
            let (i, j) = (pair[0], pair[1]);
            let Built { content, left, shifts, advance } = p.row(i, j, &fences, engine.marking, engine);
            self.unit_shifts.extend(shifts);
            let room = self.room(i);
            let (mut x, indent, align) = self.place(i, j, (content.width, left), room);
            if indent + content.width > room + SLOP {
                x = x.min(room - content.width).max(0.0);
            }
            self.origins[j] = x;
            self.lefts[j] = left;
            if p.right_to_left {
                self.advances[j] = advance;
            }
            if let Some(anchors) = &content.anchors {
                let placed = self.placed.entry(j).or_default();
                anchors.each(&mut |id, at| {
                    placed.entry(id.clone()).or_insert(at);
                });
            }
            rows.push(Row { content, x, leading: p.stops[j].point.style.leading });
            pending.push(align);
        }
        // Centered and right-aligned rows with no line to align within: within the widest row.
        if pending.iter().any(|&align| align != IndentAlign::Left) {
            let frame = rows
                .iter()
                .zip(&pending)
                .fold(0f64, |frame, (row, &align)| frame.max(if align == IndentAlign::Left { row.x } else { 0.0 } + row.content.width));
            for (row, &align) in rows.iter_mut().zip(&pending) {
                if align != IndentAlign::Left {
                    let free = frame - row.content.width;
                    row.x = (row.x + if align == IndentAlign::Center { free / 2.0 } else { free }).min(free).max(0.0);
                }
            }
        }
        // That alignment moved the anchors: find the targets once more in source order, with every
        // earlier row where it now is.
        self.targets.iter_mut().for_each(|target| *target = None);
        if let Some((ascent, descent, leading)) = stack {
            let mut earlier = vec![0.0; p.stops.len()];
            let mut receiving = earlier.clone();
            let mut y = 0.0;
            for (index, pair) in ending.windows(2).enumerate() {
                if index > 0 {
                    let above = &rows[index - 1];
                    y -= 0f64.max(above.content.descent.max(descent) + above.leading.resolve(leading) + rows[index].content.ascent.max(ascent));
                }
                receiving[pair[0]] = y;
                earlier[pair[1]] = y;
            }
            self.output_baselines = Some((earlier, receiving));
        }
        for (index, pair) in ending.windows(2).enumerate() {
            let (i, j) = (pair[0], pair[1]);
            let size = (rows[index].content.width, self.lefts[j]);
            let room = self.room(i);
            let (x, indent, align) = self.place(i, j, size, room);
            if align == IndentAlign::Left {
                rows[index].x = if indent + size.0 > room + SLOP { x.min(room - size.0).max(0.0) } else { x };
            }
            self.origins[j] = rows[index].x;
        }
        // Each `id` once, where its row has it, with those of wrappers that no longer have a box.
        // Duplicates stay ambiguous for a paragraph these rows are one unit of.
        for row in &mut rows {
            row.content.anchors = None;
        }
        for (id, anchor) in &p.ids {
            let index = output[anchor.unit];
            let (i, j) = (ending[index], ending[index + 1]);
            let at = self.placed.get(&j).and_then(|placed| placed.get(id)).copied();
            rows[index].content.retain_anchor(id, at.unwrap_or_else(|| Point::new(self.anchor_edge(anchor, i, j), anchor.y)));
        }
        for id in p.duplicate_ids.iter().flat_map(|id| [id, id]) {
            rows[0].content.retain_anchor(id, Point::new(0.0, 0.0));
        }
        rows
    }
}
