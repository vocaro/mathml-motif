//! The entry point for a formula broken into rows: [`lines`] lays the formula out, fits what
//! wraps inside it to the line, breaks it into rows, and finds the narrowest width at which no
//! row overflows.

use super::{Line, Lines, Paragraph, SLOP};
use crate::layout::Engine;
use crate::layout::lines::IndentAlign;
use crate::limits;

impl Engine<'_> {
    /// The rows `paragraph` breaks into, stacked, and the extents of them all.
    fn measured(&mut self, paragraph: &Paragraph, limit: f64, first: f64) -> Result<(Vec<Line>, f64, f64, f64), crate::Error> {
        let auto = (IndentAlign::Left, if paragraph.display { paragraph.em } else { 0.0 });
        let rows = paragraph.rows(limit, first, auto, Some(self.stack_metrics(paragraph.em)), self);
        if paragraph.is_exhausted() {
            return Err(crate::Error::LimitExceeded);
        }
        let lines = self.stack(rows, paragraph.em);
        let (mut width, mut ascent, mut descent) = (0f64, 0f64, 0f64);
        for line in &lines {
            width = width.max(line.origin.x + line.content.width);
            ascent = ascent.max(line.origin.y + line.content.ascent);
            descent = descent.max(line.content.descent - line.origin.y);
        }
        if ![width, ascent, descent].iter().all(|value| value.is_finite() && *value <= limits::EXTENT) {
            return Err(crate::Error::LimitExceeded);
        }
        Ok((lines, width, ascent, descent))
    }

    /// MathML 3, 2.2.1 and 2.1.5.2: a top-level `math`'s `maxwidth`, with the host's available
    /// width the reference for percentages and unitless multiples.
    fn math_maximum_width(&self, root: &crate::mathml::Node, style: &crate::layout::Style, available: f64) -> Option<f64> {
        use crate::length::{Length, Unit};
        if root.name != "math" {
            return None;
        }
        let length = Length::parse(root.attributes.get("maxwidth")?)?;
        if !length.value.is_finite() || length.value < 0.0 {
            return None;
        }
        let context = self.inherit(root, &self.root_context(root, style));
        let width = match length.unit {
            Unit::Points => length.value,
            Unit::Em => length.value * context.font_size,
            Unit::Ex => length.value * self.x_height(&context),
            // Zero is independent of an unknown reference, as for other length attributes.
            Unit::Percent | Unit::Multiple if length.value == 0.0 => 0.0,
            Unit::Percent | Unit::Multiple if available.is_finite() => length.value * available,
            _ => return None,
        };
        (width.is_finite() && width >= 0.0).then_some(width)
    }
}

/// Lays out a formula and breaks it into rows no wider than `maximum_width`, the first no wider
/// than `first_row_maximum_width`, the space left on the text line where an inline formula
/// starts. Lines break where the markup forces them (`linebreak="newline"`, whatever the width)
/// and otherwise at operators, at relations sooner than sums and at sums sooner than products
/// (MathML 3, 3.1.7). Only a unit that cannot break makes a row wider. A top-level `math`'s
/// `maxwidth` can narrow either width, never widen it.
pub fn lines<'a>(
    root: &crate::mathml::Node,
    fonts: &'a crate::font::FontStack,
    style: &crate::layout::Style<'a>,
    maximum_width: f64,
    first_row_maximum_width: Option<f64>,
) -> Result<Lines, crate::Error> {
    limits::with_stack(|| broken_lines(root, fonts, style, maximum_width, first_row_maximum_width))
}

fn broken_lines<'a>(
    root: &crate::mathml::Node,
    fonts: &'a crate::font::FontStack,
    style: &crate::layout::Style<'a>,
    maximum_width: f64,
    first_row_maximum_width: Option<f64>,
) -> Result<Lines, crate::Error> {
    // A line wider than any formula may be is no limit.
    let bound = |width: f64| if width.is_nan() || width > limits::EXTENT { f64::INFINITY } else { width.max(0.0) };
    let host_limit = bound(maximum_width);
    let host_first = first_row_maximum_width.map_or(host_limit, |width| if width.is_nan() { host_limit } else { bound(width) });
    let resolved = crate::defaults::resolve_marking(root);
    if resolved.truncated {
        return Err(crate::Error::LimitExceeded);
    }
    let root = &*resolved.root;
    let mut engine = Engine::new(fonts, style, root);
    engine.marking = !resolved.marked.is_empty();
    let authored = engine.math_maximum_width(root, style, host_limit).map_or(f64::INFINITY, bound);
    let (limit, first) = (host_limit.min(authored), host_first.min(authored));
    let mut passes = 0;
    let paragraph = engine.fitted(root, style, limit, first, &mut passes)?;
    let mut needed = paragraph.widest(&mut engine);
    // Before the search below, so that a formula that takes too much work is refused at once.
    let (mut rows, width, ascent, descent) = engine.measured(&paragraph, limit, first)?;
    for row in &mut rows {
        row.elements = crate::layout::placed_elements(&row.content, &resolved.marked);
    }
    // The width of a stretch in this layout need not reproduce the same layout: wrapping changes
    // height, ink and negative spacing, and indentation and a duplicated operator widen rows. Find
    // the narrowest width that fits by laying the formula out at it.
    if (!engine.pass.wrapped.parts.is_empty() || paragraph.breaks()) && needed > 0.0 {
        let excess = |engine: &mut Engine, passes: &mut usize, width: f64| -> Result<f64, crate::Error> {
            let measured = engine.fitted(root, style, width, width, passes).and_then(|candidate| engine.measured(&candidate, width, width));
            match measured {
                Ok((_, measured, _, _)) => Ok((measured - width).max(0.0)),
                Err(crate::Error::LimitExceeded) => Ok(f64::INFINITY),
                Err(error) => Err(error),
            }
        };
        let (mut low, mut high) = (needed, needed);
        let mut over = excess(&mut engine, &mut passes, high)?;
        if over > SLOP {
            for _ in 0..8 {
                if over <= SLOP || !over.is_finite() || high >= limits::EXTENT {
                    break;
                }
                high = limits::EXTENT.min(high + over.max(SLOP * 2.0));
                over = excess(&mut engine, &mut passes, high)?;
            }
            if limit.is_finite() && needed < limit && (limit < high || over > SLOP) {
                let input = excess(&mut engine, &mut passes, limit)?;
                if input <= SLOP {
                    high = limit;
                    over = input;
                }
            }
            if over > SLOP {
                // Forced rows and negative spacing can reach beyond the natural entire row.
                let natural = engine.fitted(root, style, f64::INFINITY, f64::INFINITY, &mut passes)?;
                let rows = natural.rows(f64::INFINITY, f64::INFINITY, (IndentAlign::Left, 0.0), None, &mut engine);
                let reach = rows.iter().fold(0f64, |reach, row| reach.max(row.x + row.content.width));
                high = limits::EXTENT.min(high.max(natural.entire.0).max(natural.widest(&mut engine)).max(reach));
                over = excess(&mut engine, &mut passes, high)?;
            }
            if over > SLOP && high < limits::EXTENT {
                high = limits::EXTENT;
                over = excess(&mut engine, &mut passes, high)?;
            }
            if over > SLOP {
                return Err(crate::Error::LimitExceeded);
            }
            for _ in 0..40 {
                if high - low <= SLOP {
                    break;
                }
                let middle = (low + high) / 2.0;
                if excess(&mut engine, &mut passes, middle)? <= SLOP {
                    high = middle;
                } else {
                    low = middle;
                }
            }
            needed = high;
        }
    }
    let font_size = engine.root_context(root, style).font_size;
    let axis_height = engine.fonts.constants_at(font_size).axis_height * font_size;
    Ok(Lines { rows, width, ascent, descent, widest_unbreakable: needed, axis_height, fonts: engine.fonts.faces })
}
