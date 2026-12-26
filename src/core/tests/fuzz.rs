//! Layout and speech against trees nobody wrote: a seeded generator builds hostile trees, and layout,
//! the list of what a layout draws, and speech must return for every one of them with bounded
//! results. Then the largest things markup can ask for, each of which lays out within the bounds
//! or is refused.
//!
//! The generator, its seeds and each test are those of `tests/apple/FuzzTests.swift`, which runs
//! them through the Swift binding: a seed is the same tree in both. They are laid out here in
//! STIX Two Math with the fonts of `common::fuzz::fonts` behind it, where the binding has every
//! font of the system. A test here asserts what the Swift test it is named after asserts, of the
//! core's own results. The core draws no pixels: where the Swift test draws a layout, this one
//! lists its drawing commands.
//!
//! For hunting, `FUZZ_SEEDS=start:count` runs that range of seeds in place of the 400 the suite
//! keeps, and `FUZZ_TRACE=1` names each seed on standard error before it runs, so that the last
//! line before a crash is the seed that crashed.

mod common;

use std::collections::BTreeMap;
use std::io::Write;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, LazyLock};

use common::drawn::{Drawn, Setting};
use common::fuzz::{Random, assert_cpu_scaling, checksum_of_all, images, on_thread};
use math_motif::Error;
use math_motif::display::flatten;
use math_motif::font::{Face, Fallback, FontStack};
use math_motif::layout::{Images, Style, lines};
use math_motif::limits::{DEPTH, EXTENT, NODES, TEXT_LENGTH};
use math_motif::mathml::{Node, parse};
use math_motif::speech::{Catalog, read};

// MARK: Generator

const ELEMENTARY: &[&str] = &["mstack", "mlongdiv", "msgroup", "msrow", "mscarries", "mscarry", "msline", "none"];
const TOKENS: &[&str] = &["mn", "mn", "mn", "mi", "mo", "mo", "mtext", "ms"];
const OTHERS: &[&str] = &[
    "mglyph", "mglyph", "mrow", "mstyle", "mstyle", "mfrac", "msqrt", "mroot", "msub", "msup", "msubsup", "munder",
    "mover", "munderover", "mmultiscripts", "mprescripts", "mtable", "mtr", "mtd", "mlabeledtr", "mpadded",
    "mphantom", "menclose", "mfenced", "semantics", "annotation", "annotation-xml", "maction", "merror", "mspace",
    "math", "malignmark", "maligngroup",
];
const GARBAGE: &[&str] = &["", "MSTACK", "foo", "m:mn", " mn", "\u{FFFC}", "mstack "];

const INTEGERS: &[&str] = &[
    "0", "1", "-1", "2", "-2", "3", "5", "-7", "19", "100", "-100", "20000", "-20000", "19999", "20001", "2147483647",
    "-2147483648", "2147483648", "-2147483649", "4294967296", "9223372036854775807", "-9223372036854775808",
    "9223372036854775808", "99999999999999999999", "-99999999999999999999", "+3", "1.5", "1e3", " 4 ", "", "x",
    "0x10", "\u{0663}", "nan", "inf", "-0", "+", "-", "\u{FF10}\u{FF10}\u{FF13}", "+9223372036854775807", "-9223372036854775807",
];
const LENGTHS: &[&str] = &[
    "0", "1", "-1", "1em", "-1em", "0.5ex", "10px", "3pt", "1e308", "1e308em", "nan", "inf", "infinity", "-inf",
    "99999999999999999999em", "-99999999999999999999em", "1e9em", "999999999em", "1000000%", "-1000000%", "50%",
    "200%", ".", "..", "1..2em", "1.em", ".5em", "em", "", " ", "thin", "medium", "thick", "loose", "tight", "+5em",
    "-5em", "+", "-", "0.0000001pt", "5 em", "100width", "-100height", "2depth", "1e-320em", "veryverythickmathspace",
    "negativeveryverythickmathspace", "1in", "1000cm", "0.000000000000000000000000000001em", "small", "normal", "big",
    "999999999999999999999999999999999999999999999999999999999999999",
    "179769313486231570000000000000000000000000000000000000000000em",
];
const COLORS: &[&str] = &["red", "#fff", "#12345678", "transparent", "#gggggg", "", "#", "#1234567890", "#f00f", "BLUE"];
const BOOLEANS: &[&str] = &["true", "false", "TRUE", "", "1", " true "];

const INTEGER_NAMES: &[&str] = &["position", "position", "shift", "shift", "length", "length", "selection", "scriptlevel", "rowspan", "columnspan"];
const LENGTH_NAMES: &[&str] = &[
    "charspacing", "leftoverhang", "rightoverhang", "mslinethickness", "width", "height", "depth", "valign",
    "mathsize", "fontsize", "lspace", "rspace", "scriptminsize", "linethickness", "voffset", "rowspacing",
    "columnspacing", "minsize", "maxsize",
];
const COLOR_NAMES: &[&str] = &["mathbackground", "mathcolor", "color"];
const BOOLEAN_NAMES: &[&str] = &[
    "displaystyle", "stretchy", "symmetric", "largeop", "movablelimits", "accent", "accentunder", "fence", "separator",
    "equalrows", "equalcolumns",
];

static LONG_ALT: LazyLock<String> = LazyLock::new(|| "w".repeat(200));
static NINES: LazyLock<String> = LazyLock::new(|| "9".repeat(40));
static ONES: LazyLock<String> = LazyLock::new(|| "1.".repeat(30));

/// The attributes whose values are words, each with words it may have and some it may not.
static KEYWORDS: LazyLock<BTreeMap<&str, Vec<&str>>> = LazyLock::new(|| {
    BTreeMap::from([
        (
            "longdivstyle",
            vec![
                "lefttop", "stackedrightright", "mediumstackedrightright", "shortstackedrightright", "righttop",
                "left/\\right", "left)(right", ":right=right", "stackedleftleft", "stackedleftlinetop", "mediumrightright",
                "", "LEFTTOP", " righttop ", "left/right", "x",
            ],
        ),
        ("location", vec!["w", "nw", "n", "ne", "e", "se", "s", "sw", "", "x", "N", " s "]),
        (
            "crossout",
            vec![
                "none", "updiagonalstrike", "downdiagonalstrike", "verticalstrike", "horizontalstrike",
                "updiagonalstrike downdiagonalstrike verticalstrike horizontalstrike", "none updiagonalstrike", "", "x", "  ",
                "UPDIAGONALSTRIKE\tverticalstrike",
            ],
        ),
        ("stackalign", vec!["left", "center", "right", "decimalpoint", "", "x", "LEFT"]),
        ("charalign", vec!["left", "center", "right", "", "x"]),
        (
            "align",
            vec![
                "top", "bottom", "center", "baseline", "axis", "top 1", "bottom -1", "center 2", "baseline 0", "axis 3",
                "top 9223372036854775807", "bottom -9223372036854775808", "center 99999999999999999999", "top -2", "x 1", "",
                " ", "top x", "1", "-1 top", "top 1 2", "axis -1", "baseline 2", "bottom 20000",
            ],
        ),
        ("decimalpoint", vec![".", ",", "", " ", "\u{066B}", "1", "ab", "\u{FFFC}", "7"]),
        ("scriptsizemultiplier", vec!["0.6", "10", "0.11", "0.1", "0", "-1", "1e308", "nan", "inf", "10.0000001", "1", "", "x"]),
        ("mathvariant", vec!["bold", "italic", "double-struck", "fraktur", "normal", "bold-italic", "monospace", "x", ""]),
        ("src", vec!["one", "small", "wide", "tall", "nil", "", "other", "big"]),
        ("alt", vec!["", "alt", "x\u{FFFC}y", " ", "a  b\n", "\u{FFFC}", LONG_ALT.as_str(), "1"]),
        (
            "notation",
            vec![
                "longdiv", "box", "roundedbox", "circle", "left right top bottom", "updiagonalstrike downdiagonalstrike",
                "verticalstrike horizontalstrike", "actuarial", "radical", "madruwb", "phasorangle", "", "x",
            ],
        ),
        ("open", vec!["(", "", "[", "\u{FFFC}", "((("]),
        ("close", vec![")", "", "]", "|"]),
        ("separators", vec![",", "", ";,", " ", "\u{FFFC}"]),
        ("lquote", vec!["\u{FFFC}", "", "\u{AB}"]),
        ("rquote", vec!["\u{FFFC}", "", "\u{BB}"]),
        ("form", vec!["prefix", "infix", "postfix", ""]),
        ("display", vec!["block", "inline", ""]),
        ("columnalign", vec!["left", "center right", "", "x"]),
        ("rowalign", vec!["top", "bottom axis", "baseline", ""]),
        ("frame", vec!["solid", "dashed", "none"]),
        ("rowlines", vec!["solid", "dashed none"]),
        ("columnlines", vec!["solid", "none dashed"]),
        ("side", vec!["left", "right", "leftoverlap"]),
        ("bevelled", vec!["true", "false"]),
        ("numalign", vec!["left", "right"]),
        ("denomalign", vec!["left", "right"]),
        ("fontweight", vec!["bold", "normal"]),
        ("fontstyle", vec!["italic", "normal"]),
    ])
});

static TEXTS: LazyLock<Vec<&str>> = LazyLock::new(|| {
    vec![
        "", "0", "1", "7", "12", "345", "1,234", "3.14", "2,327", " 1 156 ", "\u{0663}\u{066B}\u{0661}\u{0664}", "0.5", ".", ",",
        "..", "1.2.3", "-", "+", "\u{D7}", "\u{F7}", "=", "\u{2212}", "(", ")", "\u{2211}", "\u{222B}", "x", "sin", "\u{FFFC}",
        "\u{FFFC}\u{FFFC}\u{FFFC}", "a\u{FFFC}b", "1\u{FFFC}2.\u{FFFC}", " \u{FFFC} ", "\u{2061}", "\u{2062}", "e\u{301}",
        "\u{1F468}\u{200D}\u{1F469}\u{200D}\u{1F467}", "\u{1F1EB}\u{1F1F7}", "\u{0}", "\t\n\r ", "  7  ", "\u{5D0}\u{5D1}",
        "\u{661}\u{662}\u{663}", "\u{200B}", "\u{202E}abc", "\u{FE0F}", "\u{0301}", "\u{1D7D8}", "A\u{0308}\u{0301}\u{0327}",
        "\u{FFFD}", "'", "\u{E000}", "\u{10FFFF}", "1 000 000", "9\u{FFFC}", "\u{FFFC}.", "|", "\u{2192}", "\u{23DE}", "^",
        NINES.as_str(), ONES.as_str(),
    ]
});

/// Every attribute the generator names: those of numbers, lengths, colors and truth, then those of
/// words in the order of their names.
static ALL_NAMES: LazyLock<Vec<&str>> =
    LazyLock::new(|| [INTEGER_NAMES, LENGTH_NAMES, COLOR_NAMES, BOOLEAN_NAMES].concat().into_iter().chain(KEYWORDS.keys().copied()).collect());

/// Any value at all, for an attribute that expects another kind.
static ANY_VALUE: LazyLock<Vec<&str>> = LazyLock::new(|| [INTEGERS, LENGTHS, &TEXTS[..]].concat());

/// How many children an element is usually given, where the engine checks.
fn arity(name: &str) -> Option<usize> {
    match name {
        "mfrac" | "mroot" | "msub" | "msup" | "munder" | "mover" => Some(2),
        "msubsup" | "munderover" => Some(3),
        _ => None,
    }
}

/// A seeded generator of hostile trees: every element the engine knows and some it does not,
/// nested in any order, with absurd attribute values, odd text and U+FFFC anywhere. Trees are built
/// directly, as a host would from its own DOM, so they include shapes the XML parser cannot
/// produce (tokens with any children, text on any element).
struct Fuzzer {
    random: Random,
    /// Nodes this tree may still add.
    budget: usize,
}

impl Fuzzer {
    fn new(seed: u64) -> Fuzzer {
        Fuzzer { random: Random::of_trees(seed), budget: 0 }
    }

    fn attributes(&mut self, name: &str) -> BTreeMap<String, String> {
        // What an element reads, most of the time; anything at all, sometimes.
        let likely: &[&str] = match name {
            "mstack" | "mlongdiv" => &["align", "stackalign", "charalign", "charspacing", "longdivstyle", "decimalpoint"],
            "msgroup" => &["position", "shift"],
            "msrow" => &["position"],
            "mscarries" => &["position", "location", "crossout", "scriptsizemultiplier"],
            "mscarry" => &["location", "crossout"],
            "msline" => &["position", "length", "leftoverhang", "rightoverhang", "mslinethickness"],
            "mglyph" => &["src", "src", "alt", "width", "height", "valign", "mathbackground"],
            "mstyle" => &["decimalpoint", "scriptsizemultiplier", "scriptlevel", "mathsize", "scriptminsize"],
            "maction" => &["selection"],
            "mtable" => &["align", "rowspacing", "columnspacing", "columnalign", "rowalign", "frame", "rowlines", "columnlines", "equalrows", "equalcolumns", "width", "side"],
            "mtr" | "mlabeledtr" | "mtd" => &["rowspan", "columnspan", "rowalign", "columnalign"],
            "mo" => &["form", "stretchy", "symmetric", "largeop", "movablelimits", "accent", "fence", "separator", "lspace", "rspace", "minsize", "maxsize"],
            "mfrac" => &["linethickness", "bevelled", "numalign", "denomalign"],
            "mpadded" => &["width", "height", "depth", "lspace", "voffset"],
            "mspace" => &["width", "height", "depth"],
            "menclose" => &["notation"],
            "mfenced" => &["open", "close", "separators"],
            "munder" | "mover" | "munderover" => &["accent", "accentunder", "align"],
            "ms" => &["lquote", "rquote"],
            _ => &[],
        };
        let mut result = BTreeMap::new();
        for _ in 0..self.random.below(4) {
            let attribute = if !likely.is_empty() && self.random.chance(75) { self.random.pick(likely) } else { self.random.pick(&ALL_NAMES) };
            let value = if self.random.chance(4) {
                self.random.pick(&ANY_VALUE).to_string()
            } else if let Some(values) = KEYWORDS.get(attribute) {
                self.random.pick(values).to_string()
            } else if INTEGER_NAMES.contains(&attribute) {
                if self.random.chance(60) { (self.random.below(9) as i64 - 4).to_string() } else { self.random.pick(INTEGERS).to_string() }
            } else if LENGTH_NAMES.contains(&attribute) {
                self.random.pick(LENGTHS).to_string()
            } else if COLOR_NAMES.contains(&attribute) {
                self.random.pick(COLORS).to_string()
            } else {
                self.random.pick(BOOLEANS).to_string()
            };
            result.insert(attribute.to_string(), value);
        }
        result
    }

    fn name(&mut self, in_stack: bool) -> &'static str {
        let roll = self.random.below(200);
        if roll == 0 {
            return self.random.pick(GARBAGE);
        }
        if roll < if in_stack { 110 } else { 60 } {
            return self.random.pick(ELEMENTARY);
        }
        if roll < 165 {
            return self.random.pick(TOKENS);
        }
        self.random.pick(OTHERS)
    }

    fn node(&mut self, name: &str, depth: usize, max_depth: usize) -> Node {
        self.budget -= 1;
        let mut node = Node::new(name);
        node.attributes = self.attributes(name);
        let is_token = TOKENS.contains(&name);
        if is_token || self.random.chance(3) {
            node.text = self.random.pick(&TEXTS).to_string();
        }
        if depth >= max_depth || self.budget == 0 {
            return node;
        }
        let mut count = if is_token || ["mglyph", "none", "msline", "mspace"].contains(&name) {
            // These have no element children, apart from a token's `mglyph`s. A host's tree may.
            if self.random.chance(if is_token { 25 } else { 6 }) { 1 + self.random.below(3) } else { 0 }
        } else if let Some(fixed) = arity(name).filter(|_| self.random.chance(92)) {
            fixed
        } else if self.random.chance(2) {
            40 + self.random.below(160)
        } else {
            let count = [0, 1, 1, 2, 2, 2, 3, 3, 4, 5, 7][self.random.below(11)];
            if name == "mlongdiv" && self.random.chance(92) { count.max(2 + self.random.below(3)) } else { count }
        };
        let in_stack = ELEMENTARY.contains(&name);
        while count > 0 && self.budget > 0 {
            count -= 1;
            let child = if is_token && self.random.chance(80) { "mglyph" } else { self.name(in_stack) };
            let child = self.node(child, depth + 1, max_depth);
            node.children.push(child);
        }
        node
    }

    /// One tree. Most are small and shallow, so that layout gets past its first error; a few are
    /// wide, and a few nest past the engine's depth bound.
    fn tree(&mut self) -> Node {
        self.budget = [12, 30, 60, 60, 120, 250][self.random.below(6)];
        let max_depth = if self.random.chance(3) { 70 } else { 3 + self.random.below(7) };
        let root = if self.random.chance(70) { self.random.pick(&["mstack", "mlongdiv", "mstack", "mlongdiv", "msgroup", "msrow", "mscarries"]) } else { "math" };
        let mut tree = self.node(root, 0, max_depth);
        if max_depth == 70 {
            // A chain to the bottom: random trees seldom reach the bound on their own.
            for _ in 0..40 + self.random.below(40) {
                let wrapper = self.random.pick(&["mstack", "msrow", "msgroup", "mscarries", "mscarry", "mlongdiv", "mstyle", "mrow", "mn", "msqrt"]);
                let children = if wrapper == "mlongdiv" { vec![Node::new("mn").with_text("3"), Node::new("none"), tree] } else { vec![tree] };
                tree = Node::new(wrapper).with_children(children);
                tree.attributes = self.attributes(wrapper);
            }
        }
        if self.random.chance(50) { Node::new("math").with_children(vec![tree]) } else { tree }
    }
}

// MARK: What must hold of any tree

/// How much a host handed over: speech and layout may not do work out of proportion to it.
fn size(root: &Node) -> usize {
    let (mut total, mut pending) = (0, vec![root]);
    while let Some(node) = pending.pop() {
        total += 1 + node.text.len() + node.attributes.iter().map(|(name, value)| name.len() + value.len()).sum::<usize>();
        pending.extend(&node.children);
    }
    total
}

/// The tree as markup, which says less than the tree: the parser drops what XML cannot say.
fn xml(node: &Node) -> String {
    fn escaped(text: &str) -> String {
        text.replace('&', "&amp;").replace('<', "&lt;").replace('"', "&quot;")
    }
    let mut result = format!("<{}", node.name);
    for (name, value) in &node.attributes {
        result += &format!(" {name}=\"{}\"", escaped(value));
    }
    result.push('>');
    // An `mglyph` goes where its marker is, as the parser reads it back.
    let mut glyphs = node.children.iter().filter(|child| child.name == "mglyph");
    for scalar in node.text.chars() {
        let glyph = if scalar == '\u{FFFC}' { glyphs.next() } else { None };
        match glyph {
            Some(glyph) => result += &xml(glyph),
            None => result += &escaped(scalar.encode_utf8(&mut [0; 4])),
        }
    }
    for child in node.children.iter().filter(|child| child.name != "mglyph") {
        result += &xml(child);
    }
    for glyph in glyphs {
        result += &xml(glyph);
    }
    result + &format!("</{}>", node.name)
}

/// `text` in UTF-16: with a byte order mark and the low byte first, or with neither.
fn utf16(text: &str, marked_little_endian: bool) -> Vec<u8> {
    let units = text.encode_utf16();
    if marked_little_endian { [0xFF, 0xFE].into_iter().chain(units.flat_map(u16::to_le_bytes)).collect() } else { units.flat_map(u16::to_be_bytes).collect() }
}

/// The fonts and images the trees are laid out with.
struct Fixture {
    fonts: FontStack,
    images: Images,
}

impl Fixture {
    /// `None` without the math font.
    fn new() -> Option<Fixture> {
        let sizes = [("one", 1.0, 1.0), ("small", 16.0, 8.0), ("wide", 2000.0, 1.0), ("tall", 1.0, 2000.0), ("other", 3.0, 5.0), ("big", 600.0, 400.0)];
        Some(Fixture { fonts: common::fuzz::fonts()?, images: images(&sizes) })
    }

    /// A style with the images.
    fn style(&self, size: f64) -> Style<'_> {
        Style { images: Some(&self.images), ..Style::new(size) }
    }

    /// Lays out one tree, lists what it draws and reads it, and adds to `problems` what does not
    /// hold of the results. Returns whether layout succeeded.
    fn exercise(&self, tree: &Node, style: &Style, label: &str, problems: &mut Vec<String>) -> bool {
        let mut succeeded = false;
        match lines(tree, &self.fonts, style, f64::INFINITY, None) {
            Ok(layout) => {
                succeeded = true;
                for extent in [layout.width, layout.ascent, layout.descent] {
                    if !(extent.is_finite() && (0.0..=EXTENT).contains(&extent)) {
                        problems.push(format!("{label}: extent {extent}"));
                    }
                }
                for row in &layout.rows {
                    let mut commands = Vec::new();
                    flatten(&row.content.items, row.origin, &mut commands);
                    std::hint::black_box(&commands);
                }
            }
            Err(Error::Unsupported(_) | Error::InvalidMarkup(_) | Error::LimitExceeded) => {}
        }
        // A reading says each node at most once, in a few words.
        let bound = 200 * (size(tree) + 1);
        for locale in ["en", "fr-CA", "de", "es-MX", "it", "ja"] {
            if read(tree, locale, Catalog::standard()).text.len() > bound {
                problems.push(format!("{label}: {locale} reading"));
            }
        }
        succeeded
    }

    /// [`Fixture::exercise`] for one tree, which fails for what does not hold.
    #[track_caller]
    fn check(&self, tree: &Node, style: &Style, label: &str) -> bool {
        let mut problems = Vec::new();
        let succeeded = self.exercise(tree, style, label, &mut problems);
        assert!(problems.is_empty(), "{}", problems.join("\n"));
        succeeded
    }

    #[track_caller]
    fn assert_limit(&self, tree: &Node, style: &Style, label: &str) {
        assert_eq!(lines(tree, &self.fonts, style, f64::INFINITY, None).err(), Some(Error::LimitExceeded), "{label}");
    }

    /// Exercises the tree of each seed, and for one seed in four the tree its markup parses as,
    /// whole and damaged. Returns how many of the trees laid out, the slowest seed with its seconds,
    /// and what did not hold.
    fn run(&self, seeds: std::ops::Range<u64>, trace: bool) -> (usize, (u64, f64), Vec<String>) {
        let (mut laid_out, mut slowest, mut problems) = (0, (0, 0.0), Vec::new());
        for seed in seeds {
            if trace {
                // Past the test harness, which keeps what a test prints until the test ends.
                let _ = writeln!(std::io::stderr(), "seed {seed}");
            }
            let mut fuzzer = Fuzzer::new(seed);
            let tree = fuzzer.tree();
            let font_size = if fuzzer.random.chance(80) { 20.0 } else { fuzzer.random.pick(&[1.0, 0.5, 7.0, 100.0, 1000.0, 0.0, -3.0]) };
            let display = fuzzer.random.chance(30);
            let images = fuzzer.random.chance(70).then_some(&self.images);
            let style = Style { display, images, ..Style::new(font_size) };
            let start = std::time::Instant::now();
            if self.exercise(&tree, &style, &format!("seed {seed}"), &mut problems) {
                laid_out += 1;
            }
            // The same markup through the parser, which drops what XML cannot say: whole, then
            // damaged (cut short, with bytes changed, or in UTF-16), which it mostly refuses.
            if seed % 4 == 0 {
                let markup = xml(&tree);
                let mut damaged = markup.clone().into_bytes();
                match fuzzer.random.below(3) {
                    0 => damaged.truncate(fuzzer.random.below(damaged.len())),
                    1 => {
                        for _ in 0..=fuzzer.random.below(3) {
                            let at = fuzzer.random.below(damaged.len());
                            damaged[at] = fuzzer.random.next() as u8;
                        }
                    }
                    _ => damaged = utf16(&markup, fuzzer.random.chance(50)),
                }
                for (data, label) in [(markup.as_bytes(), "parsed"), (&damaged[..], "damaged")] {
                    if let Ok(parsed) = parse(data) {
                        self.exercise(&parsed, &style, &format!("seed {seed} {label}"), &mut problems);
                    }
                }
            }
            let seconds = start.elapsed().as_secs_f64();
            if seconds > slowest.1 {
                slowest = (seed, seconds);
            }
        }
        (laid_out, slowest, problems)
    }
}

/// The trees of the suite's seeds are those the Swift generator makes of them: the checksum is of
/// the trees that `tests/apple/FuzzTests.swift` lays out.
#[test]
fn the_generator_makes_the_trees_of_the_swift_tests() {
    assert_eq!(checksum_of_all((0..400).map(|seed| Fuzzer::new(seed).tree())), 0xffd5_63b5_101d_eea4, "the trees of seeds 0 to 399");
}

/// The regression guard: a fixed range of seeds, and bounded layout and speech.
#[test]
fn random_trees_neither_trap_nor_hang() {
    let Some(fixture) = Fixture::new() else { return };
    let asked: Vec<u64> = std::env::var("FUZZ_SEEDS").unwrap_or_default().split(':').filter_map(|part| part.parse().ok()).collect();
    let seeds = if let [start, count] = asked[..] { start..start + count } else { 0..400 };
    let (laid_out, slowest, problems) = fixture.run(seeds.clone(), std::env::var_os("FUZZ_TRACE").is_some());
    println!("FUZZ {seeds:?}: laid out {laid_out}; slowest seed {} {}s", slowest.0, slowest.1);
    assert!(problems.is_empty(), "{}", problems.join("\n"));
    // Enough of the trees must get through layout for this to test more than its errors.
    let count = (seeds.end - seeds.start) as usize;
    if count >= 100 {
        assert!(laid_out > count / 4, "{laid_out} of {count} trees laid out");
    }
}

// MARK: Directed cases

fn n(name: &str, attributes: &[(&str, &str)], children: Vec<Node>) -> Node {
    let mut node = Node::new(name).with_children(children);
    node.attributes = attributes.iter().map(|&(name, value)| (name.to_string(), value.to_string())).collect();
    node
}

fn one() -> Node {
    Node::new("mn").with_text("1")
}

/// The largest things a stack can be asked for, each of which must lay out within the bounds
/// or be refused, and be read in bounded words.
#[test]
fn stacks_and_glyphs_at_the_limits() {
    let Some(fixture) = Fixture::new() else { return };
    let (style, plain, tiny) = (fixture.style(20.0), Style::new(20.0), Style::new(1.0));
    let many = vec![one(); 19_000];
    fixture.check(&n("mstack", &[], many.clone()), &style, "rows");
    fixture.check(&n("mstack", &[], vec![n("msrow", &[], many.clone())]), &tiny, "columns");
    fixture.check(&n("mstack", &[], vec![Node::new("mn").with_text("7".repeat(19_000))]), &tiny, "digits");
    fixture.check(&n("mstack", &[], vec![n("mscarries", &[("crossout", "updiagonalstrike"), ("location", "se")], many.clone()), one()]), &tiny, "carries");
    let huge = ["2147483647", "-2147483648", "2147483648", "9223372036854775807", "-9223372036854775808", "20000"];
    for value in huge {
        for name in ["msgroup", "msrow", "mscarries", "msline"] {
            // Alone, a row far away is where every row is; beside another it is too far.
            let attributes: &[(&str, &str)] = if name == "msline" { &[("position", value), ("length", "2")] } else { &[("position", value)] };
            let far = n(name, attributes, vec![one(), one()]);
            assert!(fixture.check(&n("mstack", &[], vec![far.clone()]), &style, &format!("{name} position {value}")), "{name} position {value}");
            fixture.assert_limit(&n("mstack", &[], vec![far.clone(), one()]), &plain, &format!("{name} position {value} beside a row"));
            fixture.assert_limit(&n("mlongdiv", &[], vec![one(), one(), one(), far]), &plain, &format!("{name} position {value} in a division"));
        }
        fixture.assert_limit(&n("mstack", &[], vec![n("msgroup", &[("shift", value)], vec![one(), one(), one()])]), &plain, &format!("shift {value}"));
        if value == huge[0] {
            fixture.assert_limit(&n("mstack", &[], vec![n("msgroup", &[("shift", value)], many.clone())]), &plain, "shift over many rows");
        }
        // Shifts and positions that add up through every level of nesting.
        let mut nested = n("msgroup", &[("shift", value), ("position", value)], vec![one(), one()]);
        for _ in 0..60 {
            nested = n("msgroup", &[("shift", value), ("position", value)], vec![one(), nested]);
        }
        fixture.assert_limit(&n("mstack", &[], vec![nested]), &plain, &format!("nested shift {value}"));
        // A length is unsigned: a negative one is none, and the rule runs the width of the stack.
        let ruled = n("mstack", &[], vec![n("msline", &[("length", value)], vec![]), one()]);
        if value.starts_with('-') {
            assert!(fixture.check(&ruled, &tiny, &format!("length {value}")), "length {value}");
        } else {
            fixture.assert_limit(&n("mstack", &[], vec![ruled.clone(), ruled]), &tiny, &format!("length {value}"));
        }
    }
    fixture.check(&n("mstack", &[], vec![n("msline", &[("length", "19000")], vec![]), one()]), &tiny, "length 19000");
    // Images: any size asked of any image, and as many as a token may hold.
    let sizes = [
        ("1e9em", "", ""),
        ("999999999em", "", ""),
        ("999999999em", "999999999em", "-999999999em"),
        ("0", "", ""),
        ("-5", "7", ""),
        ("", "0.0000001px", "999999999em"),
        ("1000000%", "", ""),
    ];
    for (width, height, valign) in sizes {
        for source in ["one", "wide", "tall", "nil"] {
            let glyph = n("mglyph", &[("src", source), ("alt", "a"), ("width", width), ("height", height), ("valign", valign)], vec![]);
            let token = n("mi", &[], vec![glyph.clone()]).with_text("x\u{FFFC}y");
            fixture.check(&n("math", &[], vec![token, glyph]), &style, &format!("{source} {width}"));
        }
    }
    let glyph = n("mglyph", &[("src", "one"), ("alt", "a")], vec![]);
    for count in [19_999, 20_001] {
        let glyphs = vec![glyph.clone(); count];
        fixture.check(&n("mtext", &[], glyphs.clone()), &style, &format!("{count} glyphs"));
        fixture.check(&n("mtext", &[], glyphs.clone()).with_text("\u{FFFC}".repeat(count)), &tiny, &format!("{count} markers"));
        fixture.check(&n("math", &[], glyphs), &style, &format!("{count} glyphs alone"));
    }
}

/// A host's font fallback, which has no font to give, and notes the least stack that was left
/// when the core asked it: `usize::MAX` until it is asked where the stack's end is known.
#[derive(Default)]
struct Room {
    asked: AtomicUsize,
    least: AtomicUsize,
}

impl Fallback for Room {
    fn face_for(&self, _character: char) -> Option<Arc<Face>> {
        self.asked.fetch_add(1, Ordering::Relaxed);
        if let Some(left) = stacker::remaining_stack() {
            self.least.fetch_min(left, Ordering::Relaxed);
        }
        None
    }
}

/// Structural elements have different frame sizes. Each must leave room for a host's callbacks
/// on a worker's thread, at the bottom of the deepest tree of its shape that lays out.
///
/// The Swift test measures at its image provider. The core takes images as a table and calls no
/// host for them, so the token at the bottom has a character that the math font lacks, and the
/// measure is taken where the core asks the host's fallback for a font.
#[test]
fn nested_stacks_leave_room_for_host_callbacks() {
    let Some(fixture) = Fixture::new() else { return };
    type Wrap = fn(Node) -> Node;
    let others: [Wrap; 6] = [
        |inner| n("munderover", &[], vec![inner, one(), one()]),
        |inner| n("menclose", &[("notation", "longdiv")], vec![inner]),
        |inner| n("mtable", &[], vec![n("mtr", &[], vec![n("mtd", &[], vec![inner])])]),
        |inner| n("mpadded", &[], vec![inner]),
        |inner| n("mfrac", &[], vec![inner, one()]),
        |inner| n("msqrt", &[], vec![inner]),
    ];
    let elementary: [(&str, Wrap); 9] = [
        ("mstack", |inner| n("mstack", &[], vec![inner])),
        ("divisor", |inner| n("mlongdiv", &[], vec![inner, Node::new("none"), one()])),
        ("result", |inner| n("mlongdiv", &[("longdivstyle", "stackedrightright")], vec![Node::new("none"), inner, one()])),
        ("dividend", |inner| n("mlongdiv", &[], vec![Node::new("none"), Node::new("none"), inner])),
        ("msrow", |inner| n("msrow", &[], vec![inner])),
        ("mstyle", |inner| n("mstack", &[], vec![n("mstyle", &[], vec![inner])])),
        ("msgroup", |inner| n("mstack", &[], vec![n("msgroup", &[], vec![inner])])),
        ("mscarries", |inner| n("mscarries", &[], vec![inner])),
        ("mscarry", |inner| n("mscarry", &[], vec![inner, one()])),
    ];
    let others = others.into_iter().enumerate().map(|(index, wrap)| (format!("structural {index}"), wrap));
    let cases: Vec<(String, Wrap)> = others.chain(elementary.into_iter().map(|(name, wrap)| (name.to_string(), wrap))).collect();
    // A character that STIX Two Math has no glyph for, so that the fallback is asked for it.
    let leaf = n("mtext", &[], vec![n("mglyph", &[("src", "s"), ("alt", "\u{6570}")], vec![])]);
    assert!(fixture.fonts.primary().glyph('\u{6570}').is_none());
    let primary = fixture.fonts.primary().clone();
    let measured = on_thread(512 << 10, || {
        let mut measured = Vec::new();
        for (name, wrap) in &cases {
            // From the depth ceiling down to the deepest tree of this shape that lays out.
            let mut found = None;
            for levels in (1..=DEPTH).rev() {
                let tree = (0..levels).fold(leaf.clone(), |inner, _| wrap(inner));
                let room = Arc::new(Room { least: AtomicUsize::new(usize::MAX), ..Room::default() });
                let fonts = FontStack::new(primary.clone()).with_fallback(room.clone());
                if lines(&tree, &fonts, &Style::new(20.0), f64::INFINITY, None).is_ok() && room.asked.load(Ordering::Relaxed) > 0 {
                    found = Some(room.least.load(Ordering::Relaxed));
                    break;
                }
            }
            measured.push((name.clone(), found));
        }
        measured
    });
    assert_eq!(measured.len(), cases.len());
    for (name, least) in measured {
        let least = least.unwrap_or_else(|| panic!("{name}: no depth lays out and asks for a font"));
        assert!(least >= 64 << 10, "{name} nested to the affordable depth leaves {least} bytes of stack");
    }
}

/// One stack may span as many columns as a formula may have nodes. A formula of such stacks
/// may not: columns no cell stands in count as nodes, or 20,000 nodes would buy 200 million columns.
#[test]
fn empty_columns_count_across_stacks() {
    let Some(fixture) = Fixture::new() else { return };
    let tiny = Style::new(1.0);
    let math = |children: Vec<Node>| n("math", &[("mathsize", "0.01px")], children);
    let lays_out = |tree: &Node| lines(tree, &fixture.fonts, &tiny, f64::INFINITY, None).map(|_| ());
    let far = n("mstack", &[], vec![n("mscarries", &[("position", "9000")], vec![one()]), one()]);
    assert_eq!(lays_out(&math(vec![far.clone(), far.clone()])), Ok(()));
    fixture.assert_limit(&math(vec![far; 200]), &tiny, "200 stacks 9,000 columns wide");
    let ruled = n("mstack", &[], vec![n("msline", &[("length", "9000")], vec![])]);
    fixture.assert_limit(&math(vec![ruled; 200]), &tiny, "200 rules 9,000 columns long");
    let line = || n("msline", &[("length", "9000")], vec![]);
    let divided = n("mlongdiv", &[], vec![line(), line(), one()]);
    fixture.assert_limit(&math(vec![divided; 200]), &tiny, "200 divisions");
    // Columns that hold something are paid for already.
    let digits = n("mstack", &[], vec![Node::new("mn").with_text("7".repeat(9_000)), Node::new("msline"), line(), n("msrow", &[("position", "500")], vec![one()])]);
    assert_eq!(lays_out(&math(vec![digits.clone(), digits])), Ok(()));
}

/// An `mglyph` without an image is its `alt`, and a host's tree may give thousands of them
/// one long `alt`: the formula is refused for its text.
///
/// The Swift test also counts how many of the glyphs its image provider is asked for. The core
/// asks no host for an image, so there is nothing to count here.
#[test]
fn alt_text_is_bounded_as_it_grows() {
    let Some(fixture) = Fixture::new() else { return };
    let alt = "a".repeat(1_000);
    let glyphs = (0..5_000).map(|index| n("mglyph", &[("src", &index.to_string()), ("alt", &alt)], vec![])).collect();
    fixture.assert_limit(&n("mtext", &[], glyphs), &Style { images: Some(&Images::new()), ..Style::new(20.0) }, "alt");
}

/// What a document type declares is refused in any encoding, not only where the bytes spell
/// "<!DOCTYPE": in UTF-16 an entity would expand in attribute values, and an attribute's default
/// would be given to every element of its name, which makes gigabytes of megabytes.
#[test]
fn declarations_are_refused_in_any_encoding() {
    let math = "<math xmlns=\"http://www.w3.org/1998/Math/MathML\">";
    let document = |declaration: &str, body: &str| format!("<?xml version=\"1.0\"?><!DOCTYPE math [{declaration}]>{math}{body}</math>");
    let documents = [
        document("<!ENTITY a \"expanded\">", "<mi alt=\"&a;\">x</mi>"),
        document(&format!("<!ATTLIST mi alt CDATA \"{}\">", "d".repeat(10_000)), &"<mi/>".repeat(1_000)),
        document("<!ENTITY % p \"<!ATTLIST mi alt CDATA 'd'>\"> %p;", "<mi/>"),
        document("<!ELEMENT mi ANY>", "<mi/>"),
    ];
    let little_endian = |text: &str| text.encode_utf16().flat_map(u16::to_le_bytes).collect::<Vec<u8>>();
    for (index, document) in documents.iter().enumerate() {
        let encodings = [("UTF-8", document.clone().into_bytes()), ("UTF-16", utf16(document, true)), ("UTF-16LE", little_endian(document)), ("UTF-16BE", utf16(document, false))];
        for (encoding, bytes) in encodings {
            assert_eq!(parse(&bytes), Err(Error::InvalidMarkup("DOCTYPE".into())), "{index} {encoding}");
        }
    }
    // UTF-16 without a document type parses as UTF-8 does.
    let plain = format!("<?xml version=\"1.0\"?>{math}<mi>x</mi><mo>&lt;</mo><mn>1</mn></math>");
    assert_eq!(parse(&utf16(&plain, true)).unwrap(), parse(plain.as_bytes()).unwrap());
}

/// A reading says a digit is crossed out where the drawing strikes it, and nowhere else: not
/// under a bare `none`, which is no carry (MathML 3, 3.6.5.2), nor for a `crossout` layout ignores.
#[test]
fn crossouts_are_read_where_they_are_drawn() {
    let Some(setting) = Setting::stix() else { return };
    let strikes = |body: &str| setting.part(body).items.iter().filter(|item| matches!(item, Drawn::Path { dashed: false, .. })).count();
    let said = |body: &str| read(&setting.math("", body).unwrap(), "en", Catalog::standard()).text.matches("with the column's digit crossed out").count();
    let rows = [
        ("<mscarries crossout='updiagonalstrike'><mn>4</mn><none/></mscarries>", 1),
        ("<mscarries crossout='updiagonalstrike'><none/><none/></mscarries>", 0),
        ("<mscarries crossout='updiagonalstrike'><mscarry><none/></mscarry><mscarry crossout='none'><mn>1</mn></mscarry></mscarries>", 1),
        ("<mscarries crossout='scribble'><mn>4</mn><mn>1</mn></mscarries>", 0),
        ("<mscarries crossout='NONE'><mn>4</mn><mscarry crossout='x none'><mn>1</mn></mscarry></mscarries>", 0),
        ("<mscarries crossout=' VerticalStrike '><mn>4</mn><mscarry crossout='horizontalstrike'><none/></mscarry></mscarries>", 2),
    ];
    for (carries, expected) in rows {
        let body = format!("<mstack>{carries}<mn>52</mn></mstack>");
        assert_eq!(strikes(&body), expected, "drawn: {carries}");
        assert_eq!(said(&body), expected, "read: {carries}");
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

/// Speech is bounded as layout is: in text, and in nodes whichever element they are children of.
#[test]
fn speech_is_bounded_in_text_and_in_width() {
    let reading = |node: &Node| read(node, "fr", Catalog::standard()).text;
    let units = |node: &Node| reading(node).encode_utf16().count();
    let words = |node: &Node| reading(node).split(' ').filter(|word| !word.is_empty()).count();
    let token = |name: &str, text: &str| Node::new(name).with_text(text);
    // A host's tree may hold one long string many times over: 5 MB of it in each of these.
    let long = "a".repeat(1_000);
    let bound = TEXT_LENGTH + 2 * long.len();
    assert!(units(&n("math", &[], vec![token("mtext", &long); 5_000])) <= bound);
    assert!(units(&n("math", &[], vec![n("mglyph", &[("alt", &long)], vec![]); 5_000])) <= bound);
    let glyphs = vec![n("mglyph", &[("alt", &long)], vec![]); 5_000];
    assert!(units(&n("mi", &[], glyphs)) <= bound);
    // And none of it is gathered past the bound. A node here owns its text, where the glyphs of the
    // Swift test share one string, so these are a tenth as many: 95 MB in the larger tree.
    let longer = n("mglyph", &[("alt", &"a".repeat(50_000))], vec![]);
    let small = n("mi", &[], vec![longer.clone(); 190]);
    let large = n("mi", &[], vec![longer; 1_900]);
    // The text budget is exhausted in the first few glyphs for both inputs. Checking
    // growth catches joining all of it before truncating it, regardless of CPU speed.
    assert_cpu_scaling(cpu_time, 5.0, "glyph text past the budget", || assert!(units(&small) <= bound), || assert!(units(&large) <= bound));
    let fences = vec![n("mfenced", &[("open", &long), ("close", &long)], vec![]); 5_000];
    assert!(units(&n("math", &[], fences)) <= bound);
    let powers = vec![n("msup", &[], vec![one(), token("mn", &long)]); 5_000];
    assert!(units(&n("math", &[], powers)) <= 20 * bound);
    // Within the bound nothing is lost.
    assert_eq!(units(&token("mtext", &"a".repeat(TEXT_LENGTH))), TEXT_LENGTH);
    // Past the node bound an element says nothing of its children: no row, script or separator.
    let many = vec![one(); 100_000];
    for name in ["mtable", "mmultiscripts", "mfenced", "mrow", "msqrt"] {
        assert!(words(&n(name, &[], many.clone())) <= 4 * NODES, "{name}");
    }
    assert!(words(&n("mtable", &[], vec![Node::new("mtr"); 100_000])) <= 4 * NODES);
    assert!(words(&n("mtable", &[], vec![n("mtr", &[], many)])) <= 4 * NODES);
}
