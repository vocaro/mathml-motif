//! Line breaking against formulas nobody wrote: a seeded generator builds trees, shapes no XML
//! parser produces among them, and every one is laid out at several widths and held to what a host
//! relies on. The same seed is the same formula on every run and machine.
//!
//! The generator, its seeds and each test are those of `tests/apple/LineBreakingFuzzTests.swift`,
//! which runs them through the Swift binding. A formula is laid out here in STIX Two Math with the
//! fonts of `common::fuzz::fonts` behind it, where the binding has every font of the system, so a
//! formula with a character those fonts lack has another width here, and the widths it is broken to,
//! which are shares of that width, are others. A test here asserts what the Swift test it is named
//! after asserts, of the core's own results. The core draws no pixels: where the Swift test reads
//! a bitmap, this one reads the outlines of the glyphs and the bounds of the rules, paths and
//! images that a renderer is told to draw.
//!
//! `MATHML_FUZZ_SEEDS=first-last` in the environment runs that range instead of the seeds the
//! suite keeps, and `MATHML_FUZZ_TRACE=path` writes each seed there before it runs: a crash ends
//! the process, and the file then names the seed that did it. `MATHML_FUZZ_SHRINK=1` shrinks the
//! failures of a range of more than 120 seeds, and `MATHML_FUZZ_SKIP_WIDEST=1` leaves out the
//! layout at the widest unbreakable width.

mod common;

use std::collections::{BTreeMap, HashMap};
use std::sync::{Arc, LazyLock};

use common::drawn::{Setting, near};
use common::fuzz::{Random, assert_cpu_scaling, checksum_of_all, images, on_thread};
use math_motif::Error;
use math_motif::display::{Color, DrawCommand, Item, flatten};
use math_motif::font::{Face, FontStack};
use math_motif::geometry::{Affine, Point, Rect};
use math_motif::layout::{Images, Line, Lines, Style, lines};
use math_motif::limits::EXTENT;
use math_motif::mathml::{Node, parse};
use math_motif::speech::{Catalog, read};
use unicode_segmentation::UnicodeSegmentation;

// MARK: Generator

/// The color of every `mi`, `mn`, `mtext` and `ms` the generator makes, and of nothing else:
/// what a broken formula must draw exactly as the unbroken one does, whatever its fences
/// stretch to and its operators repeat.
const TOKEN_COLOR: &str = "#0000ff";

const OPERATORS: &[&str] = &[
    "+", "+", "+", "\u{2212}", "-", "=", "=", "<", "\u{2264}", "\u{D7}", "\u{22C5}", "\u{2062}", "\u{2062}", "\u{2061}", "\u{2063}", "\u{2064}",
    ",", ";", "(", ")", "[", "]", "|", "{", "}", "\u{2211}", "\u{222B}", "!", "\u{2192}", "/", "", "lim", "\u{B1}", ":", "\u{2026}", "'", "%", "foo", "\u{27F6}",
    "\u{2225}", "~", "\u{0302}", "\u{23DE}",
];
const LINEBREAKS: &[&str] = &["auto", "newline", "newline", "nobreak", "goodbreak", "badbreak", "indentingnewline", "NEWLINE", " newline ", "garbage", ""];
const STYLES: &[&str] = &["before", "after", "duplicate", "duplicate", "infixlinebreakstyle", "AFTER", "garbage", ""];
const ALIGNS: &[&str] = &["left", "center", "right", "auto", "id", "id", "indentalign", "CENTER", "garbage", ""];
static LENGTHS: LazyLock<Vec<String>> = LazyLock::new(|| {
    let nines = |count: usize| "9".repeat(count);
    let (percent, negative, number) = (nines(60) + "%", format!("-{}%", nines(60)), nines(62));
    [
        "0", "1em", "2em", "-1em", "-3em", "0.5ex", "10%", "-10%", "50%", "150%", "-50%", "99999%", "-99999%", "1e9em",
        "-1e9em", "nan", "inf", "-inf", "infinity", "1000em", "-1000em", "999999em", "5", "-5", "3px", "1in",
        "thinmathspace", "negativeverythickmathspace", percent.as_str(),
        negative.as_str(), number.as_str(), "+2em", " 2em ", "2 em", "",
        "em", ".", "1.5.2em", "0x10", "indentshift", "100%", "200%",
    ]
    .map(str::to_string)
    .to_vec()
});
const INTEGERS: &[&str] = &[
    "0", "1", "2", "-1", "+1", "-2", "+3", "7", "99", "-99", "9223372036854775807",
    "-9223372036854775808", "+9223372036854775807", "-9223372036854775807", "1e3", "x", "",
];
const WORDS: &[&str] = &[
    "a", "of", "the", "rate", "x", "principal", "if", "otherwise", "speed", "\u{D7}", "12", "e\u{0301}", "\u{6570}\u{5B66}",
    "\u{FB01}n", "\u{5E9}\u{5DC}\u{5D5}\u{5DD}", "\u{1F600}", "over-long-hyphenated-word", "\u{FFFC}", "a\u{00A0}b", "a\u{2003}b", "\u{200B}",
];
const SPACES: &[&str] = &[" ", " ", " ", "  ", "\u{00A0}", "\t", "\n", " \n ", "\u{2003}", "\u{FFFC}", ""];
const NOTATIONS: &[&str] = &[
    "longdiv", "box", "roundedbox", "circle", "left right", "top bottom", "updiagonalstrike",
    "radical", "actuarial", "madruwb", "horizontalstrike box", "updiagonalarrow", "nothing", "",
    "circle box", "verticalstrike downdiagonalstrike",
];

type Attributes = BTreeMap<String, String>;

fn set(attributes: &mut Attributes, name: &str, value: impl Into<String>) {
    attributes.insert(name.to_string(), value.into());
}

fn element(name: &str, attributes: Attributes, children: Vec<Node>, text: &str) -> Node {
    let mut node = Node::new(name).with_children(children).with_text(text);
    node.attributes = attributes;
    node
}

fn named(name: &str) -> Node {
    Node::new(name)
}

struct Generator {
    random: Random,
    /// Nodes left to make.
    budget: i64,
    ids: usize,
}

impl Generator {
    fn length(&mut self) -> String {
        LENGTHS[self.random.below(LENGTHS.len())].clone()
    }

    fn identifier(&mut self) -> String {
        if self.random.chance(10) {
            return "dup".to_string();
        }
        self.ids += 1;
        format!("t{}", self.ids)
    }

    /// An `indenttarget`: an element above, itself or one that comes later, one that is twice, none.
    fn target(&mut self) -> String {
        if self.random.chance(15) { self.random.pick(&["dup", "missing", ""]).to_string() } else { format!("t{}", self.random.below(self.ids + 3)) }
    }

    /// Sets `name` to `value`, `percent` times in a hundred.
    fn fixed(&mut self, attributes: &mut Attributes, percent: usize, name: &str, value: &str) {
        if self.random.chance(percent) {
            set(attributes, name, value);
        }
    }

    /// Sets `name` to one of `values`, `percent` times in a hundred.
    fn one_of(&mut self, attributes: &mut Attributes, percent: usize, name: &str, values: &[&str]) {
        if self.random.chance(percent) {
            set(attributes, name, self.random.pick(values));
        }
    }

    /// Sets `name` to a length, `percent` times in a hundred.
    fn measure(&mut self, attributes: &mut Attributes, percent: usize, name: &str) {
        if self.random.chance(percent) {
            set(attributes, name, self.length());
        }
    }

    /// Gives the element an `id`, `percent` times in a hundred.
    fn mark(&mut self, attributes: &mut Attributes, percent: usize) {
        if self.random.chance(percent) {
            set(attributes, "id", self.identifier());
        }
    }

    /// The line-breaking attributes of MathML 3 (3.2.5.2.2, 3.2.5.2.3), each with `percent` in a hundred.
    fn line_attributes(&mut self, attributes: &mut Attributes, percent: usize) {
        self.one_of(attributes, percent, "linebreak", LINEBREAKS);
        self.one_of(attributes, percent, "linebreakstyle", STYLES);
        self.one_of(attributes, percent / 2, "infixlinebreakstyle", STYLES);
        self.one_of(attributes, percent / 2, "linebreakmultchar", &["\u{D7}", "\u{22C5}", "", "\u{2062}", "abc", " ", "\u{2211}"]);
        self.measure(attributes, percent / 2, "lineleading");
        self.one_of(attributes, percent, "indentalign", ALIGNS);
        self.one_of(attributes, percent / 3, "indentalignfirst", ALIGNS);
        self.one_of(attributes, percent / 3, "indentalignlast", ALIGNS);
        self.measure(attributes, percent, "indentshift");
        self.measure(attributes, percent / 3, "indentshiftfirst");
        self.measure(attributes, percent / 3, "indentshiftlast");
        if self.random.chance(percent) {
            set(attributes, "indenttarget", self.target());
        }
    }

    fn formula(&mut self) -> Node {
        if !self.random.chance(88) {
            return self.element(0);
        }
        let mut attributes = Attributes::new();
        self.fixed(&mut attributes, 40, "display", "block");
        self.line_attributes(&mut attributes, 12);
        element("math", attributes, self.sequence(1, 9), "")
    }

    /// The children of a row, at most `most` of them: mostly operands with operators between
    /// them, as formulas are.
    fn sequence(&mut self, depth: usize, most: usize) -> Vec<Node> {
        let mut children = Vec::new();
        let count = if self.random.chance(4) { 0 } else { 1 + self.random.below(most) };
        let alternates = self.random.chance(75);
        for index in 0..count {
            if self.budget > 0 {
                children.push(match (alternates, index % 2) {
                    (true, 0) => self.operand(depth),
                    (true, _) => self.operator(),
                    (false, _) => self.element(depth),
                });
            }
        }
        children
    }

    fn operand(&mut self, depth: usize) -> Node {
        if self.random.chance(55) { self.token() } else { self.element(depth) }
    }

    fn token(&mut self) -> Node {
        self.budget -= 1;
        let mut attributes = Attributes::from([("mathcolor".to_string(), TOKEN_COLOR.to_string())]);
        self.mark(&mut attributes, 8);
        self.fixed(&mut attributes, 3, "mathbackground", "yellow");
        self.one_of(&mut attributes, 3, "mathvariant", &["bold", "italic", "normal", "double-struck", "x"]);
        match self.random.below(10) {
            0..4 => element("mi", attributes, vec![], self.random.pick(&["x", "y", "f", "j", "alpha", "sin", "", "ab"])),
            4..6 => element("mn", attributes, vec![], self.random.pick(&["1", "42", "3.14", "1 000", ""])),
            6..9 => {
                let mut text = if self.random.chance(15) { self.random.pick(SPACES).to_string() } else { String::new() };
                let words = if self.random.chance(6) { 120 } else { 1 + self.random.below(9) };
                for index in 0..words {
                    if index > 0 {
                        text += self.random.pick(SPACES);
                    }
                    text += self.random.pick(WORDS);
                }
                if self.random.chance(15) {
                    text += self.random.pick(SPACES);
                }
                let mut children = Vec::new();
                if self.random.chance(8) {
                    children.push(self.glyph());
                }
                // No attribute of an `mtext` is a line-breaking one: these must change nothing.
                self.one_of(&mut attributes, 5, "linebreak", LINEBREAKS);
                element("mtext", attributes, children, &text)
            }
            _ => {
                self.one_of(&mut attributes, 30, "lquote", &["\u{AB}", "", "\u{FFFC}", "  "]);
                element("ms", attributes, vec![], self.random.pick(&["s", "two words", ""]))
            }
        }
    }

    fn glyph(&mut self) -> Node {
        self.budget -= 1;
        let mut attributes = Attributes::new();
        set(&mut attributes, "src", self.random.pick(&["image", "image", "missing", ""]));
        set(&mut attributes, "alt", self.random.pick(&["alt", "", "two words", "\u{FFFC}"]));
        self.measure(&mut attributes, 40, "width");
        self.measure(&mut attributes, 40, "height");
        self.measure(&mut attributes, 30, "valign");
        element("mglyph", attributes, vec![], "")
    }

    fn operator(&mut self) -> Node {
        self.budget -= 1;
        let mut attributes = Attributes::new();
        self.line_attributes(&mut attributes, 14);
        self.mark(&mut attributes, 12);
        // Naming itself: the element is never on a row above the one its own break starts.
        if self.random.chance(4) {
            let id = self.identifier();
            set(&mut attributes, "id", id.clone());
            set(&mut attributes, "indenttarget", id);
            set(&mut attributes, "indentalign", "id");
        }
        self.one_of(&mut attributes, 6, "form", &["prefix", "infix", "postfix", "x"]);
        for name in ["fence", "separator", "stretchy", "largeop", "movablelimits", "symmetric", "accent"] {
            self.one_of(&mut attributes, 3, name, &["true", "false", "x"]);
        }
        self.measure(&mut attributes, 5, "lspace");
        self.measure(&mut attributes, 5, "rspace");
        self.fixed(&mut attributes, 5, "mathcolor", "red");
        self.fixed(&mut attributes, 2, "mathbackground", "#ff0");
        let mut children = Vec::new();
        let mut text = self.random.pick(OPERATORS).to_string();
        if self.random.chance(3) {
            children.push(self.glyph());
            if self.random.chance(50) {
                text += "\u{FFFC}";
            }
        }
        element("mo", attributes, children, &text)
    }

    fn space(&mut self) -> Node {
        self.budget -= 1;
        let mut attributes = Attributes::new();
        self.measure(&mut attributes, 55, "width");
        self.measure(&mut attributes, 10, "height");
        self.measure(&mut attributes, 10, "depth");
        self.line_attributes(&mut attributes, 20);
        self.one_of(&mut attributes, 40, "linebreak", LINEBREAKS);
        self.mark(&mut attributes, 10);
        element("mspace", attributes, vec![], "")
    }

    fn style_attributes(&mut self) -> Attributes {
        let mut attributes = Attributes::new();
        self.line_attributes(&mut attributes, 22);
        self.one_of(&mut attributes, 10, "displaystyle", &["true", "false"]);
        self.one_of(&mut attributes, 12, "scriptlevel", INTEGERS);
        self.one_of(&mut attributes, 8, "mathsize", &["small", "big", "200%", "5em", "1000em", "0", "-1em", "0.01em"]);
        self.one_of(&mut attributes, 6, "mathbackground", &["yellow", "#abc", "transparent", "x"]);
        self.one_of(&mut attributes, 6, "mathcolor", &["red", "green", "#123456", "x"]);
        self.one_of(&mut attributes, 4, "scriptsizemultiplier", &["0.5", "2", "10", "0.11", "nan", "-1"]);
        self.measure(&mut attributes, 4, "scriptminsize");
        self.one_of(&mut attributes, 4, "decimalpoint", &[",", "", "ab"]);
        self.mark(&mut attributes, 8);
        attributes
    }

    fn element(&mut self, depth: usize) -> Node {
        if depth >= 9 || self.budget <= 0 {
            return self.token();
        }
        self.budget -= 1;
        let next = depth + 1;
        let mut attributes = Attributes::new();
        match self.random.below(100) {
            0..14 => {
                self.budget += 1;
                self.token()
            }
            14..24 => {
                self.budget += 1;
                self.operator()
            }
            24..38 => {
                self.mark(&mut attributes, 10);
                self.fixed(&mut attributes, 4, "mathbackground", "yellow");
                element("mrow", attributes, self.sequence(next, 9), "")
            }
            38..46 => {
                let attributes = self.style_attributes();
                element("mstyle", attributes, self.sequence(next, 9), "")
            }
            46..53 => {
                self.one_of(&mut attributes, 30, "open", &["[", "{", "", "|", "((", "x", "\u{2062}"]);
                self.one_of(&mut attributes, 30, "close", &["]", "}", "", "|", "))", "+"]);
                self.one_of(&mut attributes, 30, "separators", &[";", "", ",;", " ", "+", "=", "\u{2062}", ",,,,,,,,"]);
                element("mfenced", attributes, self.sequence(next, 5), "")
            }
            53..60 => {
                self.fixed(&mut attributes, 10, "bevelled", "true");
                self.one_of(&mut attributes, 15, "linethickness", &["0", "thick", "5em", "-1", "nan"]);
                self.one_of(&mut attributes, 15, "numalign", &["left", "right", "x"]);
                let count = if self.random.chance(3) { self.random.below(4) } else { 2 };
                element("mfrac", attributes, (0..count).map(|_| self.operand(next)).collect(), "")
            }
            60..65 => {
                if self.random.chance(25) {
                    let children = vec![self.operand(next), self.operand(next)];
                    return named("mroot").with_children(children);
                }
                named("msqrt").with_children(self.sequence(next, 9))
            }
            65..70 => {
                self.one_of(&mut attributes, 85, "notation", NOTATIONS);
                element("menclose", attributes, self.sequence(next, 9), "")
            }
            70..79 => {
                let name = self.random.pick(&["msub", "msup", "msup", "msubsup", "mmultiscripts", "munder", "mover", "munderover"]);
                let mut count: usize = if name == "msubsup" || name == "munderover" { 3 } else { 2 };
                if name == "mmultiscripts" {
                    count = self.random.pick(&[1, 3, 3, 5, 2]);
                }
                if self.random.chance(3) {
                    count = self.random.below(5);
                }
                // A base that is a row is what breaks under its scripts.
                let mut children = vec![if self.random.chance(60) {
                    let base = self.random.pick(&["mrow", "mrow", "mfenced", "mstyle"]);
                    named(base).with_children(self.sequence(next, 9))
                } else {
                    self.operand(next)
                }];
                for _ in 1..count.max(1) {
                    children.push(if self.random.chance(8) { named("none") } else { self.operand(next) });
                }
                if name == "mmultiscripts" && self.random.chance(40) {
                    children.push(named("mprescripts"));
                    let count = self.random.pick(&[2, 2, 4, 1]);
                    children.extend((0..count).map(|_| self.operand(next)));
                }
                self.one_of(&mut attributes, 10, "accent", &["true", "false"]);
                element(name, attributes, children, "")
            }
            79..86 => {
                self.one_of(&mut attributes, 20, "columnalign", &["left", "right center", "x", "left left right"]);
                self.one_of(&mut attributes, 15, "frame", &["solid", "dashed", "none"]);
                self.measure(&mut attributes, 15, "columnspacing");
                self.measure(&mut attributes, 10, "rowspacing");
                if self.random.chance(10) {
                    let (horizontal, vertical) = (self.length(), self.length());
                    set(&mut attributes, "framespacing", format!("{horizontal} {vertical}"));
                }
                if self.random.chance(10) {
                    let (place, row) = (self.random.pick(&["axis", "top", "bottom 2", "center -1", "baseline"]), self.random.pick(INTEGERS));
                    set(&mut attributes, "align", format!("{place} {row}"));
                }
                if self.random.chance(10) {
                    set(&mut attributes, "rowlines", self.random.pick(&["solid", "dashed none"]));
                    set(&mut attributes, "columnlines", "dashed");
                }
                self.one_of(&mut attributes, 8, "side", &["left", "right"]);
                self.measure(&mut attributes, 8, "minlabelspacing");
                let mut rows = Vec::new();
                let columns = 1 + self.random.below(4);
                let count = if self.random.chance(4) { 0 } else { 1 + self.random.below(4) };
                for _ in 0..count {
                    if self.budget <= 0 {
                        continue;
                    }
                    if self.random.chance(8) {
                        rows.push(self.operand(next));
                        continue;
                    }
                    let mut cells = Vec::new();
                    let count = if self.random.chance(15) { self.random.below(6) } else { columns };
                    for _ in 0..count {
                        if self.budget <= 0 {
                            continue;
                        }
                        self.budget -= 1;
                        let mut cell = Attributes::new();
                        self.one_of(&mut cell, 10, "columnalign", &["left", "right", "center"]);
                        cells.push(if self.random.chance(8) { self.operand(next) } else { element("mtd", cell, self.sequence(next, 6), "") });
                    }
                    rows.push(named(if self.random.chance(12) { "mlabeledtr" } else { "mtr" }).with_children(cells));
                }
                element("mtable", attributes, rows, "")
            }
            86..89 => {
                for name in ["width", "height", "depth", "lspace", "voffset"] {
                    if self.random.chance(35) {
                        let value = if self.random.chance(40) { self.random.pick(&["+0.5width", "200%", "-2height", "0", "2depth", "+1em"]).to_string() } else { self.length() };
                        set(&mut attributes, name, value);
                    }
                }
                let name = self.random.pick(&["mpadded", "mphantom", "merror"]);
                element(name, attributes, self.sequence(next, 9), "")
            }
            89..92 => {
                if self.random.chance(50) {
                    let children = vec![self.operand(next), named("annotation").with_text("x")];
                    return named("semantics").with_children(children);
                }
                let selection = self.random.pick(INTEGERS);
                named("maction").with_attribute("selection", selection).with_children(self.sequence(next, 3))
            }
            92..95 => {
                self.budget += 1;
                self.space()
            }
            95..96 => {
                self.budget += 1;
                self.glyph()
            }
            96..98 => {
                let mut rows = Vec::new();
                let count = 1 + self.random.below(3);
                for _ in 0..count {
                    self.budget -= 1;
                    rows.push(if self.random.chance(20) { named("msline") } else { named("mn").with_text(self.random.pick(&["12", "3.5", "407"])) });
                }
                if self.random.chance(50) {
                    return named("mstack").with_children(rows);
                }
                let style = self.random.pick(&["lefttop", "stackedrightright", "x"]);
                let children = [vec![named("mn").with_text("3"), named("mn").with_text("4")], rows].concat();
                named("mlongdiv").with_attribute("longdivstyle", style).with_children(children)
            }
            _ => self.odd(next),
        }
    }

    /// What no XML parser makes but a host's own DOM might: text on a container, elements in
    /// a token, table parts and stack parts loose in a row, marks without their `mglyph`.
    fn odd(&mut self, depth: usize) -> Node {
        let colored = || Attributes::from([("mathcolor".to_string(), TOKEN_COLOR.to_string())]);
        match self.random.below(12) {
            0 => named("mrow").with_children(self.sequence(depth, 9)).with_text("stray text"),
            1 => element("mi", colored(), self.sequence(depth, 3), "x"),
            2 => {
                let name = self.random.pick(&["mtd", "mtr", "mlabeledtr"]);
                named(name).with_children(self.sequence(depth, 4))
            }
            3 => named(self.random.pick(&["none", "mprescripts", "malignmark", "maligngroup", "annotation", "annotation-xml"])),
            4 => {
                let name = self.random.pick(&["msgroup", "msrow", "msline", "mscarries", "mscarry"]);
                named(name).with_children(self.sequence(depth, 3))
            }
            5 => {
                let children = self.sequence(depth, 2);
                named("mo").with_children(children).with_text(self.random.pick(&["+", "\u{FFFC}\u{FFFC}", "("]))
            }
            6 => named("mspace").with_attribute("linebreak", "newline").with_children(self.sequence(depth, 2)).with_text("text"),
            7 => {
                let children = vec![self.glyph(), self.glyph()];
                element("mtext", colored(), children, self.random.pick(&["a b", "a \u{FFFC} b \u{FFFC}\u{FFFC} c", ""]))
            }
            8 => named("mmultiscripts").with_children([vec![named("mprescripts")], self.sequence(depth, 4)].concat()),
            9 => named("semantics"),
            10 => named(if self.random.chance(20) { "foo" } else { "mrow" }),
            _ => {
                let attributes = self.style_attributes();
                element("math", attributes, self.sequence(depth, 9), "")
            }
        }
    }
}

// MARK: What is drawn

/// One thing a row draws, with the height of its origin above the baseline.
#[derive(Clone, Copy, PartialEq, Debug)]
struct Mark {
    /// A glyph and its font, or a rule, path or image.
    kind: i64,
    is_token: bool,
    is_bidi_text: bool,
    /// The annotation an authored token is in, which its color tells.
    annotation: Option<usize>,
    y: f64,
}

impl Mark {
    fn other(kind: i64, y: f64) -> Mark {
        Mark { kind, is_token: false, is_bidi_text: false, annotation: None, y }
    }

    /// The mark wherever it is, in whichever annotation.
    fn alone(self) -> Mark {
        Mark { annotation: None, y: 0.0, ..self }
    }
}

/// The number that the green and blue of a color spell.
fn number(color: Color) -> usize {
    (color.green * 255.0).round() as usize * 256 + (color.blue * 255.0).round() as usize
}

/// Test-only backgrounds identify annotation arguments and their owning base fragments.
/// A marker never contributes a drawing mark; every original descendant still does.
fn provenance(color: Color) -> Option<usize> {
    ((color.red - 254.0 / 255.0).abs() < 1e-9 && color.alpha == 1.0).then(|| number(color))
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Decoration {
    Background,
    Error,
}

fn decoration(color: Color) -> Option<(Decoration, usize)> {
    if color.alpha != 1.0 {
        return None;
    }
    let kind = if (color.red - 253.0 / 255.0).abs() < 1e-9 {
        Decoration::Background
    } else if (color.red - 252.0 / 255.0).abs() < 1e-9 {
        Decoration::Error
    } else {
        return None;
    };
    Some((kind, number(color)))
}

/// Whether a path is the frame of an `merror`, which its color tells.
fn is_error_frame(color: Color) -> bool {
    color == Color { red: 0.85, green: 0.0, blue: 0.0, alpha: 1.0 }
}

/// The annotation of an authored token, or 0 outside them all, and whether it is bidi `mtext`;
/// `None` for what is no token. `violations` gives tokens these colors.
fn token(color: Color) -> Option<(usize, bool)> {
    if color.alpha != 1.0 {
        return None;
    }
    match (color.red * 255.0).round() as i64 {
        0xF0 => Some((number(color), false)),
        0xF1 => Some((number(color), true)),
        _ => None,
    }
}

/// What a row draws, as a binding gets it: every item but the groups, each with the origin it is
/// drawn at from the left end of the row's baseline.
fn commands(row: &Line) -> Vec<DrawCommand<'_>> {
    let mut commands = Vec::new();
    flatten(&row.content.items, Point::default(), &mut commands);
    commands
}

/// A run that a binding places with a box of its own, since its positions are mirrored about
/// its own edge.
fn is_boxed(command: &DrawCommand) -> bool {
    matches!(command.item, Item::Glyphs(run) if run.reflection_width.is_some()) && command.origin != Point::default()
}

/// Everything the rows of `layout` draw, in drawing order. Space glyphs are left out: a line that
/// breaks at a space in an `mtext` drops it.
fn marks(layout: &Lines) -> Vec<Mark> {
    // Each face by a number that is the same in every layout of a formula, and its space.
    let name = |face: &Arc<Face>| (common::fuzz::hash(face.postscript_name().unwrap_or_default().bytes()) & 0xFFFF) as i64;
    let faces: Vec<(i64, Option<u16>)> = layout.fonts.iter().map(|face| (name(face), face.glyph(' '))).collect();
    let mut marks = Vec::new();
    for row in &layout.rows {
        for command in commands(row) {
            let origin = command.origin;
            match command.item {
                // A reflected run in a box of its own is no token's.
                Item::Glyphs(_) if is_boxed(&command) => {}
                Item::Glyphs(run) => {
                    let (font, space) = faces[run.font];
                    let token = token(run.color);
                    for (&glyph, position) in run.glyphs.iter().zip(&run.positions) {
                        if glyph != u16::MAX && space != Some(glyph) {
                            marks.push(Mark {
                                kind: font << 16 | i64::from(glyph),
                                is_token: token.is_some(),
                                is_bidi_text: token.is_some_and(|(_, bidi)| bidi),
                                annotation: token.map(|(annotation, _)| annotation).filter(|&annotation| annotation != 0),
                                y: position.y + origin.y,
                            });
                        }
                    }
                }
                Item::Rect(rect, color) => {
                    if provenance(*color).is_none() && decoration(*color).is_none() {
                        marks.push(Mark::other(-1, rect.y.min(rect.max_y()) + origin.y));
                    }
                }
                Item::Path { path, color, .. } | Item::Dashes { path, color, .. } => {
                    if !is_error_frame(*color) {
                        marks.push(Mark::other(-2, path.bounds().map_or(f64::INFINITY, |bounds| bounds.y + origin.y)));
                    }
                }
                Item::Image { rect, .. } => marks.push(Mark::other(-3, rect.y.min(rect.max_y()) + origin.y)),
                Item::Group { .. } => {}
            }
        }
    }
    marks
}

/// How many backgrounds of each annotation marker the rows of `layout` draw.
fn provenance_counts(layout: &Lines) -> HashMap<usize, usize> {
    let mut counts = HashMap::new();
    for row in &layout.rows {
        for command in commands(row) {
            if let Item::Rect(_, color) = command.item
                && let Some(id) = provenance(*color)
            {
                *counts.entry(id).or_default() += 1;
            }
        }
    }
    counts
}

#[derive(Default, Debug)]
struct DecorationCounts {
    backgrounds: BTreeMap<usize, usize>,
    errors: BTreeMap<usize, usize>,
    frames: usize,
}

fn decoration_counts(layout: &Lines) -> DecorationCounts {
    let mut counts = DecorationCounts::default();
    for row in &layout.rows {
        for command in commands(row) {
            match command.item {
                Item::Rect(_, color) => match decoration(*color) {
                    Some((Decoration::Background, id)) => *counts.backgrounds.entry(id).or_default() += 1,
                    Some((Decoration::Error, id)) => *counts.errors.entry(id).or_default() += 1,
                    None => {}
                },
                Item::Path { color, .. } | Item::Dashes { color, .. } => {
                    if is_error_frame(*color) {
                        counts.frames += 1;
                    }
                }
                _ => {}
            }
        }
    }
    counts
}

/// A background or an error frame may repeat, once for each row its content is on, and is never lost.
fn check_decoration(before: &Lines, after: &Lines, decorations: &BTreeMap<usize, Decoration>) -> Vec<String> {
    let (original, output) = (decoration_counts(before), decoration_counts(after));
    let mut failures = Vec::new();
    for (id, kind) in decorations {
        let of = |counts: &DecorationCounts| *(if *kind == Decoration::Background { &counts.backgrounds } else { &counts.errors }).get(id).unwrap_or(&0);
        let (initial, copies) = (of(&original), of(&output));
        if (initial == 0) != (copies == 0) {
            failures.push(format!("decoration {id}: {copies} copies for {initial} selected source copies"));
        }
    }
    for (name, counts) in [("source", &original), ("broken", &output)] {
        if counts.frames != counts.errors.values().sum::<usize>() {
            failures.push(format!("decoration: {} {name} error frames for {:?}", counts.frames, counts.errors));
        }
    }
    failures
}

/// Whether `part` is `whole` with marks left out, in order: what breaking may add (a repeated
/// operator, a times sign made visible) it adds between what was there.
fn is_subsequence(part: &[Mark], whole: &[Mark]) -> bool {
    let mut index = 0;
    for mark in whole {
        if index < part.len() && mark.kind == part[index].kind && mark.is_bidi_text == part[index].is_bidi_text && (mark.y - part[index].y).abs() < 1e-6 {
            index += 1;
        }
    }
    index == part.len()
}

// MARK: Properties

/// What the generator put in a formula that changes what must hold of it.
#[derive(Clone, Copy, Default)]
struct Facts {
    /// A `linebreak="newline"` somewhere: the formula may be rows at any width.
    forces: bool,
    /// An indentation attribute somewhere: a row may start away from the edge.
    indents: bool,
    /// `linebreakstyle="duplicate"` or `linebreakmultchar` somewhere: breaking may draw more.
    adds: bool,
    /// Bidi `mtext` changes visual order across lines. Conservation then checks how many of each
    /// glyph there are, and not their order.
    bidi_text: bool,
}

impl Facts {
    fn of(node: &Node) -> Facts {
        let mut facts = Facts::default();
        if node.name == "mtext" {
            let ranges = [0x0590..=0x08FF, 0x202A..=0x202E, 0x2066..=0x2069, 0xFB1D..=0xFDFF, 0xFE70..=0xFEFF, 0x10800..=0x10FFF, 0x1E800..=0x1EFFF];
            facts.bidi_text = node.text.chars().any(|scalar| ranges.iter().any(|range| range.contains(&u32::from(scalar))));
        }
        for (name, value) in &node.attributes {
            let value = value.trim().to_lowercase();
            facts.forces |= name == "linebreak" && (value == "newline" || value == "indentingnewline");
            facts.indents |= name.starts_with("indent");
            facts.adds |= name == "linebreakmultchar" || name.ends_with("linebreakstyle") && value == "duplicate";
        }
        for child in &node.children {
            let inner = Facts::of(child);
            facts.forces |= inner.forces;
            facts.indents |= inner.indents;
            facts.adds |= inner.adds;
            facts.bidi_text |= inner.bidi_text;
        }
        facts
    }
}

/// The one image the formulas have.
static IMAGES: LazyLock<Images> = LazyLock::new(|| images(&[("image", 6.0, 4.0)]));

fn style(size: f64, display: bool) -> Style<'static> {
    Style { display, images: Some(&IMAGES), ..Style::new(size) }
}

/// The numbers of a result, for comparing two of them.
fn geometry(layout: &Lines) -> Vec<f64> {
    let rows = layout.rows.iter().flat_map(|row| [row.origin.x, row.origin.y, row.content.width, row.content.ascent, row.content.descent]);
    [layout.width, layout.ascent, layout.descent, layout.widest_unbreakable, layout.axis_height].into_iter().chain(rows).collect()
}

/// The limits that a maximum width and a first row's maximum width stand for.
fn limits(width: f64, first: Option<f64>) -> (f64, f64) {
    let bound = |width: f64| if width.is_nan() || width > EXTENT { f64::INFINITY } else { width.max(0.0) };
    let limit = bound(width);
    (limit, first.map_or(limit, |first| if first.is_nan() { limit } else { bound(first) }))
}

/// The union of what the commands of a row cover, as the core has the ink of each: `None` when
/// nothing is drawn.
fn ink(commands: &[DrawCommand]) -> Option<Rect> {
    let mut ink: Option<Rect> = None;
    for command in commands {
        let rect = match command.item {
            // A run with no ink, such as a space, has an empty rectangle.
            Item::Glyphs(run) if run.ink.width == 0.0 && run.ink.height == 0.0 => continue,
            Item::Glyphs(run) => run.ink,
            Item::Rect(rect, _) | Item::Image { rect, .. } => *rect,
            Item::Path { path, line_width, .. } | Item::Dashes { path, line_width, .. } => match path.bounds() {
                Some(bounds) => grown(bounds, line_width / 2.0),
                None => continue,
            },
            Item::Group { .. } => continue,
        };
        let rect = rect.offset(command.origin.x, command.origin.y);
        ink = Some(ink.map_or(rect, |ink| ink.union(&rect)));
    }
    ink
}

fn grown(rect: Rect, by: f64) -> Rect {
    Rect::new(rect.x - by, rect.y - by, rect.width + 2.0 * by, rect.height + 2.0 * by)
}

/// A formula with what tells its parts apart in a drawing: colors that say which token a glyph is
/// of and which annotation it is in, and backgrounds that count the copies of an annotation, of
/// its base, of a background and of an `merror`.
struct Tagging<'a> {
    fonts: &'a FontStack,
    /// The base of each annotation.
    annotations: BTreeMap<usize, usize>,
    provenance: usize,
    decorations: BTreeMap<usize, Decoration>,
    /// Whether each `mathbackground` so far is a color.
    colors: HashMap<String, bool>,
}

impl Tagging<'_> {
    /// Whether an attribute's value is a color, so that a background is drawn.
    fn is_color(&mut self, value: &str) -> bool {
        if let Some(&known) = self.colors.get(value) {
            return known;
        }
        let space = named("mspace").with_attribute("width", "9px").with_attribute("height", "9px").with_attribute("mathbackground", value);
        let layout = lines(&named("math").with_children(vec![space]), self.fonts, &style(20.0, false), f64::INFINITY, None);
        let drawn = layout.is_ok_and(|layout| layout.rows.iter().any(|row| !commands(row).is_empty()));
        self.colors.insert(value.to_string(), drawn);
        drawn
    }

    fn marker(child: Node, id: usize) -> Node {
        named("mrow").with_attribute("mathbackground", format!("#fe{id:04x}")).with_children(vec![child])
    }

    fn tagged(&mut self, node: &Node, annotation: usize) -> Node {
        let mut result = Node::new(node.name.as_str()).with_text(node.text.as_str());
        result.attributes = node.attributes.clone();
        result.token_text_offset = node.token_text_offset;
        if node.name == "mtext" && Facts::of(node).bidi_text {
            set(&mut result.attributes, "mathcolor", format!("#f1{annotation:04x}"));
        } else if node.attributes.get("mathcolor").is_some_and(|color| color == TOKEN_COLOR) {
            set(&mut result.attributes, "mathcolor", format!("#f0{annotation:04x}"));
        }
        if ["munder", "mover", "munderover"].contains(&node.name.as_str()) && node.children.len() >= 2 {
            self.provenance += 1;
            let base = self.provenance | 0x8000;
            let arguments = node.children.len().min(if node.name == "munderover" { 3 } else { 2 });
            for (index, child) in node.children.iter().enumerate() {
                result.children.push(if index == 0 {
                    Self::marker(self.tagged(child, annotation), base)
                } else if index >= arguments {
                    self.tagged(child, annotation)
                } else {
                    self.provenance += 1;
                    let id = self.provenance;
                    self.annotations.insert(id, base);
                    Self::marker(self.tagged(child, id), id)
                });
            }
        } else {
            result.children = node.children.iter().map(|child| self.tagged(child, annotation)).collect();
        }
        if node.attributes.get("mathbackground").is_some_and(|value| self.is_color(value)) {
            let id = self.decorations.len() + 1;
            self.decorations.insert(id, Decoration::Background);
            set(&mut result.attributes, "mathbackground", format!("#fd{id:04x}"));
        }
        if node.name == "merror" {
            let id = self.decorations.len() + 1;
            self.decorations.insert(id, Decoration::Error);
            result = named("mrow").with_attribute("mathbackground", format!("#fc{id:04x}")).with_children(vec![result]);
        }
        result
    }
}

/// Lays `input` out at one width and returns what does not hold of the result, each with the
/// name of the property; empty when all is well or the formula is refused as it may be.
fn violations(fonts: &FontStack, input: &Node, style: &Style, width: f64, first: Option<f64>) -> Vec<String> {
    let mut tagging = Tagging { fonts, annotations: BTreeMap::new(), provenance: 0, decorations: BTreeMap::new(), colors: HashMap::new() };
    let root = tagging.tagged(input, 0);
    let Tagging { annotations, decorations, .. } = tagging;
    let mut found = Vec::new();
    let facts = Facts::of(&root);
    let (limit, first_limit) = limits(width, first);
    let Ok(layout) = lines(&root, fonts, style, width, first) else { return found };
    // Finite, in bounds, and the layout's box covers every row's.
    let numbers = geometry(&layout);
    if !numbers.iter().all(|number| number.is_finite()) {
        return vec![format!("finite: {numbers:?}")];
    }
    if layout.rows.is_empty() {
        return vec!["rows: none".to_string()];
    }
    if layout.width.max(layout.ascent).max(layout.descent) > EXTENT {
        found.push(format!("extent: {:?}", &numbers[..3]));
    }
    let drawn: Vec<Vec<DrawCommand>> = layout.rows.iter().map(commands).collect();
    if drawn.iter().flatten().map(|command| if is_boxed(command) { 2 } else { 1 }).sum::<usize>() > 100_000 {
        found.push("items".to_string());
    }
    if layout.rows[0].origin.y != 0.0 {
        found.push(format!("first baseline: {}", layout.rows[0].origin.y));
    }
    for (index, row) in layout.rows.iter().enumerate() {
        let (origin, content) = (row.origin, &row.content);
        if content.width.min(content.ascent).min(content.descent).min(origin.x) < 0.0 || origin.y > 0.0 {
            found.push(format!("row {index} box: {origin:?} {} {} {}", content.width, content.ascent, content.descent));
        }
        if origin.x + content.width > layout.width + 1e-6 || origin.y + content.ascent > layout.ascent + 1e-6 || content.descent - origin.y > layout.descent + 1e-6 {
            found.push(format!("row {index} outside the layout's box"));
        }
        if index > 0 && origin.y > layout.rows[index - 1].origin.y {
            found.push(format!("row {index} above the row before it"));
        }
        // Every row's ink lies inside its box.
        if let Some(ink) = ink(&drawn[index])
            && (ink.x < -1e-6 || ink.max_x() > content.width + 1e-6 || ink.max_y() > content.ascent + 1e-6 || ink.y < -content.descent - 1e-6)
        {
            found.push(format!("row {index} ink {ink:?} outside its box {} {} {}", content.width, content.ascent, content.descent));
        }
        // Only a stretch that cannot break is wider than its line, and it starts at the edge.
        let room = if index == 0 { first_limit } else { limit };
        if origin.x + content.width > room + 0.01 {
            if origin.x > 1e-6 {
                found.push(format!("row {index} overflows {room} indented by {}", origin.x));
            }
            if content.width > layout.widest_unbreakable + 0.01 {
                found.push(format!("row {index} is {} wide in {room}, wider than the widest unbreakable {}", content.width, layout.widest_unbreakable));
            }
        }
    }
    // Without a width or a forced break: one row, which is the layout.
    if limit == f64::INFINITY && first_limit == f64::INFINITY && !facts.forces {
        if let [row] = &layout.rows[..] {
            if [layout.width, layout.ascent, layout.descent] != [row.origin.x + row.content.width, row.content.ascent, row.content.descent] {
                found.push(format!("one row's layout: {numbers:?}"));
            }
            if !facts.indents && row.origin != Point::default() {
                found.push(format!("one row's origin: {:?}", row.origin));
            }
        } else {
            found.push(format!("one row: {}", layout.rows.len()));
        }
    }
    let conserved = |marks: &[Mark]| -> Vec<Mark> {
        let values: Vec<Mark> = marks.iter().copied().filter(|mark| mark.is_token && mark.annotation.is_none()).collect();
        if !facts.bidi_text {
            return values.into_iter().map(Mark::alone).collect();
        }
        let mut text: Vec<Mark> = values.iter().copied().filter(|mark| mark.is_bidi_text).collect();
        text.sort_by(|a, b| a.kind.cmp(&b.kind).then(a.is_token.cmp(&b.is_token)).then(a.y.total_cmp(&b.y)));
        values.into_iter().filter(|mark| !mark.is_bidi_text).chain(text).map(Mark::alone).collect()
    };
    let shown_marks = marks(&layout);
    if let Ok(natural) = lines(&root, fonts, style, f64::INFINITY, None) {
        // Nothing is lost or repeated. Text visual order can change with bidi line boundaries;
        // those cases preserve multiplicity. Other tokens are drawn as the unbroken formula draws
        // them. Annotation arguments are checked apart, as complete copies belonging to their base
        // fragments: width fitting may wrap an atomic annotation's radical or table and change its
        // structural glyphs, and its authored tokens are what is conserved.
        let before = marks(&natural);
        let (original_counts, output_counts) = (provenance_counts(&natural), provenance_counts(&layout));
        let count = |counts: &HashMap<usize, usize>, id: usize| counts.get(&id).copied().unwrap_or(0);
        let normalized = |values: Vec<Mark>| -> Vec<Mark> {
            let mut bidi: Vec<Mark> = values.iter().copied().filter(|mark| mark.is_bidi_text).collect();
            bidi.sort_by_key(|mark| mark.kind);
            values.into_iter().filter(|mark| !mark.is_bidi_text).chain(bidi).collect()
        };
        for (&id, &base) in &annotations {
            let original_copies = count(&original_counts, id);
            if original_copies == 0 {
                if count(&output_counts, id) != 0 {
                    found.push(format!("annotation {id}: unselected argument drawn"));
                }
                continue;
            }
            let (original_bases, output_bases) = (count(&original_counts, base), count(&output_counts, base));
            let expected_copies = if original_bases > 0 { output_bases * original_copies / original_bases } else { original_copies };
            if count(&output_counts, id) != expected_copies {
                found.push(format!("annotation {id}: {} copies for {expected_copies} base fragments", count(&output_counts, id)));
            }
            let signature = |marks: &[Mark]| -> Vec<Mark> { marks.iter().filter(|mark| mark.annotation == Some(id)).map(|mark| mark.alone()).collect() };
            let (expected, actual) = (signature(&before), signature(&shown_marks));
            if expected.is_empty() {
                continue;
            }
            // Keep complete original sequences: no token lost, repeated or changed.
            if expected.len() % original_copies != 0 {
                found.push(format!("annotation {id}: inconsistent source copies"));
            } else {
                let one = &expected[..expected.len() / original_copies];
                if normalized(actual) != normalized(one.repeat(expected_copies)) {
                    found.push(format!("annotation {id}: incomplete or changed repeated argument"));
                }
            }
        }
        found.extend(check_decoration(&natural, &layout, &decorations));
        let (tokens, shown) = (conserved(&before), conserved(&shown_marks));
        let kept = if facts.adds { is_subsequence(&tokens, &shown) } else { shown == tokens };
        if !kept {
            found.push(format!("tokens: {} drawn of {}", shown.len(), tokens.len()));
        }
    }
    // The same again is the same.
    match lines(&root, fonts, style, width, first) {
        Ok(again) => {
            if geometry(&again) != numbers || marks(&again) != shown_marks {
                found.push("deterministic".to_string());
            }
        }
        Err(_) => found.push("deterministic: refused the second time".to_string()),
    }
    // At the width of the widest unbreakable stretch nothing overflows.
    let widest = layout.widest_unbreakable;
    if std::env::var_os("MATHML_FUZZ_SKIP_WIDEST").is_none() && widest > 0.0 {
        match lines(&root, fonts, style, widest, None) {
            Ok(exact) => {
                for (index, row) in exact.rows.iter().enumerate() {
                    let reach = row.origin.x + row.content.width;
                    if reach > widest + 0.01 {
                        found.push(format!("at its widest unbreakable width {widest} row {index} reaches {reach} (then widest {})", exact.widest_unbreakable));
                    }
                }
            }
            Err(error) => found.push(format!("at its widest unbreakable width {widest} relayout is refused: {error:?}")),
        }
    }
    found
}

// MARK: Reporting

/// `node` as the Rust that builds it.
fn literal(node: &Node) -> String {
    fn quoted(text: &str) -> String {
        let escaped = |scalar: char| match scalar {
            '"' => "\\\"".to_string(),
            '\\' => "\\\\".to_string(),
            ' '..='\u{7F}' => scalar.to_string(),
            _ => format!("\\u{{{:x}}}", u32::from(scalar)),
        };
        format!("\"{}\"", text.chars().map(escaped).collect::<String>())
    }
    let mut result = format!("Node::new({})", quoted(&node.name));
    for (name, value) in &node.attributes {
        result += &format!(".with_attribute({}, {})", quoted(name), quoted(value));
    }
    if !node.children.is_empty() {
        result += &format!(".with_children(vec![{}])", node.children.iter().map(literal).collect::<Vec<_>>().join(", "));
    }
    if !node.text.is_empty() {
        result += &format!(".with_text({})", quoted(&node.text));
    }
    result
}

/// Every formula one step smaller than `node`: a child in its place, a child, an attribute or
/// half its text gone, or the same of something inside it.
fn reductions(node: &Node) -> Vec<Node> {
    let mut result = node.children.clone();
    for index in 0..node.children.len() {
        let mut copy = node.clone();
        copy.children.remove(index);
        result.push(copy);
    }
    for name in node.attributes.keys() {
        let mut copy = node.clone();
        copy.attributes.remove(name);
        result.push(copy);
    }
    let letters: Vec<&str> = node.text.graphemes(true).collect();
    if letters.len() > 1 {
        let half = letters.len() / 2;
        for text in [letters[..half].concat(), letters[letters.len() - half..].concat()] {
            let mut copy = node.clone();
            copy.text = text;
            result.push(copy);
        }
    }
    for index in 0..node.children.len() {
        for reduced in reductions(&node.children[index]) {
            let mut copy = node.clone();
            copy.children[index] = reduced;
            result.push(copy);
        }
    }
    result
}

/// The smallest formula found that still fails, by taking any step smaller that does.
fn shrunk(root: &Node, fails: impl Fn(&Node) -> bool) -> Node {
    let mut current = root.clone();
    let mut tries = 0;
    while tries < 1500 {
        let smaller = reductions(&current).into_iter().find(|candidate| {
            tries += 1;
            tries < 1500 && fails(candidate)
        });
        match smaller {
            Some(smaller) => current = smaller,
            None => break,
        }
    }
    current
}

// MARK: Runs

/// The formula of a seed's generator alone, which needs no font.
fn tree(seed: u64) -> (Node, Random) {
    let mut random = Random::of_formulas(seed);
    // The generator draws from where the budget is drawn from, as the Swift one does: it is
    // handed the numbers before the budget takes its own.
    let start = random.clone();
    let budget = if random.chance(5) { 400 } else { 8 + random.below(70) as i64 };
    let mut generator = Generator { random: start, budget, ids: 0 };
    let root = generator.formula();
    (root, generator.random)
}

/// What a seed is: a formula, the style it is laid out in, and the widths it is broken to, each
/// with the first row's own.
struct Case {
    root: Node,
    size: f64,
    display: bool,
    widths: Vec<(f64, Option<f64>)>,
}

impl Case {
    fn new(fonts: &FontStack, seed: u64) -> Case {
        let (root, mut random) = tree(seed);
        let size = random.pick(&[1.0, 9.0, 17.0, 20.0, 20.0, 40.0, 9.0, 17.0, 20.0, 0.0, -3.0, 2000.0, f64::NAN, f64::INFINITY]);
        let display = random.chance(30);
        let natural = lines(&root, fonts, &style(size, display), f64::INFINITY, None).map_or(200.0, |layout| layout.width);
        let hostile = [0.0, -1.0, f64::NAN, f64::NEG_INFINITY, 1e-300, 1e300, f64::MAX, f64::from_bits(1), 0.001, 1.0, 5.0];
        let mut widths = vec![(f64::INFINITY, None)];
        for width in [natural * 0.7, natural * 0.35, random.pick(&hostile), random.below(natural.min(4000.0) as usize + 2) as f64] {
            // Three times in twelve the first row has no width of its own.
            let firsts = [width / 2.0, natural / 5.0, 0.0, f64::INFINITY, f64::NAN, -1.0, 1e-300, 1e300, natural * 2.0];
            widths.push((width, random.below(3 + firsts.len()).checked_sub(3).map(|index| firsts[index])));
        }
        if random.chance(20) {
            widths.push((f64::INFINITY, Some(random.pick(&[natural / 3.0, 0.0, f64::NAN, 10.0]))));
        }
        Case { root, size, display, widths }
    }

    fn style(&self) -> Style<'static> {
        style(self.size, self.display)
    }
}

/// Runs one seed and returns its failures; with `shrinks`, each with the smallest formula that shows it.
fn failures(fonts: &FontStack, seed: u64, shrinks: bool) -> Vec<String> {
    let case = Case::new(fonts, seed);
    let style = case.style();
    let mut result = Vec::new();
    for &(width, first) in &case.widths {
        let found = violations(fonts, &case.root, &style, width, first);
        let Some(name) = found.first().and_then(|first| first.split(':').next()) else { continue };
        let place = format!("seed {seed} size {} display {} width {width} first {first:?}", case.size, case.display);
        if !shrinks {
            result.push(format!("{place}: {}", found.join("; ")));
            continue;
        }
        let small = shrunk(&case.root, |candidate| violations(fonts, candidate, &style, width, first).iter().any(|violation| violation.starts_with(name)));
        let now = violations(fonts, &small, &style, width, first);
        result.push(format!("{place}: {}\n  {}", now.join("; "), literal(&small)));
    }
    result
}

// MARK: Drawing

/// What a renderer inks of the commands of a row: the outlines of the glyphs where the row places
/// them, the rules and images, and the paths with the width of their strokes. A glyph that has
/// ink and no outline to read is the ink layout has of its run.
fn rendered(fonts: &[Arc<Face>], commands: &[DrawCommand]) -> Option<Rect> {
    let mut ink: Option<Rect> = None;
    let mut add = |rect: Rect, origin: Point| {
        let rect = rect.offset(origin.x, origin.y);
        ink = Some(ink.map_or(rect, |ink| ink.union(&rect)));
    };
    for command in commands {
        match command.item {
            Item::Glyphs(run) => {
                let face = &fonts[run.font];
                let scale = run.size / face.units_per_em();
                let mut outlined = true;
                for (&glyph, position) in run.glyphs.iter().zip(&run.positions) {
                    let Some(outline) = face.outline(glyph) else {
                        outlined &= !face.ink(glyph).is_some_and(|ink| ink.width != 0.0 || ink.height != 0.0);
                        continue;
                    };
                    let mut place = Affine::scale(scale, scale).then(&run.glyph_transform.unwrap_or(Affine::IDENTITY)).then(&Affine::translation(position.x, position.y));
                    if let Some(width) = run.reflection_width {
                        place = place.then(&Affine { a: -1.0, b: 0.0, c: 0.0, d: 1.0, tx: width, ty: 0.0 });
                    }
                    if let Some(bounds) = outline.transformed(&place).bounds() {
                        add(bounds, command.origin);
                    }
                }
                if !outlined && (run.ink.width != 0.0 || run.ink.height != 0.0) {
                    add(run.ink, command.origin);
                }
            }
            Item::Rect(rect, _) | Item::Image { rect, .. } => add(*rect, command.origin),
            Item::Path { path, line_width, fill, .. } => {
                if let Some(bounds) = path.bounds() {
                    add(grown(bounds, if *fill { 0.0 } else { line_width / 2.0 }), command.origin);
                }
            }
            Item::Dashes { path, line_width, .. } => {
                if let Some(bounds) = path.bounds() {
                    add(grown(bounds, line_width / 2.0), command.origin);
                }
            }
            Item::Group { .. } => {}
        }
    }
    ink
}

/// Whether `ink` is in a box of these extents, within what antialiasing spreads past an outline
/// in the bitmaps of the Swift test: a pixel and a half.
fn is_within(ink: Rect, width: f64, ascent: f64, descent: f64) -> bool {
    ink.x >= -0.75 && ink.max_x() <= width + 0.75 && ink.y >= -descent - 0.75 && ink.max_y() <= ascent + 0.75
}

/// Renders a seed's formula as a host does, each row alone and all of them together, and returns
/// what is wrong: a row or a layout that draws outside its box.
///
/// The Swift test also draws the layout whole and compares the pixels with those of its rows at
/// their origins. The core has rows and no drawing of the whole, so there is nothing to compare.
fn drawing_failures(fonts: &FontStack, seed: u64) -> Vec<String> {
    let case = Case::new(fonts, seed);
    let mut result = Vec::new();
    for &(width, first) in case.widths.iter().take(3) {
        // The canvases the Swift test can afford: most formulas, at the sizes a book has.
        let Ok(layout) = lines(&case.root, fonts, &case.style(), width, first) else { continue };
        if !(layout.width <= 400.0 && layout.ascent + layout.descent <= 400.0) {
            continue;
        }
        let place = format!("seed {seed} width {width} first {first:?}");
        let mut whole: Option<Rect> = None;
        for (index, row) in layout.rows.iter().enumerate() {
            let Some(ink) = rendered(&layout.fonts, &commands(row)) else { continue };
            if index < 6 && !is_within(ink, row.content.width, row.content.ascent, row.content.descent) {
                result.push(format!("{place}: row {index} draws {ink:?} outside its box {} {} {}", row.content.width, row.content.ascent, row.content.descent));
            }
            let ink = ink.offset(row.origin.x, row.origin.y);
            whole = Some(whole.map_or(ink, |whole| whole.union(&ink)));
        }
        if let Some(ink) = whole
            && !is_within(ink, layout.width, layout.ascent, layout.descent)
        {
            result.push(format!("{place}: the layout draws {ink:?} outside its box {} {} {}", layout.width, layout.ascent, layout.descent));
        }
    }
    result
}

// MARK: Tests

/// The formulas of the suite's seeds are those the Swift generator makes of them: the checksum is
/// of the formulas that `tests/apple/LineBreakingFuzzTests.swift` lays out.
#[test]
fn the_generator_makes_the_formulas_of_the_swift_tests() {
    assert_eq!(checksum_of_all((0..=119).map(|seed| tree(seed).0)), 0xe6ea_805d_4905_2cf5, "the formulas of seeds 0 to 119");
}

#[test]
fn random_formulas_break_as_they_must() {
    let Some(fonts) = common::fuzz::fonts() else { return };
    let mut seeds = 0..=119;
    let asked: Vec<u64> = std::env::var("MATHML_FUZZ_SEEDS").unwrap_or_default().split('-').filter_map(|part| part.parse().ok()).collect();
    if let [first, last] = asked[..]
        && first <= last
    {
        seeds = first..=last;
    }
    let trace = std::env::var_os("MATHML_FUZZ_TRACE");
    // Shrinking lays a formula out thousands of times: for the seed under study, not a sweep.
    let shrinks = std::env::var_os("MATHML_FUZZ_SHRINK").is_some() || seeds.end() - seeds.start() < 120;
    let (mut failed, mut reported) = (0, Vec::new());
    let mut slowest = (0, 0.0);
    for seed in seeds.clone() {
        if let Some(trace) = &trace {
            let _ = std::fs::write(trace, format!("{seed}\n"));
        }
        let start = std::time::Instant::now();
        let mut found = failures(&fonts, seed, shrinks);
        // Rendering is for one seed in eight, as the bitmaps of the Swift test are.
        if seed % 8 == 0 {
            found.extend(drawing_failures(&fonts, seed));
        }
        for failure in found {
            failed += 1;
            if failed <= 200 {
                reported.push(failure);
            }
        }
        let seconds = start.elapsed().as_secs_f64();
        if seconds > slowest.1 {
            slowest = (seed, seconds);
        }
    }
    // The sweep asserts row, ink, token, and drawing invariants. Timing is diagnostic;
    // directed same-shape growth guards below check algorithmic complexity.
    if trace.is_some() {
        println!("fuzz: seeds {seeds:?} done, slowest seed {} took {}s", slowest.0, slowest.1);
    }
    assert!(failed == 0, "{failed} failures of seeds {seeds:?}:\n{}", reported.join("\n"));
}

/// Layouts share the font and its sized copies and nothing else: laid out on four threads at
/// once, every formula is what it is alone. Four, not a thread per core, because the gate runs
/// as one admitted job beside other work.
#[test]
fn random_formulas_are_the_same_on_every_thread() {
    let Some(fonts) = common::fuzz::fonts() else { return };
    let mut cases = Vec::new();
    for seed in 0..40 {
        let case = Case::new(&fonts, seed);
        cases.extend(case.widths.iter().take(3).map(|&(width, first)| (case.root.clone(), case.style(), width, first)));
    }
    let result = |(root, style, width, first): &(Node, Style<'static>, f64, Option<f64>)| -> Option<Vec<f64>> {
        let layout = lines(root, &fonts, style, *width, *first).ok()?;
        Some(geometry(&layout).into_iter().chain(marks(&layout).into_iter().flat_map(|mark| [mark.kind as f64, mark.y])).collect())
    };
    let expected: Vec<Option<Vec<f64>>> = cases.iter().map(result).collect();
    assert!(expected.iter().flatten().count() > cases.len() / 2);
    // Each thread lays out every case, starting a quarter further on, so different formulas meet.
    let different: usize = std::thread::scope(|scope| {
        let (cases, expected, result) = (&cases, &expected, &result);
        let threads: Vec<_> = (0..4)
            .map(|thread| {
                scope.spawn(move || {
                    let index = |step: usize| (thread * cases.len() / 4 + step) % cases.len();
                    (0..cases.len()).filter(|&step| result(&cases[index(step)]) != expected[index(step)]).count()
                })
            })
            .collect();
        threads.into_iter().map(|thread| thread.join().expect("a thread that lays out")).sum()
    });
    assert_eq!(different, 0);
}

// MARK: Regressions

/// `depth` levels of `name`, each holding the next among what else it must have.
fn nest(name: &str, depth: usize) -> Node {
    let x = || named("mi").with_text("x");
    (0..depth).fold(x(), |inner, _| {
        named(name).with_children(match name {
            "mfrac" | "msup" | "mroot" => vec![inner, x()],
            "munderover" => vec![inner, x(), x()],
            "mtable" => vec![named("mtr").with_children(vec![named("mtd").with_children(vec![inner])])],
            "mlongdiv" => vec![x(), x(), inner],
            _ => vec![inner],
        })
    })
}

/// The depth ceiling counts levels while the stack guard counts bytes. Affordable shapes
/// may reach that ceiling on workers; others are refused when the stack is nearly spent.
#[test]
fn deep_formulas_are_refused_where_the_stack_is_short() {
    let Some(fonts) = common::fuzz::fonts() else { return };
    let style = style(17.0, true);
    // The thread hands its layout back, as a worker hands one to the thread that draws it.
    let lay_out = |root: &Node, stack: usize, width: f64| on_thread(stack, || lines(root, &fonts, &style, width, None)).map(|_| ());
    let catalog = Catalog::standard();
    let is_layout_or_refusal = |result: Result<(), Error>| matches!(result, Ok(()) | Err(Error::LimitExceeded));
    for name in ["mrow", "msqrt", "mfrac", "munderover", "menclose", "mtable", "mlongdiv"] {
        // As deep as the bound allows: a table is three levels, a long division two.
        let deep = nest(name, if name == "mtable" { 20 } else if name == "mlongdiv" { 30 } else { 62 });
        assert_eq!(lay_out(&deep, 16 << 20, 200.0), Ok(()), "{name}");
        assert!(is_layout_or_refusal(lay_out(&deep, 256 << 10, 200.0)), "{name}");
        // Whatever the stack, down to the least a thread may have: a layout or a refusal.
        for kilobytes in [16, 96, 144, 192, 384, 512, 1024] {
            assert!(is_layout_or_refusal(lay_out(&deep, kilobytes << 10, f64::INFINITY)), "{name} {kilobytes}");
        }
        // What formulas are, a few levels deep, lays out on the thread a host is likely to use.
        assert_eq!(lay_out(&nest(name, 6), 512 << 10, 200.0), Ok(()), "{name}");
        // The reading recurses as layout does, and leaves out what the stack has no room for.
        let reading = read(&deep, "en", catalog).text;
        assert_eq!(on_thread(16 << 20, || read(&deep, "en", catalog).text), reading, "{name}");
        for kilobytes in [16, 256, 512] {
            on_thread(kilobytes << 10, || read(&deep, "en", catalog));
        }
    }
    // What looks ahead of layout (is this child space-like, is it text, an embellished operator?)
    // walks trees deeper than layout will go, from every level: with no stack of its own to spend.
    let text = (0..200).fold(named("mtext").with_text("a"), |inner, _| named("mrow").with_children(vec![inner]));
    let ahead = (0..60).fold(named("mi").with_text("x"), |inner, _| named("mrow").with_children(vec![inner, named("mo").with_text("+"), text.clone()]));
    for kilobytes in (16..=2048).step_by(112) {
        assert_eq!(lay_out(&ahead, kilobytes << 10, f64::INFINITY), Err(Error::LimitExceeded), "{kilobytes}");
    }
}

/// The time this thread has run, without its waits for a core, which a busy host makes long.
#[cfg(unix)]
fn cpu_time() -> std::time::Duration {
    let mut time = libc::timespec { tv_sec: 0, tv_nsec: 0 };
    // SAFETY: `time` is a valid place for the clock to write.
    assert_eq!(unsafe { libc::clock_gettime(libc::CLOCK_THREAD_CPUTIME_ID, &mut time) }, 0);
    std::time::Duration::new(time.tv_sec as u64, time.tv_nsec as u32)
}

#[cfg(not(unix))]
fn cpu_time() -> std::time::Duration {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap()
}

/// A row lays out its stretchy operators last, to the height of the rest, and finds each child
/// among them in time that does not grow with their number: a row of fences takes what a sum of
/// as many terms does.
#[test]
fn a_row_of_fences_takes_what_a_sum_does() {
    let Some(fonts) = common::fuzz::fonts() else { return };
    let row = |symbol: &str| named("math").with_children((0..6_666).flat_map(|_| [named("mo").with_text(symbol), named("mi").with_text("x")]).collect());
    let rows = |root: &Node| lines(root, &fonts, &style(2.0, false), f64::INFINITY, None).unwrap().rows.len();
    let sum = row("+");
    for symbol in ["|", "(", "\u{2191}"] {
        let fences = row(symbol);
        assert_cpu_scaling(cpu_time, 5.0, symbol, || assert_eq!(rows(&sum), 1), || assert_eq!(rows(&fences), 1));
    }
}

/// `scriptlevel` and `selection` are numbers an author writes, the ends of a 64-bit integer among
/// them: a level is added to the level it is in, and 1 is subtracted from a selection, without
/// overflowing.
#[test]
fn integers_at_the_ends_of_int_are_numbers_like_any_other() {
    let Some(setting) = Setting::stix() else { return };
    let width = |body: &str| setting.formula(body).width;
    let levels = [
        ("+9223372036854775807", "+24"),
        ("-9223372036854775808", "-24"),
        ("9223372036854775807", "16"),
        ("+9223372036854775806", "+30"),
        ("-9223372036854775807", "-30"),
    ];
    for (level, same) in levels {
        // In a script, and under an `mstyle` that has moved the level the other way.
        let body = |value: &str| {
            format!("<msup><mi>x</mi><mn scriptlevel='{value}'>2</mn></msup><mstyle scriptlevel='-1'><mstyle scriptlevel='{value}'><mi>y</mi></mstyle></mstyle>")
        };
        assert_eq!(width(&body(level)), width(&body(same)), "{level}");
    }
    // A level stops at either end, from wherever it was.
    assert_eq!(
        width("<mstyle scriptlevel='+3'><mstyle scriptlevel='-9223372036854775808'><mi>y</mi></mstyle></mstyle>"),
        width("<mstyle scriptlevel='-8'><mi>y</mi></mstyle>")
    );
    // A selection that is no child's shows the first.
    let (first, second) = (width("<mn>1</mn>"), width("<mn>22</mn>"));
    for selection in ["-9223372036854775808", "9223372036854775807", "0", "-1", "3", "x"] {
        assert_eq!(width(&format!("<maction selection='{selection}'><mn>1</mn><mn>22</mn></maction>")), first, "{selection}");
    }
    assert_eq!(width("<maction selection='2'><mn>1</mn><mn>22</mn></maction>"), second);
    assert_eq!(width("<maction selection=' 1 '><mn>1</mn><mn>22</mn></maction>"), first);
}

/// A table's rule is as thick as the table's own font is large, and its lines as long as its
/// content is wide, which markup sets apart: dashed where they are laid out, the lines of this
/// table would be 12 million dashes, which the bound on extent never sees. A dashed line is one
/// path with the lengths of its dashes, and the renderer dashes it.
///
/// The Swift test goes on to draw the table, and holds the time that takes and the pixels it
/// inks to bounds. The core draws nothing, so this one reads the pattern a renderer is given: over
/// the extent of solid lines, with a share of each line left bare.
#[test]
fn dashed_table_lines_are_dashed_as_they_are_drawn() {
    let Some(fonts) = common::fuzz::fonts() else { return };
    let wide = "<mstyle mathsize='1000em'><mstyle mathsize='1000em'><mspace width='1em' height='1em'/></mstyle></mstyle>";
    let hostile = format!(
        "<mtable mathsize='0.001px' frame='dashed' rowlines='dashed' columnlines='dashed'><mtr><mtd>{wide}</mtd><mtd><mn>1</mn></mtd></mtr>\
         <mtr><mtd><mn>1</mn></mtd><mtd><mn>1</mn></mtd></mtr></mtable>"
    );
    let layout = lines(&math(&hostile, false), &fonts, &style(20.0, false), f64::INFINITY, None).unwrap();
    let row = &layout.rows[0];
    assert!(row.content.width > 999.0);
    let segments = |command: &DrawCommand| match command.item {
        Item::Path { path, .. } | Item::Dashes { path, .. } => path.elements.len(),
        _ => 0,
    };
    assert!(commands(row).iter().map(segments).sum::<usize>() < 100, "a frame, a row line and a column line");

    // And they are dashes still: over the extent of solid lines, with less ink.
    let table = |kind: &str| {
        let cells = "<mtr><mtd><mi>a</mi></mtd><mtd><mi>b</mi></mtd></mtr>";
        let root = math(&format!("<mtable frame='{kind}' rowlines='{kind}' columnlines='{kind}'>{cells}{cells}</mtable>"), false);
        lines(&root, &fonts, &Style::new(40.0), f64::INFINITY, None).unwrap()
    };
    let (dashed, solid, bare) = (table("dashed"), table("solid"), table("none"));
    // What each stroked line covers, and the lengths of its dashes where it has them.
    let strokes = |layout: &Lines| -> Vec<(Rect, Option<Vec<f64>>)> {
        let stroke = |command: &DrawCommand| {
            let (path, line_width, lengths) = match command.item {
                Item::Path { path, line_width, fill: false, .. } => (path, line_width, None),
                Item::Dashes { path, line_width, lengths, .. } => (path, line_width, Some(lengths.clone())),
                _ => return None,
            };
            Some((grown(path.bounds()?, line_width / 2.0).offset(command.origin.x, command.origin.y), lengths))
        };
        layout.rows.iter().flat_map(|row| commands(row).iter().filter_map(stroke).collect::<Vec<_>>()).collect()
    };
    let extent = |strokes: &[(Rect, Option<Vec<f64>>)]| strokes.iter().map(|stroke| stroke.0).reduce(|extent, bounds| extent.union(&bounds)).unwrap();
    assert!(strokes(&bare).is_empty());
    let (whole, broken) = (strokes(&solid), strokes(&dashed));
    assert!(!whole.is_empty() && whole.iter().all(|stroke| stroke.1.is_none()));
    assert!(!broken.is_empty());
    // Short of the frame's far corners by a gap between dashes at most.
    let (frame, dashes) = (extent(&whole), extent(&broken));
    for (whole, part) in [(frame.x, dashes.x), (frame.max_x(), dashes.max_x()), (frame.y, dashes.y), (frame.max_y(), dashes.max_y())] {
        near(part, whole, 6.0, "the extent of the dashed lines");
    }
    // More than a quarter of a line is dashes, and less than nine tenths.
    for (_, lengths) in &broken {
        let lengths = lengths.as_ref().expect("a dashed line");
        assert!(lengths.len() >= 2 && lengths.iter().all(|length| length.is_finite() && *length > 0.0), "{lengths:?}");
        let share = lengths.iter().step_by(2).sum::<f64>() / lengths.iter().sum::<f64>();
        assert!(share > 0.25 && share < 0.9, "{lengths:?}");
    }
}

/// The `math` element that holds `body`.
fn math(body: &str, display: bool) -> Node {
    let attribute = if display { " display=\"block\"" } else { "" };
    parse(format!("<math xmlns=\"http://www.w3.org/1998/Math/MathML\"{attribute}>{body}</math>").as_bytes()).unwrap()
}

/// The greatest finite number is how a host says a line has no end as often as infinity is. It is
/// no width: a row centered in it or indented by a share of it would be placed past the bound on
/// extent, and the formula refused.
#[test]
fn a_line_wider_than_any_formula_is_no_limit() {
    let Some(fonts) = common::fuzz::fonts() else { return };
    let terms = "<mi>alpha</mi><mo>=</mo><mi>beta</mi><mo linebreak='newline'>+</mo><mi>gamma</mi>";
    let style = style(20.0, true);
    let lay_out = |root: &Node, width: f64, first: Option<f64>| lines(root, &fonts, &style, width, first).unwrap();
    let origins = |layout: &Lines| layout.rows.iter().map(|row| row.origin).collect::<Vec<_>>();
    let widths = |layout: &Lines| layout.rows.iter().map(|row| row.content.width).collect::<Vec<_>>();
    let indents = ["", "indentalign='center'", "indentalign='right'", "indentshift='10%'", "indentalign='center' indentshift='-5%'", "indentshift='99999%' lineleading='200%'"];
    for attributes in indents {
        let root = math(&format!("<mstyle {attributes}>{terms}</mstyle><mo>+</mo><menclose notation='circle'>{terms}</menclose>"), true);
        let endless = lay_out(&root, f64::INFINITY, None);
        assert_eq!(endless.rows.len(), 2, "{attributes}");
        for width in [f64::MAX, 1e300, 1e9, EXTENT + 1.0] {
            for first in [None, Some(width), Some(1e12)] {
                let layout = lay_out(&root, width, first);
                assert_eq!(origins(&layout), origins(&endless), "{attributes} {width}");
                assert_eq!(widths(&layout), widths(&endless), "{attributes} {width}");
                assert_eq!([layout.width, layout.ascent, layout.descent], [endless.width, endless.ascent, endless.descent]);
            }
        }
        // The first row's width is its own: unbounded where the line is not.
        let narrow = lay_out(&root, 60.0, Some(f64::MAX));
        assert_eq!(narrow.rows[0].content.width, endless.rows[0].content.width, "{attributes}");
    }
}

/// A font size that is no number is a host's mistake, and is laid out as the smallest size: no
/// measure of the formula is then no number.
#[test]
fn a_font_size_that_is_no_number_is_the_smallest() {
    let Some(fonts) = common::fuzz::fonts() else { return };
    let root = math("<mi>x</mi><mo>+</mo><mfrac><mn>1</mn><msqrt><mi>y</mi></msqrt></mfrac><mtext>some words</mtext>", false);
    let measures = |size: f64, width: f64| {
        let layout = lines(&root, &fonts, &style(size, false), width, None).unwrap();
        [layout.width, layout.ascent, layout.descent, layout.axis_height, layout.widest_unbreakable, layout.rows.len() as f64]
    };
    for width in [f64::INFINITY, 4.0] {
        let least = measures(1.0, width);
        assert!(least.iter().all(|measure| measure.is_finite() && *measure > 0.0));
        let signaling = f64::from_bits(0x7FF4_0000_0000_0000);
        for size in [f64::NAN, -f64::NAN, signaling, 0.0, -5.0, f64::NEG_INFINITY, f64::from_bits(1)] {
            assert_eq!(measures(size, width), least, "{size}");
        }
        for size in [f64::INFINITY, 1e300, f64::MAX] {
            assert_eq!(measures(size, width), measures(1000.0, width), "{size}");
        }
    }
}

/// The widest unbreakable width is the width a host scales a formula to when a row overflows.
/// Things that wrap side by side, with no operator to break at between them, are one stretch, and
/// wrap together: a line that is room for three radicals wrapped holds them, and at the width a
/// layout says it needs it needs no more.
#[test]
fn a_formula_fits_the_width_it_says_it_needs() {
    let Some(fonts) = common::fuzz::fonts() else { return };
    let sum = (1..=10).map(|term| format!("<mi>term{term}</mi>")).collect::<Vec<_>>().join("<mo>+</mo>");
    let fraction = format!("<mfrac><mrow>{sum}</mrow><mn>2</mn></mfrac>");
    let bodies = [
        format!("<msqrt>{sum}</msqrt><msqrt>{sum}</msqrt><msqrt>{sum}</msqrt>"),
        format!("{fraction}{fraction}"),
        format!("<mfenced>{fraction}</mfenced><mfenced>{fraction}</mfenced>"),
    ];
    let style = style(20.0, true);
    for body in &bodies {
        let root = math(&format!("<mi>y</mi><mo>=</mo>{body}"), true);
        let lay_out = |width: f64| lines(&root, &fonts, &style, width, None).unwrap();
        let reach = |row: &Line| row.origin.x + row.content.width;
        let natural = lay_out(f64::INFINITY).width;
        let mut overflowed = 0;
        for divisor in [1.5, 2.0, 3.0, 5.0, 8.0, 13.0, 30.0, 100.0] {
            let limit = natural / divisor;
            let narrow = lay_out(limit);
            let needed = narrow.widest_unbreakable;
            for row in &narrow.rows {
                assert!(reach(row) <= limit.max(needed) + 0.01, "{divisor} {body}");
            }
            if needed > limit {
                overflowed += 1;
            }
            // At the width it says it needs, it needs no more.
            let exact = lay_out(needed);
            for row in &exact.rows {
                assert!(reach(row) <= needed + 0.01, "{divisor} {body}");
            }
            assert!(exact.widest_unbreakable <= needed + 0.01, "{divisor} {body}");
        }
        assert!(overflowed > 1, "lines too narrow however it wraps");
        // A line with room for it wrapped holds it, and wrapped not much further than that: over
        // half the line, where each term on a line of its own would be a fifth of it.
        for share in [0.75, 0.5, 0.34] {
            let fitted = lay_out(natural * share);
            assert!(fitted.widest_unbreakable <= natural * share + 0.01, "{share} {body}");
            assert!(fitted.rows.iter().map(|row| row.content.width).fold(f64::MIN, f64::max) > natural * share * 0.55, "{share} {body}");
        }
    }
}
