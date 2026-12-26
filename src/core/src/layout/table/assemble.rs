//! Assembling a table's box from its grid: the heights of its rows, the place of every cell and
//! label, the backgrounds of its rows, the lines between rows and columns, and the frame.

use std::collections::BTreeMap;

use super::grid::span_width;
use super::{Cell, Grid, Source, list, pick, sum};
use crate::display::{Color, Frame, Item};
use crate::error::Error;
use crate::geometry::{Path, Point, Rect};
use crate::layout::{Context, Engine, MathBox};
use crate::length::flag;
use crate::mathml::Node;

impl Engine<'_> {
    #[allow(clippy::too_many_arguments)]
    pub(super) fn assemble_table(&mut self, attributes: &BTreeMap<String, String>, row_nodes: &[Node], context: &Context, mut grid: Grid, labels: Vec<Option<Cell>>, sources: &[Vec<Source>], row_axes: &[f64], depth: usize) -> Result<MathBox, Error> {
        let columns = grid.columns;
        let row_count = grid.rows.len();
        let (em, ex) = (context.font_size, self.x_height(context));
        let spacing = |engine: &Self, name: &str, standard: f64, count: usize| -> Vec<f64> {
            let values = list(attributes.get(name));
            (0..count)
                .map(|index| {
                    pick(&values, index)
                        .and_then(|value| engine.length(Some(&value.to_string()), context, Some(em)))
                        .map_or(standard, |value| value.max(0.0))
                })
                .collect()
        };
        let row_gaps = spacing(self, "rowspacing", ex, row_count.saturating_sub(1));
        let column_gaps = spacing(self, "columnspacing", 0.8 * em, columns.saturating_sub(1));
        let row_lines = list(attributes.get("rowlines"));
        let column_lines = list(attributes.get("columnlines"));
        let frame = attributes.get("frame").map_or("none".to_string(), |value| value.trim().to_lowercase());
        let framing = list(attributes.get("framespacing"));
        let frame_length = |index: usize, standard: f64| pick(&framing, index).and_then(|value| self.length(Some(&value.to_string()), context, None)).unwrap_or(standard);
        let frame_x = if frame == "none" { 0.0 } else { frame_length(0, 0.4 * em) };
        let frame_y = if frame == "none" { 0.0 } else { frame_length(1, 0.5 * ex) };
        let table_align = list(attributes.get("columnalign"));
        let label_gap = self.length(attributes.get("minlabelspacing"), context, Some(em)).unwrap_or(0.8 * em).max(0.0);
        let side = attributes.get("side").map_or("right".to_string(), |value| value.trim().to_lowercase());
        let may_overlap = side == "leftoverlap" || side == "rightoverlap";
        let label_gutter = labels.iter().flatten().map(|label| label.contents.width).reduce(f64::max).map_or(0.0, |width| width + label_gap);
        let mut sizing = self.sizing(attributes, context, columns, if may_overlap { 0.0 } else { label_gutter });
        let fixed = sum(&column_gaps) + 2.0 * frame_x + sizing.label_gutter;
        // Cells too wide for their columns wrap, as narrow as the line asks.
        let scopes = list(attributes.get("alignmentscope"));
        let rtl = context.right_to_left;
        let (mut widths, minimum) = self.wrap_cells(&mut grid, sources, &table_align, &column_gaps, fixed, may_overlap.then_some(label_gutter), &scopes, rtl, &mut sizing, depth)?;
        let label_width = sizing.label_gutter;
        let overlaps = label_width < label_gutter;
        let allocated = if sizing.is_active() { widths.clone() } else { Vec::new() };
        self.stretch_cells(&mut grid, sources, &row_gaps, &column_gaps, &widths, &allocated, depth)?;
        grid.align_columns(&scopes, rtl)?;
        let stretched = grid.widths(sizing.equal, &column_gaps);
        if columns > 0 {
            widths = widths.iter().zip(&stretched).map(|(&a, &b)| a.max(b)).collect();
        }
        if sizing.equal {
            widths = vec![widths.iter().copied().fold(0.0, f64::max); widths.len()];
        }

        let with_label = |row: &[Cell], index: usize| -> Vec<Cell> {
            let mut cells = row.to_vec();
            if !overlaps {
                cells.extend(labels[index].clone());
            }
            cells
        };
        let mut ascents = vec![0.0f64; row_count];
        let mut descents = vec![0.0f64; row_count];
        for (index, row) in grid.rows.iter().enumerate() {
            let mut tallest = 0.0f64;
            for cell in with_label(row, index) {
                if cell.row_span == 1 {
                    tallest = tallest.max(cell.contents.height());
                }
                if cell.row_align != "baseline" && cell.row_align != "axis" {
                    continue;
                }
                let shift = if cell.row_align == "axis" { row_axes[index] - cell.axis } else { 0.0 };
                ascents[index] = ascents[index].max(cell.contents.ascent + shift);
                if cell.row_span == 1 {
                    descents[index] = descents[index].max(cell.contents.descent - shift);
                }
            }
            let extra = (tallest - ascents[index] - descents[index]).max(0.0) / 2.0;
            ascents[index] += extra;
            descents[index] += extra;
        }
        for (index, row) in grid.rows.iter().enumerate() {
            for cell in with_label(row, index).into_iter().filter(|cell| cell.row_span > 1) {
                let end = index + cell.row_span;
                let anchored = cell.row_align == "baseline" || cell.row_align == "axis";
                let shift = if cell.row_align == "axis" { row_axes[index] - cell.axis } else { 0.0 };
                let available = sum(&descents[index..end]) + sum(&ascents[index + 1..end]) + sum(&row_gaps[index..end - 1])
                    + if anchored { 0.0 } else { ascents[index] };
                let required = if anchored { cell.contents.descent - shift } else { cell.contents.height() };
                let extra = (required - available).max(0.0) / cell.row_span as f64;
                for descent in &mut descents[index..end] {
                    *descent += extra;
                }
            }
        }
        if flag(attributes.get("equalrows").map(String::as_str)) == Some(true) {
            let tallest = ascents.iter().zip(&descents).map(|(a, d)| a + d).fold(0.0, f64::max);
            for index in 0..row_count {
                let extra = (tallest - ascents[index] - descents[index]).max(0.0) / 2.0;
                ascents[index] += extra;
                descents[index] += extra;
            }
        }

        let grid_width = sum(&widths) + sum(&column_gaps);
        let height = sum(&ascents) + sum(&descents) + sum(&row_gaps) + 2.0 * frame_y;
        // `align`: axis (default), center or baseline, top, bottom, for the whole table or for
        // the row whose number follows, counted from the bottom when negative. A number that
        // names no row is ignored (MathML 3, 3.5.1.2).
        let align_parts = list(attributes.get("align"));
        let mut baselines = Vec::with_capacity(row_count);
        let mut y = frame_y;
        for index in 0..row_count {
            baselines.push(y + ascents[index]);
            y += ascents[index] + descents[index] + row_gaps.get(index).copied().unwrap_or(0.0);
        }
        let axis = self.axis(context);
        let alignment = align_parts.first().map_or("axis", String::as_str);
        let rows = row_count as i64;
        let numbered = align_parts.get(1).and_then(|number| number.parse::<i64>().ok()).filter(|&number| number != 0 && (-rows..=rows).contains(&number));
        let top = match numbered {
            Some(number) => {
                let row = if number > 0 { number - 1 } else { rows + number } as usize;
                match alignment {
                    "top" => baselines[row] - ascents[row],
                    "bottom" => baselines[row] + descents[row],
                    "center" => baselines[row] + (descents[row] - ascents[row]) / 2.0,
                    "axis" => baselines[row] - row_axes[row] + axis,
                    _ => baselines[row],
                }
            }
            None => match alignment {
                "top" => 0.0,
                "bottom" => height,
                "center" | "baseline" => height / 2.0,
                _ => height / 2.0 + axis,
            },
        };
        let mut result = MathBox::default();
        let labels_left = side.starts_with("left");
        let grid_x = if labels_left { label_width } else { 0.0 };
        let mut column_starts = Vec::with_capacity(columns);
        let mut column_ends = Vec::with_capacity(columns);
        let mut x = grid_x + frame_x;
        for (index, width) in widths.iter().enumerate() {
            column_starts.push(x);
            column_ends.push(x + width);
            x += width + column_gaps.get(index).copied().unwrap_or(0.0);
        }
        // Grid indices stay in source order. Reflect column edges, not cells, physical column
        // alignment or the labels, which are placed apart.
        if rtl {
            for index in 0..widths.len() {
                let start = column_starts[index];
                column_starts[index] = 2.0 * grid_x + grid_width + 2.0 * frame_x - column_ends[index];
                column_ends[index] = 2.0 * grid_x + grid_width + 2.0 * frame_x - start;
            }
        }
        let cell_baseline = |cell: &Cell, row: usize| {
            let end = row + cell.row_span - 1;
            let cell_top = top - baselines[row] + ascents[row];
            let cell_bottom = top - baselines[end] - descents[end];
            match cell.row_align.as_str() {
                "top" => cell_top - cell.contents.ascent,
                "bottom" => cell_bottom + cell.contents.descent,
                "center" => (cell_top + cell_bottom - cell.contents.ascent + cell.contents.descent) / 2.0,
                "axis" => top - baselines[row] + row_axes[row] - cell.axis,
                _ => top - baselines[row],
            }
        };
        // A row's background is behind its cells and the gaps between them, and reaches over its
        // label where that is beside the table. The gaps between rows are not a row's
        // (`rowspacing`, MathML 3, 3.5.1.2). All are behind the cells, which may span rows.
        let band = |index: usize| {
            let (mut left, mut right) = (grid_x + frame_x, grid_x + frame_x + grid_width);
            if labels[index].is_some() && !overlaps {
                if labels_left { left = 0.0 } else { right += frame_x + label_width }
            }
            Rect::new(left, top - baselines[index] - descents[index], right - left, ascents[index] + descents[index])
        };
        let is_row = |row: &&Node| matches!(row.name.as_str(), "mtr" | "mlabeledtr");
        let mut filled = vec![false; row_count];
        for (index, row) in row_nodes.iter().enumerate().filter(|(_, row)| is_row(row)) {
            let Some(color) = row.attributes.get("mathbackground").and_then(|value| Color::parse(value)) else { continue };
            result.items.push(Item::Rect(band(index), color));
            filled[index] = true;
        }
        for (index, row) in grid.rows.iter().enumerate() {
            // A marked row's box is its band, made larger to cover what its cells draw. A row that
            // draws nothing has none.
            let element = row_nodes.get(index).filter(is_row).and_then(|row| self.element(row));
            let mut frame = element.filter(|_| filled[index]).map(|_| band(index));
            let mut cover = |contents: &MathBox, at: Point| {
                if let Some(ink) = element.and_then(|_| contents.ink()) {
                    let ink = Rect::new(ink.x + at.x, ink.y + at.y, ink.width, ink.height);
                    frame = Some(frame.unwrap_or_else(|| band(index)).union(&ink));
                }
            };
            for cell in row {
                let width = span_width(cell, &widths, &column_gaps);
                let offset = match cell.align.as_deref().or_else(|| pick(&table_align, cell.column)).unwrap_or("center") {
                    "left" => 0.0,
                    "right" => width - cell.contents.width,
                    _ => (width - cell.contents.width) / 2.0,
                };
                let start = column_starts[if rtl { cell.column + cell.column_span - 1 } else { cell.column }];
                let at = Point::new(start + offset, cell_baseline(cell, index));
                cover(&cell.contents, at);
                result.add(&cell.contents, at);
            }
            if let Some(label) = &labels[index] {
                // Beside the table, labels are aligned with each other.
                let slack = label_width - label_gap - label.contents.width;
                let indent = match label.align.as_deref() {
                    Some("right") => slack,
                    Some("center") => slack / 2.0,
                    _ => 0.0,
                };
                let label_x = match (overlaps, labels_left) {
                    (true, true) => grid_x,
                    (true, false) => grid_x + grid_width + 2.0 * frame_x - label.contents.width,
                    (false, true) => indent,
                    (false, false) => grid_x + grid_width + 2.0 * frame_x + label_gap + indent,
                };
                let label_y = if !overlaps {
                    cell_baseline(label, index)
                } else if label.row_align == "top" {
                    top - baselines[index] + ascents[index] + label_gap + label.contents.descent
                } else {
                    let last = index + label.row_span - 1;
                    top - baselines[last] - descents[last] - label_gap - label.contents.ascent
                };
                cover(&label.contents, Point::new(label_x, label_y));
                result.add(&label.contents, Point::new(label_x, label_y));
            }
            if let (Some(element), Some(rect)) = (element, frame) {
                result.frames.push(Frame { element, rect });
            }
        }

        // Lines, half-way through the gaps. A stroke reaches half its thickness to either side of
        // its path and, with round caps, as far past its ends, so lines keep that far inside the
        // table's edges, as the frame does. A table too small to hold a line that way has none.
        let stroke = self.constant(|c| c.fraction_rule_thickness, context);
        let (mut solid, mut dashed) = (Path::new(), Path::new());
        let (grid_left, grid_right) = (grid_x, grid_x + grid_width + 2.0 * frame_x);
        let (inside_left, inside_right) = (grid_left + stroke / 2.0, grid_right - stroke / 2.0);
        let (inside_top, inside_bottom) = (top - stroke / 2.0, top - height + stroke / 2.0);
        let has_room = inside_left <= inside_right && inside_bottom <= inside_top;
        let mut row_blocks: Vec<Vec<(f64, f64)>> = vec![Vec::new(); row_gaps.len()];
        let mut column_blocks: Vec<Vec<(f64, f64)>> = vec![Vec::new(); column_gaps.len()];
        for (index, row) in grid.rows.iter().enumerate() {
            for cell in row {
                let last_column = cell.column + cell.column_span - 1;
                let leading = match (cell.column == 0, rtl) {
                    (true, true) => inside_right,
                    (true, false) => inside_left,
                    (false, true) => column_ends[cell.column] + column_gaps[cell.column - 1] / 2.0,
                    (false, false) => column_starts[cell.column] - column_gaps[cell.column - 1] / 2.0,
                };
                let trailing = match (last_column == columns - 1, rtl) {
                    (true, true) => inside_left,
                    (true, false) => inside_right,
                    (false, true) => column_starts[last_column] - column_gaps[last_column] / 2.0,
                    (false, false) => column_ends[last_column] + column_gaps[last_column] / 2.0,
                };
                let (left, right) = (leading.min(trailing), leading.max(trailing));
                for boundary in index..index + cell.row_span - 1 {
                    if left <= right {
                        row_blocks[boundary].push((left, right));
                    }
                }
                let last_row = index + cell.row_span - 1;
                let upper = if index == 0 { inside_top } else { top - baselines[index] + ascents[index] + row_gaps[index - 1] / 2.0 };
                let lower = if last_row == row_count - 1 { inside_bottom } else { top - baselines[last_row] - descents[last_row] - row_gaps[last_row] / 2.0 };
                for boundary in cell.column..last_column {
                    if lower <= upper {
                        column_blocks[boundary].push((lower, upper));
                    }
                }
            }
        }
        // What is left of a line after spanning cells, its round caps kept outside them.
        let segments = |from: f64, to: f64, blocks: &mut Vec<(f64, f64)>| -> Vec<(f64, f64)> {
            blocks.sort_by(|a, b| a.0.total_cmp(&b.0));
            let mut result = Vec::new();
            let mut cursor = from;
            for &(low, high) in blocks.iter() {
                let (start, end) = (from.max(low - stroke / 2.0), to.min(high + stroke / 2.0));
                if start > end {
                    continue;
                }
                if start > cursor {
                    result.push((cursor, start));
                }
                cursor = cursor.max(end);
            }
            if cursor < to {
                result.push((cursor, to));
            }
            result
        };
        let mut line_y = top - frame_y;
        for index in 0..row_gaps.len() {
            line_y -= ascents[index] + descents[index] + row_gaps[index] / 2.0;
            if let Some(style) = pick(&row_lines, index).filter(|style| *style != "none" && has_room) {
                let path = if style == "dashed" { &mut dashed } else { &mut solid };
                let y = line_y.max(inside_bottom).min(inside_top);
                for (left, right) in segments(inside_left, inside_right, &mut row_blocks[index]) {
                    path.move_to(Point::new(left, y));
                    path.line_to(Point::new(right, y));
                }
            }
            line_y -= row_gaps[index] / 2.0;
        }
        let mut line_x = grid_x + frame_x;
        for index in 0..column_gaps.len() {
            line_x += widths[index] + column_gaps[index] / 2.0;
            if let Some(style) = pick(&column_lines, index).filter(|style| *style != "none" && has_room) {
                let physical = if rtl { grid_left + grid_right - line_x } else { line_x };
                let path = if style == "dashed" { &mut dashed } else { &mut solid };
                let x = physical.max(inside_left).min(inside_right);
                for (bottom, top) in segments(inside_bottom, inside_top, &mut column_blocks[index]) {
                    path.move_to(Point::new(x, top));
                    path.line_to(Point::new(x, bottom));
                }
            }
            line_x += column_gaps[index] / 2.0;
        }
        if frame != "none" && has_room {
            let rect = Rect::new(grid_left + stroke / 2.0, top - height + stroke / 2.0, grid_right - grid_left - stroke, height - stroke);
            if frame == "dashed" { dashed.add_rect(rect) } else { solid.add_rect(rect) }
        }
        if !solid.is_empty() {
            result.items.push(Item::Path { path: solid, line_width: stroke, color: context.color, fill: false });
        }
        if !dashed.is_empty() {
            result.items.push(Item::Dashes { path: dashed, line_width: stroke, color: context.color, lengths: vec![stroke * 4.0, stroke * 3.0] });
        }
        result.width = grid_width + 2.0 * frame_x + label_width;
        result.ascent = top;
        result.descent = height - top;
        if overlaps {
            if let Some(ink) = result.ink() {
                result.ascent = result.ascent.max(ink.max_y());
                result.descent = result.descent.max(-ink.y);
                if ink.x < 0.0 {
                    // A label wider than the grid moves the drawing right.
                    let shift = -ink.x;
                    let mut moved = MathBox::new(result.width + shift, result.ascent, result.descent);
                    moved.add(&result, Point::new(shift, 0.0));
                    moved.width = moved.width.max(ink.max_x() + shift);
                    result = moved;
                } else {
                    result.width = result.width.max(ink.max_x());
                }
            }
        }
        let widest_label = labels.iter().flatten().map(|label| label.contents.width).fold(0.0, f64::max);
        result.table_minimum_width = Some(if may_overlap { minimum.max(widest_label) } else { minimum });
        Ok(result)
    }
}
