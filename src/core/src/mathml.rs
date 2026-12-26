//! MathML markup as a tree of [`Node`]s, which layout and speech read and which a host can also
//! build itself. The tree is defined in `tree`, apart from the parsers, so that a build that reads
//! no XML has the same one. This file is the XML reader.
//!
//! `parse` reads the tree from XML. encoding_rs decodes encodings other than Unicode's, behind
//! the `encodings` feature, and roxmltree reads the XML, or the system's parser with the
//! `native-xml` feature; this module keeps the engine's rules on top:
//!
//! - Namespaces are resolved and dropped, so a prefixed `<m:math>` reads as `<math>`, and an
//!   attribute keeps only its local name. Attributes of any namespace but MathML's, XML's and
//!   XLink's are ignored.
//! - Only XML's predefined and numeric character references are known. A document type
//!   declaration is refused, in every encoding, so no entity can expand and nothing external
//!   loads.
//! - Text is kept only in tokens (`mi`, `mn`, `mo`, `mtext`, `ms`), as written: layout normalizes
//!   it. Text inside a token's descendants joins the token's.
//! - A token keeps its element children, without their own children. An `mglyph` child stands at
//!   one U+FFFC in the token's text; a U+FFFC typed in the text is dropped, so only markers have
//!   one. An `malignmark` child records where in the text it stands.
//! - At most 4 MiB, 64 levels and 20,000 elements are read.

#[cfg(not(all(feature = "native-xml", any(target_vendor = "apple", target_os = "windows"))))]
#[cfg(feature = "rust-xml")]
use roxmltree::{NodeType, ParsingOptions};

#[cfg(all(feature = "native-xml", target_vendor = "apple"))]
mod apple_xml;
mod tree;
#[cfg(all(feature = "native-xml", target_os = "windows"))]
mod windows_xml;

#[cfg(not(any(feature = "latex", feature = "rust-xml", all(feature = "native-xml", any(target_vendor = "apple", target_os = "windows", target_os = "android")))))]
compile_error!("select latex, rust-xml or native-xml on a supported platform");

#[cfg(any(feature = "rust-xml", feature = "native-xml"))]
use crate::error::Error;
#[cfg(any(feature = "rust-xml", feature = "native-xml"))]
use crate::limits;

pub use tree::{GLYPH_MARKER, Node, TOKENS};
pub(crate) use tree::PRESENTATION;

/// The namespaces whose attributes are read, beside those without one. MathML 3 (2.1.6) allows
/// attributes of any other namespace on every element, and says that they are ignored.
#[cfg(any(feature = "rust-xml", all(feature = "native-xml", any(target_vendor = "apple", target_os = "windows"))))]
const ATTRIBUTE_NAMESPACES: [&str; 3] = [
    "http://www.w3.org/1998/Math/MathML",
    "http://www.w3.org/XML/1998/namespace",
    // `xlink:href`, which MathML 2 had for links.
    "http://www.w3.org/1999/xlink",
];

/// Parses a MathML document or fragment from its bytes: UTF-8, UTF-16 with a byte order mark or
/// starting with `<`, or the ASCII-compatible encoding its XML declaration names.
///
/// Elements are read whatever their names: layout refuses those it does not lay out.
///
/// ```
/// let formula = math_motif::mathml::parse(b"<math><mi>x</mi></math>").unwrap();
/// assert_eq!(formula.name, "math");
/// assert_eq!(formula.children[0].text, "x");
/// ```
///
/// # Errors
///
/// - [`Error::InvalidMarkup`] for XML that does not parse, for a document type declaration, and
///   for bytes that are not text in the document's encoding, or whose encoding is not known.
/// - [`Error::LimitExceeded`] for more than [`limits::MARKUP_BYTES`] bytes, for nesting deeper
///   than [`limits::DEPTH`] and for more than [`limits::NODES`] elements.
#[cfg(any(feature = "rust-xml", all(feature = "native-xml", any(target_vendor = "apple", target_os = "windows"))))]
pub fn parse(bytes: &[u8]) -> Result<Node, Error> {
    parse_document(&decode_markup(bytes)?)
}

/// Decodes bounded XML bytes into Unicode for the selected XML parser.
#[cfg(any(feature = "rust-xml", feature = "native-xml"))]
pub fn decode_markup(bytes: &[u8]) -> Result<String, Error> {
    if bytes.len() > limits::MARKUP_BYTES { return Err(Error::LimitExceeded); }
    decode(bytes)
}

#[cfg(all(feature = "native-xml", target_vendor = "apple"))]
use apple_xml::parse_document;
#[cfg(all(feature = "native-xml", target_os = "windows"))]
use windows_xml::parse_document;

#[cfg(not(all(feature = "native-xml", any(target_vendor = "apple", target_os = "windows"))))]
#[cfg(feature = "rust-xml")]
fn parse_document(text: &str) -> Result<Node, Error> {
    let options = ParsingOptions {
        allow_dtd: false,
        // Bounds the tree roxmltree builds, comments and text included, before the elements
        // are counted; 4 MiB holds fewer nodes than this.
        nodes_limit: 4 * 1024 * 1024,
        ..ParsingOptions::default()
    };
    let document = roxmltree::Document::parse_with_options(text, options).map_err(|error| match error {
        roxmltree::Error::DtdDetected => Error::InvalidMarkup("DOCTYPE".into()),
        roxmltree::Error::NodesLimitReached => Error::LimitExceeded,
        other => Error::InvalidMarkup(other.to_string()),
    })?;
    build(&document)
}

/// The document's text, decoded without replacement: malformed bytes are invalid markup.
#[cfg(any(feature = "rust-xml", feature = "native-xml"))]
fn decode(bytes: &[u8]) -> Result<String, Error> {
    match bytes {
        [0xEF, 0xBB, 0xBF, rest @ ..] => utf8(rest),
        [0xFE, 0xFF, rest @ ..] => utf16(rest, u16::from_be_bytes),
        [0xFF, 0xFE, rest @ ..] => utf16(rest, u16::from_le_bytes),
        // XML 1.0, appendix F: `<` in UTF-16 without a byte order mark.
        [0, b'<', ..] => utf16(bytes, u16::from_be_bytes),
        [b'<', 0, ..] => utf16(bytes, u16::from_le_bytes),
        _ => match declared_encoding(bytes) {
            Some(label) if !label.eq_ignore_ascii_case(b"utf-8") && !label.eq_ignore_ascii_case(b"utf8") => declared(bytes, label),
            _ => utf8(bytes),
        },
    }
}

#[cfg(any(feature = "rust-xml", feature = "native-xml"))]
fn unreadable() -> Error {
    Error::InvalidMarkup("encoding".into())
}

#[cfg(any(feature = "rust-xml", feature = "native-xml"))]
fn utf8(bytes: &[u8]) -> Result<String, Error> {
    std::str::from_utf8(bytes).map(str::to_string).map_err(|_| unreadable())
}

#[cfg(any(feature = "rust-xml", feature = "native-xml"))]
fn utf16(bytes: &[u8], unit: fn([u8; 2]) -> u16) -> Result<String, Error> {
    let (pairs, []) = bytes.as_chunks::<2>() else { return Err(unreadable()) };
    char::decode_utf16(pairs.iter().map(|pair| unit(*pair))).collect::<Result<_, _>>().map_err(|_| unreadable())
}

/// The text of a document whose declaration, in ASCII, names an encoding.
#[cfg(all(feature = "encodings", any(feature = "rust-xml", feature = "native-xml")))]
fn declared(bytes: &[u8], label: &[u8]) -> Result<String, Error> {
    encoding_rs::Encoding::for_label(label)
        // A document that says UTF-16 in ASCII is not UTF-16.
        .filter(|encoding| encoding.is_ascii_compatible())
        .and_then(|encoding| encoding.decode_without_bom_handling_and_without_replacement(bytes))
        .map(|text| text.into_owned())
        .ok_or_else(unreadable)
}

/// The host decodes these.
#[cfg(all(not(feature = "encodings"), any(feature = "rust-xml", feature = "native-xml")))]
fn declared(_: &[u8], _: &[u8]) -> Result<String, Error> {
    Err(unreadable())
}

/// The `encoding` of an XML declaration at the start of ASCII-compatible bytes.
#[cfg(any(feature = "rust-xml", feature = "native-xml"))]
fn declared_encoding(bytes: &[u8]) -> Option<&[u8]> {
    let declaration = bytes.strip_prefix(b"<?xml")?;
    let end = declaration.windows(2).position(|pair| pair == b"?>")?;
    let declaration = &declaration[..end];
    let at = declaration.windows(8).position(|word| word == b"encoding")?;
    let rest = &declaration[at + 8..];
    let rest = rest.trim_ascii_start().strip_prefix(b"=")?.trim_ascii_start();
    let quote = *rest.first().filter(|&&quote| quote == b'"' || quote == b'\'')?;
    let value = &rest[1..];
    Some(&value[..value.iter().position(|&byte| byte == quote)?])
}

/// The native parsers receive UTF-8 after the same decoding and byte-limit checks as Rust.
#[cfg(all(feature = "native-xml", any(target_vendor = "apple", target_os = "windows")))]
fn utf8_declaration(text: &str) -> std::borrow::Cow<'_, str> {
    let Some(label) = declared_encoding(text.as_bytes()) else { return text.into() };
    if label == b"UTF-8" { return text.into(); }
    let start = label.as_ptr() as usize - text.as_ptr() as usize;
    let mut rewritten = text.to_owned();
    rewritten.replace_range(start..start + label.len(), "UTF-8");
    rewritten.into()
}

/// Builds MathML from a stream of element starts, ends, and decoded text. Both parser backends
/// preserve the same token flattening, marker offsets, and resource limits.
#[cfg(any(feature = "rust-xml", all(feature = "native-xml", any(target_vendor = "apple", target_os = "windows"))))]
#[derive(Default)]
struct TreeBuilder {
    stack: Vec<Node>,
    root: Option<Node>,
    elements: usize,
    // Depth of elements inside a token, whose text joins the token's.
    token_depth: usize,
}

#[cfg(any(feature = "rust-xml", all(feature = "native-xml", any(target_vendor = "apple", target_os = "windows"))))]
impl TreeBuilder {
    fn open(&mut self, name: &str, attributes: impl IntoIterator<Item = (String, String)>) -> Result<(), Error> {
        self.elements += 1;
        if self.elements > limits::NODES || self.stack.len() >= limits::DEPTH {
            return Err(Error::LimitExceeded);
        }
        if self.token_depth > 0 {
            self.token_depth += 1;
            return Ok(());
        }
        let mut element = Node::new(name);
        element.attributes.extend(attributes);
        match self.stack.last_mut().filter(|parent| parent.is_token()) {
            Some(token) => {
                if element.name == "malignmark" {
                    element.token_text_offset = Some(token.text.len());
                }
                if element.name == "mglyph" {
                    token.text.push(GLYPH_MARKER);
                }
                token.children.push(element);
                self.token_depth = 1;
            }
            None => self.stack.push(element),
        }
        Ok(())
    }

    fn close(&mut self) -> Result<(), Error> {
        if self.token_depth > 0 {
            self.token_depth -= 1;
            return Ok(());
        }
        let element = self.stack.pop().ok_or_else(|| Error::InvalidMarkup("XML".into()))?;
        match self.stack.last_mut() {
            Some(parent) => parent.children.push(element),
            None if self.root.is_some() => return Err(Error::InvalidMarkup("XML".into())),
            None => self.root = Some(element),
        }
        Ok(())
    }

    fn text(&mut self, text: &str) {
        if let Some(token) = self.stack.last_mut().filter(|parent| parent.is_token()) {
            token.text.extend(text.chars().filter(|&c| c != GLYPH_MARKER));
        }
    }

    fn finish(self) -> Result<Node, Error> {
        if !self.stack.is_empty() { return Err(Error::InvalidMarkup("XML".into())); }
        self.root.ok_or_else(|| Error::InvalidMarkup("XML".into()))
    }
}

#[cfg(not(all(feature = "native-xml", any(target_vendor = "apple", target_os = "windows"))))]
#[cfg(feature = "rust-xml")]
mod rust_xml {
    use super::*;

enum Edge<'a, 'input> {
    Open(roxmltree::Node<'a, 'input>),
    Close(roxmltree::Node<'a, 'input>),
}

/// Each node's opening and closing in document order, without recursion.
fn edges<'a, 'input>(root: roxmltree::Node<'a, 'input>) -> impl Iterator<Item = Edge<'a, 'input>> {
    let mut next = Some(Edge::Open(root));
    std::iter::from_fn(move || {
        let edge = next.take()?;
        next = match &edge {
            Edge::Open(node) => Some(node.first_child().map_or(Edge::Close(*node), Edge::Open)),
            Edge::Close(node) if *node == root => None,
            Edge::Close(node) => match node.next_sibling() {
                Some(sibling) => Some(Edge::Open(sibling)),
                None => node.parent().map(Edge::Close),
            },
        };
        Some(edge)
    })
}

    pub(super) fn build(document: &roxmltree::Document) -> Result<Node, Error> {
        let mut builder = TreeBuilder::default();
        for edge in edges(document.root_element()) {
            match edge {
                Edge::Open(node) if node.is_element() => {
                    let attributes = node
                        .attributes()
                        .filter(|attribute| attribute.namespace().is_none_or(|namespace| ATTRIBUTE_NAMESPACES.contains(&namespace)))
                        .map(|attribute| (attribute.name().to_string(), attribute.value().to_string()));
                    builder.open(node.tag_name().name(), attributes)?;
                }
                Edge::Close(node) if node.is_element() => builder.close()?,
                Edge::Open(node) if node.node_type() == NodeType::Text => builder.text(node.text().unwrap_or_default()),
                _ => {}
            }
        }
        builder.finish()
    }
}

#[cfg(not(all(feature = "native-xml", any(target_vendor = "apple", target_os = "windows"))))]
#[cfg(feature = "rust-xml")]
use rust_xml::build;
