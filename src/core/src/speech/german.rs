// Selected wording adapted from MathCAT (MIT) and Speech Rule Engine (Apache-2.0), modified for
// this engine's phrases. See doc/licenses/THIRD_PARTY_NOTICES.md and
// doc/speech-wording-audit.md for sources, decisions and what remains uncertain.

use super::vocabulary::{Accents, ScriptPosition, SpatialWords, Symbols, Vocabulary, after, before, listed, word, words};

/// German.
pub struct German;

static SYMBOLS: Symbols = words!(Symbols {
    plus: "plus", minus: "minus", plus_or_minus: "plus minus", minus_or_plus: "minus plus", times: "mal",
    divided_by: "geteilt durch", slash: "durch", equals: "gleich", not_equal: "ungleich", less: "kleiner als",
    greater: "größer als", less_or_equal: "kleiner oder gleich", greater_or_equal: "größer oder gleich",
    approximately: "ungefähr gleich", equivalent: "äquivalent zu", similar: "ähnlich zu",
    proportional: "proportional zu", right_arrow: "gegen", left_arrow: "Pfeil nach links", implies: "impliziert",
    if_and_only_if: "genau dann wenn", element: "Element von", not_element: "kein Element von",
    subset: "Teilmenge von", subset_or_equal: "Teilmenge von oder gleich", union: "vereinigt mit",
    intersection: "geschnitten mit", sum: "die Summe", product: "das Produkt", integral: "das Integral",
    contour_integral: "das Randintegral", partial: "partielle Ableitung", nabla: "Nabla",
    square_root: "Quadratwurzel", prime: "Strich", double_prime: "zwei Strich", factorial: "Fakultät",
    percent: "Prozent", degrees: "Grad", infinity: "unendlich", open_paren: "Klammer auf",
    close_paren: "Klammer zu", open_bracket: "eckige Klammer auf", close_bracket: "eckige Klammer zu",
    open_brace: "geschweifte Klammer auf", close_brace: "geschweifte Klammer zu",
    vertical_bar: "senkrechter Strich", double_vertical_bar: "doppelter senkrechter Strich",
    open_angle: "spitze Klammer auf", close_angle: "spitze Klammer zu", ellipsis: "Punkt Punkt Punkt",
    for_all: "für alle", exists: "es existiert", not: "nicht", and: "und", or: "oder",
});

static ACCENTS: Accents = Accents {
    hat: after("Zirkumflex"),
    tilde: after("Tilde"),
    bar: after("Überstrich"),
    underbar: after("Unterstrich"),
    dot: after("Punkt"),
    double_dot: after("diaeresis"),
    vector: before("Vektor"),
    check: after("Caron"),
    breve: after("Breve"),
    overbrace: after("Obere geschweifte Klammer"),
    underbrace: after("Untere geschweifte Klammer"),
};

static SPATIAL: SpatialWords = SpatialWords {
    digits: words!["null", "eins", "zwei", "drei", "vier", "fünf", "sechs", "sieben", "acht", "neun"],
    point: word("Punkt"), comma: word("Komma"), space: word("Leerzeichen"), colon: word("Doppelpunkt"),
    semicolon: word("Strichpunkt"), column: word("Spalte"), alignment: word("Ausrichtung"),
    full_width: word("über die gesamte Rechnung"), carries_or_borrows: word("Überträge oder Entlehnungen:"),
    alignments: words![
        "links",
        "mittig",
        "rechts",
        "am Dezimaltrennzeichen",
    ],
    locations: words![
        "links",
        "oben links",
        "oben",
        "oben rechts",
        "rechts",
        "unten rechts",
        "unten",
        "unten links",
    ],
    strikes: words![
        "aufsteigender diagonaler Strich",
        "absteigender diagonaler Strich",
        "senkrechter Strich",
        "waagerechter Strich",
    ],
    frames: words![
        "Divisor links, Ergebnis oben",
        "Divisor und Ergebnis rechts, volle senkrechte Linie",
        "Divisor und Ergebnis rechts, mittlere senkrechte Linie",
        "Divisor und Ergebnis rechts, kurze senkrechte Linie",
        "Divisor rechts, Ergebnis oben",
        "Divisor links vom Schrägstrich, Ergebnis rechts vom umgekehrten Schrägstrich",
        "Divisor links von der schließenden Klammer, Ergebnis rechts von der öffnenden Klammer",
        "Divisor rechts vom Doppelpunkt, Ergebnis rechts vom Gleichheitszeichen",
        "Divisor und Ergebnis links",
        "Divisor links, Ergebnis oben mit linker senkrechter Linie",
    ],
};

/// The index of a root with its ordinal, for each index that has one.
const ORDINALS: [(&str, &str); 9] = [
    ("1", "erste"),
    ("4", "vierte"),
    ("5", "fünfte"),
    ("6", "sechste"),
    ("7", "siebte"),
    ("8", "achte"),
    ("9", "neunte"),
    ("10", "zehnte"),
    ("n", "n-te"),
];

impl Vocabulary for German {
    fn language(&self) -> &str {
        "de"
    }
    fn symbols(&self) -> &Symbols {
        &SYMBOLS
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
        self.phrase(&[ordinal, "Wurzel aus", radicand, "Ende Wurzel"])
    }
    fn fraction(&self, numerator: &str, denominator: &str, simple: bool) -> String {
        if simple {
            self.phrase(&[numerator, "durch", denominator])
        } else {
            self.phrase(&["Anfang Bruch", numerator, "durch", denominator, "Ende Bruch"])
        }
    }
    fn squared(&self, base: &str) -> String {
        self.phrase(&[base, "Quadrat"])
    }
    fn cubed(&self, base: &str) -> String {
        self.phrase(&[base, "hoch 3"])
    }
    fn power(&self, base: &str, exponent: &str, simple: bool) -> String {
        self.phrase(&[base, "hoch", exponent, if simple { "" } else { "Ende Exponent" }])
    }
    fn subscripted(&self, base: &str, script: &str) -> String {
        self.phrase(&[base, "Index", script])
    }
    fn square_root(&self, radicand: &str, closed: bool) -> String {
        self.phrase(&["Quadratwurzel aus", radicand, if closed { "Ende Wurzel" } else { "" }])
    }
    fn cube_root(&self, radicand: &str) -> String {
        self.phrase(&["Kubikwurzel aus", radicand, "Ende Wurzel"])
    }
    fn root(&self, radicand: &str, index: &str) -> String {
        self.phrase(&["Wurzel mit Wurzelexponent", index, "aus", radicand, "Ende Wurzel"])
    }
    fn under(&self, base: &str, script: &str) -> String {
        self.phrase(&[base, "darunter", script])
    }
    fn over(&self, base: &str, script: &str) -> String {
        self.phrase(&[base, "darüber", script])
    }
    fn limits(&self, base: &str, lower: &str, upper: &str) -> String {
        self.phrase(&[base, "von", lower, "bis", upper])
    }
    fn script(&self, script: &str, position: ScriptPosition, simple: bool) -> String {
        let (label, end) = match position {
            ScriptPosition::RightSubscript => ("rechter unterer Index", "Ende Index"),
            ScriptPosition::RightSuperscript => ("rechter oberer Index", "Ende Index"),
            ScriptPosition::LeftSubscript => ("linker unterer Index", "Ende Index"),
            ScriptPosition::LeftSuperscript => ("linker oberer Index", "Ende Index"),
        };
        self.phrase(&[label, script, if simple { "" } else { end }])
    }
    fn table(&self, rows: usize) -> String {
        format!("Tabelle mit {rows} {}", if rows == 1 { "Zeile" } else { "Zeilen" })
    }
    fn row(&self, number: usize) -> String {
        format!("Zeile {number}:")
    }
    fn stack(&self, rows: usize) -> String {
        format!("schriftliche Rechnung mit {rows} {}", if rows == 1 { "Zeile" } else { "Zeilen" })
    }
    fn end_stack(&self) -> &str {
        "Ende der Rechnung"
    }
    fn line(&self) -> &str {
        "Strich"
    }
    fn blank(&self) -> &str {
        "leer"
    }
    fn crossed_out(&self, carry: &str) -> String {
        self.phrase(&[carry, "mit durchgestrichener Ziffer in dieser Spalte"])
    }
    fn long_division(&self, rows: usize) -> String {
        match rows {
            0 => "schriftliche Division".to_string(),
            _ => format!("schriftliche Division mit {rows} {}", if rows == 1 { "Rechenzeile" } else { "Rechenzeilen" }),
        }
    }
    fn divisor(&self, divisor: &str) -> String {
        self.phrase(&["Divisor:", divisor])
    }
    fn dividend(&self, dividend: &str) -> String {
        self.phrase(&["Dividend:", dividend])
    }
    fn result(&self, result: &str) -> String {
        self.phrase(&["Ergebnis:", result])
    }
    fn end_long_division(&self) -> &str {
        "Ende der Division"
    }
}
