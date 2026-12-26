//! The attributes `mstyle` and `math` set for what is in them (MathML 3, 2.2.1 and 3.3.4), put on
//! each element that takes them before layout and speech read the tree, so that they read such a
//! default as they read the element's own attribute.
//!
//! An element's own attribute wins, then the nearest `mstyle` or `math`. The attributes that the
//! layout context carries down (`displaystyle`, `scriptlevel`, `mathsize`, `mathcolor`,
//! `mathvariant`, `dir`, `rowalign`, `groupalign`, `decimalpoint`, `scriptsizemultiplier`,
//! `scriptminsize`, the line-breaking and indentation attributes, and their deprecated spellings)
//! are not listed here.
//!
//! The same pass puts a presentation annotation in the place of Content MathML
//! ([`presentation_annotation`]), and for layout numbers the elements whose boxes it reports and
//! expands each `mfenced` ([`resolve_marking`]).

use std::borrow::Cow;
use std::collections::BTreeMap;
use std::rc::Rc;

use crate::limits;
use crate::mathml::{Node, PRESENTATION};
use crate::semantics::{is_markup_annotation, is_presentation_encoding, separators, shown_index};

/// Each attribute passed down, with the elements that take it: what reads an attribute by one of
/// these names on one of these elements gets the default.
///
/// An element missing from a list is one the specification excludes, or one that does not have the
/// attribute (3.3.4): `width`, `height` and `depth` are only `mspace`'s here, `lspace` only `mo`'s,
/// `align` only that of under- and overscripts, and `columnalign` only `mtable`'s. `index`, `src`,
/// `alt`, `actiontype`, `voffset` and `mathbackground` are never passed down, nor is what only
/// `math` has (`display`, `maxwidth`, `overflow`, `altimg`, `alttext` and the like). Nor is
/// `displaystyle` to `mtable`, which is "false" within a table without the attribute (3.5.1.2).
const PASSED_DOWN: &[(&str, &[&str])] = &[
    // Operators.
    ("form", &["mo"]),
    ("fence", &["mo"]),
    ("separator", &["mo"]),
    ("lspace", &["mo"]),
    ("rspace", &["mo"]),
    ("stretchy", &["mo"]),
    ("symmetric", &["mo"]),
    ("minsize", &["mo"]),
    ("maxsize", &["mo"]),
    ("largeop", &["mo"]),
    ("movablelimits", &["mo"]),
    ("accent", &["mo", "mover", "munderover"]),
    ("accentunder", &["munder", "munderover"]),
    // Other tokens and spaces.
    ("lquote", &["ms"]),
    ("rquote", &["ms"]),
    ("width", &["mspace"]),
    ("height", &["mspace"]),
    ("depth", &["mspace"]),
    ("valign", &["mglyph"]),
    // General layout.
    ("linethickness", &["mfrac"]),
    ("numalign", &["mfrac"]),
    ("denomalign", &["mfrac"]),
    ("bevelled", &["mfrac"]),
    ("notation", &["menclose"]),
    ("open", &["mfenced"]),
    ("close", &["mfenced"]),
    ("separators", &["mfenced"]),
    ("selection", &["maction"]),
    // Scripts and limits.
    ("subscriptshift", &["msub", "msubsup", "mmultiscripts"]),
    ("superscriptshift", &["msup", "msubsup", "mmultiscripts"]),
    ("align", &["munder", "mover", "munderover"]),
    // Tables.
    ("columnalign", &["mtable"]),
    ("alignmentscope", &["mtable"]),
    ("columnwidth", &["mtable"]),
    ("rowspacing", &["mtable"]),
    ("columnspacing", &["mtable"]),
    ("rowlines", &["mtable"]),
    ("columnlines", &["mtable"]),
    ("frame", &["mtable"]),
    ("framespacing", &["mtable"]),
    ("equalrows", &["mtable"]),
    ("equalcolumns", &["mtable"]),
    ("side", &["mtable"]),
    ("minlabelspacing", &["mtable"]),
    ("rowspan", &["mtd"]),
    ("columnspan", &["mtd"]),
    ("edge", &["malignmark"]),
    // Elementary math. An `mscarry` takes its `location` and `crossout` from its `mscarries`.
    ("stackalign", &["mstack", "mlongdiv"]),
    ("charalign", &["mstack", "mlongdiv"]),
    ("charspacing", &["mstack", "mlongdiv"]),
    ("longdivstyle", &["mlongdiv"]),
    ("position", &["msgroup", "msrow", "mscarries", "msline"]),
    ("shift", &["msgroup"]),
    ("location", &["mscarries"]),
    ("crossout", &["mscarries"]),
    ("length", &["msline"]),
    ("leftoverhang", &["msline"]),
    ("rightoverhang", &["msline"]),
    ("mslinethickness", &["msline"]),
];

/// Before the name of an operator's attribute on an `mfenced`, which has no operators of its own
/// until it is expanded: no XML attribute name has a space.
pub(crate) const FOR_FENCES: &str = " mo ";

/// The attribute that numbers a marked element, one with an `id` or an `href`, in document order.
/// Layout copies elements as it goes, and a copy keeps its number. No XML attribute name has a space.
pub(crate) const ELEMENT: &str = " element";

/// What a marked element is known by.
#[derive(Clone, PartialEq, Eq, Debug, Default)]
pub(crate) struct Marked {
    /// Its `id`, unless it has none or an empty one.
    pub id: Option<String>,
    /// Its `href`, likewise.
    pub href: Option<String>,
}

impl Marked {
    fn of(node: &Node) -> Option<Marked> {
        let value = |name: &str| node.attributes.get(name).filter(|value| !value.is_empty()).cloned();
        is_marked(node).then(|| Marked { id: value("id"), href: value("href") })
    }
}

fn is_marked(node: &Node) -> bool {
    ["id", "href"].iter().any(|name| node.attributes.get(*name).is_some_and(|value| !value.is_empty()))
}

/// What the elements around one set, by place in [`PASSED_DOWN`].
type Scope<'a> = Rc<BTreeMap<usize, &'a str>>;

/// The tree with the defaults in place, and whether all of them are.
pub(crate) struct Resolved<'a> {
    pub root: Cow<'a, Node>,
    /// The names and values passed down, counted at every element that takes them, came to more
    /// than [`limits::MARKUP_BYTES`]: the elements past that have none.
    pub truncated: bool,
    /// The marked elements, in document order, when they were asked for: each has its place here as
    /// its [`ELEMENT`].
    pub marked: Vec<Marked>,
}

fn sets_defaults(node: &Node) -> bool {
    matches!(node.name.as_str(), "math" | "mstyle") && node.attributes.keys().any(|name| PASSED_DOWN.iter().any(|(passed, _)| passed == name))
}

/// The annotation that is drawn and read for a `semantics` whose child is no Presentation MathML: its
/// first `annotation-xml` that says it is, and holds some (MathML 3, 5.1.3).
fn presentation_annotation(node: &Node) -> Option<usize> {
    if node.name != "semantics" || PRESENTATION.contains(&node.children[shown_index(node)?].name.as_str()) {
        return None;
    }
    node.children.iter().position(|child| {
        is_markup_annotation(&child.name) && !child.children.is_empty() && child.attributes.get("encoding").is_some_and(|encoding| is_presentation_encoding(encoding))
    })
}

/// `root` with the defaults of its `math` and `mstyle` elements on the elements that take them, and
/// each [`presentation_annotation`] as the `mrow` that its `semantics` shows: a copy when there are
/// any, made without recursion, however deep a host nests its nodes.
pub(crate) fn resolve(root: &Node) -> Resolved<'_> {
    resolved(root, false)
}

/// As [`resolve`], with each marked element numbered and the children of each `mfenced` those of the
/// row it abbreviates: a copy when there are any. Layout then finds what is in an `mfenced` in the
/// formula itself each time it lays it out, and can keep what it learns of it.
pub(crate) fn resolve_marking(root: &Node) -> Resolved<'_> {
    resolved(root, true)
}

fn resolved(root: &Node, marking: bool) -> Resolved<'_> {
    let mut pending = vec![root];
    loop {
        match pending.pop() {
            None => return Resolved { root: Cow::Borrowed(root), truncated: false, marked: Vec::new() },
            Some(node) if sets_defaults(node) || presentation_annotation(node).is_some() || marking && (is_marked(node) || node.name == "mfenced") => break,
            Some(node) => pending.extend(&node.children),
        }
    }
    let mut budget = limits::MARKUP_BYTES;
    let mut truncated = false;
    let mut marked = Vec::new();
    let mut copy = |node: &Node, scope: &Scope| {
        let mut result = Node::new(node.name.clone()).with_text(node.text.clone());
        result.attributes = node.attributes.clone();
        result.token_text_offset = node.token_text_offset;
        // Elements are copied in document order.
        if let Some(element) = Marked::of(node).filter(|_| marking) {
            result.attributes.insert(ELEMENT.to_string(), marked.len().to_string());
            marked.push(element);
        }
        for (&place, &value) in scope.iter() {
            let (name, elements) = PASSED_DOWN[place];
            let name = if elements.contains(&node.name.as_str()) {
                // Only an image is raised by `valign`; one on a font's glyph would hide it.
                if node.name == "mglyph" && !node.attributes.contains_key("src") {
                    continue;
                }
                name.to_string()
            } else if node.name == "mfenced" && elements.contains(&"mo") {
                format!("{FOR_FENCES}{name}")
            } else {
                continue;
            };
            if result.attributes.contains_key(&name) {
                continue;
            }
            match budget.checked_sub(name.len() + value.len()) {
                Some(left) => {
                    budget = left;
                    result.attributes.insert(name, value.to_string());
                }
                None => truncated = true,
            }
        }
        result
    };
    // The scope within `node`, which is its parent's own unless it sets something.
    fn within<'a>(node: &'a Node, outer: &Scope<'a>) -> Scope<'a> {
        let mut scope = outer.clone();
        if sets_defaults(node) {
            let own = Rc::make_mut(&mut scope);
            for (place, (name, _)) in PASSED_DOWN.iter().enumerate() {
                if let Some(value) = node.attributes.get(*name) {
                    own.insert(place, value);
                }
            }
        }
        scope
    }
    let outer = Scope::default();
    // Each element whose children are being copied: its copy, those left, and its scope.
    let mut open = vec![(copy(root, &outer), root.children.iter(), within(root, &outer))];
    let result = loop {
        let (_, children, scope) = open.last_mut().expect("the root is open until it returns");
        if let Some(child) = children.next() {
            let entry = (copy(child, scope), child.children.iter(), within(child, scope));
            open.push(entry);
        } else {
            let (mut done, ..) = open.pop().expect("an element is open");
            if let Some(index) = presentation_annotation(&done) {
                let mut shown = done.children.swap_remove(index);
                shown.name = "mrow".to_string();
                done.children = vec![shown];
            }
            if marking && done.name == "mfenced" {
                let children = std::mem::take(&mut done.children);
                done.children = fenced(&done, children);
            }
            match open.last_mut() {
                Some((parent, ..)) => parent.children.push(done),
                None => break done,
            }
        }
    };
    Resolved { root: Cow::Owned(result), truncated, marked }
}

/// The row that `node`, an `mfenced`, abbreviates (MathML 3, 3.3.8), with `children` as its own.
fn fenced(node: &Node, children: Vec<Node>) -> Vec<Node> {
    let open = node.attributes.get("open").map_or("(", String::as_str);
    let close = node.attributes.get("close").map_or(")", String::as_str);
    let separators = separators(node.attributes.get("separators").map_or(",", String::as_str));
    // The defaults an enclosing `mstyle` sets for operators, under the generated ones' own.
    let operator = |mut operator: Node| {
        for (name, value) in &node.attributes {
            if let Some(name) = name.strip_prefix(FOR_FENCES) {
                operator.attributes.entry(name.to_string()).or_insert_with(|| value.clone());
            }
        }
        operator
    };
    let mut inner = Vec::new();
    for (index, child) in children.into_iter().enumerate() {
        if index > 0 && !separators.is_empty() {
            let separator = separators[(index - 1).min(separators.len() - 1)];
            inner.push(operator(Node::new("mo").with_attribute("separator", "true").with_text(separator.to_string())));
        }
        inner.push(child);
    }
    let mut row = Vec::new();
    if !open.is_empty() {
        row.push(operator(Node::new("mo").with_attribute("fence", "true").with_attribute("form", "prefix").with_text(open)));
    }
    if inner.len() == 1 {
        row.extend(inner);
    } else {
        row.push(Node::new("mrow").with_children(inner));
    }
    if !close.is_empty() {
        row.push(operator(Node::new("mo").with_attribute("fence", "true").with_attribute("form", "postfix").with_text(close)));
    }
    row
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mathml::parse;

    #[test]
    fn a_formula_with_no_marked_element_is_read_and_not_copied() {
        for markup in ["<math><mi>x</mi><mo>+</mo><mn>1</mn></math>", "<math><mi id=''>x</mi><mo href=''>+</mo></math>"] {
            let root = parse(markup.as_bytes()).unwrap();
            let resolved = resolve_marking(&root);
            assert!(matches!(resolved.root, Cow::Borrowed(_)) && resolved.marked.is_empty(), "{markup}");
        }
    }

    /// Layout has the row an `mfenced` abbreviates, in one another too; speech reads the element as it is.
    #[test]
    fn layout_has_each_mfenced_as_its_row() {
        let root = parse(b"<math><mfenced open='['><mi>x</mi><mfenced separators=''><mi>y</mi><mi>z</mi></mfenced></mfenced></math>").unwrap();
        let written = |root: &Node| {
            let (mut text, mut pending) = (String::new(), vec![root]);
            while let Some(node) = pending.pop() {
                text.push_str(&node.text);
                pending.extend(node.children.iter().rev());
            }
            text
        };
        assert_eq!(written(&resolve_marking(&root).root), "[x,(yz))");
        assert_eq!(written(&resolve(&root).root), "xyz");
    }

    #[test]
    fn marked_elements_are_numbered_in_document_order() {
        let root = parse(b"<math id='m'><mfrac href='#f'><mi id='x' href='#x'>x</mi><mn>2</mn></mfrac><mo id='plus'>+</mo></math>").unwrap();
        let resolved = resolve_marking(&root);
        let marked = |id: Option<&str>, href: Option<&str>| Marked { id: id.map(str::to_string), href: href.map(str::to_string) };
        assert_eq!(resolved.marked, [marked(Some("m"), None), marked(None, Some("#f")), marked(Some("x"), Some("#x")), marked(Some("plus"), None)]);
        let mut numbers = Vec::new();
        let mut pending = vec![&*resolved.root];
        while let Some(node) = pending.pop() {
            numbers.push((node.name.clone(), node.attributes.get(ELEMENT).cloned()));
            pending.extend(node.children.iter().rev());
        }
        let number = |name: &str, number: Option<&str>| (name.to_string(), number.map(str::to_string));
        assert_eq!(numbers, [number("math", Some("0")), number("mfrac", Some("1")), number("mi", Some("2")), number("mn", None), number("mo", Some("3"))]);
        // Without marking, the same formula is left as it is.
        assert!(matches!(resolve(&root).root, Cow::Borrowed(_)));
    }
}
