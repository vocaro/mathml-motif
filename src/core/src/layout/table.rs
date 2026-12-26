//! Tables (MathML Core 3.5, with MathML 3's attributes), ported from the Swift engine's
//! `Elements.swift`, `TableGrid.swift`, `TableSizing.swift` and `TableStretching.swift`: a grid
//! of cells with spans, labels, alignment, spacing, lines, frame, column widths and stretchy
//! operators that cover their row or column. Cells too wide for the line wrap
//! (`LineBreaking.swift`'s `wrapCells`), and then the alignment groups of each column line up
//! ([`super::align`]).
//!
//! This file reads an `mtable` into a grid of cells, with the cells of a nested table measured once
//! in a pass, and holds the types that the modules within share. [`grid`] places the cells and
//! finds the widths of the columns, [`sizing`] applies the widths the author gave, [`wrapping`]
//! narrows the table to the line, [`stretching`] stretches the operators that are cells, and
//! [`assemble`] builds the table's box.

mod assemble;
mod grid;
mod sizing;
mod stretching;
mod wrapping;

use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::Arc;

use super::align::{column_group_align, group_align, has_groups};
use super::row::TableId;
use super::{Context, Embellishment, Engine, MathBox};
use crate::error::Error;
use crate::length::flag;
use crate::limits;
use crate::mathml::Node;

/// A source cell's rectangle in the table, apart from the label column.
#[derive(Clone, Debug)]
struct Cell {
    contents: MathBox,
    /// The contents before their groups were aligned, to align again once an operator stretches.
    unaligned: Option<MathBox>,
    align: Option<String>,
    /// The alignment of each of its groups.
    group_align: Vec<String>,
    row_align: String,
    column: usize,
    row_span: usize,
    column_span: usize,
    /// The math axis of the cell's own context.
    axis: f64,
}

/// Sparse occupancy, bounded apart from the number of source nodes. A cell starts at the first
/// completely free rectangle at or after the cell before it. Rows past the table are clipped;
/// malformed spans are one, and excessive valid ones are refused.
#[derive(Clone, Debug)]
struct Grid {
    rows: Vec<Vec<Cell>>,
    occupied: HashSet<usize>,
    columns: usize,
    work: usize,
}

/// A whitespace-separated list attribute, lowercased.
fn list(value: Option<&String>) -> Vec<String> {
    value.map_or_else(Vec::new, |value| value.split_whitespace().map(str::to_lowercase).collect())
}

/// The value for `index`, the last one repeating.
fn pick(values: &[String], index: usize) -> Option<&str> {
    values.get(index.min(values.len().saturating_sub(1))).map(String::as_str)
}

fn vertical(value: Option<&str>) -> Option<String> {
    let value = value?.trim().to_lowercase();
    ["top", "bottom", "center", "baseline", "axis"].contains(&value.as_str()).then_some(value)
}

fn sum(values: &[f64]) -> f64 {
    values.iter().sum()
}

/// A column's authored width: a floor when fixed, a share of the table's width when relative.
#[derive(Clone, Copy, PartialEq)]
enum Column {
    Auto,
    Fit,
    Fixed(f64),
    Fraction(f64),
}

/// Authored widths are preferences above the content's widths. Fixed column lengths are floors;
/// percentages divide the table's width, and fit columns take the remaining space.
struct Sizing {
    equal: bool,
    columns: Vec<Column>,
    requested: Option<f64>,
    label_gutter: f64,
}

/// A nested table's cells as they were first laid out, before they were wrapped to its columns.
#[derive(Debug)]
struct Measured {
    attributes: BTreeMap<String, String>,
    context: Context,
    grid: Grid,
    labels: Vec<Option<Cell>>,
    /// Each row's.
    contexts: Vec<Context>,
    row_axes: Vec<f64>,
    nodes: usize,
    work: usize,
}

/// The nested tables of one pass. A cell laid out again, narrower, takes the cells of the tables in
/// it from here: laid out afresh they would break to the width of the whole cell, whatever is
/// beside them, and each level of nesting would multiply the work.
#[derive(Default, Debug)]
pub(crate) struct MeasuredTables {
    /// By the `mtable`, or the `mtr` outside a table. Only the formula's own nodes have an identity:
    /// a table that layout copies is not kept.
    tables: HashMap<TableId, Vec<Arc<Measured>>>,
    /// How many tables the cell being laid out is in.
    depth: usize,
    /// Whether a cell is being laid out again.
    again: bool,
}

/// What a table lays out again: the cell's node and its row's context.
struct Source<'n> {
    node: &'n Node,
    context: Context,
}

impl Engine<'_> {
    fn count_table_work(&mut self, count: usize) -> Result<(), Error> {
        self.pass.table_work += count;
        if self.pass.table_work > limits::TABLE_WORK { Err(Error::LimitExceeded) } else { Ok(()) }
    }

    fn axis(&self, context: &Context) -> f64 {
        self.constant(|c| c.axis_height, context)
    }

    /// Lays a cell out again with its rows broken to `width`, apart from the formula: what it counts
    /// does not count twice.
    fn relayout(&mut self, node: &Node, context: &Context, width: f64, embellishment: Embellishment, depth: usize) -> Result<MathBox, Error> {
        let none = HashMap::new();
        let tables = std::mem::take(&mut self.pass.measured_tables.tables);
        let (result, tables) = self.apart(Some((&(0..0), &none, width, width)), |engine| {
            engine.pass.measured_tables = MeasuredTables { tables, depth: 0, again: true };
            let result = engine.layout(node, context, embellishment, depth);
            (result, std::mem::take(&mut engine.pass.measured_tables.tables))
        });
        self.pass.measured_tables.tables = tables;
        result
    }

    /// `mtable`: a grid of rows aligned on their baselines with `columnalign`, `rowspacing`,
    /// `columnspacing`, lines and frame, centered on the math axis by default. `mlabeledtr`
    /// labels form a column at the side. Spanning cells reserve rectangles in a bounded grid.
    /// An `mtr` or `mlabeledtr` outside a table is one with that row and no attributes.
    pub(crate) fn table(&mut self, node: &Node, context: &Context, depth: usize) -> Result<MathBox, Error> {
        if depth + 2 >= limits::DEPTH {
            return Err(Error::LimitExceeded);
        }
        let none = BTreeMap::new();
        let (attributes, row_nodes) = if node.name == "mtable" { (&node.attributes, &node.children[..]) } else { (&none, std::slice::from_ref(node)) };
        // Cells are in text style whatever surrounds the table, unless the table itself says
        // otherwise (MathML Core 3.5.1).
        let mut cell_context = context.clone();
        cell_context.display = flag(attributes.get("displaystyle").map(String::as_str)).unwrap_or(false);
        cell_context.track_alignment = context.track_alignment || row_nodes.iter().any(has_groups);
        cell_context.alignment_baseline = true;
        let table_groups = column_group_align(attributes.get("groupalign").or(context.table_group_align.as_ref()));
        let table_row_align = list(attributes.get("rowalign").or(context.table_row_align.as_ref()));
        let id = self.rows.table_id(node);
        if let Some(id) = id.filter(|_| self.pass.measured_tables.again) {
            let known = self.pass.measured_tables.tables.get(&id).and_then(|known| known.iter().find(|known| known.attributes == *attributes && known.context == *context)).cloned();
            if let Some(known) = known {
                self.count_nodes(known.nodes)?;
                self.count_table_work(known.work)?;
                let mut grid = known.grid.clone();
                for cell in grid.rows.iter_mut().flatten() {
                    self.restamp_alignment(&mut cell.contents);
                }
                let sources: Vec<Vec<Source>> = row_nodes.iter().zip(&known.contexts).map(|(row, context)| {
                    let cells = match row.name.as_str() {
                        "mtr" => &row.children[..],
                        "mlabeledtr" => row.children.get(1..).unwrap_or_default(),
                        _ => std::slice::from_ref(row),
                    };
                    cells.iter().map(|node| Source { node, context: context.clone() }).collect()
                }).collect();
                return self.assemble_table(attributes, row_nodes, context, grid, known.labels.clone(), &sources, &known.row_axes, depth);
            }
        }
        let (nodes, work) = (self.pass.nodes, self.pass.table_work);
        self.pass.measured_tables.depth += 1;
        let mut contexts = Vec::new();
        let mut grid = Grid::new(row_nodes.len())?;
        let mut labels: Vec<Option<Cell>> = Vec::new();
        let mut sources: Vec<Vec<Source>> = Vec::new();
        let mut row_axes = Vec::new();
        for (row_index, row_node) in row_nodes.iter().enumerate() {
            let is_row = matches!(row_node.name.as_str(), "mtr" | "mlabeledtr");
            let (row_context, mut cell_nodes) = if is_row {
                // A row is a node as its cells are, though only they are laid out.
                self.count_nodes(1)?;
                (self.inherit(row_node, &cell_context), &row_node.children[..])
            } else {
                (cell_context.clone(), std::slice::from_ref(row_node))
            };
            let mut label = None;
            if row_node.name == "mlabeledtr" && !cell_nodes.is_empty() {
                label = Some(&cell_nodes[0]);
                cell_nodes = &cell_nodes[1..];
            }
            let row_align = list(row_node.attributes.get("columnalign"));
            let row_groups = column_group_align(row_node.attributes.get("groupalign"));
            let row_vertical = is_row
                .then(|| vertical(row_node.attributes.get("rowalign").map(String::as_str)))
                .flatten()
                .or_else(|| vertical(pick(&table_row_align, row_index)))
                .unwrap_or_else(|| "baseline".to_string());
            row_axes.push(self.axis(&row_context));
            contexts.push(row_context.clone());
            let mut row_sources = Vec::new();
            for cell in cell_nodes {
                row_sources.push(Source { node: cell, context: row_context.clone() });
                let contents = self.layout(cell, &row_context, Embellishment::NONE, depth + 2)?;
                let cell_context = self.inherit(cell, &row_context);
                let entry = Cell {
                    contents,
                    unaligned: None,
                    group_align: Vec::new(),
                    align: cell.attributes.get("columnalign").map(|value| value.trim().to_lowercase()),
                    row_align: vertical(cell.attributes.get("rowalign").map(String::as_str)).unwrap_or_else(|| row_vertical.clone()),
                    column: 0,
                    row_span: Grid::span(cell.attributes.get("rowspan"))?,
                    column_span: Grid::span(cell.attributes.get("columnspan"))?,
                    axis: self.axis(&cell_context),
                };
                let old_work = grid.work;
                grid.insert(entry, row_index, limits::TABLE_WORK.saturating_sub(self.pass.table_work))?;
                self.count_table_work(grid.work - old_work)?;
                // Row alignment lists address grid columns, occupied ones included.
                let inserted = grid.rows[row_index].last_mut().unwrap();
                let pick_groups = |lists: &[Vec<String>]| lists.get(inserted.column.min(lists.len().saturating_sub(1))).cloned();
                inserted.group_align = cell.attributes.get("groupalign").map(|value| group_align(value))
                    .or_else(|| pick_groups(&row_groups))
                    .or_else(|| pick_groups(&table_groups))
                    .unwrap_or_default();
                if inserted.align.is_none() {
                    inserted.align = pick(&row_align, inserted.column).map(str::to_string);
                }
            }
            sources.push(row_sources);
            labels.push(match label {
                Some(label) => {
                    // Labels have their own gutter; spans reserve no place in the grid for them
                    // (MathML 3, 3.5.4.2), but still touch row tracks.
                    let row_span = Grid::span(label.attributes.get("rowspan"))?.min(grid.rows.len() - row_index);
                    Grid::span(label.attributes.get("columnspan"))?;
                    self.count_table_work(row_span)?;
                    let mut contents = self.layout(label, &row_context, Embellishment::NONE, depth + 2)?;
                    contents.alignment.clear();
                    let label_context = self.inherit(label, &row_context);
                    Some(Cell {
                        contents,
                        unaligned: None,
                        group_align: Vec::new(),
                        // A row's attributes apply to its label too (MathML 3, 3.5.3.2).
                        align: label.attributes.get("columnalign").or(row_node.attributes.get("columnalign")).and_then(|value| value.split_whitespace().next()).map(str::to_lowercase),
                        row_align: vertical(label.attributes.get("rowalign").map(String::as_str)).unwrap_or(row_vertical),
                        column: 0,
                        row_span,
                        column_span: 1,
                        axis: self.axis(&label_context),
                    })
                }
                None => None,
            });
        }
        self.pass.measured_tables.depth -= 1;
        if let Some(id) = id.filter(|_| self.pass.measured_tables.depth > 0 && !self.pass.measured_tables.again) {
            let measured = Measured {
                attributes: attributes.clone(),
                context: context.clone(),
                grid: grid.clone(),
                labels: labels.clone(),
                contexts,
                row_axes: row_axes.clone(),
                nodes: self.pass.nodes - nodes,
                work: self.pass.table_work - work,
            };
            self.pass.measured_tables.tables.entry(id).or_default().push(Arc::new(measured));
        }
        self.assemble_table(attributes, row_nodes, context, grid, labels, &sources, &row_axes, depth)
    }
}
