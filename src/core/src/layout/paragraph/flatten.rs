//! Flattening: a laid-out row into the units and stops of a [`Paragraph`]. The rows nested in the
//! row become its units in turn, each `id` keeps the place it was laid out at, and a stop is made
//! at each operator or space where a line may break.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use super::{Anchor, FragmentRange, Maxima, Paragraph, Span, Stop, Unit, covering, penalty};
use crate::geometry::Point;
use crate::layout::MathBox;
use crate::layout::lines::{BreakPoint, BreakableRow, LineStyle, Linebreak, LinebreakStyle};
use crate::limits;
use crate::operator::{BreakClass, Flags};

/// A unit a line may break at, as `flatten` finds it.
struct Break {
    unit: usize,
    point: Arc<BreakPoint>,
    depth: usize,
    unary: bool,
    visible: Option<MathBox>,
}

/// Whether no value is less than the one before it; a unit without ink has none.
fn rises(values: &[f64]) -> bool {
    let mut last = f64::NEG_INFINITY;
    for &value in values.iter().filter(|value| value.is_finite()) {
        if value < last {
            return false;
        }
        last = value;
    }
    true
}

/// The fence a child of a row is, when it is one.
fn fence(content: &MathBox) -> Option<&Arc<BreakPoint>> {
    let op = content.op.as_ref()?;
    if op.flags.contains(Flags::FENCE) { op.break_point.as_ref() } else { None }
}

/// Whether `row` is a bracket pair and what it holds, as the row of an `mfenced` is.
fn is_pair(row: &BreakableRow) -> bool {
    let children = &row.children;
    if children.len() < 2
        || !fence(&children[0].content).is_some_and(|point| point.opens)
        || !fence(&children[children.len() - 1].content).is_some_and(|point| point.closes)
    {
        return false;
    }
    let mut open = 1;
    for child in &children[1..children.len() - 1] {
        let Some(fence) = fence(&child.content) else { continue };
        if fence.closes {
            open -= 1;
        }
        // Closed before the end: two pairs side by side, or more.
        if open <= 0 {
            return false;
        }
        if fence.opens {
            open += 1;
        }
    }
    open == 1
}

/// An active row while flattening.
struct Frame {
    row: Arc<BreakableRow>,
    x: f64,
    depth: usize,
    unary: bool,
    attached: bool,
    level: usize,
    phantom: bool,
    ids: Vec<String>,
    first_unit: usize,
    index: usize,
    fences: usize,
    /// The alignment marks that take an edge of it.
    targets: Vec<usize>,
    /// The marked elements its box is.
    marks: Vec<usize>,
}

impl Paragraph {
    pub(crate) fn new(content: MathBox, font_size: f64) -> Self {
        let right_to_left = content.row.as_ref().is_some_and(|row| row.right_to_left);
        let (unbroken, left) = covering(&content, content.spacing_ink());
        let lead = Arc::new(BreakPoint::new(BreakClass::None, Linebreak::Auto, Arc::new(LineStyle::default())));
        let mut paragraph = Paragraph {
            units: Vec::new(),
            fragments: Vec::new(),
            spans: Vec::new(),
            stops: Vec::new(),
            inserts: Vec::new(),
            ids: HashMap::new(),
            duplicate_ids: HashSet::new(),
            pairs: Vec::new(),
            forced: false,
            lead,
            starts: Vec::new(),
            ends: Vec::new(),
            ink_from: Vec::new(),
            ink_to: Vec::new(),
            farthest: None,
            rightmost: None,
            leftmost: None,
            entire: (unbroken.width, left),
            alignment_orders: content.alignment.iter().filter(|event| event.identity != 0).map(|event| (event.identity, event.order)).collect(),
            unbroken,
            right_to_left,
            unbroken_advance: content.width,
            texts: vec![0],
            work: None,
            em: font_size,
            display: false,
        };
        match &content.row {
            Some(row) if row.item_count == content.items.len() => {
                paragraph.em = row.font_size;
                paragraph.display = row.display;
                // The marked elements the whole is break with it, as any row within it does.
                let marks = if content.phantom { Vec::new() } else { content.frames.iter().map(|frame| frame.element).collect() };
                let breaks = paragraph.flatten(row.clone(), content.phantom, content.alignment_targets.clone(), marks);
                if !paragraph.units.is_empty() {
                    paragraph.add_stops(breaks);
                }
            }
            _ => {}
        }
        if paragraph.units.is_empty() {
            let ink = paragraph.progression_ink(&content);
            paragraph.units.push(Unit { content: content.clone(), x: 0.0, ink, attached: false, text: None, space: None, slice: None });
        }
        for unit in &paragraph.units {
            let counts = unit.slice.is_some() || right_to_left && unit.text.is_some();
            paragraph.texts.push(paragraph.texts[paragraph.texts.len() - 1] + usize::from(counts));
        }
        let mut opened = Vec::new();
        for (index, unit) in paragraph.units.iter().enumerate() {
            let Some(point) = fence(&unit.content) else { continue };
            if point.closes {
                if let Some(start) = opened.pop() {
                    paragraph.pairs.push((start, index));
                }
            }
            if point.opens {
                opened.push(index);
            }
        }
        let count = paragraph.units.len();
        let mut stops = vec![Stop::new(0, paragraph.lead.clone())];
        stops.append(&mut paragraph.stops);
        stops.push(Stop::new(count, paragraph.lead.clone()));
        paragraph.stops = stops;
        let units = &paragraph.units;
        let lefts: Vec<f64> = units.iter().map(|unit| unit.ink.map_or(f64::INFINITY, |ink| unit.x + ink.x)).collect();
        let rights: Vec<f64> = units.iter().map(|unit| unit.ink.map_or(f64::NEG_INFINITY, |ink| unit.x + ink.max_x())).collect();
        let mut ink_from = vec![f64::INFINITY; count + 1];
        let mut ink_to = vec![f64::NEG_INFINITY; count + 1];
        for index in 0..count {
            ink_to[index + 1] = ink_to[index].max(rights[index]);
        }
        for index in (0..count).rev() {
            ink_from[index] = ink_from[index + 1].min(lefts[index]);
        }
        // The formula's own edges stay where the unbroken row has them. A row made by a break
        // starts at its first unit and ends with its last, without the space the operator there
        // had outside.
        let starts: Vec<f64> = paragraph.stops.iter().map(|stop| if stop.at == 0 { 0.0 } else { units[stop.at.min(count - 1)].x }).collect();
        let ends: Vec<f64> = paragraph
            .stops
            .iter()
            .map(|stop| {
                if stop.at == count {
                    content.width
                } else if stop.at == 0 {
                    0.0
                } else {
                    units[stop.at - 1].x + units[stop.at - 1].content.width
                }
            })
            .collect();
        if !rises(&ends) {
            paragraph.farthest = Some(Maxima::new(ends.clone()));
        }
        if !rises(&rights) {
            paragraph.rightmost = Some(Maxima::new(rights));
        }
        if !rises(&lefts) {
            paragraph.leftmost = Some(Maxima::new(lefts.iter().map(|value| -value).collect()));
        }
        paragraph.starts = starts;
        paragraph.ends = ends;
        paragraph.ink_from = ink_from;
        paragraph.ink_to = ink_to;
        paragraph
    }

    fn anchor(&mut self, id: Option<&String>, unit: usize, at: Point, trims_leading: bool) {
        let Some(id) = id.filter(|id| !id.is_empty()) else { return };
        if self.duplicate_ids.contains(id) {
            return;
        }
        if self.ids.remove(id).is_some() {
            self.duplicate_ids.insert(id.clone());
        } else {
            self.ids.insert(id.clone(), Anchor { unit, x: at.x, y: at.y, trims_leading, end_unit: None });
        }
    }

    /// The `id`s a unit has placed, its lines broken and its scripts raised; false when it has none.
    fn placed_anchors(&mut self, content: &MathBox, unit: usize, x: f64) -> bool {
        let Some(anchors) = &content.anchors else { return false };
        let right_to_left = self.right_to_left;
        anchors.each(&mut |id, at| {
            let along = if right_to_left { content.width - at.x } else { at.x };
            self.anchor(Some(id), unit, Point::new(x + along, at.y), false);
        });
        true
    }

    /// An opaque row (a background or a phantom's) still has placed children: their anchors are
    /// kept without breaks inside it.
    fn anchors(&mut self, row: &Arc<BreakableRow>, unit: usize, x: f64, level: usize) {
        let mut pending = vec![(row.clone(), x, level)];
        while let Some((row, x, level)) = pending.pop() {
            if level >= limits::DEPTH {
                continue;
            }
            for child in &row.children {
                let physical = if row.right_to_left { row.width - child.x - child.content.width } else { child.x };
                let child_x = x + if self.right_to_left { row.width - physical - child.content.width } else { physical };
                let edge = child_x + if self.right_to_left { child.content.width } else { 0.0 };
                self.anchor(child.id.as_ref(), unit, Point::new(edge, 0.0), false);
                if let Some(inner) = &child.content.row {
                    pending.push((inner.clone(), child_x, level + 1));
                }
            }
        }
    }

    /// Rows nested in `row` become its units in turn. `depth` counts what a break there is nested
    /// in: rows, and bracket pairs. A pair is one level however it is written: its fences flat in
    /// a row among other things or in a row of their own, and what they hold in a row or not.
    fn flatten(&mut self, row: Arc<BreakableRow>, phantom: bool, targets: Vec<usize>, marks: Vec<usize>) -> Vec<Break> {
        let mut breaks = Vec::new();
        let mut pending = vec![Frame { row, x: 0.0, depth: 0, unary: false, attached: false, level: 0, phantom, ids: Vec::new(), first_unit: 0, index: 0, fences: 0, targets, marks }];
        while let Some(last) = pending.len().checked_sub(1) {
            if pending[last].index >= pending[last].row.children.len() {
                let frame = pending.pop().unwrap();
                if self.units.len() > frame.first_unit {
                    if let Some(fragment) = &frame.row.fragment {
                        self.fragments.push(FragmentRange {
                            first: frame.first_unit,
                            end: self.units.len(),
                            fragment: fragment.clone(),
                            phantom: frame.phantom,
                            ids: frame.ids.clone(),
                            marks: frame.marks.clone(),
                            level: frame.level,
                        });
                    } else if !frame.marks.is_empty() {
                        self.spans.push(Span { first: frame.first_unit, end: self.units.len(), level: frame.level, elements: frame.marks.clone() });
                    }
                }
                for id in &frame.ids {
                    let end = self.units.len().checked_sub(1);
                    if let Some(found) = self.ids.get_mut(id) {
                        found.end_unit = end;
                    }
                }
                continue;
            }
            let row = pending[last].row.clone();
            let index = pending[last].index;
            let (frame_x, frame_depth, frame_unary, frame_attached, level, frame_phantom) = {
                let frame = &pending[last];
                (frame.x, frame.depth, frame.unary, frame.attached, frame.level, frame.phantom)
            };
            pending[last].index += 1;
            let child = &row.children[index];
            // What holds a row to its neighbor holds the row's first unit.
            let attached = child.attached || index == 0 && frame_attached;
            let child_fence = fence(&child.content).cloned();
            if child_fence.as_ref().is_some_and(|point| point.closes) {
                pending[last].fences = pending[last].fences.saturating_sub(1);
            }
            let fences = pending[last].fences;
            // This opening affects the caller's next child, not this one.
            if child_fence.as_ref().is_some_and(|point| point.opens) {
                pending[last].fences += 1;
            }
            let first_unit = self.units.len();
            let child_x = frame_x + child.x;
            let inner = child.content.row.as_ref().filter(|inner| {
                inner.right_to_left == row.right_to_left && inner.item_count == child.content.items.len() && !inner.children.is_empty() && level < limits::DEPTH
            });
            let edge = child_x + if self.right_to_left { child.content.width } else { 0.0 };
            if let Some(inner) = inner {
                let ids = if child.content.local_ids.is_empty() { child.id.iter().cloned().collect() } else { child.content.local_ids.clone() };
                for id in &ids {
                    self.anchor(Some(id), first_unit, Point::new(edge, 0.0), true);
                }
                let held = index > 0
                    && index + 1 < row.children.len()
                    && fence(&row.children[index - 1].content).is_some_and(|point| point.opens)
                    && fence(&row.children[index + 1].content).is_some_and(|point| point.closes);
                let deeper = if inner.operator || row.children.len() == 1 || held || is_pair(inner) { 0 } else { 1 };
                pending.push(Frame {
                    row: inner.clone(),
                    x: child_x,
                    depth: frame_depth + fences + deeper,
                    unary: frame_unary || child.unary,
                    attached,
                    level: level + 1,
                    phantom: frame_phantom || child.content.phantom,
                    ids,
                    first_unit,
                    index: 0,
                    fences: 0,
                    targets: pending[last].targets.iter().chain(&child.content.alignment_targets).copied().collect(),
                    // What a phantom holds is not drawn.
                    marks: if frame_phantom || child.content.phantom { Vec::new() } else { child.content.frames.iter().map(|frame| frame.element).collect() },
                });
            } else {
                let mut content = child.content.clone();
                content.phantom = content.phantom || frame_phantom;
                // A space that is only a place to break has no edge in the element it is in.
                if child.point.is_none() || content.width != 0.0 || content.height() != 0.0 || !content.alignment.is_empty() {
                    content.alignment_targets.extend(&pending[last].targets);
                }
                let mut visible = row.visible.get(&index).cloned();
                if let Some(visible) = visible.as_mut() {
                    visible.alignment_targets = content.alignment_targets.clone();
                }
                if content.phantom {
                    if let Some(visible) = visible.as_mut() {
                        visible.phantom = true;
                    }
                }
                if !self.placed_anchors(&child.content, first_unit, child_x) {
                    self.anchor(child.id.as_ref(), first_unit, Point::new(edge, 0.0), false);
                    if let Some(inner) = &child.content.row {
                        self.anchors(inner, first_unit, child_x, level + 1);
                    }
                }
                if let Some(point) = &child.point {
                    breaks.push(Break { unit: self.units.len(), point: point.clone(), depth: frame_depth + fences, unary: frame_unary || child.unary, visible });
                }
                if self.units.is_empty() {
                    self.lead = Arc::new(BreakPoint::new(BreakClass::None, Linebreak::Auto, row.style.clone()));
                }
                let ink = self.progression_ink(&content);
                let text = row.text.then_some(pending[last].first_unit);
                self.units.push(Unit { content, x: child_x, ink, attached, text, space: child.space.clone(), slice: child.slice.clone() });
                if self.work.is_none() && (child.slice.is_some() || self.right_to_left) {
                    self.work = row.work.clone();
                }
            }
        }
        breaks
    }

    /// The stops, from the units a line may break at. A forced break (`linebreak="newline"`) is
    /// always one. Any other must be allowed where it falls: at an operator the dictionary ranks
    /// (so not a prefix or postfix one) that is not a sign, not just after an opening fence or
    /// another prefix operator, not just before a closing fence or a postfix operator, and never
    /// beside a function application.
    fn add_stops(&mut self, breaks: Vec<Break>) {
        let unary: HashSet<usize> = breaks.iter().filter(|item| item.unary).map(|item| item.unit).collect();
        let point_of = |unit: &Unit| unit.content.op.as_ref().and_then(|op| op.break_point.clone());
        for item in breaks {
            let Break { unit: index, point, depth, unary: is_unary, visible } = item;
            if point.linebreak == Linebreak::Nobreak {
                continue;
            }
            let forced = point.linebreak == Linebreak::Newline;
            let at = if point.position == LinebreakStyle::Before { index } else { index + 1 };
            // A break that would leave an empty row, before the first unit or after the last, is
            // none, and nor is one between a base and its script.
            if at == 0 || at >= self.units.len() || self.units[at].attached {
                continue;
            }
            if !forced {
                if !(point.linebreak == Linebreak::Goodbreak || (point.kind != BreakClass::None && point.kind != BreakClass::Glue && !is_unary)) {
                    continue;
                }
                if at - 1 != index {
                    if let Some(before) = point_of(&self.units[at - 1]) {
                        if before.opens || unary.contains(&(at - 1)) || before.kind == BreakClass::Glue {
                            continue;
                        }
                    }
                }
                if at != index {
                    if let Some(after) = point_of(&self.units[at]) {
                        if after.closes || after.kind == BreakClass::Glue {
                            continue;
                        }
                    }
                }
            }
            let mut stop = Stop { penalty: if forced { 0.0 } else { penalty(&point, depth) }, forced, ..Stop::new(at, point.clone()) };
            // `linebreakstyle="duplicate"` repeats the operator at the start of the new row, and
            // `linebreakmultchar` shows an invisible times wherever the style puts the operator.
            let mut head = if point.position == LinebreakStyle::After {
                None
            } else {
                visible.clone().or_else(|| (point.position == LinebreakStyle::Duplicate).then(|| self.units[index].content.clone()))
            };
            let tail = if point.position == LinebreakStyle::Before { None } else { visible.clone() };
            if let Some(head) = &head {
                stop.head_unit = Some(index);
                stop.head_advance = match &visible {
                    Some(shown) => shown.width + shown.op.as_ref().map_or(0.0, |op| op.rspace),
                    None => self.units[at].x - self.units[index].x,
                };
                let ink = self.progression_ink(head);
                stop.head_left = (-ink.map_or(0.0, |ink| ink.x)).max(0.0);
                stop.head_ink = ink.map_or(f64::NEG_INFINITY, |ink| ink.max_x());
            }
            if let Some(tail) = &tail {
                let ink = self.progression_ink(tail);
                stop.tail_offset = tail.op.as_ref().map_or(0.0, |op| op.lspace);
                stop.tail_advance = stop.tail_offset + tail.width;
                stop.tail_right = (ink.map_or(0.0, |ink| ink.max_x()) - tail.width).max(0.0);
                stop.tail_ink = ink.map_or(f64::INFINITY, |ink| ink.x);
            }
            self.forced = self.forced || forced;
            let last = match self.stops.last() {
                Some(last) if last.at == at => last.clone(),
                _ => {
                    if head.is_some() || tail.is_some() {
                        stop.insert = Some(self.inserts.len());
                        self.inserts.push((head, tail));
                    }
                    self.stops.push(stop);
                    continue;
                }
            };
            // An operator that breaks after it and the next that breaks before it share a stop: a
            // line that breaks there breaks at both. The better of the two says what the break
            // costs and how the row after it is placed, and each still adds to the rows what it
            // adds wherever a line breaks at it.
            let mut shared = if !last.forced && (forced || stop.penalty < last.penalty) { stop.clone() } else { last.clone() };
            let first = last.insert.map(|insert| self.inserts[insert].clone());
            shared.tail_offset = last.tail_offset;
            shared.tail_advance = last.tail_advance;
            shared.tail_right = last.tail_right;
            shared.tail_ink = last.tail_ink;
            shared.head_advance = last.head_advance + stop.head_advance;
            shared.head_unit = last.head_unit.or(stop.head_unit);
            let repeated = first.as_ref().and_then(|first| first.0.clone());
            if let (Some(repeated), Some(shown)) = (&repeated, &head) {
                let mut both = MathBox::new(last.head_advance + shown.width, repeated.ascent.max(shown.ascent), repeated.descent.max(shown.descent));
                both.add(repeated, Point::new(if self.right_to_left { shown.width } else { 0.0 }, 0.0));
                both.add(shown, Point::new(if self.right_to_left { 0.0 } else { last.head_advance }, 0.0));
                head = Some(both);
            } else {
                head = repeated.or(head);
            }
            let ink = head.as_ref().and_then(|head| self.progression_ink(head));
            shared.head_left = (-ink.map_or(0.0, |ink| ink.x)).max(0.0);
            shared.head_ink = ink.map_or(f64::NEG_INFINITY, |ink| ink.max_x());
            shared.insert = last.insert;
            if let Some(insert) = last.insert {
                self.inserts[insert] = (head, first.and_then(|first| first.1));
            } else if head.is_some() {
                shared.insert = Some(self.inserts.len());
                self.inserts.push((head, None));
            }
            let end = self.stops.len() - 1;
            self.stops[end] = shared;
        }
    }

    /// The paragraph of `content` with the tables among its units as narrow as they can be, to
    /// measure a cell's least width. Only rows are rebuilt, keeping operator spacing, attachments
    /// and break points; other wrappers keep their width, as in ordinary breaking.
    pub(crate) fn minimum_tables(content: &MathBox) -> Paragraph {
        struct Frame {
            result: MathBox,
            row: Arc<BreakableRow>,
            children: Vec<crate::layout::lines::RowChild>,
            index: usize,
            lost: f64,
        }
        let mut pending: Vec<Frame> = Vec::new();
        let mut current = content.clone();
        loop {
            if let Some(minimum) = current.table_minimum_width {
                current = MathBox::new(minimum, 0.0, 0.0);
            } else if let Some(row) = current.row.clone().filter(|row| row.item_count == current.items.len()) {
                let mut result = current.clone();
                result.items.clear();
                result.hidden_ink = None;
                result.alignment.clear();
                result.anchors = None;
                if let Some(first) = row.children.first() {
                    let next = first.content.clone();
                    pending.push(Frame { result, children: row.children.clone(), row, index: 0, lost: 0.0 });
                    current = next;
                    continue;
                }
                let mut replaced = (*row).clone();
                replaced.item_count = 0;
                replaced.width = result.width;
                result.row = Some(Arc::new(replaced));
                current = result;
            }
            while let Some(mut frame) = pending.pop() {
                let index = frame.index;
                let original = frame.children[index].content.width;
                frame.children[index].x -= frame.lost;
                frame.lost += original - current.width;
                if !frame.row.right_to_left {
                    frame.result.add(&current, Point::new(frame.children[index].x, 0.0));
                }
                frame.children[index].content = current;
                frame.index += 1;
                if frame.index < frame.children.len() {
                    current = frame.children[frame.index].content.clone();
                    pending.push(frame);
                    break;
                }
                frame.result.width -= frame.lost;
                if frame.row.right_to_left {
                    frame.result.items.clear();
                    frame.result.hidden_ink = None;
                    frame.result.alignment.clear();
                    let width = frame.result.width;
                    for child in &frame.children {
                        frame.result.add(&child.content, Point::new(width - child.x - child.content.width, 0.0));
                    }
                }
                let mut replaced = (*frame.row).clone();
                replaced.children = frame.children;
                replaced.item_count = frame.result.items.len();
                replaced.width = frame.result.width;
                frame.result.row = Some(Arc::new(replaced));
                current = frame.result;
            }
            if pending.is_empty() {
                return Paragraph::new(current, 0.0);
            }
        }
    }
}
