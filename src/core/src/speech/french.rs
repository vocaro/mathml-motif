// Selected wording adapted from MathCAT (MIT) and Speech Rule Engine (Apache-2.0), modified for
// this engine's phrases. See doc/licenses/THIRD_PARTY_NOTICES.md and
// doc/speech-wording-audit.md for sources, decisions and what remains uncertain.

use crate::grapheme::graphemes;

use super::vocabulary::{Accents, ScriptPosition, SpatialWords, Symbols, Vocabulary, after, before, listed, word, words};

/// French. A label's colon takes a space before it, and none and one are singular.
pub struct French;

static SYMBOLS: Symbols = words!(Symbols {
    plus: "plus", minus: "moins", plus_or_minus: "plus ou moins", minus_or_plus: "moins ou plus", times: "fois",
    divided_by: "divisé par", slash: "sur", equals: "égale", not_equal: "est différent de", less: "est inférieur à",
    greater: "est supérieur à", less_or_equal: "est inférieur ou égal à",
    greater_or_equal: "est supérieur ou égal à", approximately: "est approximativement égal à",
    equivalent: "est équivalent à", similar: "est semblable à", proportional: "est proportionnel à",
    right_arrow: "tend vers", left_arrow: "flèche vers la gauche", implies: "implique",
    if_and_only_if: "si et seulement si", element: "appartient à", not_element: "n'appartient pas à",
    subset: "est inclus dans", subset_or_equal: "est inclus dans ou égal à", union: "union", intersection: "inter",
    sum: "la somme", product: "le produit", integral: "l'intégrale", contour_integral: "l'intégrale de contour",
    partial: "dérivée partielle", nabla: "nabla", square_root: "racine carrée", prime: "prime",
    double_prime: "seconde", factorial: "factorielle", percent: "pour cent", degrees: "degrés",
    infinity: "l'infini", open_paren: "parenthèse ouvrante", close_paren: "parenthèse fermante",
    open_bracket: "crochet ouvrant", close_bracket: "crochet fermant", open_brace: "accolade ouvrante",
    close_brace: "accolade fermante", vertical_bar: "barre verticale",
    double_vertical_bar: "double barre verticale", open_angle: "chevron ouvrant", close_angle: "chevron fermant",
    ellipsis: "points de suspension", for_all: "pour tout", exists: "il existe", not: "non", and: "et", or: "ou",
});

static ACCENTS: Accents = Accents {
    hat: after("accent circonflexe"),
    tilde: after("tilde"),
    bar: after("barre"),
    underbar: after("trait souscrit"),
    dot: after("point"),
    double_dot: after("tréma"),
    vector: before("vecteur"),
    check: after("caron"),
    breve: after("brève"),
    overbrace: after("accolade supérieure"),
    underbrace: after("accolade inférieure"),
};

static SPATIAL: SpatialWords = SpatialWords {
    digits: words!["zéro", "un", "deux", "trois", "quatre", "cinq", "six", "sept", "huit", "neuf"],
    point: word("point"), comma: word("virgule"), space: word("espace"), colon: word("deux-points"),
    semicolon: word("point-virgule"), column: word("colonne"), alignment: word("alignement"),
    full_width: word("sur toute la largeur de l’opération"), carries_or_borrows: word("retenues ou emprunts :"),
    alignments: words![
        "à gauche",
        "au centre",
        "à droite",
        "sur le séparateur décimal",
    ],
    locations: words![
        "à gauche",
        "en haut à gauche",
        "au-dessus",
        "en haut à droite",
        "à droite",
        "en bas à droite",
        "en dessous",
        "en bas à gauche",
    ],
    strikes: words![
        "trait diagonal montant",
        "trait diagonal descendant",
        "trait vertical",
        "trait horizontal",
    ],
    frames: words![
        "diviseur à gauche, résultat au-dessus",
        "diviseur et résultat à droite, trait vertical complet",
        "diviseur et résultat à droite, trait vertical moyen",
        "diviseur et résultat à droite, trait vertical court",
        "diviseur à droite, résultat au-dessus",
        "diviseur à gauche d’une barre oblique, résultat à droite d’une barre oblique inverse",
        "diviseur à gauche d’une parenthèse fermante, résultat à droite d’une parenthèse ouvrante",
        "diviseur à droite des deux-points, résultat à droite du signe égal",
        "diviseur et résultat à gauche",
        "diviseur à gauche, résultat au-dessus avec trait vertical à gauche",
    ],
};

/// The index of a root with its ordinal, for each index that has one.
const ORDINALS: [(&str, &str); 9] = [
    ("1", "première"),
    ("4", "quatrième"),
    ("5", "cinquième"),
    ("6", "sixième"),
    ("7", "septième"),
    ("8", "huitième"),
    ("9", "neuvième"),
    ("10", "dixième"),
    ("n", "n-ième"),
];

impl Vocabulary for French {
    fn language(&self) -> &str {
        "fr"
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
        self.phrase(&["racine", ordinal, &self.de(radicand), "fin de racine"])
    }
    fn fraction(&self, numerator: &str, denominator: &str, simple: bool) -> String {
        if simple {
            self.phrase(&[numerator, "sur", denominator])
        } else {
            self.phrase(&["début de fraction", numerator, "sur", denominator, "fin de fraction"])
        }
    }
    fn squared(&self, base: &str) -> String {
        self.phrase(&[base, "au carré"])
    }
    fn cubed(&self, base: &str) -> String {
        self.phrase(&[base, "au cube"])
    }
    fn power(&self, base: &str, exponent: &str, simple: bool) -> String {
        self.phrase(&[base, "puissance", exponent, if simple { "" } else { "fin d'exposant" }])
    }
    fn subscripted(&self, base: &str, script: &str) -> String {
        self.phrase(&[base, "indice", script])
    }
    fn square_root(&self, radicand: &str, closed: bool) -> String {
        self.phrase(&["racine carrée", &self.de(radicand), if closed { "fin de racine" } else { "" }])
    }
    fn cube_root(&self, radicand: &str) -> String {
        self.phrase(&["racine cubique", &self.de(radicand), "fin de racine"])
    }
    fn root(&self, radicand: &str, index: &str) -> String {
        self.phrase(&["racine d'indice", index, &self.de(radicand), "fin de racine"])
    }
    fn under(&self, base: &str, script: &str) -> String {
        self.phrase(&[base, "avec en dessous", script])
    }
    fn over(&self, base: &str, script: &str) -> String {
        self.phrase(&[base, "avec au-dessus", script])
    }
    fn limits(&self, base: &str, lower: &str, upper: &str) -> String {
        self.phrase(&[base, &self.de(lower), "à", upper])
    }
    fn script(&self, script: &str, position: ScriptPosition, simple: bool) -> String {
        let (label, end) = match position {
            ScriptPosition::RightSubscript => ("indice droite", "fin d'indice"),
            ScriptPosition::RightSuperscript => ("exposant droite", "fin d'exposant"),
            ScriptPosition::LeftSubscript => ("indice gauche", "fin d'indice"),
            ScriptPosition::LeftSuperscript => ("exposant gauche", "fin d'exposant"),
        };
        self.phrase(&[label, script, if simple { "" } else { end }])
    }
    fn table(&self, rows: usize) -> String {
        format!("tableau de {rows} {}", if rows < 2 { "ligne" } else { "lignes" })
    }
    fn row(&self, number: usize) -> String {
        format!("ligne {number} :")
    }
    fn stack(&self, rows: usize) -> String {
        format!("opération posée de {rows} {}", if rows < 2 { "ligne" } else { "lignes" })
    }
    fn end_stack(&self) -> &str {
        "fin de l'opération"
    }
    fn line(&self) -> &str {
        "trait"
    }
    fn blank(&self) -> &str {
        "vide"
    }
    fn crossed_out(&self, carry: &str) -> String {
        self.phrase(&[carry, "avec le chiffre de la colonne barré"])
    }
    fn long_division(&self, rows: usize) -> String {
        match rows {
            0 => "division posée".to_string(),
            _ => format!("division posée avec {rows} {} de calcul", if rows < 2 { "ligne" } else { "lignes" }),
        }
    }
    fn divisor(&self, divisor: &str) -> String {
        self.phrase(&["diviseur :", divisor])
    }
    fn dividend(&self, dividend: &str) -> String {
        self.phrase(&["dividende :", dividend])
    }
    fn result(&self, result: &str) -> String {
        self.phrase(&["résultat :", result])
    }
    fn end_long_division(&self) -> &str {
        "fin de la division"
    }
}

impl French {
    /// "de" before `operand`, elided before a written vowel. A silent or aspirated h, and letters
    /// whose names begin otherwise than they are written, need the author's `alttext`.
    fn de(&self, operand: &str) -> String {
        let opening = operand.split(' ').find(|word| !word.is_empty()).unwrap_or_default().to_lowercase();
        let first = graphemes(operand).next().unwrap_or_default().to_lowercase();
        // The Canadian elision guide's words that keep "de".
        let keeps = matches!(opening.as_str(), "oui" | "onze" | "onzième" | "onzie\u{300}me");
        if operand.is_empty() {
            String::new()
        } else if VOWELS.contains(&first.as_str()) && !keeps {
            format!("d'{operand}")
        } else {
            self.phrase(&["de", operand])
        }
    }
}

/// Each accented one also as its canonical equivalent.
const VOWELS: [&str; 33] = [
    "a", "e", "i", "o", "u", "à", "â", "ä", "é", "è", "ê", "ë", "î", "ï", "ô", "ö", "ù", "û", "ü", "a\u{300}", "a\u{302}", "a\u{308}", "e\u{301}",
    "e\u{300}", "e\u{302}", "e\u{308}", "i\u{302}", "i\u{308}", "o\u{302}", "o\u{308}", "u\u{300}", "u\u{302}", "u\u{308}",
];
