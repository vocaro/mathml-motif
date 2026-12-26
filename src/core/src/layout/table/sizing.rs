//! The widths an author gives a table and its columns, ported from the Swift engine's
//! `TableSizing.swift`: `columnwidth`, `width` and `equalcolumns` as the table has them, and the
//! room of the table shared among its columns by them.

use std::collections::BTreeMap;

use super::{Column, Sizing, list, pick, sum};
use crate::layout::{Context, Engine};
use crate::length::{Length, Unit, flag};

impl Sizing {
    /// Makes room for labels beside the table.
    pub(super) fn reserve(&mut self, gutter: f64) {
        self.label_gutter += gutter;
        self.requested = self.requested.map(|width| width + gutter);
    }

    pub(super) fn is_active(&self) -> bool {
        self.equal || self.requested.is_some() || self.columns.iter().any(|column| *column != Column::Auto)
    }

    pub(super) fn minimum(&self, content: &[f64]) -> Vec<f64> {
        let mut result: Vec<f64> = content
            .iter()
            .zip(&self.columns)
            .map(|(&width, column)| if let Column::Fixed(fixed) = column { width.max(*fixed) } else { width })
            .collect();
        if self.equal {
            let widest = result.iter().copied().fold(0.0, f64::max);
            result = vec![widest; result.len()];
        }
        result
    }

    /// The columns' widths: content and floors first, then authored preferences, reduced
    /// toward the floors when they ask for more than the table has, with what is left to fit
    /// columns, or else automatic ones. Fit columns fill the `budget` the table wraps to.
    pub(super) fn allocate(&self, content: &[f64], minimum: &[f64], budget: f64, fixed: f64) -> Vec<f64> {
        if content.is_empty() {
            return Vec::new();
        }
        let preferred: f64 = content
            .iter()
            .zip(minimum)
            .zip(&self.columns)
            .map(|((&content, &minimum), column)| match column {
                Column::Fixed(_) | Column::Fit => minimum,
                _ => content.max(minimum),
            })
            .sum::<f64>()
            + fixed;
        let fit = self.columns.contains(&Column::Fit);
        let desired = self.requested.unwrap_or(if fit { budget } else { preferred });
        let target = (sum(minimum) + fixed).max(desired.min(budget));
        let room = (target - fixed).max(0.0);
        if self.equal {
            let widest = minimum.iter().copied().fold(0.0, f64::max);
            return vec![widest.max(room / content.len() as f64); content.len()];
        }
        let mut upper: Vec<f64> = content.iter().zip(minimum).map(|(&a, &b)| a.max(b)).collect();
        for (index, column) in self.columns.iter().enumerate() {
            match *column {
                Column::Fixed(width) => upper[index] = minimum[index].max(width),
                Column::Fraction(fraction) => upper[index] = minimum[index].max(fraction * (target - self.label_gutter).max(0.0)),
                Column::Fit => upper[index] = minimum[index],
                Column::Auto => {}
            }
        }
        let occupied = sum(&upper);
        if occupied > room {
            // Even oversubscribed percentages stay bounded: keep content and fixed floors, and
            // reduce the preferences toward them to fit.
            let (mut low, mut high) = (0.0f64, 1.0f64);
            for _ in 0..48 {
                let level = (low + high) / 2.0;
                let total: f64 = upper.iter().zip(minimum).map(|(&upper, &minimum)| minimum + (upper - minimum) * level).sum();
                if total <= room { low = level } else { high = level }
            }
            return upper.iter().zip(minimum).map(|(&upper, &minimum)| minimum + (upper - minimum) * low).collect();
        }
        let indices = |wanted: Column| -> Vec<usize> { (0..upper.len()).filter(|&index| self.columns[index] == wanted).collect() };
        let mut flexible = indices(Column::Fit);
        if flexible.is_empty() {
            flexible = indices(Column::Auto);
        }
        if flexible.is_empty() {
            flexible = (0..upper.len()).collect();
        }
        let extra = (room - occupied) / flexible.len() as f64;
        for index in flexible {
            upper[index] += extra;
        }
        upper
    }
}

impl Engine<'_> {
    pub(super) fn sizing(&self, attributes: &BTreeMap<String, String>, context: &Context, columns: usize, label_gutter: f64) -> Sizing {
        let parse = |text: Option<&str>| -> Column {
            let Some(text) = text else { return Column::Auto };
            if text == "fit" {
                return Column::Fit;
            }
            let Some(value) = Length::parse(text).filter(|value| value.value >= 0.0) else { return Column::Auto };
            match value.unit {
                Unit::Percent | Unit::Multiple => Column::Fraction(value.value.min(1000.0)),
                Unit::Points | Unit::Em | Unit::Ex => value
                    .resolve(context.font_size, self.x_height(context), None, None)
                    .map_or(Column::Auto, Column::Fixed),
                _ => Column::Auto,
            }
        };
        let widths = list(attributes.get("columnwidth"));
        // A relative table width is relative to the line, when there is one.
        let line = self.wrap.line_width;
        let requested = match parse(attributes.get("width").map(|value| value.trim().to_lowercase()).as_deref()) {
            Column::Fixed(width) => Some(width + label_gutter),
            Column::Fraction(fraction) if line.is_finite() => Some((fraction * line).min(1000.0 * context.font_size) + label_gutter),
            _ => None,
        };
        // "fit" shares what is left of a width (MathML 3, 3.5.1.2). With none there is nothing to share.
        let has_width = requested.is_some() || self.next_wrap_width().is_finite();
        let column = |index: usize| Some(parse(pick(&widths, index))).filter(|&column| has_width || column != Column::Fit).unwrap_or(Column::Auto);
        Sizing {
            equal: flag(attributes.get("equalcolumns").map(String::as_str)) == Some(true),
            columns: (0..columns).map(column).collect(),
            requested,
            label_gutter,
        }
    }
}
