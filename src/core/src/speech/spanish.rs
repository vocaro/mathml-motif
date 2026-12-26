// Selected wording adapted from MathCAT (MIT) and Speech Rule Engine (Apache-2.0), modified for
// this engine's phrases. See doc/licenses/THIRD_PARTY_NOTICES.md and
// doc/speech-wording-audit.md for sources, decisions and what remains uncertain.

use super::vocabulary::{Accents, ScriptPosition, SpatialWords, Symbols, Vocabulary, after, before, listed, word, words};

/// Spanish. Regional terminology has not been verified. No ordinal for a root of index n was found.
pub struct Spanish;

static SYMBOLS: Symbols = words!(Symbols {
    plus: "más", minus: "menos", plus_or_minus: "más o menos", minus_or_plus: "menos o más", times: "por",
    divided_by: "dividido entre", slash: "sobre", equals: "igual a", not_equal: "es distinto de",
    less: "es menor que", greater: "es mayor que", less_or_equal: "es menor o igual que",
    greater_or_equal: "es mayor o igual que", approximately: "es aproximadamente igual a",
    equivalent: "es equivalente a", similar: "es semejante a", proportional: "es proporcional a",
    right_arrow: "tiende a", left_arrow: "flecha hacia la izquierda", implies: "implica",
    if_and_only_if: "si y solo si", element: "pertenece a", not_element: "no pertenece a",
    subset: "es subconjunto de", subset_or_equal: "es subconjunto de o igual a", union: "unión",
    intersection: "intersección", sum: "la suma", product: "el producto", integral: "la integral",
    contour_integral: "la integral de contorno", partial: "parcial", nabla: "nabla", square_root: "raíz cuadrada",
    prime: "prima", double_prime: "doble prima", factorial: "factorial", percent: "por ciento", degrees: "grados",
    infinity: "infinito", open_paren: "abre paréntesis", close_paren: "cierra paréntesis",
    open_bracket: "abre corchete", close_bracket: "cierra corchete", open_brace: "abre llave",
    close_brace: "cierra llave", vertical_bar: "barra vertical", double_vertical_bar: "doble barra vertical",
    open_angle: "abre corchete angular", close_angle: "cierra corchete angular", ellipsis: "puntos suspensivos",
    for_all: "para todo", exists: "existe", not: "no", and: "y", or: "o",
});

static ACCENTS: Accents = Accents {
    hat: after("circunflejo"),
    tilde: after("tilde"),
    bar: after("barra"),
    underbar: after("subbarra"),
    dot: after("punto"),
    double_dot: after("diéresis"),
    vector: before("vector"),
    check: after("carón"),
    breve: after("breve"),
    overbrace: after("corchete rizado superior"),
    underbrace: after("corchete rizado inferior"),
};

static SPATIAL: SpatialWords = SpatialWords {
    digits: words!["cero", "uno", "dos", "tres", "cuatro", "cinco", "seis", "siete", "ocho", "nueve"],
    point: word("punto"), comma: word("coma"), space: word("espacio"), colon: word("dos puntos"),
    semicolon: word("punto y coma"), column: word("columna"), alignment: word("alineación"),
    full_width: word("en todo el ancho de la operación"), carries_or_borrows: word("acarreos o préstamos:"),
    alignments: words![
        "a la izquierda",
        "en el centro",
        "a la derecha",
        "en el separador decimal",
    ],
    locations: words![
        "a la izquierda",
        "arriba a la izquierda",
        "arriba",
        "arriba a la derecha",
        "a la derecha",
        "abajo a la derecha",
        "abajo",
        "abajo a la izquierda",
    ],
    strikes: words![
        "tachado diagonal ascendente",
        "tachado diagonal descendente",
        "tachado vertical",
        "tachado horizontal",
    ],
    frames: words![
        "divisor a la izquierda, resultado arriba",
        "divisor y resultado a la derecha, línea vertical completa",
        "divisor y resultado a la derecha, línea vertical media",
        "divisor y resultado a la derecha, línea vertical corta",
        "divisor a la derecha, resultado arriba",
        "divisor a la izquierda de la barra, resultado a la derecha de la barra inversa",
        "divisor a la izquierda del paréntesis de cierre, resultado a la derecha del paréntesis de apertura",
        "divisor a la derecha de los dos puntos, resultado a la derecha del signo igual",
        "divisor y resultado a la izquierda",
        "divisor a la izquierda, resultado arriba con línea vertical izquierda",
    ],
};

/// The index of a root with its ordinal, for each index that has one.
const ORDINALS: [(&str, &str); 8] = [
    ("1", "primera"),
    ("4", "cuarta"),
    ("5", "quinta"),
    ("6", "sexta"),
    ("7", "séptima"),
    ("8", "octava"),
    ("9", "novena"),
    ("10", "décima"),
];

impl Vocabulary for Spanish {
    fn language(&self) -> &str {
        "es"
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
        self.phrase(&[ordinal, "raíz de", radicand, "fin de raíz"])
    }
    fn fraction(&self, numerator: &str, denominator: &str, simple: bool) -> String {
        if simple {
            self.phrase(&[numerator, "sobre", denominator])
        } else {
            self.phrase(&["inicio de fracción", numerator, "sobre", denominator, "fin de fracción"])
        }
    }
    fn squared(&self, base: &str) -> String {
        self.phrase(&[base, "al cuadrado"])
    }
    fn cubed(&self, base: &str) -> String {
        self.phrase(&[base, "al cubo"])
    }
    fn power(&self, base: &str, exponent: &str, simple: bool) -> String {
        self.phrase(&[base, "elevado a", exponent, if simple { "" } else { "fin de exponente" }])
    }
    fn subscripted(&self, base: &str, script: &str) -> String {
        self.phrase(&[base, "sub", script])
    }
    fn square_root(&self, radicand: &str, closed: bool) -> String {
        self.phrase(&["raíz cuadrada de", radicand, if closed { "fin de raíz" } else { "" }])
    }
    fn cube_root(&self, radicand: &str) -> String {
        self.phrase(&["raíz cúbica de", radicand, "fin de raíz"])
    }
    fn root(&self, radicand: &str, index: &str) -> String {
        self.phrase(&["raíz de índice", index, "de", radicand, "fin de raíz"])
    }
    fn under(&self, base: &str, script: &str) -> String {
        self.phrase(&[base, "y debajo", script])
    }
    fn over(&self, base: &str, script: &str) -> String {
        self.phrase(&[base, "y encima", script])
    }
    fn limits(&self, base: &str, lower: &str, upper: &str) -> String {
        self.phrase(&[base, "desde", lower, "hasta", upper])
    }
    fn script(&self, script: &str, position: ScriptPosition, simple: bool) -> String {
        let (label, end) = match position {
            ScriptPosition::RightSubscript => ("subíndice derecho", "fin de subíndice"),
            ScriptPosition::RightSuperscript => ("superíndice derecho", "fin de superíndice"),
            ScriptPosition::LeftSubscript => ("subíndice izquierdo", "fin de subíndice"),
            ScriptPosition::LeftSuperscript => ("superíndice izquierdo", "fin de superíndice"),
        };
        self.phrase(&[label, script, if simple { "" } else { end }])
    }
    fn table(&self, rows: usize) -> String {
        format!("tabla de {rows} {}", if rows == 1 { "fila" } else { "filas" })
    }
    fn row(&self, number: usize) -> String {
        format!("fila {number}:")
    }
    fn stack(&self, rows: usize) -> String {
        format!("operación en columna de {rows} {}", if rows == 1 { "fila" } else { "filas" })
    }
    fn end_stack(&self) -> &str {
        "fin de la operación"
    }
    fn line(&self) -> &str {
        "línea"
    }
    fn blank(&self) -> &str {
        "vacío"
    }
    fn crossed_out(&self, carry: &str) -> String {
        self.phrase(&[carry, "con la cifra de la columna tachada"])
    }
    fn long_division(&self, rows: usize) -> String {
        match rows {
            0 => "división larga".to_string(),
            _ => format!("división larga con {rows} {} de cálculo", if rows == 1 { "fila" } else { "filas" }),
        }
    }
    fn divisor(&self, divisor: &str) -> String {
        self.phrase(&["divisor:", divisor])
    }
    fn dividend(&self, dividend: &str) -> String {
        self.phrase(&["dividendo:", dividend])
    }
    fn result(&self, result: &str) -> String {
        self.phrase(&["resultado:", result])
    }
    fn end_long_division(&self) -> &str {
        "fin de la división"
    }
}
