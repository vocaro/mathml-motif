//! What a tree means without fonts: which elements hold nothing that is drawn or read, which child of
//! an element stands for it, a token's text, and the columns and notations of elementary math
//! (MathML 3, 3.6). Layout, speech and the pass that puts the defaults of `mstyle` in place all read a
//! tree by these, so that a formula is read aloud as it is drawn. This module imports none of the
//! three.

use crate::grapheme::graphemes;
use crate::mathml::{GLYPH_MARKER, Node};

/// Whether `name` is that of an annotation of a `semantics`: `annotation` or `annotation-xml`.
pub fn is_annotation(name: &str) -> bool {
    matches!(name, "annotation" | "annotation-xml")
}

/// Whether an element named `name` takes no room and says nothing, whatever it holds: `none`,
/// `mprescripts` and an annotation. Where it stands in its parent matters, and neither its text nor
/// its children do, so a tree that a host hands over has its name alone. The one such element with a
/// use for what it holds is the [annotation that is drawn](is_markup_annotation).
pub fn is_silent(name: &str) -> bool {
    matches!(name, "none" | "mprescripts") || is_annotation(name)
}

/// Whether `name` is that of the annotation that holds markup: `annotation-xml`. The first one of a
/// `semantics` that has children and an `encoding` of [Presentation MathML](is_presentation_encoding)
/// is drawn and read where the child that stands for the `semantics` is no Presentation MathML
/// (MathML 3, 5.1.3).
pub fn is_markup_annotation(name: &str) -> bool {
    name == "annotation-xml"
}

/// Whether this `encoding` of an `annotation-xml` says that it holds Presentation MathML.
pub fn is_presentation_encoding(encoding: &str) -> bool {
    ["MathML-Presentation", "application/mathml-presentation+xml"].iter().any(|name| encoding.trim().eq_ignore_ascii_case(name))
}

/// Where among its children the child that stands for a `semantics` or an `maction` is: the first
/// child of `semantics` that is no annotation, and the child of `maction` that `selection` names,
/// counted from 1, or its first. A tooltip's or a status line's other child is a message, which is never
/// drawn (MathML 3, 3.7.1).
pub(crate) fn shown_index(node: &Node) -> Option<usize> {
    let children = &node.children;
    match node.name.as_str() {
        "semantics" => children.iter().position(|child| !is_annotation(&child.name)),
        "maction" => {
            let action = node.attributes.get("actiontype").map(|value| value.trim().to_ascii_lowercase());
            if matches!(action.as_deref(), Some("tooltip" | "statusline")) {
                return if children.is_empty() { None } else { Some(0) };
            }
            let selection = node.attributes.get("selection").and_then(|value| value.trim().parse::<i64>().ok()).unwrap_or(1);
            if selection >= 1 && selection <= children.len() as i64 {
                Some(selection as usize - 1)
            } else if children.is_empty() {
                None
            } else {
                Some(0)
            }
        }
        _ => None,
    }
}

/// An `mfenced`'s separators: each is what reads as one character, with any accents.
pub(crate) fn separators(text: &str) -> Vec<&str> {
    graphemes(text).filter(|character| !character.starts_with(char::is_whitespace)).collect()
}

/// Token text with runs of XML white space collapsed to one space, and trimmed unless `trimming`
/// is off: `mtext` keeps an edge space as browsers do, so "if " stays apart from what follows.
pub(crate) fn normalized(text: &str, trimming: bool) -> String {
    let space = |c: char| matches!(c, ' ' | '\t' | '\n' | '\r');
    if !text.contains(space) {
        return text.to_string();
    }
    let mut result = String::with_capacity(text.len());
    let mut pending = false;
    for character in text.chars() {
        if space(character) {
            pending = !trimming || !result.is_empty();
            continue;
        }
        if pending {
            result.push(' ');
            pending = false;
        }
        result.push(character);
    }
    if pending && !trimming {
        result.push(' ');
    }
    result
}

/// Text without `mglyph` markers.
pub(crate) fn unmarked(text: &str) -> String {
    text.chars().filter(|&c| c != GLYPH_MARKER).collect()
}

pub(crate) fn has_glyph(node: &Node) -> bool {
    node.children.iter().any(|child| child.name == "mglyph")
}

/// `text` with only its first `count` markers.
pub(crate) fn keep_markers(text: &str, count: usize) -> String {
    let mut markers = 0;
    let keep = |&character: &char| {
        if character != GLYPH_MARKER {
            return true;
        }
        markers += 1;
        markers <= count
    };
    text.chars().filter(keep).collect()
}

pub(crate) fn keyword(node: &Node, name: &str) -> Option<String> {
    node.attributes.get(name).map(|value| value.trim().to_lowercase())
}

/// An attribute that counts columns (`position`, `shift`, `length`), bounded so that sums of them
/// cannot overflow. `Engine::arrange` in `layout/stack.rs` bounds what a stack may span.
pub(crate) fn columns(node: &Node, name: &str) -> i64 {
    node.attributes.get(name).and_then(|value| value.trim().parse::<i64>().ok()).unwrap_or(0).clamp(-(1 << 31), 1 << 31)
}

/// An element's `decimalpoint` (3.3.4.2), when it names a character.
pub(crate) fn decimal_point(node: &Node) -> Option<&str> {
    node.attributes.get("decimalpoint").map(|value| value.trim()).filter(|value| !value.is_empty())
}

/// Whether a cell's text is the decimal point: the `decimalpoint` in effect, else "." (the
/// default) or U+066B, which is nothing but a decimal separator.
pub(crate) fn is_decimal_point(text: &str, point: Option<&str>) -> bool {
    point.map_or(text == "." || text == "\u{66B}", |point| text == point)
}

/// `stackalign` (3.6.1.2): what each line of a stack lines up by, its physical sides whatever the
/// direction. Column zero is the alignment column, and columns count up to the right.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum StackAlignment {
    /// `left`: each line starts at the alignment column.
    Left,
    /// `center`: each line has its middle cell at the alignment column.
    Center,
    /// `right`: each line ends at the alignment column.
    Right,
    /// `decimalpoint`, the default: each line has its decimal point at the alignment column.
    DecimalPoint,
}

impl StackAlignment {
    pub(crate) fn of(node: &Node) -> Self {
        match keyword(node, "stackalign").as_deref() {
            Some("left") => Self::Left,
            Some("center") => Self::Center,
            Some("right") => Self::Right,
            _ => Self::DecimalPoint,
        }
    }

    /// The column a line of `count` cells starts in (`stackalign`): flush left or right of the
    /// alignment column, with its middle cell (the one right of the middle of an even count)
    /// there, or with its decimal point there. `position` then moves it that many columns towards
    /// the tens (3.6.3.2). `point` is the cell holding the point, or the one after the first number
    /// when the point is implied; a line with neither ends at the point.
    pub(crate) fn first_column(self, count: i64, point: Option<usize>, position: i64) -> i64 {
        let anchor = match self {
            Self::Left => 0,
            Self::Center => count / 2,
            Self::Right => count,
            Self::DecimalPoint => point.map_or(count, |point| point as i64),
        };
        -anchor - position
    }
}

/// `longdivstyle` (3.6.2.2): where the divisor and the result go around the dividend.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum LongDivision {
    /// `lefttop`, the default: the divisor, a bracket, then the dividend under a bar that carries
    /// the result.
    LeftTop,
    /// `stackedrightright`: the dividend, a vertical line as tall as the work, then the divisor
    /// over a line over the result.
    StackedRightRight,
    /// `mediumstackedrightright`: the same, with a vertical line as tall as the divisor and the
    /// result.
    MediumStackedRightRight,
    /// `shortstackedrightright`: the same, with a vertical line as tall as the divisor alone.
    ShortStackedRightRight,
    /// `righttop`: the result over a bar; under the bar the dividend, then the divisor between a
    /// line before it and a line below it.
    RightTop,
    /// `left/\right`: on one line, divisor / dividend \ result.
    LeftSlashRight,
    /// `left)(right`: on one line, divisor ) dividend ( result.
    LeftParenRight,
    /// `:right=right`: on one line, dividend : divisor = result.
    ColonRightEqualsRight,
    /// `stackedleftleft`: the divisor over a line over the result, a vertical line, then the
    /// dividend.
    StackedLeftLeft,
    /// `stackedleftlinetop`: the divisor, underlined, then the dividend after a line and under a
    /// bar that carries the result.
    StackedLeftLineTop,
}

impl LongDivision {
    /// An unknown value is ignored, as the specification allows. Its list of notations also calls
    /// the medium one "mediumrightright".
    pub(crate) fn of(node: &Node) -> Self {
        match keyword(node, "longdivstyle").as_deref() {
            Some("stackedrightright") => Self::StackedRightRight,
            Some("mediumstackedrightright" | "mediumrightright") => Self::MediumStackedRightRight,
            Some("shortstackedrightright") => Self::ShortStackedRightRight,
            Some("righttop") => Self::RightTop,
            Some("left/\\right") => Self::LeftSlashRight,
            Some("left)(right") => Self::LeftParenRight,
            Some(":right=right") => Self::ColonRightEqualsRight,
            Some("stackedleftleft") => Self::StackedLeftLeft,
            Some("stackedleftlinetop") => Self::StackedLeftLineTop,
            _ => Self::LeftTop,
        }
    }

    /// The result is a row of the dividend's stack, above it, so their digits share columns.
    pub(crate) fn has_result_on_top(self) -> bool {
        matches!(self, Self::LeftTop | Self::RightTop | Self::StackedLeftLineTop)
    }
}

/// Where a carry goes around the character it annotates (3.6.5.2): a compass point.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum CarryLocation {
    /// `w`: left of the character.
    W,
    /// `nw`: above it, to the left.
    NW,
    /// `n`: above it.
    N,
    /// `ne`: above it, to the right.
    NE,
    /// `e`: right of it.
    E,
    /// `se`: below it, to the right.
    SE,
    /// `s`: below it.
    S,
    /// `sw`: below it, to the left.
    SW,
}

impl CarryLocation {
    pub(crate) fn of(node: &Node) -> Option<CarryLocation> {
        Some(match keyword(node, "location")?.as_str() {
            "w" => CarryLocation::W,
            "nw" => CarryLocation::NW,
            "n" => CarryLocation::N,
            "ne" => CarryLocation::NE,
            "e" => CarryLocation::E,
            "se" => CarryLocation::SE,
            "s" => CarryLocation::S,
            "sw" => CarryLocation::SW,
            _ => return None,
        })
    }
}

/// How the character under a carry is struck out (3.6.5.2). Several may be drawn at once.
#[derive(Clone, Copy, PartialEq, Default)]
pub(crate) struct Crossout {
    pub(crate) up: bool,
    pub(crate) down: bool,
    pub(crate) vertical: bool,
    pub(crate) horizontal: bool,
}

impl Crossout {
    /// `None` without the attribute, so an `mscarry` takes its `mscarries`' value. `none` and
    /// unknown values add nothing.
    pub(crate) fn of(node: &Node) -> Option<Crossout> {
        let mut result = Crossout::default();
        for value in node.attributes.get("crossout")?.split_whitespace() {
            match value.to_lowercase().as_str() {
                "updiagonalstrike" => result.up = true,
                "downdiagonalstrike" => result.down = true,
                "verticalstrike" => result.vertical = true,
                "horizontalstrike" => result.horizontal = true,
                _ => {}
            }
        }
        Some(result)
    }

    pub(crate) fn is_empty(&self) -> bool {
        *self == Crossout::default()
    }
}

#[cfg(test)]
mod tests {
    use super::normalized;

    #[test]
    fn xml_white_space_collapses() {
        for (text, expected) in
            [("x", "x"), (" x", "x"), ("x ", "x"), ("\n\t x \r\n", "x"), ("a  \n b", "a b"), (" \t\n", ""), ("a\u{A0}\u{A0}b", "a\u{A0}\u{A0}b")]
        {
            assert_eq!(normalized(text, true), expected, "{text:?}");
        }
        assert_eq!(normalized("  a   b  ", false), " a b ");
    }
}
