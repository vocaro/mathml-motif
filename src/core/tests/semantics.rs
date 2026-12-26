//! What `math_motif::semantics` says of an element is what layout and speech do with it. A tree that
//! a host hands over is without what these rules say is neither drawn nor read.

use std::sync::Arc;

use math_motif::Error;
use math_motif::font::{Face, FontStack};
use math_motif::geometry::Rect;
use math_motif::layout::{Style, lines};
use math_motif::mathml::Node;
use math_motif::semantics::{is_annotation, is_markup_annotation, is_presentation_encoding, is_silent};
use math_motif::speech::{Catalog, read};

mod common;

fn fonts() -> FontStack {
    let path = common::repository().join("tests/fixtures/ExternalFixtures/fonts/MathMLBidiTest.ttf");
    FontStack::new(Arc::new(Face::new(Arc::from(std::fs::read(path).unwrap()), 0, &[]).unwrap()))
}

fn token(name: &str, text: &str) -> Node {
    Node::new(name).with_text(text)
}

/// The measures of `root` and the ink of what it draws, or why it is not laid out, and how it is read.
fn drawn_and_read(root: &Node, fonts: &FontStack) -> (Result<([f64; 3], Vec<Option<Rect>>), Error>, String) {
    let layout = lines(root, fonts, &Style::new(20.0), f64::INFINITY, None).map(|layout| ([layout.width, layout.ascent, layout.descent], layout.rows.iter().map(|row| row.content.ink()).collect()));
    (layout, read(root, "en", Catalog::standard()).text)
}

/// An element named `name` with all that an element can hold.
fn full(name: &str) -> Node {
    let mut node = token(name, "text").with_children(vec![Node::new("mfrac").with_children(vec![token("mn", "1"), token("mn", "2")]), token("mtext", "more")]);
    for (name, value) in [("mathcolor", "red"), ("mathsize", "40px"), ("encoding", "MathML-Content"), ("width", "5em"), ("selection", "2")] {
        node.attributes.insert(name.into(), value.into());
    }
    node
}

/// Trees with `element` in each place where an element of its kind has a meaning, and in a row.
fn places(element: &Node) -> Vec<Node> {
    let (a, one) = (token("mi", "a"), token("mn", "1"));
    vec![
        Node::new("math").with_children(vec![a.clone(), element.clone(), one.clone()]),
        Node::new("math").with_children(vec![Node::new("mmultiscripts").with_children(vec![a.clone(), element.clone(), one.clone()])]),
        Node::new("math").with_children(vec![Node::new("mmultiscripts").with_children(vec![a.clone(), one.clone(), one.clone(), element.clone(), one.clone(), one.clone()])]),
        Node::new("math").with_children(vec![Node::new("semantics").with_children(vec![a.clone(), element.clone()])]),
        Node::new("math").with_children(vec![Node::new("semantics").with_children(vec![element.clone(), a, element.clone()]), one]),
    ]
}

#[test]
fn a_silent_element_is_drawn_and_read_as_its_name_alone() {
    let fonts = fonts();
    for name in ["none", "mprescripts", "annotation", "annotation-xml"] {
        assert!(is_silent(name), "{name}");
        assert_eq!(is_annotation(name), name.starts_with("annotation"), "{name}");
        assert_eq!(is_markup_annotation(name), name == "annotation-xml", "{name}");
        for (whole, bare) in places(&full(name)).iter().zip(places(&Node::new(name))) {
            assert_eq!(drawn_and_read(whole, &fonts), drawn_and_read(&bare, &fonts), "{name}");
        }
    }
    // Other elements are drawn and read by what they hold.
    for name in ["mrow", "mphantom", "mpadded", "mtext", "maction", "semantics"] {
        assert!(!is_silent(name) && !is_annotation(name) && !is_markup_annotation(name), "{name}");
        let (whole, bare) = (&places(&full(name))[0], &places(&Node::new(name))[0]);
        assert_ne!(drawn_and_read(whole, &fonts), drawn_and_read(bare, &fonts), "{name}");
    }
}

#[test]
fn an_annotation_of_presentation_markup_stands_for_content_markup() {
    let fonts = fonts();
    let annotated = |encoding: Option<&str>, children: Vec<Node>| {
        let mut annotation = Node::new("annotation-xml").with_children(children);
        annotation.attributes.extend(encoding.map(|encoding| ("encoding".to_string(), encoding.to_string())));
        Node::new("math").with_children(vec![Node::new("semantics").with_children(vec![token("ci", "y"), annotation])])
    };
    let seven = || vec![token("mn", "7")];
    let shown = drawn_and_read(&Node::new("math").with_children(vec![Node::new("mrow").with_children(seven())]), &fonts);
    assert!(shown.0.is_ok() && shown.1 == "7");
    for encoding in ["MathML-Presentation", "application/mathml-presentation+xml", "mathml-presentation", " APPLICATION/MathML-Presentation+XML\n", "\u{a0}MathML-Presentation\u{2003}"] {
        assert!(is_presentation_encoding(encoding), "{encoding:?}");
        assert_eq!(drawn_and_read(&annotated(Some(encoding), seven()), &fonts), shown, "{encoding:?}");
        // One that holds nothing stands for nothing.
        assert_eq!(drawn_and_read(&annotated(Some(encoding), Vec::new()), &fonts).0, Err(Error::Unsupported("ci".into())), "{encoding:?}");
    }
    for encoding in ["", "MathML-Content", "MathML Presentation", "MathML-Presentation;charset=utf-8", "application/mathml+xml", "application/mathml-presentation"] {
        assert!(!is_presentation_encoding(encoding), "{encoding:?}");
        assert_eq!(drawn_and_read(&annotated(Some(encoding), seven()), &fonts).0, Err(Error::Unsupported("ci".into())), "{encoding:?}");
    }
    assert_eq!(drawn_and_read(&annotated(None, seven()), &fonts).0, Err(Error::Unsupported("ci".into())));
}
