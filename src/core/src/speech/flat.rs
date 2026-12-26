//! A vocabulary in flat form, as a host that is not written in Rust has one: each word by a number,
//! and one function that composes every phrase from the phrase's number, its parts, a number and a
//! flag. [`Vocabulary::word`], [`Vocabulary::is_before`], [`Vocabulary::ordinals`] and
//! [`Vocabulary::compose`] give any vocabulary in this form, and a [`FlatVocabulary`] is a vocabulary
//! that is given in it.

use crate::limits::TEXT_LENGTH;
use crate::semantics::StackAlignment;

use super::vocabulary::{Accent, Accents, ScriptPosition, SpatialWords, Symbols, Vocabulary, Word};

/// Defines [`WordId`] from the name of each word and where a vocabulary has it: a field of its
/// [`Symbols`], of its [`Accents`] or of its [`SpatialWords`], or a function of its own. From them come
/// both ways between a vocabulary's words and the flat form: `word` and `is_before`, behind the
/// functions of [`Vocabulary`] with those names, and `Words`, which a [`FlatVocabulary`] keeps its
/// words in. A word is numbered by its place here, so a word that a vocabulary gains is added here.
macro_rules! word_ids {
    (
        symbols { $($symbol:ident: $symbol_field:ident),+ $(,)? }
        accents { $($accent:ident: $accent_field:ident),+ $(,)? }
        spatial { $($place:ident: $spatial_field:ident $([$index:literal])?),+ $(,)? }
        own { $($own:ident: $function:ident),+ $(,)? }
    ) => {
        /// Each word that a vocabulary has, numbered from zero in this order: the symbols, the accents,
        /// the digits, punctuation and places of elementary math, then the words that end a stack or
        /// stand for a line or for nothing in one. [`Vocabulary::word`] is a vocabulary's word for one.
        #[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
        pub enum WordId {
            $(#[doc = concat!("The word of [`Symbols::", stringify!($symbol_field), "`].")] $symbol,)+
            $(#[doc = concat!("The name of the accent of [`Accents::", stringify!($accent_field), "`], on whichever side of its base it is said.")] $accent,)+
            $(#[doc = concat!("The word of [`SpatialWords::", stringify!($spatial_field), "`]" $(, "`[", stringify!($index), "]`")?, ".")] $place,)+
            $(#[doc = concat!("The word that [`Vocabulary::", stringify!($function), "`] returns.")] $own,)+
        }

        impl WordId {
            /// Every word, each at the place of its number.
            pub const ALL: &[WordId] = &[$(WordId::$symbol,)+ $(WordId::$accent,)+ $(WordId::$place,)+ $(WordId::$own,)+];
        }

        /// What `vocabulary` has for `word`.
        pub(super) fn word<V: Vocabulary + ?Sized>(vocabulary: &V, word: WordId) -> &str {
            match word {
                $(WordId::$symbol => &vocabulary.symbols().$symbol_field,)+
                $(WordId::$accent => vocabulary.accents().$accent_field.name(),)+
                $(WordId::$place => &vocabulary.spatial().$spatial_field $([$index])?,)+
                $(WordId::$own => vocabulary.$function(),)+
            }
        }

        /// Whether `word` is an accent that `vocabulary` says before its base.
        pub(super) fn is_before<V: Vocabulary + ?Sized>(vocabulary: &V, word: WordId) -> bool {
            let accent = match word {
                $(WordId::$accent => &vocabulary.accents().$accent_field,)+
                _ => return false,
            };
            matches!(accent, Accent::Before(_))
        }

        /// The words that a vocabulary has in functions of its own.
        struct Own {
            $($function: Word),+
        }

        /// Every word of a vocabulary, where a [`Vocabulary`] has it.
        struct Words {
            symbols: Symbols,
            accents: Accents,
            spatial: SpatialWords,
            own: Own,
        }

        impl Words {
            /// `word` is asked for each word once, in the order of their numbers, and `is_before` for each
            /// accent.
            fn new(mut word: impl FnMut(WordId) -> Word, is_before: impl Fn(WordId) -> bool) -> Self {
                // A field that has no word here does not compile.
                let symbols = Symbols { $($symbol_field: word(WordId::$symbol)),+ };
                let mut accent = |accent| if is_before(accent) { Accent::Before(word(accent)) } else { Accent::After(word(accent)) };
                let accents = Accents { $($accent_field: accent(WordId::$accent)),+ };
                let mut spatial = SpatialWords::empty();
                $(spatial.$spatial_field $([$index])? = word(WordId::$place);)+
                let own = Own { $($function: word(WordId::$own)),+ };
                Words { symbols, accents, spatial, own }
            }
        }
    };
}

word_ids! {
    symbols {
        Plus: plus, Minus: minus, PlusOrMinus: plus_or_minus, MinusOrPlus: minus_or_plus, Times: times, DividedBy: divided_by,
        Slash: slash, Equals: equals, NotEqual: not_equal, Less: less, Greater: greater, LessOrEqual: less_or_equal,
        GreaterOrEqual: greater_or_equal, Approximately: approximately, Equivalent: equivalent, Similar: similar,
        Proportional: proportional, RightArrow: right_arrow, LeftArrow: left_arrow, Implies: implies,
        IfAndOnlyIf: if_and_only_if, Element: element, NotElement: not_element, Subset: subset,
        SubsetOrEqual: subset_or_equal, Union: union, Intersection: intersection, Sum: sum, Product: product,
        Integral: integral, ContourIntegral: contour_integral, Partial: partial, Nabla: nabla, SquareRoot: square_root,
        Prime: prime, DoublePrime: double_prime, Factorial: factorial, Percent: percent, Degrees: degrees,
        Infinity: infinity, OpenParen: open_paren, CloseParen: close_paren, OpenBracket: open_bracket,
        CloseBracket: close_bracket, OpenBrace: open_brace, CloseBrace: close_brace, VerticalBar: vertical_bar,
        DoubleVerticalBar: double_vertical_bar, OpenAngle: open_angle, CloseAngle: close_angle, Ellipsis: ellipsis,
        ForAll: for_all, Exists: exists, Not: not, And: and, Or: or,
    }
    accents {
        AccentHat: hat, AccentTilde: tilde, AccentBar: bar, AccentUnderbar: underbar, AccentDot: dot,
        AccentDoubleDot: double_dot, AccentVector: vector, AccentCheck: check, AccentBreve: breve,
        AccentOverbrace: overbrace, AccentUnderbrace: underbrace,
    }
    spatial {
        Digit0: digits[0], Digit1: digits[1], Digit2: digits[2], Digit3: digits[3], Digit4: digits[4], Digit5: digits[5],
        Digit6: digits[6], Digit7: digits[7], Digit8: digits[8], Digit9: digits[9],
        Point: point, Comma: comma, Space: space, Colon: colon, Semicolon: semicolon,
        Column: column, Alignment: alignment, FullWidth: full_width, CarriesOrBorrows: carries_or_borrows,
        AlignmentLeft: alignments[0], AlignmentCenter: alignments[1], AlignmentRight: alignments[2],
        AlignmentDecimalPoint: alignments[3],
        LocationWest: locations[0], LocationNorthWest: locations[1], LocationNorth: locations[2],
        LocationNorthEast: locations[3], LocationEast: locations[4], LocationSouthEast: locations[5],
        LocationSouth: locations[6], LocationSouthWest: locations[7],
        StrikeUpwardDiagonal: strikes[0], StrikeDownwardDiagonal: strikes[1], StrikeVertical: strikes[2],
        StrikeHorizontal: strikes[3],
        FrameLeftTop: frames[0], FrameStackedRightRight: frames[1], FrameMediumStackedRightRight: frames[2],
        FrameShortStackedRightRight: frames[3], FrameRightTop: frames[4], FrameLeftSlashRight: frames[5],
        FrameLeftParenRight: frames[6], FrameColonRightEqualsRight: frames[7], FrameStackedLeftLeft: frames[8],
        FrameStackedLeftLineTop: frames[9],
    }
    own {
        EndStack: end_stack, Line: line, Blank: blank, EndLongDivision: end_long_division,
    }
}

/// What a phrase's `number` is in an argument of its function.
trait Number: Sized {
    fn number(self) -> i64;
    /// `None` for a number that the argument cannot be.
    fn from_number(number: i64) -> Option<Self>;
}

impl Number for i64 {
    fn number(self) -> i64 {
        self
    }
    fn from_number(number: i64) -> Option<Self> {
        Some(number)
    }
}

/// How many of something: none for a number below zero.
impl Number for usize {
    fn number(self) -> i64 {
        self as i64
    }
    fn from_number(number: i64) -> Option<Self> {
        Some(usize::try_from(number).unwrap_or_default())
    }
}

/// In the order of [`SpatialWords::alignments`].
impl Number for StackAlignment {
    fn number(self) -> i64 {
        match self {
            StackAlignment::Left => 0,
            StackAlignment::Center => 1,
            StackAlignment::Right => 2,
            StackAlignment::DecimalPoint => 3,
        }
    }
    fn from_number(number: i64) -> Option<Self> {
        Some(match number {
            0 => StackAlignment::Left,
            1 => StackAlignment::Center,
            2 => StackAlignment::Right,
            3 => StackAlignment::DecimalPoint,
            _ => return None,
        })
    }
}

impl Number for ScriptPosition {
    fn number(self) -> i64 {
        match self {
            ScriptPosition::RightSubscript => 0,
            ScriptPosition::RightSuperscript => 1,
            ScriptPosition::LeftSubscript => 2,
            ScriptPosition::LeftSuperscript => 3,
        }
    }
    fn from_number(number: i64) -> Option<Self> {
        Some(match number {
            0 => ScriptPosition::RightSubscript,
            1 => ScriptPosition::RightSuperscript,
            2 => ScriptPosition::LeftSubscript,
            3 => ScriptPosition::LeftSuperscript,
            _ => return None,
        })
    }
}

/// What a vocabulary says for one phrase of the table in flat form: the phrase's function called with
/// the parts, the number and the flag as its arguments, or nothing for parts or a number that it does
/// not take.
macro_rules! from_flat {
    // A phrase whose function takes something else has a function here that composes it.
    ($vocabulary:ident, $parts:ident, $number:ident, $flag:ident, $function:ident) => {
        $function($vocabulary, $parts, $number, $flag)
    };
    ($vocabulary:ident, $parts:ident, $number:ident, $flag:ident, $function:ident($($part:ident),* $(; number $count:ident: $type:ty $(, if $range:expr)?)? $(; flag $is:ident)?)) => {
        match $parts {
            [$($part),*] => {
                $(let Some($count) = <$type as Number>::from_number($number) $(.filter(|count| ($range).contains(count)))? else { return String::new() };)?
                $(let $is = $flag;)?
                $vocabulary.$function($($part,)* $($count,)? $($is)?)
            }
            _ => String::new(),
        }
    };
}

/// The function of a [`FlatVocabulary`] for one phrase of the table: its arguments as the phrase's
/// parts, number and flag, for the vocabulary's one function to compose.
macro_rules! to_flat {
    (@number) => { 0 };
    (@number $count:ident) => { Number::number($count) };
    (@flag) => { false };
    (@flag $is:ident) => { $is };
    // A phrase whose function takes something else has that function written out in `FlatVocabulary`.
    ($phrase:ident, $function:ident) => {};
    ($phrase:ident, $function:ident($($part:ident),* $(; number $count:ident: $type:ty $(, if $range:expr)?)? $(; flag $is:ident)?)) => {
        fn $function(&self, $($part: &str,)* $($count: $type,)? $($is: bool)?) -> String {
            self.compose(Phrase::$phrase, &[$($part),*], to_flat!(@number $($count)?), to_flat!(@flag $($is)?))
        }
    };
}

/// Defines [`Phrase`] from each phrase and the function of [`Vocabulary`] that composes it. The
/// function's arguments are the phrase's parts in order, then what `number` is, if it is anything, with
/// its type and the numbers it may be, then what `flag` is. From them come both ways between a
/// function of a vocabulary and the flat form: `composed`, behind [`Vocabulary::compose`], and the
/// functions of a [`FlatVocabulary`]. A phrase is numbered by its place here, so a phrase that a
/// vocabulary gains is added here, with its function in [`Vocabulary`].
///
/// A phrase whose function takes anything else names the function alone. Then a function here of
/// that name composes it from flat form, and [`FlatVocabulary`] has the function written out.
macro_rules! phrases {
    ($($(#[$meta:meta])* $phrase:ident = $function:ident $(($($arguments:tt)*))?),+ $(,)?) => {
        /// The phrases that a vocabulary composes, numbered from zero in this order. Each says which parts
        /// it is given, already read, then what `number` and `flag` are for it: they are zero and false for a
        /// phrase that says nothing of them. A part is empty where the formula leaves it out or the bounds
        /// do. [`Vocabulary::compose`] composes one.
        #[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
        pub enum Phrase {
            $($(#[$meta])* $phrase,)+
        }

        impl Phrase {
            /// Every phrase, each at the place of its number.
            pub const ALL: &[Phrase] = &[$(Phrase::$phrase),+];
        }

        /// What `vocabulary` says for `phrase` of `parts`, `number` and `flag`.
        pub(super) fn composed<V: Vocabulary + ?Sized>(vocabulary: &V, phrase: Phrase, parts: &[&str], number: i64, flag: bool) -> String {
            match phrase {
                $(Phrase::$phrase => from_flat!(vocabulary, parts, number, flag, $function $(($($arguments)*))?),)+
            }
        }

        /// The functions of a [`FlatVocabulary`] for the phrases of the table.
        macro_rules! flat_phrases {
            () => { $(to_flat!($phrase, $function $(($($arguments)*))?);)+ };
        }
    };
}

phrases! {
    /// Any number of parts to join, such as a row's. The empty ones are left out.
    Join = phrase,
    /// The accent's name and its base. `flag`: the name goes before the base.
    Accent = accent,
    /// No parts. `number`: the column, which may be negative.
    Column = column(; number number: i64),
    /// The alignment's word. `number`: which alignment it is, from 0 for [`WordId::AlignmentLeft`].
    Alignment = alignment,
    /// The radicand and the index's ordinal.
    OrdinalRoot = ordinal_root(radicand, ordinal),
    /// The numerator and the denominator. `flag`: both are single tokens.
    Fraction = fraction(numerator, denominator; flag simple),
    /// The base.
    Squared = squared(base),
    /// The base.
    Cubed = cubed(base),
    /// The base. `number`: how many primes, from one to four for each character that a formula may
    /// have.
    Primed = primed(base; number count: usize, if 1..=4 * TEXT_LENGTH),
    /// The base and the exponent. `flag`: the exponent is a single token.
    Power = power(base, exponent; flag simple),
    /// The base and the script.
    Subscripted = subscripted(base, script),
    /// The radicand. `flag`: it is more than a single token, so say where it ends.
    SquareRoot = square_root(radicand; flag closed),
    /// The radicand.
    CubeRoot = cube_root(radicand),
    /// The radicand and the index.
    Root = root(radicand, index),
    /// The base and the script.
    Under = under(base, script),
    /// The base and the script.
    Over = over(base, script),
    /// The base, the lower limit and the upper limit.
    Limits = limits(base, lower, upper),
    /// The script. `number`: its corner, from 0 in the order of [`ScriptPosition`]. `flag`: it is a
    /// single token.
    Script = script(script; number position: ScriptPosition; flag simple),
    /// No parts. `number`: how many rows.
    Table = table(; number rows: usize),
    /// No parts. `number`: which row of a table or stack, from 1.
    Row = row(; number number: usize),
    /// No parts. `number`: how many rows of digits.
    Stack = stack(; number rows: usize),
    /// The carries or borrows over a row, joined.
    Carries = carries(carries),
    /// The carry.
    CrossedOut = crossed_out(carry),
    /// No parts. `number`: how many rows of working.
    LongDivision = long_division(; number rows: usize),
    /// The divisor.
    Divisor = divisor(divisor),
    /// The dividend.
    Dividend = dividend(dividend),
    /// The result.
    Result = result(result),
}

/// [`Phrase::Join`], of any number of parts.
fn phrase<V: Vocabulary + ?Sized>(vocabulary: &V, parts: &[&str], _: i64, _: bool) -> String {
    vocabulary.phrase(parts)
}

/// [`Phrase::Accent`], whose accent is the name with its side.
fn accent<V: Vocabulary + ?Sized>(vocabulary: &V, parts: &[&str], _: i64, is_before: bool) -> String {
    let [name, base] = parts else { return String::new() };
    let name = Word::Owned(name.to_string());
    vocabulary.accent(&if is_before { Accent::Before(name) } else { Accent::After(name) }, base)
}

/// [`Phrase::Alignment`], whose word the vocabulary has itself: the number says which.
fn alignment<V: Vocabulary + ?Sized>(vocabulary: &V, parts: &[&str], number: i64, _: bool) -> String {
    match (parts, StackAlignment::from_number(number)) {
        ([_], Some(alignment)) => vocabulary.alignment(alignment),
        _ => String::new(),
    }
}

/// A vocabulary that is given in flat form: each word by its [`WordId`], and one function that
/// composes every [`Phrase`]. What the reader asks of it, it asks of that function, with the parts, the
/// number and the flag that [`Phrase`] says the phrase has.
pub struct FlatVocabulary {
    language: String,
    words: Words,
    ordinals: Vec<(String, String)>,
    compose: Box<dyn Fn(Phrase, &[&str], i64, bool) -> String + Send + Sync>,
}

impl FlatVocabulary {
    /// A vocabulary for `language`, a BCP 47 tag.
    ///
    /// `word` gives each word and is asked once for each, in the order of their numbers. A vocabulary
    /// with an empty word is one that [`Catalog::new`](super::Catalog::new) leaves out. `is_before` says
    /// of each accent whether it is said before its base. `ordinals` has the index of a root with its
    /// ordinal, as "4" with "fourth", for each index that has one.
    ///
    /// `compose` is the vocabulary's [`Vocabulary::compose`]. Any thread may call it, and several at
    /// once, and what it returns must stay in proportion to its parts.
    pub fn new(
        language: impl Into<String>,
        word: impl FnMut(WordId) -> Word,
        is_before: impl Fn(WordId) -> bool,
        ordinals: Vec<(String, String)>,
        compose: impl Fn(Phrase, &[&str], i64, bool) -> String + Send + Sync + 'static,
    ) -> Self {
        FlatVocabulary { language: language.into(), words: Words::new(word, is_before), ordinals, compose: Box::new(compose) }
    }
}

impl Vocabulary for FlatVocabulary {
    fn language(&self) -> &str {
        &self.language
    }
    fn symbols(&self) -> &Symbols {
        &self.words.symbols
    }
    fn accents(&self) -> &Accents {
        &self.words.accents
    }
    fn spatial(&self) -> &SpatialWords {
        &self.words.spatial
    }
    fn ordinal(&self, index: &str) -> Option<&str> {
        self.ordinals.iter().find(|(known, _)| known == index).map(|(_, name)| name.as_str())
    }
    fn ordinals(&self) -> Vec<(&str, &str)> {
        self.ordinals.iter().map(|(index, name)| (index.as_str(), name.as_str())).collect()
    }
    fn end_stack(&self) -> &str {
        &self.words.own.end_stack
    }
    fn line(&self) -> &str {
        &self.words.own.line
    }
    fn blank(&self) -> &str {
        &self.words.own.blank
    }
    fn end_long_division(&self) -> &str {
        &self.words.own.end_long_division
    }
    fn compose(&self, phrase: Phrase, parts: &[&str], number: i64, flag: bool) -> String {
        (self.compose)(phrase, parts, number, flag)
    }
    fn phrase(&self, parts: &[&str]) -> String {
        self.compose(Phrase::Join, parts, 0, false)
    }
    fn accent(&self, accent: &Accent, base: &str) -> String {
        self.compose(Phrase::Accent, &[accent.name(), base], 0, matches!(accent, Accent::Before(_)))
    }
    fn alignment(&self, alignment: StackAlignment) -> String {
        self.compose(Phrase::Alignment, &[self.words.spatial.stack_alignment(alignment)], alignment.number(), false)
    }
    // Every other phrase, as the table has it.
    flat_phrases!();
}
