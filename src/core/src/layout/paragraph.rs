//! Breaking a formula into rows, ported from the Swift engine's `Paragraph`.
//!
//! The spine of a formula is its row and every row laid out directly as its child: an `mrow`,
//! `mstyle` or `mfenced`, through `semantics` and `maction`, the words of an `mtext`, and the
//! base of `msub`, `msup`, `msubsup` and `mmultiscripts` when it is a row, with its scripts held
//! to it. Everything else is one unit that never parts. A bracket pair split across rows keeps
//! one size; one that stays on a row shrinks to that row once the breaks are chosen. Operator
//! spacing and the chosen breaks stay fixed.
//!
//! This file holds the model that the modules within share: a [`Paragraph`], which is a row's units
//! that never part, the stops between them where a row may end, and what a break at each costs.
//! [`flatten`] makes a paragraph from a laid-out row, [`assemble`] builds the row between two
//! stops, [`search`] chooses the stops and places the rows, [`result`] stacks the rows into the
//! lines a host gets, and [`entry`] is [`lines`], which a host calls.

mod assemble;
mod entry;
mod flatten;
mod result;
mod search;

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use super::lines::{BreakPoint, RowFragment, LineLength, Linebreak};
use super::logical::{TextSlice, TextWork};
use super::MathBox;
use crate::geometry::{Point, Rect};
use crate::operator::BreakClass;

pub use entry::lines;
pub use result::{Line, Lines};

/// Floating-point slack when a width is compared with a limit: a formula fits the width it measured.
pub(crate) const SLOP: f64 = 0.001;
// Costs, in the units of a break's penalty. A row costs its break, how empty it is left (the
// square of the unused share of the line, as TeX's badness grows) and a little for being a row.
// So a relation is the place to break unless it leaves its row some 70% empty where a sum would
// fill it, and likewise a sum before a product, and an outer level before an inner.
const EMPTINESS: f64 = 60.0;
const ROW_COST: f64 = 10.0;
const NESTING: f64 = 25.0;
const OVERFLOW: f64 = 1_000_000.0;

/// A unit that never parts, where the unbroken row has it.
#[derive(Clone)]
struct Unit {
    content: MathBox,
    /// Progression coordinate in the unbroken row; ink uses the same coordinates.
    x: f64,
    ink: Option<Rect>,
    /// Held to the unit before it: no row starts here.
    attached: bool,
    /// The `mtext` it is a word of, as the first unit of its words.
    text: Option<usize>,
    /// What the space before it draws, as [`RowChild::space`](super::RowChild::space).
    space: Option<Arc<(MathBox, f64)>>,
    /// The text it is, as [`RowChild::slice`](super::RowChild::slice).
    slice: Option<TextSlice>,
}

/// A place a row may end. The row after it starts with unit `at`.
#[derive(Clone)]
struct Stop {
    at: usize,
    penalty: f64,
    forced: bool,
    /// The `mo`, `mspace` or space there: its attributes indent the row after it.
    point: Arc<BreakPoint>,
    /// What the stop adds to the rows it parts, as an index into `inserts`: at the start of the row
    /// after it a head, `head_advance` wide to the unit that follows and overhanging its left edge
    /// by `head_left`; at the end of the row before it a tail, `tail_offset` after the last unit,
    /// ending `tail_advance` after it and overhanging that by `tail_right`. The other edge of each
    /// one's ink, from its own origin, is `head_ink` and `tail_ink`.
    insert: Option<usize>,
    /// The unit a head repeats, or shows in another form.
    head_unit: Option<usize>,
    head_advance: f64,
    head_left: f64,
    head_ink: f64,
    tail_offset: f64,
    tail_advance: f64,
    tail_right: f64,
    tail_ink: f64,
}

impl Stop {
    fn new(at: usize, point: Arc<BreakPoint>) -> Self {
        Stop {
            at,
            penalty: 0.0,
            forced: false,
            point,
            insert: None,
            head_unit: None,
            head_advance: 0.0,
            head_left: 0.0,
            head_ink: f64::NEG_INFINITY,
            tail_offset: 0.0,
            tail_advance: 0.0,
            tail_right: 0.0,
            tail_ink: f64::INFINITY,
        }
    }
}

/// One row of a broken formula, covering its ink.
#[derive(Clone, Debug)]
pub(crate) struct Row {
    pub content: MathBox,
    pub x: f64,
    /// The `lineleading` under it.
    pub leading: LineLength,
}

/// A source element's left edge, kept apart from its first unit: a wrapper can start before that
/// unit, before an operator's leading space.
#[derive(Clone)]
struct Anchor {
    unit: usize,
    x: f64,
    /// Above the baseline, in a unit whose own lines or scripts place it.
    y: f64,
    trims_leading: bool,
    end_unit: Option<usize>,
}

/// The greatest of any stretch of a sequence, found in constant time: a table whose every level
/// holds the greatest of each stretch twice as long as those of the level before.
struct Maxima {
    levels: Vec<Vec<f64>>,
}

impl Maxima {
    fn new(values: Vec<f64>) -> Self {
        let count = values.len();
        let mut levels = vec![values];
        let mut span = 1;
        while span * 2 <= count {
            let below = &levels[levels.len() - 1];
            let next = (0..=count - span * 2).map(|index| below[index].max(below[index + span])).collect();
            levels.push(next);
            span *= 2;
        }
        Maxima { levels }
    }

    /// The greatest of the values in `range`; of none, minus infinity.
    fn max(&self, range: std::ops::Range<usize>) -> f64 {
        if range.is_empty() {
            return f64::NEG_INFINITY;
        }
        let level = (usize::BITS - 1 - range.len().leading_zeros()) as usize;
        self.levels[level][range.start].max(self.levels[level][range.end - (1 << level)])
    }
}

/// What breaking at `point` costs: relations before sums before products, a visible operator
/// before an invisible one, and more for each level of nesting. Never negative, so that no break
/// pays for itself and a formula that fits stays whole.
fn penalty(point: &BreakPoint, depth: usize) -> f64 {
    let mut value = match point.kind {
        BreakClass::Relation => 0.0,
        BreakClass::Separator => 10.0,
        BreakClass::Space => 20.0,
        BreakClass::Additive => 30.0,
        BreakClass::Multiplicative if point.invisible_times => 70.0,
        BreakClass::Multiplicative | BreakClass::None | BreakClass::Glue => 60.0,
    };
    value += NESTING * depth.min(8) as f64;
    match point.linebreak {
        Linebreak::Goodbreak => value -= 40.0,
        Linebreak::Badbreak => value += 100.0,
        _ => {}
    }
    value.max(0.0)
}

/// `content` in a box that covers its ink, as every row does so that a host may clip to it, and
/// how far the ink overhung its left edge.
fn covering(content: &MathBox, ink: Option<Rect>) -> (MathBox, f64) {
    let ink = ink.unwrap_or_default();
    let left = (-ink.x).max(0.0);
    let mut result = MathBox::new(
        0f64.max(content.width + left).max(ink.max_x() + left),
        0f64.max(content.ascent).max(ink.max_y()),
        0f64.max(content.descent).max(-ink.y),
    );
    result.add(content, Point::new(left, 0.0));
    (result, left)
}

/// The units a wrapper holds, which its recipe rebuilds around those on each row: collected
/// inner first, so that nested wrappers are rebuilt inside out.
struct FragmentRange {
    first: usize,
    end: usize,
    fragment: Arc<RowFragment>,
    phantom: bool,
    /// The wrapper's own `id`s.
    ids: Vec<String>,
    /// The marked elements the wrapper is, and how deep its row is in the rows around it.
    marks: Vec<usize>,
    level: usize,
}

/// The units of marked elements whose row breaks with the rows around it. Such an element has no
/// box of its own left: on each row, its box is around the units it has there, as its background
/// would be.
struct Span {
    first: usize,
    end: usize,
    /// How deep its row is in the rows around it.
    level: usize,
    elements: Vec<usize>,
}

/// A row as built between two stops: its box, covering its ink, how far that ink overhangs its
/// left edge, the shift of each unit from where the unbroken row had it, and its advance.
struct Built {
    content: MathBox,
    left: f64,
    shifts: HashMap<usize, f64>,
    advance: f64,
}

/// A row flattened for breaking: the units that never part, in order, and the stops between them
/// where a row may end.
pub(crate) struct Paragraph {
    units: Vec<Unit>,
    fragments: Vec<FragmentRange>,
    spans: Vec<Span>,
    /// The start, every place a row may end, and the end.
    stops: Vec<Stop>,
    /// A duplicated operator, or an invisible times made visible, for the stops that have one.
    inserts: Vec<(Option<MathBox>, Option<MathBox>)>,
    ids: HashMap<String, Anchor>,
    /// Duplicate IDs are ambiguous: no target is chosen for them.
    duplicate_ids: HashSet<String>,
    /// Matching fence units, including pairs written flat among other children.
    pairs: Vec<(usize, usize)>,
    forced: bool,
    /// The attributes the formula starts with, those of the row its first unit is in.
    lead: Arc<BreakPoint>,
    /// By stop: where a row starting there begins and one ending there ends in the unbroken row.
    starts: Vec<f64>,
    ends: Vec<f64>,
    /// By unit boundary: the leftmost ink from there on and the rightmost before it.
    ink_from: Vec<f64>,
    ink_to: Vec<f64>,
    /// Where the ends of the stops, the right edges of the units' ink or its left edges (negated)
    /// do not rise from one to the next, as after a negative space, these find the greatest
    /// within a row instead.
    farthest: Option<Maxima>,
    rightmost: Option<Maxima>,
    leftmost: Option<Maxima>,
    /// The unbroken row, covering its ink: the one row when nothing breaks.
    unbroken: MathBox,
    right_to_left: bool,
    unbroken_advance: f64,
    /// By unit boundary, how many units before it are words whose lines are measured as they are
    /// drawn, and what that may still spend.
    texts: Vec<usize>,
    work: Option<Arc<TextWork>>,
    /// Its width, and how far its ink overhangs its left edge.
    entire: (f64, f64),
    /// The source order of each alignment mark, by its identity.
    alignment_orders: HashMap<usize, usize>,
    /// The font size and style of the row that breaks.
    pub em: f64,
    pub display: bool,
}

impl Paragraph {
    /// Ink in progression coordinates, whatever the direction of the glyphs.
    fn progression_ink(&self, content: &MathBox) -> Option<Rect> {
        content.spacing_ink().map(|ink| {
            if self.right_to_left { Rect::new(content.width - ink.max_x(), ink.y, ink.width, ink.height) } else { ink }
        })
    }

    /// Whether the row between two stops has words whose width is known only once it is built.
    fn contains_text(&self, i: usize, j: usize) -> bool {
        self.texts[self.stops[i].at] != self.texts[self.stops[j].at]
    }

    /// Whether building rows took more than it may.
    fn is_exhausted(&self) -> bool {
        self.work.as_ref().is_some_and(|work| work.is_exhausted())
    }

    fn last(&self) -> usize {
        self.stops.len() - 1
    }

    /// Whether the formula may break anywhere: it has a stop other than its start and end.
    pub(crate) fn breaks(&self) -> bool {
        self.stops.len() > 2
    }

    /// Whether a table is one of its units.
    pub(crate) fn has_table(&self) -> bool {
        self.units.iter().any(|unit| unit.content.table_minimum_width.is_some())
    }

    /// Its width, covering its ink, and how far that ink overhangs its left edge.
    pub(crate) fn entire(&self) -> (f64, f64) {
        self.entire
    }
}
