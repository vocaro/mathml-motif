// Selected wording adapted from MathCAT (MIT) and Speech Rule Engine (Apache-2.0), modified for
// this engine's phrases. See doc/licenses/THIRD_PARTY_NOTICES.md and
// doc/speech-wording-audit.md for sources, decisions and what remains uncertain.

use std::sync::LazyLock;

use super::vocabulary::{Accents, ScriptPosition, SpatialWords, Symbols, Vocabulary, after, listed, word, words};

/// English, and the reading of every locale without a vocabulary of its own. The phrases follow
/// the user guide (<https://github.com/vocaro/math-motif/blob/main/doc/user-guide.md#spoken-readings>).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum English {
    /// `en`: the words of every English locale but those below.
    General,
    /// `en-GB`: round, square and curly brackets, by WJEC's mathematics glossary
    /// (<https://glossary.resources.wjec.co.uk/en/mathematics/brackets>). All else is general.
    UnitedKingdom,
}

static SYMBOLS: Symbols = words!(Symbols {
    plus: "plus", minus: "minus", plus_or_minus: "plus or minus", minus_or_plus: "minus or plus", times: "times",
    divided_by: "divided by", slash: "over", equals: "equals", not_equal: "is not equal to", less: "is less than",
    greater: "is greater than", less_or_equal: "is less than or equal to",
    greater_or_equal: "is greater than or equal to", approximately: "is approximately equal to",
    equivalent: "is equivalent to", similar: "is similar to", proportional: "is proportional to",
    right_arrow: "goes to", left_arrow: "left arrow", implies: "implies", if_and_only_if: "if and only if",
    element: "is in", not_element: "is not in", subset: "is a subset of",
    subset_or_equal: "is a subset of or equal to", union: "union", intersection: "intersection", sum: "the sum",
    product: "the product", integral: "the integral", contour_integral: "the contour integral", partial: "partial",
    nabla: "nabla", square_root: "square root", prime: "prime", double_prime: "double prime",
    factorial: "factorial", percent: "percent", degrees: "degrees", infinity: "infinity", open_paren: "open paren",
    close_paren: "close paren", open_bracket: "open bracket", close_bracket: "close bracket",
    open_brace: "open brace", close_brace: "close brace", vertical_bar: "vertical bar",
    double_vertical_bar: "double vertical bar", open_angle: "open angle bracket",
    close_angle: "close angle bracket", ellipsis: "dot dot dot", for_all: "for all", exists: "there exists",
    not: "not", and: "and", or: "or",
});

static UNITED_KINGDOM: LazyLock<Symbols> = LazyLock::new(|| Symbols {
    open_paren: word("open round bracket"),
    close_paren: word("close round bracket"),
    open_bracket: word("open square bracket"),
    close_bracket: word("close square bracket"),
    open_brace: word("open curly bracket"),
    close_brace: word("close curly bracket"),
    ..SYMBOLS.clone()
});

static ACCENTS: Accents = Accents {
    hat: after("hat"),
    tilde: after("tilde"),
    bar: after("bar"),
    underbar: after("underbar"),
    dot: after("dot"),
    double_dot: after("double dot"),
    vector: after("vector"),
    check: after("check"),
    breve: after("breve"),
    overbrace: after("top brace"),
    underbrace: after("bottom brace"),
};

static SPATIAL: SpatialWords = SpatialWords {
    digits: words!["zero", "one", "two", "three", "four", "five", "six", "seven", "eight", "nine"],
    point: word("point"), comma: word("comma"), space: word("space"), colon: word("colon"),
    semicolon: word("semicolon"), column: word("column"), alignment: word("alignment"),
    full_width: word("across the whole stack"), carries_or_borrows: word("carries or borrows:"),
    alignments: words![
        "left",
        "center",
        "right",
        "decimal point",
    ],
    locations: words![
        "left",
        "above left",
        "above",
        "above right",
        "right",
        "below right",
        "below",
        "below left",
    ],
    strikes: words![
        "upward diagonal strike",
        "downward diagonal strike",
        "vertical strike",
        "horizontal strike",
    ],
    frames: words![
        "divisor left, result above",
        "divisor and result stacked right, full vertical line",
        "divisor and result stacked right, medium vertical line",
        "divisor and result stacked right, short vertical line",
        "divisor right, result above",
        "divisor left of slash, result right of backslash",
        "divisor left of closing parenthesis, result right of opening parenthesis",
        "divisor right of colon, result right of equals",
        "divisor and result stacked left",
        "divisor left, result above with left vertical line",
    ],
};

/// The index of a root with its ordinal, for each index that has one.
const ORDINALS: [(&str, &str); 9] = [
    ("1", "first"),
    ("4", "fourth"),
    ("5", "fifth"),
    ("6", "sixth"),
    ("7", "seventh"),
    ("8", "eighth"),
    ("9", "ninth"),
    ("10", "tenth"),
    ("n", "n-th"),
];

impl Vocabulary for English {
    fn language(&self) -> &str {
        match self {
            English::General => "en",
            English::UnitedKingdom => "en-GB",
        }
    }
    fn symbols(&self) -> &Symbols {
        match self {
            English::General => &SYMBOLS,
            English::UnitedKingdom => &UNITED_KINGDOM,
        }
    }
    fn accents(&self) -> &Accents {
        &ACCENTS
    }
    fn spatial(&self) -> &SpatialWords {
        &SPATIAL
    }
    fn ordinal(&self, index: &str) -> Option<&str> {
        listed(&ORDINALS, index)
    }
    fn ordinals(&self) -> Vec<(&str, &str)> {
        ORDINALS.to_vec()
    }
    fn ordinal_root(&self, radicand: &str, ordinal: &str) -> String {
        self.phrase(&["the", ordinal, "root of", radicand, "end root"])
    }
    fn fraction(&self, numerator: &str, denominator: &str, simple: bool) -> String {
        if simple {
            self.phrase(&[numerator, "over", denominator])
        } else {
            self.phrase(&["start fraction", numerator, "over", denominator, "end fraction"])
        }
    }
    fn squared(&self, base: &str) -> String {
        self.phrase(&[base, "squared"])
    }
    fn cubed(&self, base: &str) -> String {
        self.phrase(&[base, "cubed"])
    }
    fn power(&self, base: &str, exponent: &str, simple: bool) -> String {
        self.phrase(&[base, "to the power of", exponent, if simple { "" } else { "end power" }])
    }
    fn subscripted(&self, base: &str, script: &str) -> String {
        self.phrase(&[base, "sub", script])
    }
    fn square_root(&self, radicand: &str, closed: bool) -> String {
        self.phrase(&["the square root of", radicand, if closed { "end root" } else { "" }])
    }
    fn cube_root(&self, radicand: &str) -> String {
        self.phrase(&["the cube root of", radicand, "end root"])
    }
    fn root(&self, radicand: &str, index: &str) -> String {
        self.phrase(&["the root with index", index, "of", radicand, "end root"])
    }
    fn under(&self, base: &str, script: &str) -> String {
        self.phrase(&[base, "under", script])
    }
    fn over(&self, base: &str, script: &str) -> String {
        self.phrase(&[base, "over", script])
    }
    fn limits(&self, base: &str, lower: &str, upper: &str) -> String {
        self.phrase(&[base, "from", lower, "to", upper])
    }
    fn script(&self, script: &str, position: ScriptPosition, simple: bool) -> String {
        let (label, end) = match position {
            ScriptPosition::RightSubscript => ("right subscript", "end subscript"),
            ScriptPosition::RightSuperscript => ("right superscript", "end superscript"),
            ScriptPosition::LeftSubscript => ("left subscript", "end subscript"),
            ScriptPosition::LeftSuperscript => ("left superscript", "end superscript"),
        };
        self.phrase(&[label, script, if simple { "" } else { end }])
    }
    fn table(&self, rows: usize) -> String {
        format!("table with {rows} {}", if rows == 1 { "row" } else { "rows" })
    }
    fn row(&self, number: usize) -> String {
        format!("row {number}:")
    }
    fn stack(&self, rows: usize) -> String {
        format!("stack with {rows} {}", if rows == 1 { "row" } else { "rows" })
    }
    fn end_stack(&self) -> &str {
        "end stack"
    }
    fn line(&self) -> &str {
        "line"
    }
    fn blank(&self) -> &str {
        "blank"
    }
    fn crossed_out(&self, carry: &str) -> String {
        self.phrase(&[carry, "with the column's digit crossed out"])
    }
    fn long_division(&self, rows: usize) -> String {
        match rows {
            0 => "long division".to_string(),
            _ => format!("long division with {rows} {}", if rows == 1 { "working row" } else { "working rows" }),
        }
    }
    fn divisor(&self, divisor: &str) -> String {
        self.phrase(&["divisor:", divisor])
    }
    fn dividend(&self, dividend: &str) -> String {
        self.phrase(&["dividend:", dividend])
    }
    fn result(&self, result: &str) -> String {
        self.phrase(&["result:", result])
    }
    fn end_long_division(&self) -> &str {
        "end long division"
    }
}
