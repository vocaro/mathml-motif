//! Wrapping a table to the line, ported from `wrapCells` in the Swift engine's
//! `LineBreaking.swift`: the columns of a table wider than the line are narrowed, and the cells
//! that no longer fit theirs are broken into stacked rows.

use super::grid::span_width;
use super::{Cell, Grid, Sizing, Source, sum};
use crate::error::Error;
use crate::layout::align::{Scope, scope};
use crate::layout::lines::IndentAlign;
use crate::layout::paragraph::{Paragraph, SLOP};
use crate::layout::wrap::WrapPart;
use crate::layout::{Embellishment, Engine};

impl Engine<'_> {
    /// Narrows the columns of a table wider than the line, and wraps the cells that no longer fit
    /// theirs into stacked rows: a column's width "should be used as the line wrapping width for
    /// linebreaking, and each entry in an mtable is linewrapped as needed" (MathML 3, 3.1.7.1).
    /// Columns narrower than an equal share keep their width and the rest share what is left,
    /// none below its widest unbreakable unit. A cell with a forced break is stacked whatever the
    /// width. `fixed` is the width of everything but the columns. Labels that may overlap the rows
    /// go beside the table where the budget has room for it whole and for `overlap_gutter`, which
    /// `sizing` then has. Returns the columns' widths and the least the table can be, which is its
    /// width without that gutter.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn wrap_cells(&mut self, grid: &mut Grid, sources: &[Vec<Source>], column_align: &[String], gaps: &[f64], mut fixed: f64, overlap_gutter: Option<f64>, scopes: &[String], right_to_left: bool, sizing: &mut Sizing, depth: usize) -> Result<(Vec<f64>, f64), Error> {
        let part = self.pass.wrapped.parts.len();
        let budget = self.next_wrap_width();
        self.pass.wrapped.parts.push(WrapPart { natural: 0.0, width: 0.0, minimum: 0.0 });
        let align = |cell: &Cell| -> IndentAlign {
            let name = cell.align.clone().or_else(|| column_align.get(cell.column.min(column_align.len().saturating_sub(1))).cloned());
            match name.as_deref() {
                Some("left") => IndentAlign::Left,
                Some("right") => IndentAlign::Right,
                _ => IndentAlign::Center,
            }
        };
        let original = grid.rows.clone();
        let has_groups = grid.rows.iter().flatten().any(|cell| {
            scope(scopes, cell.column, cell.column_span) == Scope::Local && !cell.contents.alignment_groups(&cell.group_align).is_empty()
        });
        // Asked before a forced break stacks a cell, which is then a box and no row.
        let several = grid.rows.iter().flatten().any(|cell| cell.contents.row.as_ref().is_some_and(|row| row.several));
        let mut paragraphs: Vec<Vec<Option<Paragraph>>> = grid.rows.iter().map(|row| row.iter().map(|_| None).collect()).collect();
        for row in 0..grid.rows.len() {
            for column in 0..grid.rows[row].len() {
                let cell = &grid.rows[row][column];
                if !cell.contents.row.as_ref().is_some_and(|row| row.forced) {
                    continue;
                }
                let paragraph = Paragraph::new(cell.contents.clone(), 0.0);
                let alignment = align(cell);
                if let Some(stacked) = self.wrapped_paragraph(&paragraph, f64::INFINITY, alignment) {
                    grid.rows[row][column].contents = stacked;
                }
                paragraphs[row][column] = Some(paragraph);
            }
        }
        let unaligned_rows = grid.rows.clone();
        grid.align_columns(scopes, right_to_left)?;
        let mut natural = grid.widths(sizing.equal, gaps);
        let natural_rows = std::mem::replace(&mut grid.rows, unaligned_rows);
        let without_gutter = fixed;
        if let Some(gutter) = overlap_gutter {
            let table = (sum(&sizing.minimum(&natural)) + fixed).max(sizing.requested.unwrap_or(0.0));
            if table + gutter <= budget + SLOP {
                fixed += gutter;
                sizing.reserve(gutter);
            }
        }
        let mut width = sum(&natural) + fixed;
        self.pass.wrapped.parts[part] = WrapPart { natural: width, width, minimum: width };
        for row in 0..grid.rows.len() {
            for column in 0..grid.rows[row].len() {
                if paragraphs[row][column].is_none() {
                    paragraphs[row][column] = Some(Paragraph::new(grid.rows[row][column].contents.clone(), 0.0));
                }
            }
        }
        let mut cell_minima = vec![Vec::new(); grid.rows.len()];
        for row in 0..grid.rows.len() {
            for column in 0..grid.rows[row].len() {
                let paragraph = paragraphs[row][column].as_ref().unwrap();
                let least = if paragraph.has_table() {
                    Paragraph::minimum_tables(&original[row][column].contents).widest(self)
                } else {
                    paragraph.widest(self)
                };
                cell_minima[row].push(least.min(grid.rows[row][column].contents.width));
            }
        }
        let mut least = grid.widths_by(sizing.equal, gaps, |row, index, _| cell_minima[row][index]);
        let mut minimum = sum(&least) + without_gutter;
        // The least an aligned column can be is the shared room of its broken groups, not its widest
        // unit: lay the cells out as narrow as they go and align them.
        let mut minimum_rows = None;
        if has_groups {
            let unaligned_rows = grid.rows.clone();
            for row in 0..grid.rows.len() {
                for column in 0..grid.rows[row].len() {
                    let rebuilt = if paragraphs[row][column].as_ref().unwrap().has_table() {
                        let rebuilt = self.relayout(sources[row][column].node, &sources[row][column].context, 0.0, Embellishment::NONE, depth + 2)?;
                        grid.rows[row][column].contents = rebuilt.clone();
                        Some(Paragraph::new(rebuilt, 0.0))
                    } else {
                        None
                    };
                    let paragraph = rebuilt.as_ref().or(paragraphs[row][column].as_ref()).unwrap();
                    let alignment = align(&grid.rows[row][column]);
                    if let Some(stacked) = self.wrapped_paragraph(paragraph, 0.0, alignment) {
                        grid.rows[row][column].contents = stacked;
                    }
                }
            }
            grid.align_columns(scopes, right_to_left)?;
            let smallest = grid.widths(sizing.equal, gaps);
            let smallest_rows = std::mem::replace(&mut grid.rows, unaligned_rows);
            // Negative spacing, or ink that depends on height, may make breaking wider.
            if sum(&smallest) + fixed < width {
                minimum = sum(&smallest) + without_gutter;
                least = smallest;
                minimum_rows = Some(smallest_rows);
            } else {
                minimum = sum(&natural) + without_gutter;
                least = natural.clone();
                minimum_rows = Some(natural_rows.clone());
            }
        }
        // Wraps each cell wider than its share of `shares`.
        let mut wrap_to = |engine: &mut Self, grid: &mut Grid, shares: &[f64]| -> Result<(), Error> {
            for row in 0..grid.rows.len() {
                for column in 0..grid.rows[row].len() {
                    let share = span_width(&grid.rows[row][column], shares, gaps);
                    if grid.rows[row][column].contents.width <= share + SLOP {
                        continue;
                    }
                    let mut paragraph = paragraphs[row][column].take().unwrap();
                    if paragraph.has_table() {
                        let rebuilt = engine.relayout(sources[row][column].node, &sources[row][column].context, share, Embellishment::NONE, depth + 2)?;
                        grid.rows[row][column].contents = rebuilt.clone();
                        paragraph = Paragraph::new(rebuilt, 0.0);
                    }
                    let alignment = align(&grid.rows[row][column]);
                    if let Some(stacked) = engine.wrapped_paragraph(&paragraph, share, alignment) {
                        grid.rows[row][column].contents = stacked;
                    }
                    paragraphs[row][column] = Some(paragraph);
                }
            }
            Ok(())
        };
        if sizing.is_active() {
            least = sizing.minimum(&least);
            minimum = sum(&least) + without_gutter;
            if least.is_empty() {
                if let Some(desired) = sizing.requested {
                    width = fixed.max(desired.min(budget));
                    if width > minimum + SLOP {
                        self.loose(width);
                    }
                    self.pass.wrapped.parts[part] = WrapPart { natural: width, width, minimum };
                    self.note(width, minimum, true);
                    return Ok((vec![(width - fixed).max(0.0)], minimum));
                }
            }
            let shares = sizing.allocate(&natural, &least, budget, fixed);
            wrap_to(self, grid, &shares)?;
            grid.align_columns(scopes, right_to_left)?;
            let mut measured = grid.widths(sizing.equal, gaps);
            // Breaking a cell takes no account of the room other cells add to its groups.
            if let Some(rows) = minimum_rows.filter(|_| sum(&measured) > sum(&shares) + SLOP) {
                grid.rows = rows;
                measured = grid.widths(sizing.equal, gaps);
            }
            let mut tracks: Vec<f64> = shares.iter().zip(&measured).map(|(&a, &b)| a.max(b)).collect();
            if sizing.equal {
                tracks = vec![tracks.iter().copied().fold(0.0, f64::max); tracks.len()];
            }
            width = sum(&tracks) + fixed;
            if width > minimum + SLOP {
                self.loose(width);
            }
            self.pass.wrapped.parts[part] = WrapPart { natural: width.max(sum(&natural) + fixed), width, minimum };
            self.note(width, minimum, true);
            return Ok((tracks, minimum));
        }
        // Nested minima are found even without a finite budget: the containing table needs them.
        let line = self.wrap.line_width;
        if !(line.is_finite() && width > budget.min(line / 2.0)) {
            grid.rows = natural_rows;
            if several || width > minimum + SLOP {
                self.loose(width);
            }
            self.pass.wrapped.parts[part].minimum = minimum;
            return Ok((natural, minimum));
        }
        if budget <= minimum + SLOP {
            if let Some(rows) = minimum_rows {
                grid.rows = rows;
                self.pass.wrapped.parts[part].width = minimum;
                self.pass.wrapped.parts[part].minimum = minimum;
                return Ok((least, minimum));
            }
        }
        if width > budget + SLOP {
            let room = budget - fixed;
            let upper: Vec<f64> = natural.iter().zip(&least).map(|(&a, &b)| a.max(b)).collect();
            let filled = |level: f64| -> f64 { upper.iter().zip(&least).map(|(&upper, &least)| upper.min(least.max(level))).sum() };
            let (mut low, mut high) = (0.0f64, upper.iter().copied().fold(0.0, f64::max));
            if filled(0.0) < room {
                for _ in 0..48 {
                    let level = (low + high) / 2.0;
                    if filled(level) <= room { low = level } else { high = level }
                }
            }
            let shares: Vec<f64> = upper.iter().zip(&least).map(|(&upper, &least)| upper.min(least.max(low))).collect();
            wrap_to(self, grid, &shares)?;
            grid.align_columns(scopes, right_to_left)?;
            natural = grid.widths(sizing.equal, gaps);
            width = sum(&natural) + fixed;
            if let Some(rows) = minimum_rows.filter(|_| width > budget + SLOP) {
                grid.rows = rows;
                width = minimum;
            }
        } else {
            grid.rows = natural_rows;
        }
        if width > minimum + SLOP {
            self.loose(width);
        }
        self.pass.wrapped.parts[part].width = width;
        self.pass.wrapped.parts[part].minimum = minimum;
        self.note(width, minimum, true);
        Ok((grid.widths(sizing.equal, gaps), minimum))
    }
}
