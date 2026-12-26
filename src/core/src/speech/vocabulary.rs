//! What a language supplies to read formulas aloud: its names for symbols and places, and the
//! order its phrases put them in.

use std::borrow::Cow;

use crate::grapheme::graphemes;

use super::flat::{self, Phrase, WordId};
use super::numbers::digit;
use crate::semantics::{CarryLocation, LongDivision, StackAlignment};

/// A word or a phrase, built in or a host's.
pub type Word = Cow<'static, str>;

pub(super) const fn word(text: &'static str) -> Word {
    Cow::Borrowed(text)
}

pub(super) const fn after(name: &'static str) -> Accent {
    Accent::After(word(name))
}

pub(super) const fn before(name: &'static str) -> Accent {
    Accent::Before(word(name))
}

/// `words!(Type { field: "text", … })` and `words!["text", …]`, each text as a [`Word`].
macro_rules! words {
    ($type:ident { $($field:ident: $text:literal),+ $(,)? }) => { $type { $($field: $crate::speech::vocabulary::word($text)),+ } };
    ($($text:literal),+ $(,)?) => { [$($crate::speech::vocabulary::word($text)),+] };
}
pub(super) use words;

/// The ordinal that `ordinals`, each index with its own, has for `index`.
pub(super) fn listed<'a>(ordinals: &[(&str, &'a str)], index: &str) -> Option<&'a str> {
    ordinals.iter().find(|(known, _)| *known == index).map(|&(_, ordinal)| ordinal)
}

/// The four corners of an `mmultiscripts` base, whichever is read first.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ScriptPosition {
    /// After the base, below.
    RightSubscript,
    /// After the base, above.
    RightSuperscript,
    /// Before the base, below.
    LeftSubscript,
    /// Before the base, above.
    LeftSuperscript,
}

/// One language's way of reading a formula aloud. The reader walks the tree and hands each
/// construct's spoken parts to these functions, so every language puts its own words in its own
/// order: "x squared" is "x au carré", "x vector" is "vecteur x". A function with a default uses only
/// the vocabulary's own words, so no language borrows another's in the middle of a reading.
///
/// Parts have been read already. An empty one is content that the bounds left out, and should leave
/// no label dangling. What a function returns must stay in proportion to its parts.
pub trait Vocabulary: Send + Sync {
    /// BCP 47 tag of the language.
    fn language(&self) -> &str;
    /// The language's names for operators, relations and fences.
    fn symbols(&self) -> &Symbols;
    /// The language's names for accents, each with the side of its base it is said on.
    fn accents(&self) -> &Accents;
    /// The language's names for digits, punctuation and places, for elementary math.
    fn spatial(&self) -> &SpatialWords;
    /// The ordinal for a root of `index` ("4", "n"), `None` to read it by [`Vocabulary::root`].
    fn ordinal(&self, index: &str) -> Option<&str>;
    /// Each index that [`Vocabulary::ordinal`] has an ordinal for, with the ordinal, in the order to list
    /// them in. A vocabulary cannot be asked which indexes it knows, so one that is to be handed on in
    /// flat form lists them here. The default lists none.
    fn ordinals(&self) -> Vec<(&str, &str)> {
        Vec::new()
    }

    /// The parts that say something, a space apart.
    fn phrase(&self, parts: &[&str]) -> String {
        let mut result = String::new();
        for part in parts.iter().filter(|part| !part.is_empty()) {
            if !result.is_empty() {
                result.push(' ');
            }
            result.push_str(part);
        }
        result
    }
    /// `base` with an accent: "x hat".
    fn accent(&self, accent: &Accent, base: &str) -> String {
        accent.reading(base)
    }
    /// Introduces what stands in column `number` of a stack: "column 2:". Columns count up to the
    /// right from the alignment column, which is zero.
    fn column(&self, number: i64) -> String {
        let sign = if number < 0 { self.symbols().minus.as_ref() } else { "" };
        self.phrase(&[&self.spatial().column, sign, &number.unsigned_abs().to_string()]) + ":"
    }
    /// What the lines of a stack line up by: "alignment right".
    fn alignment(&self, alignment: StackAlignment) -> String {
        self.phrase(&[&self.spatial().alignment, self.spatial().stack_alignment(alignment)])
    }
    /// A root whose index has an `ordinal`: "the fourth root of x end root".
    fn ordinal_root(&self, radicand: &str, ordinal: &str) -> String;

    /// `simple` when both parts are single tokens, which speech need not bracket.
    fn fraction(&self, numerator: &str, denominator: &str, simple: bool) -> String;
    /// `base` to the power of two: "x squared".
    fn squared(&self, base: &str) -> String;
    /// `base` to the power of three: "x cubed".
    fn cubed(&self, base: &str) -> String;
    /// `count` primes, at least one and at most four for each character read for them.
    fn primed(&self, base: &str, count: usize) -> String {
        let mut parts = vec![base];
        parts.resize(count + 1, self.symbols().prime.as_ref());
        self.phrase(&parts)
    }
    /// `simple` when the exponent is a single token, so the listener hears where it ends.
    fn power(&self, base: &str, exponent: &str, simple: bool) -> String;
    /// `base` with a subscript: "x sub 1".
    fn subscripted(&self, base: &str, script: &str) -> String;
    /// `closed` marks the end of a radicand that is more than a single token.
    fn square_root(&self, radicand: &str, closed: bool) -> String;
    /// A root with the index 3: "the cube root of x end root".
    fn cube_root(&self, radicand: &str) -> String;
    /// A root whose `index` is read as it is: "the root with index k of x end root".
    fn root(&self, radicand: &str, index: &str) -> String;
    /// `base` with `script` under it: "x under y".
    fn under(&self, base: &str, script: &str) -> String;
    /// `base` with `script` over it: "x over y".
    fn over(&self, base: &str, script: &str) -> String;
    /// A large operator with its limits: "the sum from i equals 1 to n".
    fn limits(&self, base: &str, lower: &str, upper: &str) -> String;
    /// One script at a corner. One that is not `simple` says where it ends.
    fn script(&self, script: &str, position: ScriptPosition, simple: bool) -> String;
    /// Opens a table of `rows` rows: "table with 2 rows".
    fn table(&self, rows: usize) -> String;
    /// Introduces row `number`, from 1, of a table or a stack.
    fn row(&self, number: usize) -> String;

    /// Opens an `mstack` of `rows` digit rows. Its lines and carries are announced but not counted.
    fn stack(&self, rows: usize) -> String;
    /// Closes an `mstack`: "end stack".
    fn end_stack(&self) -> &str;
    /// An `msline`.
    fn line(&self) -> &str;
    /// A group of carries or borrows above the next row, listed left to right.
    fn carries(&self, carries: &str) -> String {
        self.phrase(&[&self.spatial().carries_or_borrows, carries])
    }
    /// A column without a carry, or a row without digits.
    fn blank(&self) -> &str;
    /// A carry whose `crossout` strikes the annotated column's digit.
    fn crossed_out(&self, carry: &str) -> String;
    /// Opens an `mlongdiv` with `rows` digit rows of working under its dividend.
    fn long_division(&self, rows: usize) -> String;
    /// The divisor of a long division: "divisor: 3".
    fn divisor(&self, divisor: &str) -> String;
    /// The dividend of a long division: "dividend: 1306".
    fn dividend(&self, dividend: &str) -> String;
    /// The result of a long division: "result: 435".
    fn result(&self, result: &str) -> String;
    /// Closes an `mlongdiv`: "end long division".
    fn end_long_division(&self) -> &str;

    /// The vocabulary's word for `word`: a name of its [`Vocabulary::symbols`],
    /// [`Vocabulary::accents`] or [`Vocabulary::spatial`], or what one of its own functions returns.
    fn word(&self, word: WordId) -> &str {
        flat::word(self, word)
    }
    /// Whether `accent` is an accent that is said before its base, as "vecteur" is. False for one that
    /// is said after it, and for a word that is no accent.
    fn is_before(&self, accent: WordId) -> bool {
        flat::is_before(self, accent)
    }
    /// What the vocabulary says for `phrase`, asked for in flat form: `parts`, `number` and `flag` are
    /// what [`Phrase`] says they are for it. Nothing for parts or a number that the phrase does not take.
    fn compose(&self, phrase: Phrase, parts: &[&str], number: i64, flag: bool) -> String {
        flat::composed(self, phrase, parts, number, flag)
    }
}

/// A struct with a field for each name, and the texts that have it.
macro_rules! names {
    ($(#[$meta:meta])* $type:ident, $value:ty, $($field:ident: $($text:literal)|+,)+) => {
        $(#[$meta])*
        #[derive(Clone, Debug)]
        pub struct $type {
            $(
                #[doc = concat!("What is said for", $(" `", $text, "`"),+, ".")]
                pub $field: $value
            ),+
        }

        impl $type {
            /// The names of the fields, in order.
            pub const NAMES: &'static [&'static str] = &[$(stringify!($field)),+];

            /// Each field's value by its name, asked for in the order of [`Self::NAMES`].
            pub fn from_names(mut value: impl FnMut(&'static str) -> $value) -> Self {
                $type { $($field: value(stringify!($field))),+ }
            }

            /// What `text` is called, `None` for a text without a name here.
            pub fn get(&self, text: &str) -> Option<&$value> {
                Some(match text {
                    $($($text)|+ => &self.$field,)+
                    _ => return None,
                })
            }

            /// The fields' values, in the order of [`Self::NAMES`].
            pub fn all(&self) -> impl Iterator<Item = &$value> {
                [$(&self.$field),+].into_iter()
            }
        }
    };
}

// `≠`, `∉` and `·` also as their canonical equivalents.
names! {
    /// The names of operators, relations and fences in one language. Characters that read alike
    /// share one, so a language cannot name the minus sign and forget the hyphen.
    Symbols, Word,
    plus: "+", minus: "\u{2212}" | "-", plus_or_minus: "±", minus_or_plus: "∓",
    times: "×" | "·" | "\u{387}" | "⋅" | "∗" | "*", divided_by: "÷", slash: "/", equals: "=",
    not_equal: "≠" | "=\u{338}", less: "<", greater: ">", less_or_equal: "≤", greater_or_equal: "≥",
    approximately: "≈", equivalent: "≡", similar: "∼", proportional: "∝", right_arrow: "→", left_arrow: "←",
    implies: "⇒", if_and_only_if: "⇔", element: "∈", not_element: "∉" | "∈\u{338}", subset: "⊂",
    subset_or_equal: "⊆", union: "∪", intersection: "∩", sum: "∑", product: "∏", integral: "∫",
    contour_integral: "∮", partial: "∂", nabla: "∇", square_root: "√", prime: "′", double_prime: "″",
    factorial: "!", percent: "%", degrees: "°", infinity: "∞", open_paren: "(", close_paren: ")",
    open_bracket: "[", close_bracket: "]", open_brace: "{", close_brace: "}", vertical_bar: "|",
    double_vertical_bar: "‖", open_angle: "⟨", close_angle: "⟩", ellipsis: "…" | "⋯", for_all: "∀",
    exists: "∃", not: "¬", and: "∧", or: "∨",
}

names! {
    /// The recognized over- and under-accents in one language, by the script of an `mover`.
    Accents, Accent,
    hat: "^" | "ˆ" | "\u{302}", tilde: "~" | "˜" | "\u{303}", bar: "¯" | "‾" | "\u{305}",
    underbar: "_" | "\u{332}", dot: "˙" | "\u{307}", double_dot: "¨" | "\u{308}",
    vector: "→" | "\u{20D7}", check: "ˇ", breve: "˘", overbrace: "⏞", underbrace: "⏟",
}

impl Symbols {
    pub(super) fn is_complete(&self) -> bool {
        self.all().all(|name| !name.is_empty())
    }
}

impl Accents {
    pub(super) fn is_complete(&self) -> bool {
        self.all().all(|accent| !accent.reading("").is_empty())
    }
}

/// An accent's name and the side of its base it is said on: "x hat", but "vecteur x".
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum Accent {
    /// A name said after the base: "x hat".
    After(Word),
    /// A name said before the base: "vecteur x".
    Before(Word),
}

impl Accent {
    /// The accent's name, on whichever side of its base it is said.
    pub(super) fn name(&self) -> &str {
        let (Accent::After(name) | Accent::Before(name)) = self;
        name
    }

    /// `base` with the accent's name on its side of it, or the name alone for an empty base.
    pub fn reading(&self, base: &str) -> String {
        match self {
            Accent::After(name) | Accent::Before(name) if base.is_empty() => name.to_string(),
            Accent::After(name) => format!("{base} {name}"),
            Accent::Before(name) => format!("{name} {base}"),
        }
    }
}

/// The names of digits, punctuation and places, for elementary math.
#[derive(Clone, Debug)]
pub struct SpatialWords {
    /// Zero to nine.
    pub digits: [Word; 10],
    /// A `.` in a number.
    pub point: Word,
    /// A `,` in a number.
    pub comma: Word,
    /// A space in a number.
    pub space: Word,
    /// A `:` in a number.
    pub colon: Word,
    /// A `;` in a number.
    pub semicolon: Word,
    /// Introduces a column's number.
    pub column: Word,
    /// Introduces what the lines of a stack line up by.
    pub alignment: Word,
    /// Follows an `msline` as wide as its stack.
    pub full_width: Word,
    /// Introduces a row of carries.
    pub carries_or_borrows: Word,
    /// Left, center, right and decimal point.
    pub alignments: [Word; 4],
    /// The compass points clockwise from west, a carry's place around its character: left, above left, above, above
    /// right, right, below right, below and below left.
    pub locations: [Word; 8],
    /// Upward diagonal, downward diagonal, vertical and horizontal.
    pub strikes: [Word; 4],
    /// The `longdivstyle`s: `lefttop`, `stackedrightright`, `mediumstackedrightright`, `shortstackedrightright`,
    /// `righttop`, `left/\right`, `left)(right`, `:right=right`, `stackedleftleft` and `stackedleftlinetop`.
    pub frames: [Word; 10],
}

impl SpatialWords {
    /// No word for anything.
    pub(super) fn empty() -> Self {
        fn none<const COUNT: usize>() -> [Word; COUNT] {
            std::array::from_fn(|_| Word::default())
        }
        SpatialWords {
            digits: none(),
            point: Word::default(),
            comma: Word::default(),
            space: Word::default(),
            colon: Word::default(),
            semicolon: Word::default(),
            column: Word::default(),
            alignment: Word::default(),
            full_width: Word::default(),
            carries_or_borrows: Word::default(),
            alignments: none(),
            locations: none(),
            strikes: none(),
            frames: none(),
        }
    }

    pub(super) fn is_complete(&self) -> bool {
        let single = [&self.point, &self.comma, &self.space, &self.colon, &self.semicolon, &self.column, &self.alignment, &self.full_width, &self.carries_or_borrows];
        single.into_iter().chain(&self.digits).chain(&self.alignments).chain(&self.locations).chain(&self.strikes).chain(&self.frames).all(|name| !name.is_empty())
    }

    pub(super) fn stack_alignment(&self, alignment: StackAlignment) -> &str {
        let [left, center, right, decimal_point] = &self.alignments;
        match alignment {
            StackAlignment::Left => left,
            StackAlignment::Center => center,
            StackAlignment::Right => right,
            StackAlignment::DecimalPoint => decimal_point,
        }
    }

    /// The name of a carry's place around its character.
    pub fn location(&self, location: CarryLocation) -> &str {
        let [w, nw, n, ne, e, se, s, sw] = &self.locations;
        match location {
            CarryLocation::W => w,
            CarryLocation::NW => nw,
            CarryLocation::N => n,
            CarryLocation::NE => ne,
            CarryLocation::E => e,
            CarryLocation::SE => se,
            CarryLocation::S => s,
            CarryLocation::SW => sw,
        }
    }

    /// The name of a long division's notation.
    pub fn frame(&self, frame: LongDivision) -> &str {
        let [left_top, stacked_right, medium_stacked_right, short_stacked_right, right_top, slash, paren, colon, stacked_left, stacked_left_line_top] = &self.frames;
        match frame {
            LongDivision::LeftTop => left_top,
            LongDivision::StackedRightRight => stacked_right,
            LongDivision::MediumStackedRightRight => medium_stacked_right,
            LongDivision::ShortStackedRightRight => short_stacked_right,
            LongDivision::RightTop => right_top,
            LongDivision::LeftSlashRight => slash,
            LongDivision::LeftParenRight => paren,
            LongDivision::ColonRightEqualsRight => colon,
            LongDivision::StackedLeftLeft => stacked_left,
            LongDivision::StackedLeftLineTop => stacked_left_line_top,
        }
    }

    /// The name of one grapheme cluster of a number: a digit of any script, or punctuation.
    /// Anything else is read as written.
    pub fn character<'a>(&'a self, character: &'a str) -> &'a str {
        match character {
            "." => &self.point,
            "," => &self.comma,
            " " => &self.space,
            ":" => &self.colon,
            ";" => &self.semicolon,
            _ => digit(character).map_or(character, |digit| &self.digits[digit]),
        }
    }

    /// `text` spelled character by character.
    pub(super) fn spelled<'a>(&'a self, text: &'a str) -> Vec<&'a str> {
        graphemes(text).map(|character| self.character(character)).collect()
    }
}
