// Selected wording adapted from Speech Rule Engine (Apache-2.0), modified for
// this engine's phrases. See doc/licenses/THIRD_PARTY_NOTICES.md and
// doc/speech-wording-audit.md for sources, decisions and what remains uncertain.

use super::vocabulary::{Accents, ScriptPosition, SpatialWords, Symbols, Vocabulary, after, before, listed, word, words};

/// Italian.
pub struct Italian;

static SYMBOLS: Symbols = words!(Symbols {
    plus: "più", minus: "meno", plus_or_minus: "più o meno", minus_or_plus: "meno o più", times: "per",
    divided_by: "diviso", slash: "fratto", equals: "uguale a", not_equal: "è diverso da", less: "è minore di",
    greater: "è maggiore di", less_or_equal: "è minore o uguale a", greater_or_equal: "è maggiore o uguale a",
    approximately: "è circa uguale a", equivalent: "è equivalente a", similar: "è simile a",
    proportional: "è proporzionale a", right_arrow: "tende a", left_arrow: "freccia verso sinistra",
    implies: "implica", if_and_only_if: "se e solo se", element: "appartiene a", not_element: "non appartiene a",
    subset: "è sottoinsieme di", subset_or_equal: "è sottoinsieme di o uguale a", union: "unione",
    intersection: "intersezione", sum: "la sommatoria", product: "la produttoria", integral: "l'integrale",
    contour_integral: "l'integrale di contorno", partial: "derivata parziale", nabla: "nabla",
    square_root: "radice quadrata", prime: "primo", double_prime: "secondo", factorial: "fattoriale",
    percent: "per cento", degrees: "gradi", infinity: "infinito", open_paren: "aperta parentesi",
    close_paren: "chiusa parentesi", open_bracket: "aperta parentesi quadra",
    close_bracket: "chiusa parentesi quadra", open_brace: "aperta parentesi graffa",
    close_brace: "chiusa parentesi graffa", vertical_bar: "barra verticale",
    double_vertical_bar: "doppia barra verticale", open_angle: "aperta parentesi angolare",
    close_angle: "chiusa parentesi angolare", ellipsis: "puntini", for_all: "per ogni", exists: "esiste",
    not: "non", and: "e", or: "o",
});

static ACCENTS: Accents = Accents {
    hat: after("accento circonflesso"),
    tilde: after("tilde"),
    bar: after("barra sopra"),
    underbar: after("con barra sotto"),
    dot: after("punto"),
    double_dot: after("dieresi"),
    vector: before("vettore"),
    check: after("con caron"),
    breve: after("breve"),
    overbrace: after("parentesi graffa superiore"),
    underbrace: after("parentesi graffa inferiore"),
};

static SPATIAL: SpatialWords = SpatialWords {
    digits: words!["zero", "uno", "due", "tre", "quattro", "cinque", "sei", "sette", "otto", "nove"],
    point: word("punto"), comma: word("virgola"), space: word("spazio"), colon: word("due punti"),
    semicolon: word("punto e virgola"), column: word("colonna"), alignment: word("allineamento"),
    full_width: word("su tutta la larghezza dell’operazione"), carries_or_borrows: word("riporti o prestiti:"),
    alignments: words![
        "a sinistra",
        "al centro",
        "a destra",
        "al separatore decimale",
    ],
    locations: words![
        "a sinistra",
        "in alto a sinistra",
        "sopra",
        "in alto a destra",
        "a destra",
        "in basso a destra",
        "sotto",
        "in basso a sinistra",
    ],
    strikes: words![
        "barratura diagonale ascendente",
        "barratura diagonale discendente",
        "barratura verticale",
        "barratura orizzontale",
    ],
    frames: words![
        "divisore a sinistra, risultato sopra",
        "divisore e risultato a destra, linea verticale completa",
        "divisore e risultato a destra, linea verticale media",
        "divisore e risultato a destra, linea verticale corta",
        "divisore a destra, risultato sopra",
        "divisore a sinistra della barra, risultato a destra della barra inversa",
        "divisore a sinistra della parentesi chiusa, risultato a destra della parentesi aperta",
        "divisore a destra dei due punti, risultato a destra del segno uguale",
        "divisore e risultato a sinistra",
        "divisore a sinistra, risultato sopra con linea verticale sinistra",
    ],
};

/// The index of a root with its ordinal, for each index that has one.
const ORDINALS: [(&str, &str); 9] = [
    ("1", "prima"),
    ("4", "quarta"),
    ("5", "quinta"),
    ("6", "sesta"),
    ("7", "settima"),
    ("8", "ottava"),
    ("9", "nona"),
    ("10", "decima"),
    ("n", "n-esima"),
];

impl Vocabulary for Italian {
    fn language(&self) -> &str {
        "it"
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
        self.phrase(&["radice", ordinal, "di", radicand, "fine radice"])
    }
    fn fraction(&self, numerator: &str, denominator: &str, simple: bool) -> String {
        if simple {
            self.phrase(&[numerator, "fratto", denominator])
        } else {
            self.phrase(&["inizio frazione", numerator, "fratto", denominator, "fine frazione"])
        }
    }
    fn squared(&self, base: &str) -> String {
        self.phrase(&[base, "al quadrato"])
    }
    fn cubed(&self, base: &str) -> String {
        self.phrase(&[base, "al cubo"])
    }
    fn power(&self, base: &str, exponent: &str, simple: bool) -> String {
        self.phrase(&[base, "elevato a", exponent, if simple { "" } else { "fine esponente" }])
    }
    fn subscripted(&self, base: &str, script: &str) -> String {
        self.phrase(&[base, "pedice", script])
    }
    fn square_root(&self, radicand: &str, closed: bool) -> String {
        self.phrase(&["radice quadrata di", radicand, if closed { "fine radice" } else { "" }])
    }
    fn cube_root(&self, radicand: &str) -> String {
        self.phrase(&["radice cubica di", radicand, "fine radice"])
    }
    fn root(&self, radicand: &str, index: &str) -> String {
        self.phrase(&["radice di indice", index, "di", radicand, "fine radice"])
    }
    fn under(&self, base: &str, script: &str) -> String {
        self.phrase(&[base, "con sotto", script])
    }
    fn over(&self, base: &str, script: &str) -> String {
        self.phrase(&[base, "con sopra", script])
    }
    fn limits(&self, base: &str, lower: &str, upper: &str) -> String {
        self.phrase(&[base, "da", lower, "fino a", upper])
    }
    fn script(&self, script: &str, position: ScriptPosition, simple: bool) -> String {
        let (label, end) = match position {
            ScriptPosition::RightSubscript => ("pedice destro", "fine pedice"),
            ScriptPosition::RightSuperscript => ("apice destro", "fine apice"),
            ScriptPosition::LeftSubscript => ("pedice sinistro", "fine pedice"),
            ScriptPosition::LeftSuperscript => ("apice sinistro", "fine apice"),
        };
        self.phrase(&[label, script, if simple { "" } else { end }])
    }
    fn table(&self, rows: usize) -> String {
        format!("tabella di {rows} {}", if rows == 1 { "riga" } else { "righe" })
    }
    fn row(&self, number: usize) -> String {
        format!("riga {number}:")
    }
    fn stack(&self, rows: usize) -> String {
        format!("operazione in colonna di {rows} {}", if rows == 1 { "riga" } else { "righe" })
    }
    fn end_stack(&self) -> &str {
        "fine dell'operazione"
    }
    fn line(&self) -> &str {
        "linea"
    }
    fn blank(&self) -> &str {
        "vuoto"
    }
    fn crossed_out(&self, carry: &str) -> String {
        self.phrase(&[carry, "con la cifra della colonna barrata"])
    }
    fn long_division(&self, rows: usize) -> String {
        match rows {
            0 => "divisione in colonna".to_string(),
            _ => format!("divisione in colonna con {rows} {} di calcolo", if rows == 1 { "riga" } else { "righe" }),
        }
    }
    fn divisor(&self, divisor: &str) -> String {
        self.phrase(&["divisore:", divisor])
    }
    fn dividend(&self, dividend: &str) -> String {
        self.phrase(&["dividendo:", dividend])
    }
    fn result(&self, result: &str) -> String {
        self.phrase(&["risultato:", result])
    }
    fn end_long_division(&self) -> &str {
        "fine della divisione"
    }
}
