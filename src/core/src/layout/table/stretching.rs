//! Operators that are cells, ported from the Swift engine's `TableStretching.swift`: a cell that
//! is an embellished stretchy operator is laid out again to cover its row or its column
//! (MathML 3, 3.2.5.8).

use super::grid::span_width;
use super::{Grid, Source, sum};
use crate::error::Error;
use crate::layout::row::Rows;
use crate::layout::token::{has_glyph, operator_flags};
use crate::layout::{Embellishment, Engine, MathBox, Stretch};
use crate::length::flag;
use crate::limits;
use crate::mathml::Node;
use crate::operator::Flags;

/// A stretchy operator that is all of a cell: its core, and the path of child indices to it.
struct OperatorCell {
    core: Node,
    path: Vec<usize>,
    horizontal: bool,
}

/// The core of an `mtd` that holds one embellished operator, with the path to it.
fn table_operator_core(rows: &Rows, source: &Node) -> Option<(Node, Vec<usize>)> {
    if source.name != "mtd" || source.children.len() != 1 {
        return None;
    }
    let mut node = &source.children[0];
    let mut path = vec![0];
    for _ in 0..limits::DEPTH {
        if node.name == "mo" {
            return Some((node.clone(), path));
        }
        let child = rows.core_index(node)?;
        path.push(child);
        node = node.children.get(child)?;
    }
    None
}

/// `source` with the node at `path` replaced by `core`.
fn replacing_core(source: &Node, path: &[usize], core: Node) -> Node {
    let Some((&first, rest)) = path.split_first() else { return core };
    let mut copy = source.clone();
    copy.children[first] = replacing_core(&source.children[first], rest, core);
    copy
}

impl Engine<'_> {
    /// MathML 3, 3.2.5.8: a cell that is an embellished operator stretches to cover its row or
    /// column. A spanning neighbor counts only when its whole span is within the operator's.
    /// Every target is measured before any cell is laid out again.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn stretch_cells(&mut self, grid: &mut Grid, sources: &[Vec<Source>], row_gaps: &[f64], column_gaps: &[f64], widths: &[f64], allocated_widths: &[f64], depth: usize) -> Result<(), Error> {
        let measured = grid.rows.clone();
        let mut operators: Vec<Vec<Option<OperatorCell>>> = Vec::new();
        for row in sources {
            let mut found = Vec::new();
            for source in row {
                found.push(table_operator_core(&self.rows, source.node).filter(|(core, _)| {
                    operator_flags(core, None).contains(Flags::STRETCHY)
                        && (!has_glyph(core) || flag(core.attributes.get("stretchy").map(String::as_str)) == Some(true))
                }).map(|(core, path)| {
                    let horizontal = self.is_horizontal(&core);
                    OperatorCell { core, path, horizontal }
                }));
            }
            operators.push(found);
        }
        let mut natural: Vec<Vec<Option<MathBox>>> = measured.iter().map(|row| vec![None; row.len()]).collect();
        let mut plans: Vec<(usize, usize, Node, Stretch)> = Vec::new();
        for row in 0..measured.len() {
            for index in 0..measured[row].len() {
                let Some(op) = &operators[row][index] else { continue };
                let cell = &measured[row][index];
                // Authored widths are a further target, apart from the content's widths.
                let allocated = if op.horizontal && allocated_widths.len() == grid.columns { span_width(cell, allocated_widths, column_gaps) } else { 0.0 };
                let mut peers = Vec::new();
                let mut stretchy_peers = Vec::new();
                for other_row in 0..measured.len() {
                    // Row spans can only hold cells that start within their rows.
                    if !op.horizontal && !(row..row + cell.row_span).contains(&other_row) {
                        continue;
                    }
                    for other_index in 0..measured[other_row].len() {
                        self.count_table_work(1)?;
                        if row == other_row && index == other_index {
                            continue;
                        }
                        let other = &measured[other_row][other_index];
                        let contained = if op.horizontal {
                            other.column >= cell.column && other.column + other.column_span <= cell.column + cell.column_span
                        } else {
                            other_row + other.row_span <= row + cell.row_span
                        };
                        if !contained {
                            continue;
                        }
                        if operators[other_row][other_index].as_ref().map(|other| other.horizontal) == Some(op.horizontal) {
                            stretchy_peers.push((other_row, other_index));
                        } else {
                            peers.push((other_row, other_index));
                        }
                    }
                }
                // No neighbor means nothing to stretch to. When every neighbor stretches, use
                // their sizes before stretching.
                if peers.is_empty() && stretchy_peers.is_empty() && !op.core.attributes.contains_key("minsize") && allocated <= cell.contents.width {
                    continue;
                }
                let all_stretchy = peers.is_empty();
                if all_stretchy {
                    peers = stretchy_peers;
                    peers.push((row, index));
                }
                let mut boxes = Vec::with_capacity(peers.len());
                for &(peer_row, peer_index) in &peers {
                    if !all_stretchy {
                        boxes.push(measured[peer_row][peer_index].contents.clone());
                        continue;
                    }
                    if natural[peer_row][peer_index].is_none() {
                        let size = match &operators[peer_row][peer_index] {
                            None => measured[peer_row][peer_index].contents.clone(),
                            Some(peer) => {
                                let mut core = peer.core.clone();
                                core.attributes.insert("stretchy".into(), "false".into());
                                let source = &sources[peer_row][peer_index];
                                let node = replacing_core(source.node, &peer.path, core);
                                self.relayout(&node, &source.context, span_width(&measured[peer_row][peer_index], widths, column_gaps), Embellishment::NONE, depth + 2)?
                            }
                        };
                        natural[peer_row][peer_index] = Some(size);
                    }
                    boxes.push(natural[peer_row][peer_index].clone().unwrap());
                }
                let source = &sources[row][index];
                let stretch = if op.horizontal {
                    let mut target = boxes.iter().map(|peer| peer.width).fold(allocated, f64::max);
                    // The same author bounds as vertical stretching, relative to the core's own
                    // width, without scripts or limits.
                    if op.core.attributes.contains_key("minsize") || op.core.attributes.contains_key("maxsize") {
                        let mut outer = self.inherit(source.node, &source.context);
                        let mut node = source.node;
                        for (position, &child) in op.path.iter().enumerate() {
                            node = &node.children[child];
                            if position + 1 < op.path.len() {
                                outer = self.inherit(node, &outer);
                            }
                        }
                        let core_context = self.inherit(&op.core, &outer);
                        let mut core = op.core.clone();
                        core.attributes.insert("stretchy".into(), "false".into());
                        let normal = self.relayout(&core, &outer, f64::INFINITY, Embellishment::NONE, depth + 2)?;
                        let minimum = self.length(op.core.attributes.get("minsize"), &core_context, Some(normal.width)).unwrap_or(0.0).max(0.0);
                        target = target.max(minimum);
                        if let Some(maximum) = self.length(op.core.attributes.get("maxsize"), &core_context, Some(normal.width)) {
                            target = target.min(maximum.max(minimum));
                        }
                    }
                    Stretch::Horizontal { width: target }
                } else {
                    let mut ascents = vec![0.0f64; cell.row_span];
                    let mut descents = vec![0.0f64; cell.row_span];
                    let mut spanning = Vec::new();
                    for (&(peer_row, peer_index), peer) in peers.iter().zip(boxes) {
                        let other = &measured[peer_row][peer_index];
                        let mut peer = peer;
                        if other.row_align == "axis" {
                            let shift = self.axis(&sources[peer_row][peer_index].context) - other.axis;
                            peer.ascent += shift;
                            peer.descent -= shift;
                        }
                        let offset = peer_row - row;
                        if other.row_span == 1 {
                            ascents[offset] = ascents[offset].max(peer.ascent);
                            descents[offset] = descents[offset].max(peer.descent);
                        } else {
                            spanning.push((offset, other.row_span, peer));
                        }
                    }
                    for (offset, span, peer) in spanning {
                        let end = offset + span;
                        ascents[offset] = ascents[offset].max(peer.ascent);
                        let available = sum(&ascents[offset + 1..end]) + sum(&descents[offset..end]) + sum(&row_gaps[row + offset..row + end - 1]);
                        let extra = (peer.descent - available).max(0.0) / span as f64;
                        for descent in &mut descents[offset..end] {
                            *descent += extra;
                        }
                    }
                    let own_shift = if cell.row_align == "axis" { self.axis(&source.context) - cell.axis } else { 0.0 };
                    Stretch::Vertical {
                        ascent: ascents[0] - own_shift,
                        descent: sum(&descents) + sum(&ascents[1..]) + sum(&row_gaps[row..row + cell.row_span - 1]) + own_shift,
                    }
                };
                // Symmetric stretching in a table applies only to baseline and axis alignment.
                let node = if !op.horizontal && cell.row_align != "baseline" && cell.row_align != "axis" {
                    let mut core = op.core.clone();
                    core.attributes.insert("symmetric".into(), "false".into());
                    replacing_core(source.node, &op.path, core)
                } else {
                    source.node.clone()
                };
                plans.push((row, index, node, stretch));
            }
        }
        if plans.is_empty() {
            return Ok(());
        }
        // An operator that stretches may change the room of its group, and so every cell's place in
        // the column.
        for cell in grid.rows.iter_mut().flatten() {
            if let Some(unaligned) = cell.unaligned.take() {
                cell.contents = unaligned;
            }
        }
        for (row, index, node, stretch) in plans {
            let context = sources[row][index].context.clone();
            let width = span_width(&measured[row][index], widths, column_gaps);
            grid.rows[row][index].contents = self.relayout(&node, &context, width, Embellishment { stretch: Some(stretch), ..Embellishment::NONE }, depth + 2)?;
        }
        for cell in grid.rows.iter_mut().flatten() {
            self.restamp_alignment(&mut cell.contents);
        }
        Ok(())
    }
}
