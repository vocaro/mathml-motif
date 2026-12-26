//! A host's tree that goes through `MMLTree`: what the tree keeps of it, within which bounds, and that
//! the library draws and reads what is kept as it does the whole tree.

use std::ptr::{null, null_mut};
use std::rc::Rc;

use math_motif::mathml::{Node, parse};
use math_motif::semantics::{is_annotation, is_markup_annotation, is_presentation_encoding, is_silent};
use math_motif_c::common::*;
use math_motif_c::font::*;
use math_motif_c::layout::*;
use math_motif_c::limits::*;
use math_motif_c::node::*;
use math_motif_c::speech::*;
use math_motif_c::tree::*;
use serde_json::Value;

#[path = "../../core/tests/common/mod.rs"]
mod common;

fn string(text: &str) -> MMLString {
    MMLString { data: text.as_ptr().cast(), length: text.len() }
}

fn text(string: MMLString) -> String {
    if string.length == 0 {
        return String::new();
    }
    String::from_utf8(unsafe { std::slice::from_raw_parts(string.data.cast(), string.length) }.to_vec()).unwrap()
}

/// A node of a host's tree. Its children may be under other parents too.
struct Host {
    name: String,
    attributes: Vec<(String, String)>,
    text: String,
    /// Where an `malignmark` stands in its token's text, in the host's units.
    offset: Option<i64>,
    children: Vec<Rc<Host>>,
}

impl Drop for Host {
    /// Releases the tree with a list and not a call for each level, as a host's tree may be deeper
    /// than a thread has stack for.
    fn drop(&mut self) {
        let mut released = std::mem::take(&mut self.children);
        while let Some(node) = released.pop() {
            // A node that is under other parents too stays until the last of them lets go of it.
            if let Some(mut node) = Rc::into_inner(node) {
                released.append(&mut node.children);
            }
        }
    }
}

impl Host {
    fn of_parts(name: &str, attributes: &[(&str, &str)], text: &str, offset: Option<i64>, children: Vec<Rc<Host>>) -> Rc<Host> {
        let attributes = attributes.iter().map(|&(name, value)| (name.to_string(), value.to_string())).collect();
        Rc::new(Host { name: name.into(), attributes, text: text.into(), offset, children })
    }

    fn new(name: &str, children: Vec<Rc<Host>>) -> Rc<Host> {
        Host::of_parts(name, &[], "", None, children)
    }

    fn token(name: &str, text: &str) -> Rc<Host> {
        Host::of_parts(name, &[], text, None, vec![])
    }

    fn with(name: &str, attributes: &[(&str, &str)], children: Vec<Rc<Host>>) -> Rc<Host> {
        Host::of_parts(name, attributes, "", None, children)
    }

    /// The host's tree for a tree of the core's, with offsets in bytes.
    fn of(node: &Node) -> Rc<Host> {
        Rc::new(Host {
            name: node.name.clone(),
            attributes: node.attributes.iter().map(|(name, value)| (name.clone(), value.clone())).collect(),
            text: node.text.clone(),
            offset: node.token_text_offset.map(|offset| offset as i64),
            children: node.children.iter().map(Host::of).collect(),
        })
    }
}

/// The units of a host's offsets.
#[derive(Clone, Copy)]
enum Units {
    Utf8,
    Utf16,
}

/// Hands `root` over as a binding does: one loop, and no rule about what the library has a use for.
fn handed(root: &Host, units: Units) -> *mut MMLTree {
    unsafe fn opens(tree: *mut MMLTree, node: &Host, units: Units) -> bool {
        unsafe {
            if !mml_tree_open(tree, string(&node.name)) {
                return false;
            }
            for (name, value) in &node.attributes {
                mml_tree_set_attribute(tree, string(name), string(value));
            }
            if !node.text.is_empty() {
                mml_tree_set_text(tree, string(&node.text));
            }
            match (node.offset, units) {
                (Some(offset), Units::Utf8) => mml_tree_set_token_text_offset(tree, offset),
                (Some(offset), Units::Utf16) => mml_tree_set_token_text_offset_utf16(tree, offset),
                (None, _) => {}
            }
            true
        }
    }
    unsafe {
        let tree = mml_tree_new();
        let mut open: Vec<(&Host, usize)> = Vec::new();
        if opens(tree, root, units) {
            open.push((root, 0));
        }
        while let Some(&mut (node, ref mut next)) = open.last_mut() {
            if *next < node.children.len() && mml_tree_wants_child(tree) {
                let child: &Host = &node.children[*next];
                *next += 1;
                if opens(tree, child, units) {
                    open.push((child, 0));
                }
            } else {
                mml_tree_close(tree);
                open.pop();
            }
        }
        tree
    }
}

/// `node` read as a C host reads one.
fn copied(node: *const MMLNode) -> Node {
    unsafe extern "C" fn attribute(context: *mut std::ffi::c_void, name: MMLString, value: MMLString) {
        unsafe { &mut *context.cast::<Node>() }.attributes.insert(text(name), text(value));
    }
    unsafe {
        let mut result = Node::new(text(mml_node_name(node))).with_text(text(mml_node_text(node)));
        result.token_text_offset = usize::try_from(mml_node_token_text_offset(node)).ok();
        mml_node_each_attribute(node, (&raw mut result).cast(), Some(attribute));
        result.children = (0..mml_node_child_count(node)).map(|index| copied(mml_node_child(node, index))).collect();
        result
    }
}

/// What a tree has of `root`, whether that is all the library has a use for, and its image sources.
fn taken(root: &Host, units: Units) -> (Node, bool, Vec<String>) {
    let tree = handed(root, units);
    unsafe {
        let sources = (0..mml_tree_source_count(tree)).map(|index| text(mml_tree_source(tree, index))).collect();
        let result = (copied(mml_tree_node(tree)), mml_tree_is_whole(tree), sources);
        mml_tree_free(tree);
        result
    }
}

fn kept_of(root: &Host) -> Node {
    let (node, is_whole, _) = taken(root, Units::Utf8);
    assert!(is_whole);
    node
}

/// How many elements `node` has.
fn size(node: &Node) -> usize {
    1 + node.children.iter().map(size).sum::<usize>()
}

/// How many elements deep `node` is.
fn depth(node: &Node) -> usize {
    1 + node.children.iter().map(depth).max().unwrap_or(0)
}

/// The rules of the core about what it draws and reads of a tree, written out apart from the tree that
/// applies them, and without its bounds.
fn used(node: &Node) -> Node {
    let is_presentation =
        |node: &Node| is_markup_annotation(&node.name) && !node.children.is_empty() && node.attributes.get("encoding").is_some_and(|encoding| is_presentation_encoding(encoding));
    if is_silent(&node.name) && !is_presentation(node) {
        return Node::new(&node.name);
    }
    let shown = node.children.iter().position(|child| !is_annotation(&child.name)).filter(|_| node.name == "semantics");
    let children = match shown {
        Some(shown) => node.children[..=shown].iter().chain(node.children[shown + 1..].iter().find(|child| is_presentation(child))).map(used).collect(),
        None => node.children.iter().map(used).collect(),
    };
    Node { name: node.name.clone(), attributes: node.attributes.clone(), text: node.text.clone(), token_text_offset: node.token_text_offset, children }
}

/// The formulas of the core's speech fixture, and some with what the fixture's do not have.
fn formulas() -> Vec<Node> {
    fn tree(value: &Value) -> Node {
        let mut node = Node::new(value["name"].as_str().unwrap()).with_text(value["text"].as_str().unwrap_or(""));
        for (name, value) in value["attributes"].as_object().into_iter().flatten() {
            node.attributes.insert(name.clone(), value.as_str().unwrap().to_string());
        }
        node.children = value["children"].as_array().into_iter().flatten().map(tree).collect();
        node
    }
    let fixture = std::fs::read_to_string(common::repository().join("tests/fixtures/core/swift-speech.jsonl")).unwrap();
    // The deepest are past what serde_json reads; the core's own test has them.
    let mut trees: Vec<Node> = fixture.lines().filter_map(|line| serde_json::from_str::<Value>(line).ok()).map(|case| tree(&case["tree"])).collect();
    assert!(trees.len() > 500, "{}", trees.len());
    let presentation = "<annotation-xml encoding='MathML-Presentation'><mi id='p'>p</mi><mn>2</mn></annotation-xml>";
    let content = "<annotation-xml encoding='MathML-Content' cd='arith1'><apply><plus/><ci>a</ci><ci>b</ci></apply></annotation-xml>";
    let text = "<annotation encoding='application/x-tex' id='t'>a+b</annotation>";
    for markup in [
        format!("<math><semantics><mi>a</mi>{text}{content}{presentation}</semantics></math>"),
        format!("<math><semantics>{text}{presentation}<ci>a</ci>{content}{presentation}{presentation}<mi>z</mi></semantics></math>"),
        format!("<math><semantics><ci>a</ci>{text}<annotation-xml encoding='MathML-Presentation'/>{content}{presentation}</semantics></math>"),
        format!("<math><semantics><apply><plus/><ci>a</ci></apply>{content}</semantics><mo>+</mo><semantics>{text}{content}</semantics><semantics/></math>"),
        format!("<math><mrow>{presentation}{content}{text}</mrow><semantics><semantics><ci>a</ci>{presentation}</semantics>{text}</semantics></math>"),
        format!("<math><semantics><ci>a</ci><annotation-xml encoding=' application/MATHML-presentation+xml\n'><mfrac><mi>a</mi>{presentation}</mfrac></annotation-xml></semantics></math>"),
        "<math><mmultiscripts><mi>a</mi><none id='n'>x</none><mn>1</mn><mprescripts id='m'><mi>b</mi></mprescripts><mn>2</mn><none/></mmultiscripts></math>".to_string(),
        "<math><mtext>a<mglyph src='one' alt='1'/>b<mglyph src='two'/><mglyph src='one'/><mglyph src=''/><mglyph/></mtext><mi src='three'>c</mi></math>".to_string(),
        "<math><maction actiontype='toggle' selection='2'><mi>a</mi><mfrac><mn>1</mn><mn>2</mn></mfrac><mi>c</mi></maction></math>".to_string(),
        "<math><mtext>a\u{1F600}b<malignmark/>é</mtext><mo>=</mo><mi>x<malignmark edge='right'/></mi></math>".to_string(),
    ] {
        trees.push(parse(markup.as_bytes()).unwrap());
    }
    trees
}

/// The fonts of the tests: STIX Two Math where it is installed, then the project's test font.
fn fonts() -> *mut MMLFonts {
    let stix = common::system_font("Supplemental/STIXTwoMath.otf");
    let test = common::repository().join("tests/fixtures/ExternalFixtures/fonts/MathMLBidiTest.ttf");
    let faces: Vec<*const MMLFace> = stix
        .into_iter()
        .chain([test])
        .map(|path| {
            let bytes = std::fs::read(path).unwrap();
            let data = MMLFontData { bytes: bytes.as_ptr(), length: bytes.len(), release: None, ink: None, outline: None, context: null_mut() };
            let face = unsafe { mml_face_new(data, 0, null(), 0) };
            assert!(!face.is_null());
            face
        })
        .collect();
    let fonts = unsafe { mml_fonts_new(faces.as_ptr(), faces.len(), null()) };
    faces.iter().for_each(|&face| unsafe { mml_face_release(face) });
    fonts
}

/// What comes of laying `node` out, and the numbers of the layout.
fn laid_out(node: *const MMLNode, fonts: *const MMLFonts) -> (MMLStatus, String) {
    use std::fmt::Write;
    let images = [mml_image(string("one"), 20.0, 10.0), mml_image(string("two"), 8.0, 9.0)];
    let style = MMLStyle { display: true, images: images.as_ptr(), image_count: images.len(), ..mml_style(17.0) };
    let mut layout = null_mut();
    let status = unsafe { mml_layout_new(node, fonts, &style, f64::INFINITY, f64::NAN, &mut layout, null_mut()) };
    let mut numbers = String::new();
    unsafe {
        if !layout.is_null() {
            write!(numbers, "{:?}", mml_layout_metrics(layout)).unwrap();
        }
        for index in 0..mml_layout_row_count(layout) {
            let mut count = 0;
            let commands = mml_layout_commands(layout, index, &mut count);
            for command in if count == 0 { &[] } else { std::slice::from_raw_parts(commands, count) } {
                write!(numbers, " {:?} {:?}", command.kind, command.origin).unwrap();
            }
            let elements = mml_layout_elements(layout, index, &mut count);
            for element in if count == 0 { &[] } else { std::slice::from_raw_parts(elements, count) } {
                write!(numbers, " {} {} {:?}", text(element.id), text(element.href), element.frame).unwrap();
            }
        }
        mml_layout_free(layout);
    }
    (status, numbers)
}

/// `node` read aloud in English.
fn reading(node: *const MMLNode) -> String {
    let reading = unsafe { mml_node_read(node, string("en"), null(), null_mut()) };
    assert!(!reading.is_null());
    let result = text(unsafe { mml_text_string(reading) });
    unsafe { mml_text_free(reading) };
    result
}

/// `node` built as a C host builds one that it does not hand over through a tree.
fn built(node: &Node) -> *mut MMLNode {
    unsafe {
        let result = mml_node_new(string(&node.name));
        for (name, value) in &node.attributes {
            mml_node_set_attribute(result, string(name), string(value));
        }
        mml_node_set_text(result, string(&node.text));
        mml_node_set_token_text_offset(result, node.token_text_offset.map_or(-1, |offset| offset as i64));
        for child in &node.children {
            mml_node_add_child(result, built(child));
        }
        result
    }
}

/// Adds the `src` of each `mglyph` of `node` that `sources` does not have, in document order.
/// Where the children of `token` stand in its text, in UTF-16 units.
fn places_in_units(token: *const MMLNode) -> Vec<i64> {
    unsafe {
        let mut places = vec![i64::MIN; mml_node_child_count(token)];
        assert_eq!(mml_node_child_token_text_offsets_utf16(token, places.as_mut_ptr(), places.len()), places.len());
        places
    }
}

fn add_sources(node: &Node, sources: &mut Vec<String>) {
    if let Some(source) = node.attributes.get("src").filter(|source| node.name == "mglyph" && !source.is_empty() && !sources.contains(source)) {
        sources.push(source.clone());
    }
    node.children.iter().for_each(|child| add_sources(child, sources));
}

#[test]
fn a_tree_keeps_what_the_library_has_a_use_for() {
    let (mut left_out, mut with_images) = (0, 0);
    for formula in formulas() {
        let (kept, is_whole, sources) = taken(&Host::of(&formula), Units::Utf8);
        assert!(is_whole);
        assert_eq!(kept, used(&formula));
        let mut expected = Vec::new();
        add_sources(&kept, &mut expected);
        assert_eq!(sources, expected);
        left_out += usize::from(kept != formula);
        with_images += usize::from(!sources.is_empty());
    }
    assert!(left_out >= 8 && with_images >= 8, "{left_out} {with_images}");
}

#[test]
fn what_a_tree_leaves_out_is_neither_drawn_nor_read() {
    let fonts = fonts();
    let (mut drawn, mut refused) = (0, 0);
    for formula in formulas() {
        let (tree, whole) = (handed(&Host::of(&formula), Units::Utf8), built(&formula));
        unsafe {
            let kept = mml_tree_node(tree);
            let layout = laid_out(kept, fonts);
            assert_eq!(layout, laid_out(whole, fonts));
            if layout.0 == MMLStatus::Ok { drawn += 1 } else { refused += 1 }
            assert_eq!(reading(kept), reading(whole));
            mml_node_free(whole);
            mml_tree_free(tree);
        }
    }
    assert!(drawn > 500 && refused > 0, "{drawn} {refused}");
    unsafe { mml_fonts_free(fonts) };
}

#[test]
fn an_annotation_is_kept_when_it_may_be_drawn() {
    let mn = || Host::token("mn", "1");
    let annotation = |encoding: &str, children: Vec<Rc<Host>>| Host::with("annotation-xml", &[("encoding", encoding), ("id", "a")], children);
    let kept = |encoding: &str, children: Vec<Node>| {
        let mut node = Node::new("annotation-xml").with_children(children);
        node.attributes = [("encoding".to_string(), encoding.to_string()), ("id".to_string(), "a".to_string())].into();
        node
    };
    let one = || Node::new("mn").with_text("1");
    let bare = || Node::new("annotation-xml");

    // The encoding is compared without its case and without the white space around it.
    for encoding in ["MathML-Presentation", "application/mathml-presentation+xml", " \t\r\nmathml-PRESENTATION\u{a0}\u{2003}", "\u{85}APPLICATION/MATHML-PRESENTATION+XML\u{c}"] {
        let root = Host::new("mrow", vec![annotation(encoding, vec![mn()])]);
        assert_eq!(kept_of(&root), Node::new("mrow").with_children(vec![kept(encoding, vec![one()])]), "{encoding:?}");
    }
    for encoding in ["", "MathML-Content", "MathML Presentation", "MathML-Presentation;", "x MathML-Presentation", "application/mathml+xml"] {
        let root = Host::new("mrow", vec![annotation(encoding, vec![mn()])]);
        assert_eq!(kept_of(&root), Node::new("mrow").with_children(vec![bare()]), "{encoding:?}");
    }
    // One that holds nothing is not drawn, and one without the attribute is not looked into.
    let root = Host::new("mrow", vec![annotation("MathML-Presentation", vec![]), Host::new("annotation-xml", vec![mn()]), Host::with("annotation", &[("encoding", "MathML-Presentation")], vec![mn()])]);
    assert_eq!(kept_of(&root), Node::new("mrow").with_children(vec![bare(), bare(), Node::new("annotation")]));
    // The root may be one.
    assert_eq!(kept_of(&annotation("MathML-Presentation", vec![mn()])), kept("MathML-Presentation", vec![one()]));
    assert_eq!(kept_of(&annotation("MathML-Content", vec![mn()])), bare());
    assert_eq!(kept_of(&Host::with("none", &[("id", "a")], vec![mn()])), Node::new("none"));

    // After the child that stands for a `semantics`, the first that may be drawn is kept, and nothing else.
    let content = || annotation("MathML-Content", vec![mn()]);
    let presentation = |text: &str| annotation("MathML-Presentation", vec![Host::token("mi", text)]);
    let shown = |text: &str| kept("MathML-Presentation", vec![Node::new("mi").with_text(text)]);
    let ci = || Host::token("ci", "x");
    let root = Host::new(
        "semantics",
        vec![content(), presentation("before"), Host::token("annotation", "tex"), ci(), content(), Host::token("annotation", "tex"), mn(), annotation("MathML-Presentation", vec![]), presentation("first"), presentation("second"), mn()],
    );
    let expected = vec![bare(), shown("before"), Node::new("annotation"), Node::new("ci").with_text("x"), shown("first")];
    assert_eq!(kept_of(&root), Node::new("semantics").with_children(expected));
    // Without such a child, every annotation is kept as it is elsewhere.
    let root = Host::new("semantics", vec![content(), presentation("a"), presentation("b")]);
    assert_eq!(kept_of(&root), Node::new("semantics").with_children(vec![bare(), shown("a"), shown("b")]));
}

#[test]
fn image_sources_are_listed_once_and_in_order() {
    let glyph = |source: &str| Host::with("mglyph", &[("alt", "x"), ("src", source)], vec![]);
    let hidden = Host::with("annotation-xml", &[("encoding", "MathML-Content")], vec![glyph("hidden")]);
    let shown = Host::with("annotation-xml", &[("encoding", "MathML-Presentation")], vec![glyph("shown")]);
    let root = Host::new(
        "math",
        vec![
            Host::new("mtext", vec![glyph("b"), glyph("a"), glyph(""), glyph("b")]),
            Host::with("mi", &[("src", "no image")], vec![]),
            Host::new("none", vec![glyph("silent")]),
            Host::new("semantics", vec![Host::new("mrow", vec![glyph("c")]), hidden, shown, glyph("after")]),
            glyph("a"),
        ],
    );
    let (kept, is_whole, sources) = taken(&root, Units::Utf8);
    assert!(is_whole);
    assert_eq!(sources, ["b", "a", "c", "shown"]);
    assert_eq!(size(&kept), 14);
}

#[test]
fn a_mark_is_placed_in_either_unit() {
    // One, four, one and two bytes, and one, two, one and one units.
    let token = "a\u{1F600}b\u{e9}";
    let mark = |offset| Host::of_parts("malignmark", &[], "", offset, vec![]);
    let places = |units, offsets: &[i64]| {
        let root = Host::of_parts("mtext", &[], token, None, offsets.iter().map(|&offset| mark(Some(offset))).collect());
        let tree = handed(&root, units);
        let places: Vec<(i64, i64)> = unsafe {
            let token = mml_tree_node(tree);
            places_in_units(token).into_iter().enumerate().map(|(index, units)| (mml_node_token_text_offset(mml_node_child(token, index)), units)).collect()
        };
        unsafe { mml_tree_free(tree) };
        places
    };
    let offsets = [i64::MIN, -1, 0, 1, 2, 3, 4, 5, 6, 7, 8, 9, i64::MAX];
    // Inside a character, before it, and no further than the text.
    let bytes = [0, 0, 0, 1, 1, 1, 1, 5, 6, 6, 8, 8, 8];
    let units = [0, 0, 0, 1, 1, 1, 1, 3, 4, 4, 5, 5, 5];
    assert_eq!(places(Units::Utf8, &offsets), bytes.into_iter().zip(units).collect::<Vec<_>>());
    let bytes = [0, 0, 0, 1, 1, 5, 6, 8, 8, 8, 8, 8, 8];
    let units = [0, 0, 0, 1, 1, 3, 4, 5, 5, 5, 5, 5, 5];
    assert_eq!(places(Units::Utf16, &offsets), bytes.into_iter().zip(units).collect::<Vec<_>>());

    // A mark without a place stands after the text, and the root is in no text.
    let root = Host::of_parts("mi", &[], "ab", Some(1), vec![mark(None)]);
    let (kept, ..) = taken(&root, Units::Utf16);
    assert_eq!((kept.token_text_offset, kept.children[0].token_text_offset), (Some(0), None));
    // A child without a place has none in units, and a place past the text is read within it. No
    // more is written than there is room for, or than there are children.
    unsafe {
        let token = mml_node_new(string("mi"));
        mml_node_set_text(token, string("\u{1F600}"));
        for offset in [None, Some(0), Some(2), Some(4), Some(9)] {
            let mark = mml_node_new(string("malignmark"));
            if let Some(offset) = offset {
                mml_node_set_token_text_offset(mark, offset);
            }
            mml_node_add_child(token, mark);
        }
        assert_eq!(places_in_units(token), [-1, 0, 0, 2, 2]);
        let mut places = [7i64; 7];
        assert_eq!((mml_node_child_token_text_offsets_utf16(token, places.as_mut_ptr(), 2), places), (2, [-1, 0, 7, 7, 7, 7, 7]));
        assert_eq!((mml_node_child_token_text_offsets_utf16(token, places.as_mut_ptr(), 7), places), (5, [-1, 0, 0, 2, 2, 7, 7]));
        assert_eq!(mml_node_child_token_text_offsets_utf16(null(), places.as_mut_ptr(), 7), 0);
        assert_eq!(mml_node_child_token_text_offsets_utf16(token, null_mut(), 7), 0);
        mml_node_free(token);
    }
}

#[test]
fn a_mark_is_placed_alike_anywhere_in_a_long_text() {
    // Characters of one to four bytes, the last of two units, in texts of several steps of the index
    // that a place is found from: with a character of two units between two of one, a step falls
    // inside a pair. The marks are in no order.
    for pattern in ["a", "\u{e9}", "\u{4e2d}", "\u{1F600}", "a\u{1F600}", "\u{e9}\u{1F600}\u{4e2d}a"] {
        let text = pattern.repeat(900);
        // Each place a mark may have: the start of a character or the end of the text, in bytes and in units.
        let mut starts = Vec::new();
        let mut before = 0;
        for (start, character) in text.char_indices() {
            starts.push((start, before));
            before += character.len_utf16();
        }
        starts.push((text.len(), before));
        for (units, count) in [(Units::Utf16, before + 3), (Units::Utf8, text.len() + 3)] {
            let offsets: Vec<usize> = (0..count).map(|index| index * 7919 % count).collect();
            let marks = offsets.iter().map(|&offset| Host::of_parts("malignmark", &[], "", Some(offset as i64), vec![])).collect();
            let root = Host::of_parts("mtext", &[], &text, None, marks);
            let tree = handed(&root, units);
            let places: Vec<(usize, usize)> = unsafe {
                let token = mml_tree_node(tree);
                places_in_units(token).into_iter().enumerate().map(|(index, units)| (mml_node_token_text_offset(mml_node_child(token, index)) as usize, units as usize)).collect()
            };
            unsafe { mml_tree_free(tree) };
            // The last place that is not past the offset, in the offset's own unit.
            let expected: Vec<(usize, usize)> = offsets
                .iter()
                .map(|&offset| {
                    *starts.iter().rfind(|&&(start, before)| if matches!(units, Units::Utf8) { start <= offset } else { before <= offset }).unwrap()
                })
                .collect();
            assert!(places == expected, "{pattern:?} repeated, with places in {}", if matches!(units, Units::Utf8) { "bytes" } else { "UTF-16 units" });
        }
    }
}

#[test]
fn a_tree_takes_no_more_than_its_bounds() {
    let mn = Host::token("mn", "1");
    // The root and each child count.
    let wide = |count: usize| Host::new("mrow", vec![mn.clone(); count]);
    let (kept, is_whole, _) = taken(&wide(MML_LIMIT_TREE_NODES - 1), Units::Utf8);
    assert!(is_whole && size(&kept) == MML_LIMIT_TREE_NODES);
    let (kept, is_whole, _) = taken(&wide(MML_LIMIT_TREE_NODES), Units::Utf8);
    assert!(!is_whole && size(&kept) == MML_LIMIT_TREE_NODES + 1);
    let (kept, is_whole, _) = taken(&wide(3 * MML_LIMIT_TREE_NODES), Units::Utf8);
    assert!(!is_whole && size(&kept) == MML_LIMIT_TREE_NODES + 1);

    // One list of children under many parents: over a million elements, of which the host has 21.
    let mut shared = mn.clone();
    for _ in 0..20 {
        shared = Host::new("mrow", vec![shared.clone(), shared]);
    }
    let (kept, is_whole, _) = taken(&shared, Units::Utf8);
    assert!(!is_whole && size(&kept) == MML_LIMIT_TREE_NODES + 1);

    // The names and the values of the attributes and the text count, in bytes.
    let heavy = |length: usize| {
        let attributes = Host::with("mi", &[("class", &"é".repeat(length / 2)), ("id", &"a".repeat(length % 2))], vec![]);
        Host::new("math", vec![attributes, Host::token("mn", "12"), Host::token("mn", ""), Host::token("mn", "3")])
    };
    let rest = "class".len() + "id".len() + "12".len();
    let (kept, is_whole, _) = taken(&heavy(MML_LIMIT_TREE_BYTES - rest - 1), Units::Utf8);
    assert!(is_whole && size(&kept) == 5);
    // The element with the byte that is one too many is kept, and nothing after it.
    let (kept, is_whole, _) = taken(&heavy(MML_LIMIT_TREE_BYTES - rest), Units::Utf8);
    assert!(!is_whole && size(&kept) == 5 && kept.children[3].text == "3");
    let (kept, is_whole, _) = taken(&heavy(MML_LIMIT_TREE_BYTES - rest + 1), Units::Utf8);
    assert!(!is_whole && size(&kept) == 3 && kept.children[1].text == "12");
    // What the tree does not keep of an element does not count.
    let silent = Host::with("none", &[("class", &"a".repeat(MML_LIMIT_TREE_BYTES))], vec![]);
    let (kept, is_whole, _) = taken(&Host::new("math", vec![silent.clone(), silent, mn.clone()]), Units::Utf8);
    assert!(is_whole && size(&kept) == 4);

    // A tree is as deep as the bound, and no deeper.
    let deep = |levels: usize| (1..levels).fold(mn.clone(), |child, _| Host::new("mrow", vec![child.clone(), Host::new("none", vec![])]));
    for (levels, expected) in [(MML_LIMIT_TREE_DEPTH - 1, MML_LIMIT_TREE_DEPTH - 1), (MML_LIMIT_TREE_DEPTH, MML_LIMIT_TREE_DEPTH), (MML_LIMIT_TREE_DEPTH + 1, MML_LIMIT_TREE_DEPTH), (5000, MML_LIMIT_TREE_DEPTH)] {
        let (kept, is_whole, _) = taken(&deep(levels), Units::Utf8);
        assert!(is_whole);
        assert_eq!((depth(&kept), size(&kept)), (expected, 2 * expected - 1), "{levels}");
    }
}

#[test]
fn the_search_for_an_annotation_is_bounded() {
    let mi = |text: &str| Host::token("mi", text);
    let presentation = |text: &str| Host::with("annotation-xml", &[("encoding", "MathML-Presentation")], vec![mi(text)]);
    let found = |semantics: &Node| semantics.children.get(1).map(|annotation| annotation.children[0].text.clone());

    // How many children are passed over, in the whole tree.
    let passing = |count: usize| {
        let mut children = vec![mi("x")];
        children.extend(vec![Host::token("annotation", "tex"); count]);
        children.push(presentation("found"));
        Host::new("semantics", children)
    };
    let (kept, is_whole, _) = taken(&passing(MML_LIMIT_TREE_NODES), Units::Utf8);
    assert!(is_whole && found(&kept).as_deref() == Some("found"));
    let (kept, is_whole, _) = taken(&passing(MML_LIMIT_TREE_NODES + 1), Units::Utf8);
    assert!(is_whole && found(&kept).is_none());
    let half = passing(MML_LIMIT_TREE_NODES / 2 - 1);
    let (kept, is_whole, _) = taken(&Host::new("math", vec![half.clone(), half.clone(), half]), Units::Utf8);
    assert!(is_whole);
    assert_eq!(kept.children.iter().map(found).collect::<Vec<_>>(), [Some("found".to_string()), Some("found".to_string()), None]);
    // An annotation elsewhere is looked at all the same.
    let (kept, ..) = taken(&Host::new("math", vec![passing(MML_LIMIT_TREE_NODES + 1), presentation("elsewhere")]), Units::Utf8);
    assert_eq!(kept.children[1].children[0].text, "elsewhere");

    // How many bytes the annotations that are not kept have.
    let heavy = Host::with("annotation-xml", &[("encoding", "MathML-Content"), ("class", &"a".repeat(MML_LIMIT_TREE_BYTES / 4))], vec![mi("c")]);
    let weighing = |count: usize| {
        let mut children = vec![mi("x")];
        children.extend(vec![heavy.clone(); count]);
        children.push(presentation("found"));
        Host::new("semantics", children)
    };
    let (kept, is_whole, _) = taken(&weighing(3), Units::Utf8);
    assert!(is_whole && found(&kept).as_deref() == Some("found"));
    let (kept, is_whole, _) = taken(&Host::new("math", vec![weighing(4), presentation("elsewhere"), mi("y")]), Units::Utf8);
    assert!(is_whole && found(&kept.children[0]).is_none());
    assert_eq!((kept.children[1].clone(), kept.children[2].text.as_str()), (Node::new("annotation-xml"), "y"));
}

#[test]
fn text_that_is_not_utf_8_is_taken_with_replacements() {
    unsafe {
        let tree = mml_tree_new();
        let bytes = |bytes: &'static [u8]| MMLString { data: bytes.as_ptr().cast(), length: bytes.len() };
        assert!(mml_tree_open(tree, bytes(b"m\xffi")));
        mml_tree_set_attribute(tree, bytes(b"i\xc3d"), bytes(b"\xf0\x9f"));
        mml_tree_set_text(tree, bytes(b"a\x80b"));
        mml_tree_close(tree);
        let node = copied(mml_tree_node(tree));
        assert_eq!((node.name.as_str(), node.text.as_str(), node.attributes["i\u{fffd}d"].as_str()), ("m\u{fffd}i", "a\u{fffd}b", "\u{fffd}"));
        mml_tree_free(tree);
    }
}

#[test]
fn a_tree_is_handed_over_in_order() {
    unsafe {
        // Nothing is open before the root, and a tree has one root.
        let tree = mml_tree_new();
        assert!(mml_tree_node(tree).is_null() && mml_tree_is_whole(tree) && !mml_tree_wants_child(tree));
        mml_tree_set_attribute(tree, string("id"), string("a"));
        mml_tree_set_text(tree, string("a"));
        mml_tree_set_token_text_offset(tree, 1);
        mml_tree_set_token_text_offset_utf16(tree, 1);
        mml_tree_close(tree);
        assert!(mml_tree_node(tree).is_null());
        assert!(mml_tree_open(tree, string("math")));
        assert!(mml_tree_open(tree, string("mi")));
        mml_tree_set_text(tree, string("x"));
        mml_tree_close(tree);
        // The name of a silent element is all that the tree needs, so it is not open.
        assert!(!mml_tree_open(tree, string("none")));
        mml_tree_set_attribute(tree, string("id"), string("root"));
        assert!(mml_tree_node(tree).is_null(), "the root is open");
        mml_tree_close(tree);
        let root = mml_tree_node(tree);
        assert!(!root.is_null());
        assert!(!mml_tree_open(tree, string("math")) && !mml_tree_wants_child(tree));
        mml_tree_close(tree);
        mml_tree_set_text(tree, string("late"));
        assert_eq!(mml_tree_node(tree), root);
        let mut expected = Node::new("math").with_children(vec![Node::new("mi").with_text("x"), Node::new("none")]);
        expected.attributes.insert("id".into(), "root".into());
        assert_eq!(copied(root), expected);
        mml_tree_free(tree);

        // Without a tree there is nothing to do.
        assert!(!mml_tree_open(null_mut(), string("math")) && !mml_tree_wants_child(null_mut()));
        mml_tree_set_attribute(null_mut(), string("id"), string("a"));
        mml_tree_set_text(null_mut(), string("a"));
        mml_tree_set_token_text_offset(null_mut(), 1);
        mml_tree_set_token_text_offset_utf16(null_mut(), 1);
        mml_tree_close(null_mut());
        assert!(mml_tree_node(null()).is_null() && !mml_tree_is_whole(null()));
        assert!(mml_tree_source_count(null()) == 0 && mml_tree_source(null(), 0).length == 0);
        mml_tree_free(null_mut());

        // A silent root is a tree, and a source past the last is empty.
        let tree = mml_tree_new();
        assert!(!mml_tree_open(tree, string("mprescripts")));
        assert_eq!(copied(mml_tree_node(tree)), Node::new("mprescripts"));
        assert!(mml_tree_source(tree, 0).data.is_null());
        mml_tree_free(tree);
    }
}

/// How many cases `shared-trees.tsv` has. Each binding's test has the same number, so a case that is
/// added or removed changes it in all five.
const TREE_CASES: usize = 15;

/// One line of `shared-trees.tsv`, which the README.md beside it describes.
struct Case {
    id: String,
    lays_out: bool,
    /// What the tree is read as, for a case that says.
    reading: Option<String>,
    tree: Rc<Host>,
}

/// The cases of `shared-trees.tsv`. A line that does not read as one fails with its number.
fn cases() -> Vec<Case> {
    let name = "shared-trees.tsv";
    let file = std::fs::read_to_string(common::repository().join("tests/fixtures/ExternalFixtures/layout").join(name)).unwrap();
    let case = |(index, line): (usize, &str)| {
        let place = format!("{name}:{}", index + 1);
        let fields: Vec<&str> = line.split('\t').collect();
        let [id, outcome, reading, depth, parent, count, leaf, text, repeats, attribute, value, times] = fields[..] else { panic!("{place}: {} fields, not 12", fields.len()) };
        let number = |field: &str| field.parse::<usize>().unwrap_or_else(|_| panic!("{place}: {field:?} is not a count"));
        let lays_out = match outcome {
            "layout" => true,
            "limit" => false,
            _ => panic!("{place}: unknown outcome {outcome:?}"),
        };
        let value = value.repeat(number(times));
        let attributes = if attribute == "-" { vec![] } else { vec![(attribute, value.as_str())] };
        let leaf = Host::of_parts(leaf, &attributes, &text.repeat(number(repeats)), None, vec![]);
        // One leaf, listed as often as the case says.
        let body = Host::new(parent, vec![leaf; number(count)]);
        let tree = Host::new("math", vec![(0..number(depth)).fold(body, |child, _| Host::new("mrow", vec![child]))]);
        Case { id: id.into(), lays_out, reading: (reading != "-").then(|| reading.into()), tree }
    };
    file.lines().enumerate().map(case).collect()
}

/// The trees that the tests of every binding build from their own nodes and lay out: one at each bound
/// on a formula and on a host's tree, and one past it.
#[test]
fn shared_trees_have_their_outcome() {
    let cases = cases();
    assert_eq!(cases.len(), TREE_CASES, "shared-trees.tsv: change the count here and in the four bindings' tests");
    // Ahem, as the Kotlin, C# and C++ tests lay the trees out, and a math font, as the Swift tests do.
    let ahem = {
        let bytes = std::fs::read(common::repository().join("tests/fixtures/ExternalFixtures/fonts/Ahem.ttf")).unwrap();
        let data = MMLFontData { bytes: bytes.as_ptr(), length: bytes.len(), release: None, ink: None, outline: None, context: null_mut() };
        let face = unsafe { mml_face_new(data, 0, null(), 0) };
        let fonts = unsafe { mml_fonts_new(&face, 1, null()) };
        unsafe { mml_face_release(face) };
        fonts
    };
    let math = fonts();
    let style = mml_style(20.0);
    let (mut layouts, mut refusals) = (0, 0);
    for case in &cases {
        for units in [Units::Utf8, Units::Utf16] {
            let tree = handed(&case.tree, units);
            let node = unsafe { mml_tree_node(tree) };
            for fonts in [ahem, math] {
                // A binding refuses a tree that is not whole without laying it out.
                let lays_out = unsafe { mml_tree_is_whole(tree) } && {
                    let mut layout = null_mut();
                    let status = unsafe { mml_layout_new(node, fonts, &style, f64::INFINITY, f64::NAN, &mut layout, null_mut()) };
                    unsafe { mml_layout_free(layout) };
                    assert!(matches!(status, MMLStatus::Ok | MMLStatus::LimitExceeded), "{}: {status:?}", case.id);
                    status == MMLStatus::Ok
                };
                assert_eq!(lays_out, case.lays_out, "{}", case.id);
                if lays_out { layouts += 1 } else { refusals += 1 }
            }
            if let Some(expected) = &case.reading {
                assert_eq!(&reading(node), expected, "{}", case.id);
            }
            unsafe { mml_tree_free(tree) };
        }
    }
    assert!(layouts >= 24 && refusals >= 24, "{layouts} layouts, {refusals} refusals");
    unsafe {
        mml_fonts_free(ahem);
        mml_fonts_free(math);
    }
}
