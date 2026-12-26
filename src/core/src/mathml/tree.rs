//! The tree that markup is read into: a [`Node`] for each element, and the names of the token and
//! presentation elements. It is the same whatever reads the markup and whatever the crate is built
//! with.

use std::collections::BTreeMap;

/// The character that marks an `mglyph`'s place in its token's text.
pub const GLYPH_MARKER: char = '\u{FFFC}';

/// The elements whose text is drawn.
pub const TOKENS: [&str; 5] = ["mi", "mn", "mo", "mtext", "ms"];

/// The elements of Presentation MathML (MathML 3, chapter 3), apart from annotations. `semantics` is
/// Content MathML too.
pub(crate) const PRESENTATION: [&str; 42] = [
    "math", "mi", "mn", "mo", "mtext", "mspace", "ms", "mglyph", "mrow", "mfrac", "msqrt", "mroot", "mstyle", "merror", "mpadded", "mphantom",
    "mfenced", "menclose", "msub", "msup", "msubsup", "munder", "mover", "munderover", "mmultiscripts", "mprescripts", "none", "mtable",
    "mlabeledtr", "mtr", "mtd", "maligngroup", "malignmark", "mstack", "mlongdiv", "msgroup", "msrow", "mscarries", "mscarry", "msline", "maction",
    "semantics",
];

/// One MathML element.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Node {
    /// The local name, such as `mfrac`.
    pub name: String,
    /// Attributes by local name.
    pub attributes: BTreeMap<String, String>,
    /// The child elements, in document order. A token keeps its own, such as `mglyph` and
    /// `malignmark`, without their children.
    pub children: Vec<Node>,
    /// A token's text; empty for other elements.
    pub text: String,
    /// An `malignmark`'s place in its token's text, as a UTF-8 byte offset. `None` places a
    /// mark built by a host after the token's content.
    pub token_text_offset: Option<usize>,
}

impl Node {
    /// An element named `name`, with no attributes, children or text.
    pub fn new(name: impl Into<String>) -> Self {
        Node { name: name.into(), attributes: BTreeMap::new(), children: Vec::new(), text: String::new(), token_text_offset: None }
    }

    /// The element with `text` as its text, in place of any it had.
    pub fn with_text(mut self, text: impl Into<String>) -> Self {
        self.text = text.into();
        self
    }

    /// The element with `children` as its children, in place of any it had.
    pub fn with_children(mut self, children: Vec<Node>) -> Self {
        self.children = children;
        self
    }

    /// The element with the attribute `name` set to `value`.
    pub fn with_attribute(mut self, name: impl Into<String>, value: impl Into<String>) -> Self {
        self.attributes.insert(name.into(), value.into());
        self
    }

    /// Whether the element is one of [`TOKENS`], whose text is drawn.
    pub fn is_token(&self) -> bool {
        TOKENS.contains(&self.name.as_str())
    }
}

impl Drop for Node {
    /// Drops descendants without recursing, however deep a host nests them.
    fn drop(&mut self) {
        let mut pending = std::mem::take(&mut self.children);
        while let Some(mut node) = pending.pop() {
            pending.append(&mut node.children);
        }
    }
}
