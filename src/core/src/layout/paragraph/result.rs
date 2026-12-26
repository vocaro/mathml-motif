//! What breaking a formula gives: its rows stacked one under another, as the [`Lines`] a host
//! gets and as the [`Line`]s that a part wrapped inside a formula is built from.

use std::sync::Arc;

use super::Row;
use crate::geometry::Point;
use crate::layout::{Engine, MathBox};

/// A broken formula's rows, each covering its ink, with its baseline's left end relative to the
/// first row's (y up).
pub struct Lines {
    pub rows: Vec<Line>,
    pub width: f64,
    pub ascent: f64,
    pub descent: f64,
    /// The width of the widest unit that cannot break: the narrowest maximum width at which no
    /// row overflows.
    pub widest_unbreakable: f64,
    /// How far the math axis is above the baseline.
    pub axis_height: f64,
    /// The faces glyph runs index.
    pub fonts: Vec<Arc<crate::font::Face>>,
}

/// One row of a formula.
pub struct Line {
    /// The left end of the row's baseline from the first row's, y up.
    pub origin: Point,
    /// The row's box, covering its ink.
    pub content: MathBox,
    /// The marked elements the row draws, those with an `id` or an `href`, in document order: one
    /// drawn twice, as an operator repeated where a line breaks is, is here twice.
    pub elements: Vec<crate::layout::PlacedElement>,
}

impl Engine<'_> {
    /// The font's ascent, descent and `mathLeading` at `em`, from which rows are stacked.
    pub(crate) fn stack_metrics(&self, em: f64) -> (f64, f64, f64) {
        let (ascent, descent) = self.fonts.primary.vertical_metrics();
        let leading = self.fonts.constants_at(em).math_leading;
        (ascent / self.fonts.units_per_em * em, descent / self.fonts.units_per_em * em, leading * em)
    }

    /// Rows one under another like lines of text. Each counts as at least a strut of the font's
    /// ascent and descent, so rows of plain symbols keep one baseline distance, and a taller row
    /// pushes its neighbors away. Between them goes the MATH table's `mathLeading`, scaled by
    /// `lineleading`. Origins have y up.
    pub(crate) fn stack(&self, rows: Vec<Row>, em: f64) -> Vec<Line> {
        let (ascent, descent, leading) = self.stack_metrics(em);
        let mut y = 0.0;
        let mut result: Vec<Line> = Vec::with_capacity(rows.len());
        for (index, row) in rows.iter().enumerate() {
            if index > 0 {
                let above = &rows[index - 1];
                y += 0f64.max(above.content.descent.max(descent) + above.leading.resolve(leading) + row.content.ascent.max(ascent));
            }
            result.push(Line { origin: Point::new(row.x, 0.0 - y), content: row.content.clone(), elements: Vec::new() });
        }
        result
    }
}
