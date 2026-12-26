//! The C interface against the core it wraps, on the formulas of the core's speech fixture, and what
//! it adds: ownership, callbacks, errors, NULLs, numbers that are no value, and use by several threads.

use std::ffi::c_void;
use std::ptr::{null, null_mut};
use std::sync::atomic::{AtomicBool, AtomicPtr, AtomicUsize, Ordering};
use std::sync::{Arc, Barrier};
use std::time::Duration;

use math_motif::display::{Item, flatten};
use math_motif::font::{Face, FontStack};
use math_motif::geometry::{Affine, PathElement, Point};
use math_motif::layout::{Image, Images, StackAlignment, StretchDirection, Style, lines};
use math_motif::mathml::{Node, parse};
use math_motif::speech::{Accent, Accents, Catalog, English, Phrase, ScriptPosition, Vocabulary, WordId, read};
use math_motif_c::common::*;
use math_motif_c::font::*;
use math_motif_c::layout::*;
use math_motif_c::node::*;
use math_motif_c::speech::*;
use serde_json::Value;


#[path = "../../core/tests/common/mod.rs"]
mod common;

/// The project's bidirectional test font.
fn font() -> String {
    common::repository().join("tests/fixtures/ExternalFixtures/fonts/MathMLBidiTest.ttf").to_str().unwrap().into()
}

fn string(text: &str) -> MMLString {
    MMLString { data: text.as_ptr().cast(), length: text.len() }
}

fn text(string: MMLString) -> String {
    if string.length == 0 {
        return String::new();
    }
    String::from_utf8(unsafe { std::slice::from_raw_parts(string.data.cast(), string.length) }.to_vec()).unwrap()
}

/// The text of `text`, which it frees.
fn taken(text: *mut MMLText) -> String {
    assert!(!text.is_null());
    let result = self::text(unsafe { mml_text_string(text) });
    unsafe { mml_text_free(text) };
    result
}

fn array<'a, T>(data: *const T, count: usize) -> &'a [T] {
    if count == 0 { &[] } else { unsafe { std::slice::from_raw_parts(data, count) } }
}

/// The fixture's formulas.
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
    let trees: Vec<Node> = fixture.lines().filter_map(|line| serde_json::from_str::<Value>(line).ok()).map(|case| tree(&case["tree"])).collect();
    assert!(trees.len() > 500, "{}", trees.len());
    trees
}

/// `node` built as a C host builds one.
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

/// `node` read as a C host reads one.
fn copied(node: *const MMLNode) -> Node {
    unsafe extern "C" fn attribute(context: *mut c_void, name: MMLString, value: MMLString) {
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

fn parsed(markup: &str) -> *mut MMLNode {
    let mut node = null_mut();
    assert_eq!(unsafe { mml_node_parse(markup.as_ptr(), markup.len(), &mut node, null_mut()) }, MMLStatus::Ok);
    node
}

fn face(path: &str) -> Option<*const MMLFace> {
    let bytes = std::fs::read(path).ok()?;
    let data = MMLFontData { bytes: bytes.as_ptr(), length: bytes.len(), release: None, ink: None, outline: None, context: null_mut() };
    let face = unsafe { mml_face_new(data, 0, null(), 0) };
    assert!(!face.is_null());
    Some(face)
}

/// STIX Two Math, where it is installed, then the test font, for the interface and for the core.
fn fonts() -> (*mut MMLFonts, FontStack) {
    let stix = common::system_font("Supplemental/STIXTwoMath.otf");
    let paths = stix.iter().map(|path| path.to_str().unwrap().to_string()).chain([font()]);
    let faces: Vec<*const MMLFace> = paths.clone().map(|path| face(&path).unwrap()).collect();
    let fonts = unsafe { mml_fonts_new(faces.as_ptr(), faces.len(), null()) };
    faces.iter().for_each(|&face| unsafe { mml_face_release(face) });
    let mut own = paths.map(|path| Arc::new(Face::new(Arc::from(std::fs::read(path).unwrap()), 0, &[]).unwrap()));
    let primary = FontStack::new(own.next().unwrap());
    (fonts, own.fold(primary, |stack, face| stack.with_face(face)))
}

#[test]
fn trees_go_both_ways() {
    for formula in formulas() {
        let node = built(&formula);
        assert_eq!(copied(node), formula);
        unsafe { mml_node_free(node) };
    }
    let markup = "<math><mi>a<malignmark/>é</mi><mtext>b<mglyph src='x'/></mtext></math>";
    let node = parsed(markup);
    assert_eq!(copied(node), parse(markup.as_bytes()).unwrap());
    unsafe { mml_node_free(node) };
}

fn same_point(ours: MMLPoint, theirs: Point) -> bool {
    (ours.x, ours.y) == (theirs.x, theirs.y)
}

fn assert_same(command: &MMLCommand, theirs: &Item, at: Point) {
    let color = match theirs {
        Item::Glyphs(run) => run.color,
        Item::Rect(_, color) | Item::Path { color, .. } | Item::Dashes { color, .. } | Item::Image { color, .. } => *color,
        Item::Group { .. } => panic!("a group is not drawn"),
    };
    assert_eq!(command.color, color.into());
    assert!(same_point(command.origin, at));
    let path = |path: &math_motif::geometry::Path, width: f64, fill: bool, lengths: &[f64]| {
        assert_eq!(command.kind, MMLCommandKind::Path);
        let ours = unsafe { command.content.path };
        assert_eq!((ours.line_width, ours.is_filled, array(ours.dashes, ours.dash_count)), (width, fill, lengths));
        assert_eq!(ours.count, path.elements.len());
        for (ours, theirs) in array(ours.elements, ours.count).iter().zip(&path.elements) {
            let (verb, points) = match *theirs {
                PathElement::MoveTo(p) => (MMLPathVerb::Move, vec![p]),
                PathElement::LineTo(p) => (MMLPathVerb::Line, vec![p]),
                PathElement::QuadTo(a, p) => (MMLPathVerb::Quad, vec![a, p]),
                PathElement::CurveTo(a, b, p) => (MMLPathVerb::Curve, vec![a, b, p]),
                PathElement::Close => (MMLPathVerb::Close, vec![]),
            };
            assert_eq!(MMLPathVerb::numbered(ours.verb), Some(verb));
            assert!(points.iter().zip(ours.points).all(|(&theirs, ours)| same_point(ours, theirs)));
        }
    };
    match theirs {
        Item::Glyphs(run) => {
            assert_eq!(command.kind, MMLCommandKind::Glyphs);
            let ours = unsafe { command.content.glyphs };
            assert_eq!((ours.face, ours.size, array(ours.glyphs, ours.count)), (run.font, run.size, &run.glyphs[..]));
            assert!(array(ours.positions, ours.count).iter().zip(&run.positions).all(|(&ours, &theirs)| same_point(ours, theirs)));
            assert_eq!(ours.is_reflected.then_some(ours.reflection_width), run.reflection_width);
            assert_eq!(ours.ink, run.ink.into());
            assert_eq!(ours.transform, run.glyph_transform.unwrap_or(Affine::IDENTITY).into());
        }
        Item::Rect(rect, _) => {
            assert_eq!(command.kind, MMLCommandKind::Rect);
            assert_eq!(unsafe { command.content.rect }, (*rect).into());
        }
        Item::Path { path: shape, line_width, fill, .. } => path(shape, *line_width, *fill, &[]),
        Item::Dashes { path: shape, line_width, lengths, .. } => path(shape, *line_width, false, lengths),
        Item::Image { source, rect, .. } => {
            assert_eq!(command.kind, MMLCommandKind::Image);
            let ours = unsafe { command.content.image };
            assert_eq!((text(ours.source), ours.rect), (source.clone(), (*rect).into()));
        }
        Item::Group { .. } => unreachable!(),
    }
}

#[test]
fn layouts_are_the_cores() {
    let (fonts, own) = fonts();
    let mut formulas = formulas();
    // What the fixture's formulas do not draw.
    formulas.extend(
        [
            "<math><mi><mglyph src='one'/></mi><mo><mglyph src='two'/></mo><mfrac><mi>a</mi><mi>b</mi></mfrac></math>",
            "<math><mtable frame='dashed' rowlines='dashed'><mtr><mtd><mi>a</mi></mtd></mtr><mtr><mtd><mi>b</mi></mtd></mtr></mtable></math>",
            "<math dir='rtl'><msqrt><mi>x</mi></msqrt><menclose notation='circle roundedbox'><mi>y</mi></menclose></math>",
            "<math><mi mathcolor='#12345678'>a</mi><mo>=</mo><mi mathbackground='red'>b</mi><mo linebreak='newline'>+</mo><mi>c</mi></math>",
            "<math id='all'><mi id='a' href='#a'>a</mi><mo href='plus' linebreak='newline' linebreakstyle='duplicate'>+</mo><mrow id='row'><mi>b</mi><mi id=''>c</mi></mrow><mphantom><mi id='hidden'>d</mi></mphantom></math>",
        ]
        .map(|markup| parse(markup.as_bytes()).unwrap()),
    );
    let two = MMLImage { stretch: MMLStretch::Vertical as u32, italic_correction: 2.0, top_accent_attachment: 3.0, ..mml_image(string("two"), 8.0, 9.0) };
    let images = [mml_image(string("one"), 20.0, 10.0), two];
    let own_two = Image { stretch_direction: Some(StretchDirection::Vertical), italic_correction: Some(2.0), top_accent_attachment: Some(3.0), ..Image::new(8.0, 9.0) };
    let own_images = Images::from([("one".to_string(), Image::new(20.0, 10.0)), ("two".to_string(), own_two)]);
    let style = MMLStyle { display: true, images: images.as_ptr(), image_count: images.len(), ..mml_style(17.0) };
    let own_style = Style { display: true, images: Some(&own_images), ..Style::new(17.0) };
    let (mut kinds, mut broken, mut failed, mut placed) = ([0; 4], 0, 0, Vec::new());
    for formula in &formulas {
        for (width, first) in [(f64::INFINITY, None), (120.0, Some(60.0))] {
            let node = built(formula);
            let (mut layout, mut detail) = (null_mut(), null_mut());
            let status = unsafe { mml_layout_new(node, fonts, &style, width, first.unwrap_or(f64::NAN), &mut layout, &mut detail) };
            unsafe { mml_node_free(node) };
            let theirs = match lines(formula, &own, &own_style, width, first) {
                Ok(theirs) => theirs,
                Err(error) => {
                    use math_motif::Error::*;
                    assert!(layout.is_null());
                    let (expected, reason) = match error {
                        Unsupported(reason) => (MMLStatus::Unsupported, Some(reason)),
                        LimitExceeded => (MMLStatus::LimitExceeded, None),
                        InvalidMarkup(reason) => (MMLStatus::InvalidMarkup, Some(reason)),
                    };
                    assert_eq!(status, expected);
                    assert_eq!((!detail.is_null()).then(|| taken(detail)), reason);
                    failed += 1;
                    continue;
                }
            };
            assert_eq!(status, MMLStatus::Ok);
            assert!(detail.is_null());
            let metrics = unsafe { mml_layout_metrics(layout) };
            assert_eq!((metrics.width, metrics.ascent, metrics.descent), (theirs.width, theirs.ascent, theirs.descent));
            assert_eq!((metrics.axis_height, metrics.widest_unbreakable_width), (theirs.axis_height, theirs.widest_unbreakable));
            assert_eq!(unsafe { mml_layout_row_count(layout) }, theirs.rows.len());
            broken += usize::from(theirs.rows.len() > 1);
            for (index, line) in theirs.rows.iter().enumerate() {
                let row = unsafe { mml_layout_row(layout, index) };
                assert!(same_point(row.origin, line.origin));
                assert_eq!((row.width, row.ascent, row.descent), (line.content.width, line.content.ascent, line.content.descent));
                let mut count = 0;
                let commands = array(unsafe { mml_layout_commands(layout, index, &mut count) }, count);
                let mut drawn = Vec::new();
                flatten(&line.content.items, Point::default(), &mut drawn);
                assert_eq!(count, drawn.len());
                for (command, theirs) in commands.iter().zip(drawn) {
                    assert_same(command, theirs.item, theirs.origin);
                    kinds[command.kind as usize] += 1;
                }
                let elements = array(unsafe { mml_layout_elements(layout, index, &mut count) }, count);
                assert_eq!(count, line.elements.len());
                for (element, theirs) in elements.iter().zip(&line.elements) {
                    // An element without an `id` or without a link has an empty one.
                    assert_eq!((text(element.id), text(element.href)), (theirs.id.clone().unwrap_or_default(), theirs.href.clone().unwrap_or_default()));
                    assert_eq!(element.frame, MMLRect { x: theirs.frame.x, y: theirs.frame.y, width: theirs.frame.width, height: theirs.frame.height });
                    placed.push((index, text(element.id), text(element.href)));
                }
            }
            assert_eq!(unsafe { mml_layout_face_count(layout) }, theirs.fonts.len());
            for (index, theirs) in theirs.fonts.iter().enumerate() {
                let (face, mut length) = (unsafe { mml_layout_face(layout, index) }, 0);
                assert!(array(unsafe { mml_face_data(face, &mut length) }, length) == theirs.data());
            }
            unsafe { mml_layout_free(layout) };
        }
    }
    assert!(kinds.iter().all(|&count| count > 0) && broken > 0 && failed > 0, "{kinds:?} {broken} {failed}");
    // The marked formula, whose operator is on both of its rows, once for each of the two widths.
    let place = |row: usize, id: &str, href: &str| (row, id.to_string(), href.to_string());
    let once = [place(0, "all", ""), place(0, "a", "#a"), place(0, "", "plus"), place(1, "all", ""), place(1, "", "plus"), place(1, "row", "")];
    assert_eq!(placed, [once.clone(), once].concat());
    unsafe { mml_fonts_free(fonts) };
}

/// Counts in `context`, an `AtomicUsize`, how often it is called.
unsafe extern "C" fn count(context: *mut c_void) {
    unsafe { &*context.cast::<AtomicUsize>() }.fetch_add(1, Ordering::SeqCst);
}

#[test]
fn faces_last_as_long_as_what_uses_them() {
    let released = AtomicUsize::new(0);
    let context = (&raw const released).cast_mut().cast::<c_void>();
    let bytes = std::fs::read(font()).unwrap();
    let data = |bytes: &[u8]| MMLFontData { bytes: bytes.as_ptr(), length: bytes.len(), release: Some(count), ink: None, outline: None, context };
    unsafe {
        assert!(mml_face_new(data(b"no font"), 0, null(), 0).is_null());
        assert_eq!(released.swap(0, Ordering::SeqCst), 1);

        let variation = MMLVariation { tag: 0x7767_6874, value: 650.0 };
        let face = mml_face_new(data(&bytes), 0, &variation, 1);
        let mut length = 0;
        assert_eq!((mml_face_data(face, &mut length), length), (bytes.as_ptr(), bytes.len()), "the bytes are not copied");
        assert_eq!((mml_face_index(face), mml_face_variation_count(face)), (0, 1));
        let setting = mml_face_variation(face, 0);
        assert_eq!((setting.tag, setting.value), (0x7767_6874, 650.0));
        assert_eq!(mml_face_variation(face, 1).tag, 0);

        let fonts = mml_fonts_new(&face, 1, null());
        let node = parsed("<math><mi>A</mi></math>");
        let mut layout = null_mut();
        assert_eq!(mml_layout_new(node, fonts, &mml_style(20.0), f64::INFINITY, f64::NAN, &mut layout, null_mut()), MMLStatus::Ok);
        assert_eq!(mml_layout_face(layout, 0), face, "the host's own face");
        assert!(mml_layout_face(layout, 1).is_null());
        mml_node_free(node);
        mml_fonts_free(fonts);
        mml_face_release(face);
        assert_eq!(released.load(Ordering::SeqCst), 0, "the layout has it");
        let kept = mml_face_retain(mml_layout_face(layout, 0));
        mml_layout_free(layout);
        assert_eq!(released.load(Ordering::SeqCst), 0, "the host has it");
        mml_face_release(kept);
        assert_eq!(released.load(Ordering::SeqCst), 1);

        let name = "MathMLBidiTest-Regular";
        assert_eq!(mml_font_index_named(bytes.as_ptr(), bytes.len(), string(name)), 0);
        assert_eq!(mml_font_index_named(bytes.as_ptr(), bytes.len(), string("mathmlbiditest-regular")), -1);
        assert_eq!(mml_font_index_named(null(), 0, string(name)), -1);
    }
}

struct Host {
    face: *const MMLFace,
    asked: std::sync::Mutex<Vec<String>>,
    released: AtomicUsize,
}

#[test]
fn a_host_supplies_fallback_faces() {
    unsafe extern "C" fn face_for(context: *mut c_void, character: u32) -> *const MMLFace {
        let host = unsafe { &*context.cast::<Host>() };
        host.asked.lock().unwrap().push(format!("{character:X}"));
        if character == 0x5D0 { unsafe { mml_face_retain(host.face) } } else { null() }
    }
    unsafe extern "C" fn face_named(context: *mut c_void, name: MMLString, bold: bool, italic: bool) -> *const MMLFace {
        let host = unsafe { &*context.cast::<Host>() };
        host.asked.lock().unwrap().push(format!("{} {bold} {italic}", text(name)));
        unsafe { mml_face_retain(host.face) }
    }
    unsafe extern "C" fn release(context: *mut c_void) {
        unsafe { &*context.cast::<Host>() }.released.fetch_add(1, Ordering::SeqCst);
    }
    let variations = common::repository().join("tests/fixtures/ExternalFixtures/fonts/MathMLVariationTest.ttf");
    let primary = face(variations.to_str().unwrap()).unwrap();
    let host = Host { face: face(&font()).unwrap(), asked: Default::default(), released: AtomicUsize::new(0) };
    let context = (&raw const host).cast_mut().cast();
    let fallback = MMLFallback { context, face_for: Some(face_for), face_named: Some(face_named), release: Some(release) };
    unsafe {
        assert!(mml_fonts_new(null(), 0, &fallback).is_null());
        assert_eq!(host.released.swap(0, Ordering::SeqCst), 1, "also where there are no fonts");
        let fonts = mml_fonts_new(&primary, 1, &fallback);
        let node = parsed("<math><mtext>\u{5D0}\u{4E00}</mtext><mi mathvariant='bold'><mglyph fontfamily='Some Font' index='3' alt=''/></mi></math>");
        let mut layout = null_mut();
        assert_eq!(mml_layout_new(node, fonts, &mml_style(20.0), f64::INFINITY, f64::NAN, &mut layout, null_mut()), MMLStatus::Ok);
        assert!((0..mml_layout_face_count(layout)).any(|index| mml_layout_face(layout, index) == host.face));
        let asked = host.asked.lock().unwrap().clone();
        assert!(["5D0", "4E00", "Some Font true false"].iter().all(|name| asked.iter().any(|known| known == name)), "{asked:?}");
        mml_node_free(node);
        mml_layout_free(layout);
        assert_eq!(host.released.load(Ordering::SeqCst), 0);
        mml_fonts_free(fonts);
        assert_eq!(host.released.load(Ordering::SeqCst), 1);
        // Every reference handed out was released: these are the last.
        mml_face_release(host.face);
        mml_face_release(primary);
    }
}

/// The header's words, phrases and corners are the core's: each value has the core's name for it at the
/// number that the core gives it.
#[test]
fn words_and_phrases_are_numbered_as_the_core_has_them() {
    assert_eq!(WordId::ALL.len(), MMLWord::Count as usize);
    for (number, &word) in WordId::ALL.iter().enumerate() {
        // The enum is contiguous from zero, and the number within it.
        let ours: MMLWord = unsafe { std::mem::transmute(number as u32) };
        assert_eq!((format!("{ours:?}"), ours as usize), (format!("{word:?}"), word as usize));
    }
    assert_eq!(Phrase::ALL.len(), MMLPhrase::Result as usize + 1);
    for (number, &phrase) in Phrase::ALL.iter().enumerate() {
        let ours = MMLPhrase::numbered(number as u32).unwrap();
        assert_eq!((format!("{ours:?}"), MMLPhrase::from(phrase), Phrase::from(ours), phrase as usize), (format!("{phrase:?}"), ours, phrase, number));
    }
    let words = English::General;
    for (ours, position) in [
        (MMLScriptPosition::RightSubscript, ScriptPosition::RightSubscript),
        (MMLScriptPosition::RightSuperscript, ScriptPosition::RightSuperscript),
        (MMLScriptPosition::LeftSubscript, ScriptPosition::LeftSubscript),
        (MMLScriptPosition::LeftSuperscript, ScriptPosition::LeftSuperscript),
    ] {
        assert_eq!((format!("{ours:?}"), words.compose(Phrase::Script, &["a"], ours as i64, false)), (format!("{position:?}"), words.script("a", position, false)));
    }
    // The alignments of a stack have the numbers of their words, from the first.
    for (word, alignment) in [
        (MMLWord::AlignmentLeft, StackAlignment::Left),
        (MMLWord::AlignmentCenter, StackAlignment::Center),
        (MMLWord::AlignmentRight, StackAlignment::Right),
        (MMLWord::AlignmentDecimalPoint, StackAlignment::DecimalPoint),
    ] {
        assert_eq!(words.compose(Phrase::Alignment, &[""], word as i64 - MMLWord::AlignmentLeft as i64, false), words.alignment(alignment));
    }
}

/// What English says of a phrase.
fn english(phrase: MMLPhrase, parts: &[String], number: i64, flag: bool) -> String {
    let words = English::General;
    let part = |index: usize| parts[index].as_str();
    let count = number as usize;
    match phrase {
        MMLPhrase::Join => words.phrase(&parts.iter().map(String::as_str).collect::<Vec<_>>()),
        MMLPhrase::Accent => {
            let name = parts[0].clone().into();
            words.accent(&if flag { Accent::Before(name) } else { Accent::After(name) }, part(1))
        }
        MMLPhrase::Column => words.column(number),
        MMLPhrase::Alignment => {
            let all = [StackAlignment::Left, StackAlignment::Center, StackAlignment::Right, StackAlignment::DecimalPoint];
            assert_eq!(part(0), words.spatial().alignments[count]);
            words.alignment(all[count])
        }
        MMLPhrase::OrdinalRoot => words.ordinal_root(part(0), part(1)),
        MMLPhrase::Fraction => words.fraction(part(0), part(1), flag),
        MMLPhrase::Squared => words.squared(part(0)),
        MMLPhrase::Cubed => words.cubed(part(0)),
        MMLPhrase::Primed => words.primed(part(0), count),
        MMLPhrase::Power => words.power(part(0), part(1), flag),
        MMLPhrase::Subscripted => words.subscripted(part(0), part(1)),
        MMLPhrase::SquareRoot => words.square_root(part(0), flag),
        MMLPhrase::CubeRoot => words.cube_root(part(0)),
        MMLPhrase::Root => words.root(part(0), part(1)),
        MMLPhrase::Under => words.under(part(0), part(1)),
        MMLPhrase::Over => words.over(part(0), part(1)),
        MMLPhrase::Limits => words.limits(part(0), part(1), part(2)),
        MMLPhrase::Script => {
            let all = [ScriptPosition::RightSubscript, ScriptPosition::RightSuperscript, ScriptPosition::LeftSubscript, ScriptPosition::LeftSuperscript];
            words.script(part(0), all[count], flag)
        }
        MMLPhrase::Table => words.table(count),
        MMLPhrase::Row => words.row(count),
        MMLPhrase::Stack => words.stack(count),
        MMLPhrase::Carries => words.carries(part(0)),
        MMLPhrase::CrossedOut => words.crossed_out(part(0)),
        MMLPhrase::LongDivision => words.long_division(count),
        MMLPhrase::Divisor => words.divisor(part(0)),
        MMLPhrase::Dividend => words.dividend(part(0)),
        MMLPhrase::Result => words.result(part(0)),
    }
}

/// English again, as a host's vocabulary through the interface: every word and phrase must arrive
/// as the core's own do.
#[test]
fn a_hosts_vocabulary_reads_as_a_built_in_one() {
    unsafe extern "C" fn compose(_: *mut c_void, phrase: MMLPhrase, parts: *const MMLString, count: usize, number: i64, flag: bool, result: *mut MMLText) {
        let parts: Vec<String> = array(parts, count).iter().map(|&part| text(part)).collect();
        let said = english(phrase, &parts, number, flag);
        // In two parts, as a host may.
        let middle = said.char_indices().nth(said.chars().count() / 2).map_or(0, |(index, _)| index);
        unsafe {
            mml_text_append(result, string(&said[..middle]));
            mml_text_append(result, string(&said[middle..]));
        }
    }
    let words = English::General;
    let (accents, spatial) = (words.accents(), words.spatial());
    let mut texts: Vec<&str> = words.symbols().all().map(|word| &**word).collect();
    let mut accents_before = 0;
    for (index, accent) in accents.all().enumerate() {
        let (Accent::After(word) | Accent::Before(word)) = accent;
        accents_before |= u32::from(matches!(accent, Accent::Before(_))) << index;
        texts.push(word);
    }
    texts.extend(spatial.digits.iter().map(|word| &**word));
    let spatial_words = [&spatial.point, &spatial.comma, &spatial.space, &spatial.colon, &spatial.semicolon];
    texts.extend(spatial_words.iter().map(|word| &***word));
    texts.extend([&spatial.column, &spatial.alignment, &spatial.full_width, &spatial.carries_or_borrows].map(|word| &**word));
    texts.extend(spatial.alignments.iter().chain(&spatial.locations).chain(&spatial.strikes).chain(&spatial.frames).map(|word| &**word));
    texts.extend([words.end_stack(), words.line(), words.blank(), words.end_long_division()]);
    assert_eq!(texts.len(), MMLWord::Count as usize);
    let strings: Vec<MMLString> = texts.iter().map(|text| string(text)).collect();
    let indexes: Vec<String> = (0..200).map(|index| index.to_string()).chain(('a'..='z').map(String::from)).collect();
    let ordinals: Vec<MMLOrdinal> =
        indexes.iter().filter_map(|index| words.ordinal(index).map(|name| MMLOrdinal { index: string(index), name: string(name) })).collect();
    assert!(!ordinals.is_empty());

    let released = AtomicUsize::new(0);
    let context = (&raw const released).cast_mut().cast();
    let vocabulary = |language: &'static str| MMLVocabulary {
        language: string(language),
        words: strings.as_ptr(),
        accents_before,
        ordinals: ordinals.as_ptr(),
        ordinal_count: ordinals.len(),
        context,
        compose: Some(compose),
        release: Some(count),
    };
    let mut incomplete = strings.clone();
    incomplete[MMLWord::Semicolon as usize].length = 0;
    let hosts = [
        vocabulary("eo"),
        vocabulary("not a tag"),
        MMLVocabulary { compose: None, ..vocabulary("is") },
        MMLVocabulary { words: null(), ..vocabulary("is") },
        MMLVocabulary { words: incomplete.as_ptr(), ..vocabulary("is") },
    ];
    unsafe {
        let catalog = mml_catalog_new(hosts.as_ptr(), hosts.len());
        assert_eq!(released.load(Ordering::SeqCst), 4, "those left out are released");
        let languages: Vec<String> = (0..mml_catalog_language_count(catalog)).map(|index| text(mml_catalog_language(catalog, index))).collect();
        assert_eq!(languages.len(), 1 + mml_catalog_language_count(null()));
        assert!(languages.contains(&"eo".to_string()) && !languages.contains(&"is".to_string()), "{languages:?}");
        assert_eq!(mml_catalog_language(catalog, languages.len()).length, 0);
        for formula in formulas() {
            let node = built(&formula);
            let theirs = read(&formula, "en", Catalog::standard());
            for (locale, catalog, expected) in [("eo-XX", catalog.cast_const(), "eo"), ("en", null(), "en")] {
                let mut language = null_mut();
                assert_eq!(taken(mml_node_read(node, string(locale), catalog, &mut language)), theirs.text, "{formula:?}");
                assert_eq!(taken(language), expected);
            }
            mml_node_free(node);
        }
        assert_eq!(released.load(Ordering::SeqCst), 4);
        mml_catalog_free(catalog);
        assert_eq!(released.load(Ordering::SeqCst), 5);
    }
}

/// Each built-in vocabulary handed back as a host's, as a binding does that lets an app change one: its
/// words, its ordinals and its phrases all come from `mml_builtin_*`, and it reads as the built-in one.
#[test]
fn a_built_in_vocabulary_goes_out_and_comes_back() {
    struct BuiltIn {
        language: String,
        composed: AtomicUsize,
    }
    unsafe extern "C" fn compose(context: *mut c_void, phrase: MMLPhrase, parts: *const MMLString, count: usize, number: i64, flag: bool, result: *mut MMLText) {
        unsafe {
            let own = &*context.cast::<BuiltIn>();
            own.composed.fetch_add(1, Ordering::SeqCst);
            let composed = mml_builtin_compose(string(&own.language), phrase as u32, parts, count, number, flag);
            mml_text_append(result, mml_text_string(composed));
            mml_text_free(composed);
        }
    }
    let formulas = formulas();
    unsafe {
        let languages: Vec<String> = (0..mml_catalog_language_count(null())).map(|index| text(mml_catalog_language(null(), index))).collect();
        assert!(["en", "fr", "de", "es", "it", "en-GB"].iter().all(|&language| languages.iter().any(|known| known == language)), "{languages:?}");
        for language in &languages {
            let mut words = [string(""); MMLWord::Count as usize];
            let mut accents_before = u32::MAX;
            assert!(mml_builtin_words(string(language), words.as_mut_ptr(), &mut accents_before));
            assert!(words.iter().all(|word| word.length > 0) && accents_before < 1 << Accents::NAMES.len());
            let ordinals: Vec<MMLOrdinal> = (0..).map(|index| mml_builtin_ordinal(string(language), index)).take_while(|ordinal| ordinal.index.length > 0).collect();
            assert!(!ordinals.is_empty() && ordinals.iter().all(|ordinal| ordinal.name.length > 0));

            let own = BuiltIn { language: language.clone(), composed: AtomicUsize::new(0) };
            let vocabulary = MMLVocabulary {
                language: string(language),
                words: words.as_ptr(),
                accents_before,
                ordinals: ordinals.as_ptr(),
                ordinal_count: ordinals.len(),
                context: (&raw const own).cast_mut().cast(),
                compose: Some(compose),
                release: None,
            };
            let catalog = mml_catalog_new(&vocabulary, 1);
            assert_eq!(mml_catalog_language_count(catalog), languages.len(), "the host's is in the built-in one's place");
            for formula in &formulas {
                let node = built(formula);
                let theirs = taken(mml_node_read(node, string(language), null(), null_mut()));
                let mut tag = null_mut();
                assert_eq!(taken(mml_node_read(node, string(language), catalog, &mut tag)), theirs, "{language}: {formula:?}");
                assert_eq!(taken(tag), *language);
                mml_node_free(node);
            }
            assert!(own.composed.load(Ordering::SeqCst) > formulas.len(), "the host's was the one that read");
            mml_catalog_free(catalog);
        }

        // A tag that is not built in has nothing, and nothing is written for it.
        let mut words = [string(""); MMLWord::Count as usize];
        let mut accents_before = 7;
        assert!(!mml_builtin_words(string("eo"), words.as_mut_ptr(), &mut accents_before));
        assert!(!mml_builtin_words(string("en"), null_mut(), &mut accents_before) && !mml_builtin_words(string("en"), words.as_mut_ptr(), null_mut()));
        assert!(accents_before == 7 && words.iter().all(|word| word.length == 0));
        assert_eq!(mml_builtin_ordinal(string("eo"), 0).index.length + mml_builtin_ordinal(string("en"), 1000).index.length, 0);
        assert!(mml_builtin_compose(string("eo"), MMLPhrase::Join as u32, null(), 0, 0, false).is_null());
    }
}

/// `mml_builtin_compose` takes its phrase as a number, and any number: one that is no phrase composes nothing.
#[test]
fn a_number_that_is_no_phrase_composes_nothing() {
    let parts = ["a", "b", "c"].map(String::from);
    let strings: Vec<MMLString> = parts.iter().map(|part| string(part)).collect();
    let compose = |phrase: u32, count: usize| unsafe { mml_builtin_compose(string("en"), phrase, strings.as_ptr(), count, 1, false) };
    for number in [MMLPhrase::Result as u32 + 1, 0xFF, 0x7FFF_FFFF, 0x8000_0000, u32::MAX] {
        assert_eq!(MMLPhrase::numbered(number), None);
        assert!(compose(number, 3).is_null(), "{number}");
    }
    // Every number up to the last is the phrase that has it, and says what the phrase says of as many parts as it takes.
    let mut said = 0;
    for number in 0..=MMLPhrase::Result as u32 {
        let phrase = MMLPhrase::numbered(number).unwrap();
        assert_eq!(phrase as u32, number);
        for count in 0..=3 {
            let composed = taken(compose(number, count));
            let takes = match phrase {
                MMLPhrase::Join => count,
                MMLPhrase::Column | MMLPhrase::Table | MMLPhrase::Row | MMLPhrase::Stack | MMLPhrase::LongDivision => 0,
                MMLPhrase::Limits => 3,
                MMLPhrase::Accent | MMLPhrase::OrdinalRoot | MMLPhrase::Fraction | MMLPhrase::Power | MMLPhrase::Subscripted => 2,
                MMLPhrase::Root | MMLPhrase::Under | MMLPhrase::Over => 2,
                _ => 1,
            };
            assert_eq!(composed.is_empty(), count != takes || count == 0 && phrase == MMLPhrase::Join, "{phrase:?} of {count}: {composed}");
            // The name of an alignment is the core's own.
            if count == takes && phrase != MMLPhrase::Alignment {
                assert_eq!(composed, english(phrase, &parts[..count], 1, false), "{phrase:?}");
                said += 1;
            }
        }
    }
    assert_eq!(said, MMLPhrase::Result as usize + 3, "each phrase but one, and a row of any number of parts");
}

#[test]
fn errors_say_what_is_wrong() {
    unsafe {
        let (mut node, mut detail) = (null_mut(), null_mut());
        let markup = "<math><mi>x</math>";
        assert_eq!(mml_node_parse(markup.as_ptr(), markup.len(), &mut node, &mut detail), MMLStatus::InvalidMarkup);
        assert!(node.is_null() && !taken(detail).is_empty());
        assert_eq!(mml_node_parse(markup.as_ptr(), markup.len(), &mut node, null_mut()), MMLStatus::InvalidMarkup);
        assert_eq!(mml_node_parse(null(), 0, &mut node, null_mut()), MMLStatus::InvalidMarkup);
        assert_eq!(mml_node_parse(markup.as_ptr(), markup.len(), null_mut(), null_mut()), MMLStatus::InvalidArgument);

        // Malformed UTF-8 from a host reads as U+FFFD.
        let name = MMLString { data: b"m\xFFi".as_ptr().cast(), length: 3 };
        let node = mml_node_new(name);
        assert_eq!(text(mml_node_name(node)), "m\u{FFFD}i");
        let (fonts, _) = fonts();
        let mut layout = null_mut();
        let mut detail = null_mut();
        assert_eq!(mml_layout_new(node, fonts, &mml_style(20.0), f64::INFINITY, f64::NAN, &mut layout, &mut detail), MMLStatus::Unsupported);
        assert_eq!(taken(detail), "m\u{FFFD}i");
        mml_node_free(node);

        // A node is not its own child.
        let alone = mml_node_new(string("mrow"));
        mml_node_add_child(alone, alone);
        assert_eq!(mml_node_child_count(alone), 0);
        mml_node_free(alone);

        // Nesting past the bound, which a host may build, is refused and freed.
        let nested = |levels: usize| {
            (0..levels).fold(mml_node_new(string("mi")), |child, _| {
                let parent = mml_node_new(string("mrow"));
                mml_node_add_child(parent, child);
                parent
            })
        };
        mml_node_free(nested(100_000));
        let deep = nested(1_000);
        assert_eq!(mml_layout_new(deep, fonts, &mml_style(20.0), f64::INFINITY, f64::NAN, &mut layout, &mut detail), MMLStatus::LimitExceeded);
        assert!(layout.is_null() && detail.is_null());
        mml_text_free(mml_node_read(deep, string("en"), null(), null_mut()));
        mml_node_free(deep);
        mml_fonts_free(fonts);
    }
}

#[test]
fn null_is_nothing() {
    unsafe {
        mml_node_free(null_mut());
        mml_text_free(null_mut());
        mml_face_release(null());
        mml_fonts_free(null_mut());
        mml_layout_free(null_mut());
        mml_catalog_free(null_mut());
        mml_text_append(null_mut(), string("a"));
        mml_node_set_attribute(null_mut(), string("a"), string("b"));
        mml_node_set_text(null_mut(), string("a"));
        mml_node_set_token_text_offset(null_mut(), 1);
        mml_node_add_child(null_mut(), null_mut());
        mml_node_add_child(null_mut(), mml_node_new(string("mi")));
        mml_node_each_attribute(null(), null_mut(), None);
        assert_eq!(mml_string(null()).length + mml_text_string(null()).length + mml_node_name(null()).length + mml_node_text(null()).length, 0);
        assert_eq!((mml_node_child_count(null()), mml_node_token_text_offset(null())), (0, -1));
        assert!(mml_node_child(null(), 0).is_null());
        assert!(mml_face_retain(null()).is_null());
        let mut count = 1;
        assert!(mml_face_data(null(), &mut count).is_null() && count == 0);
        assert!(mml_face_data(null(), null_mut()).is_null());
        assert_eq!((mml_face_index(null()), mml_face_variation_count(null()), mml_face_variation(null(), 0).tag), (0, 0, 0));
        assert!(mml_fonts_new([null()].as_ptr(), 1, null()).is_null());
        assert!(mml_fonts_new_with_system_fallback(null(), 0).is_null());
        let mut layout = null_mut();
        let style = mml_style(20.0);
        assert_eq!(mml_layout_new(null(), null(), &style, 1.0, 1.0, &mut layout, null_mut()), MMLStatus::InvalidArgument);
        assert_eq!((mml_layout_row_count(null()), mml_layout_face_count(null()), mml_layout_metrics(null()).width, mml_layout_row(null(), 0).width), (0, 0, 0.0, 0.0));
        count = 1;
        assert!(mml_layout_commands(null(), 0, &mut count).is_null() && count == 0);
        count = 1;
        assert!(mml_layout_elements(null(), 0, &mut count).is_null() && count == 0);
        assert!(mml_layout_elements(null(), 0, null_mut()).is_null());
        assert!(mml_layout_face(null(), 0).is_null());
        assert!(mml_node_read(null(), string("en"), null(), null_mut()).is_null());
        assert_eq!(text(mml_string(c"abc".as_ptr())), "abc");
    }
}

#[test]
fn a_host_measures_the_glyphs_of_a_font_the_core_cannot() {
    unsafe extern "C" fn ink(context: *mut c_void, _: u16, ink: *mut MMLRect) -> bool {
        unsafe { *ink = *context.cast::<MMLRect>() };
        true
    }
    let bytes = std::fs::read(font()).unwrap();
    let mut tall = MMLRect { x: 0.0, y: -3000.0, width: 10.0, height: 8000.0 };
    let data = MMLFontData { bytes: bytes.as_ptr(), length: bytes.len(), release: None, ink: Some(ink), outline: None, context: (&raw mut tall).cast() };
    unsafe {
        let face = mml_face_new(data, 0, null(), 0);
        let fonts = mml_fonts_new(&face, 1, null());
        let node = parsed("<math><mi>A</mi></math>");
        let mut layout = null_mut();
        assert_eq!(mml_layout_new(node, fonts, &mml_style(20.0), f64::INFINITY, f64::NAN, &mut layout, null_mut()), MMLStatus::Ok);
        let metrics = mml_layout_metrics(layout);
        assert!(metrics.ascent >= 40.0 && metrics.descent >= 20.0, "room for the ink: {} {}", metrics.ascent, metrics.descent);
        mml_layout_free(layout);
        mml_node_free(node);
        mml_fonts_free(fonts);
        mml_face_release(face);
    }
}

type Add = unsafe extern "C" fn(*mut c_void, *const MMLPathElement, usize);

/// Three corners of a square and the way back, with `last` for the verb of the fourth element, in two calls.
unsafe fn add_square(path: *mut c_void, add: Add, last: u32) {
    let element = |verb, x, y| MMLPathElement { verb, points: [MMLPoint { x, y }, MMLPoint { x: 0.0, y: 0.0 }, MMLPoint { x: 0.0, y: 0.0 }] };
    let (to, line) = (MMLPathVerb::Move as u32, MMLPathVerb::Line as u32);
    let elements = [element(to, 0.0, 0.0), element(line, 500.0, 0.0), element(line, 500.0, 900.0), element(last, 0.0, 0.0)];
    unsafe {
        add(path, elements.as_ptr(), 2);
        add(path, elements[2..].as_ptr(), 2);
    }
}

#[test]
fn a_host_reads_the_outline_of_a_root_sign() {
    unsafe extern "C" fn square(_: *mut c_void, _: u16, path: *mut c_void, add: Add) -> bool {
        unsafe { add_square(path, add, MMLPathVerb::Close as u32) };
        true
    }
    unsafe extern "C" fn none(_: *mut c_void, _: u16, _: *mut c_void, _: Add) -> bool {
        false
    }
    // An outline with a number that is no verb is none, whatever else it has and whatever the host returns.
    unsafe extern "C" fn unknown(_: *mut c_void, glyph: u16, path: *mut c_void, add: Add) -> bool {
        let numbers = [MMLPathVerb::Close as u32 + 1, 0x7FFF_FFFF, u32::MAX];
        unsafe {
            add_square(path, add, numbers[usize::from(glyph) % 3]);
            add_square(path, add, MMLPathVerb::Close as u32);
            add(null_mut(), null(), 1);
        }
        true
    }
    // A font with a MATH table: the core strokes a sign of its own for one without.
    let bytes = std::fs::read(common::repository().join("tests/fixtures/ExternalFixtures/fonts/radical-rulethickness8000.otf")).unwrap();
    for (outline, has_outline) in [(square as unsafe extern "C" fn(_, _, _, _) -> _, true), (none, false), (unknown, false)] {
        let data = MMLFontData { bytes: bytes.as_ptr(), length: bytes.len(), release: None, ink: None, outline: Some(outline), context: null_mut() };
        unsafe {
            let face = mml_face_new(data, 0, null(), 0);
            let fonts = mml_fonts_new(&face, 1, null());
            let node = parsed("<math><msqrt><mspace width='1em' height='1em'/></msqrt></math>");
            let mut layout = null_mut();
            assert_eq!(mml_layout_new(node, fonts, &mml_style(20.0), f64::INFINITY, f64::NAN, &mut layout, null_mut()), MMLStatus::Ok);
            let mut count = 0;
            let commands = mml_layout_commands(layout, 0, &mut count);
            let commands = std::slice::from_raw_parts(commands, count);
            let path = commands.iter().find(|command| command.kind == MMLCommandKind::Path);
            // Four elements for each glyph of the sign and five for the bar, or else glyphs and a rectangle.
            assert_eq!(path.map(|command| command.content.path.count % 4), has_outline.then_some(1));
            assert_eq!(commands.iter().any(|command| command.kind == MMLCommandKind::Rect), !has_outline);
            mml_layout_free(layout);
            mml_node_free(node);
            mml_fonts_free(fonts);
            mml_face_release(face);
        }
    }
}

/// A host's callbacks may lay out with the face that they are asked about: the library holds no lock of
/// its own while it calls one. With a lock held, the layout inside would wait for the one outside.
#[test]
fn a_callback_lays_out_with_its_own_face() {
    #[derive(Default)]
    struct Nesting {
        fonts: AtomicPtr<MMLFonts>,
        node: AtomicPtr<MMLNode>,
        /// For `ink` and for `outline`: whether a layout that it makes is under way, how many it has made, and
        /// how many of all have failed.
        is_inside: [AtomicBool; 2],
        made: [AtomicUsize; 2],
        failed: AtomicUsize,
    }
    /// Lays the formula out with the fonts of the face that is asked about, unless this callback is inside
    /// such a layout of its own. The layout that `ink` makes asks `outline`, which makes another.
    unsafe fn nest(context: *mut c_void, callback: usize) {
        let host = unsafe { &*context.cast::<Nesting>() };
        if host.is_inside[callback].swap(true, Ordering::SeqCst) {
            return;
        }
        let mut layout = null_mut();
        let status = unsafe { mml_layout_new(host.node.load(Ordering::SeqCst), host.fonts.load(Ordering::SeqCst), &mml_style(20.0), f64::INFINITY, f64::NAN, &mut layout, null_mut()) };
        let counter = if status == MMLStatus::Ok && unsafe { mml_layout_row_count(layout) } == 1 { &host.made[callback] } else { &host.failed };
        counter.fetch_add(1, Ordering::SeqCst);
        unsafe { mml_layout_free(layout) };
        host.is_inside[callback].store(false, Ordering::SeqCst);
    }
    unsafe extern "C" fn ink(context: *mut c_void, _: u16, ink: *mut MMLRect) -> bool {
        unsafe {
            nest(context, 0);
            *ink = MMLRect { x: 0.0, y: -200.0, width: 500.0, height: 900.0 };
        }
        true
    }
    unsafe extern "C" fn outline(context: *mut c_void, _: u16, path: *mut c_void, add: Add) -> bool {
        unsafe {
            nest(context, 1);
            add_square(path, add, MMLPathVerb::Close as u32);
        }
        true
    }
    let (sender, receiver) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        // A font with a MATH table, for the sign of a root to have an outline.
        let bytes = std::fs::read(common::repository().join("tests/fixtures/ExternalFixtures/fonts/radical-rulethickness8000.otf")).unwrap();
        let host = Nesting::default();
        let data = MMLFontData { bytes: bytes.as_ptr(), length: bytes.len(), release: None, ink: Some(ink), outline: Some(outline), context: (&raw const host).cast_mut().cast() };
        unsafe {
            let face = mml_face_new(data, 0, null(), 0);
            let fonts = mml_fonts_new(&face, 1, null());
            let node = parsed("<math><msqrt><mi>A</mi><mspace width='1em' height='1em'/></msqrt></math>");
            host.fonts.store(fonts, Ordering::SeqCst);
            host.node.store(node, Ordering::SeqCst);
            let mut layout = null_mut();
            let status = mml_layout_new(node, fonts, &mml_style(20.0), f64::INFINITY, f64::NAN, &mut layout, null_mut());
            let mut count = 0;
            let commands = array(mml_layout_commands(layout, 0, &mut count), count);
            let has_outline = commands.iter().any(|command| command.kind == MMLCommandKind::Path);
            mml_layout_free(layout);
            mml_node_free(node);
            mml_fonts_free(fonts);
            mml_face_release(face);
            let made = host.made.each_ref().map(|made| made.load(Ordering::SeqCst));
            sender.send((status, has_outline, made, host.failed.load(Ordering::SeqCst))).unwrap();
        }
    });
    let (status, has_outline, made, failed) = receiver.recv_timeout(Duration::from_secs(60)).expect("a callback that lays out with its face returns");
    assert_eq!((status, has_outline, failed), (MMLStatus::Ok, true, 0));
    assert!(made[0] > 0 && made[1] > 0, "a layout inside each callback: {made:?}");
}

/// What the header lets several threads use at once, for them to share.
struct Shared<T>(T);

unsafe impl<T> Send for Shared<T> {}
unsafe impl<T> Sync for Shared<T> {}

impl<T> Shared<T> {
    fn get(&self) -> &T {
        &self.0
    }
}

/// The numbers of a layout, to compare it with another of the same formula.
fn described(layout: *const MMLLayout) -> String {
    use std::fmt::Write;
    let mut text = String::new();
    unsafe {
        write!(text, "{:?}", mml_layout_metrics(layout)).unwrap();
        for index in 0..mml_layout_row_count(layout) {
            let mut count = 0;
            write!(text, " {:?}", mml_layout_row(layout, index)).unwrap();
            for command in array(mml_layout_commands(layout, index, &mut count), count) {
                write!(text, " {:?} {:?}", command.kind, command.origin).unwrap();
            }
            mml_layout_elements(layout, index, &mut count);
            write!(text, " {count}").unwrap();
        }
    }
    text
}

/// Fonts, a catalog, trees and a layout are for any number of threads at once, as the header says, and so
/// are a host's callbacks: every thread sees what one thread alone sees, and each object is released once.
#[test]
fn several_threads_use_the_same_objects() {
    #[derive(Default)]
    struct Calls {
        other: AtomicPtr<MMLFace>,
        measured: AtomicUsize,
        outlined: AtomicUsize,
        asked: AtomicUsize,
        composed: AtomicUsize,
        released: AtomicUsize,
    }
    fn calls<'a>(context: *mut c_void, count: impl Fn(&Calls) -> &AtomicUsize) -> &'a Calls {
        let calls = unsafe { &*context.cast::<Calls>() };
        count(calls).fetch_add(1, Ordering::SeqCst);
        calls
    }
    unsafe extern "C" fn ink(context: *mut c_void, glyph: u16, ink: *mut MMLRect) -> bool {
        calls(context, |calls| &calls.measured);
        unsafe { *ink = MMLRect { x: 0.0, y: -200.0, width: 400.0 + f64::from(glyph % 7), height: 900.0 } };
        true
    }
    unsafe extern "C" fn outline(context: *mut c_void, _: u16, path: *mut c_void, add: Add) -> bool {
        calls(context, |calls| &calls.outlined);
        unsafe { add_square(path, add, MMLPathVerb::Close as u32) };
        true
    }
    unsafe extern "C" fn face_for(context: *mut c_void, _: u32) -> *const MMLFace {
        unsafe { mml_face_retain(calls(context, |calls| &calls.asked).other.load(Ordering::SeqCst)) }
    }
    unsafe extern "C" fn compose(context: *mut c_void, phrase: MMLPhrase, parts: *const MMLString, count: usize, number: i64, flag: bool, result: *mut MMLText) {
        calls(context, |calls| &calls.composed);
        unsafe {
            let composed = mml_builtin_compose(string("en"), phrase as u32, parts, count, number, flag);
            mml_text_append(result, mml_text_string(composed));
            mml_text_free(composed);
        }
    }
    unsafe extern "C" fn release(context: *mut c_void) {
        calls(context, |calls| &calls.released);
    }

    // A math font that the host measures and outlines, another of its faces for what that one lacks, and
    // its vocabulary: English's, with the built-in phrases.
    let math = std::fs::read(common::repository().join("tests/fixtures/ExternalFixtures/fonts/radical-rulethickness8000.otf")).unwrap();
    let mut words = [string(""); MMLWord::Count as usize];
    let mut accents_before = 0;
    assert!(unsafe { mml_builtin_words(string("en"), words.as_mut_ptr(), &mut accents_before) });
    let objects = |host: &Calls| unsafe {
        let context = (&raw const *host).cast_mut().cast::<c_void>();
        host.other.store(face(&font()).unwrap().cast_mut(), Ordering::SeqCst);
        let data = MMLFontData { bytes: math.as_ptr(), length: math.len(), release: Some(release), ink: Some(ink), outline: Some(outline), context };
        let primary = mml_face_new(data, 0, null(), 0);
        let fallback = MMLFallback { context, face_for: Some(face_for), face_named: None, release: Some(release) };
        let fonts = mml_fonts_new(&primary, 1, &fallback);
        mml_face_release(primary);
        let vocabulary =
            MMLVocabulary { language: string("eo"), words: words.as_ptr(), accents_before, ordinals: null(), ordinal_count: 0, context, compose: Some(compose), release: Some(release) };
        (fonts, mml_catalog_new(&vocabulary, 1))
    };
    let free = |host: &Calls, fonts: *mut MMLFonts, catalog: *mut MMLCatalog| unsafe {
        mml_fonts_free(fonts);
        mml_catalog_free(catalog);
        mml_face_release(host.other.load(Ordering::SeqCst));
        assert_eq!(host.released.load(Ordering::SeqCst), 3, "the font's bytes, the fallback and the vocabulary");
    };
    // What a host sees of a formula: its layout, with each face taken and given back, and its reading.
    let seen = |node: *const MMLNode, fonts: *const MMLFonts, catalog: *const MMLCatalog| unsafe {
        let mut layout = null_mut();
        let status = mml_layout_new(node, fonts, &mml_style(20.0), 150.0, f64::NAN, &mut layout, null_mut());
        let drawn = described(layout);
        for index in 0..mml_layout_face_count(layout) {
            mml_face_release(mml_face_retain(mml_layout_face(layout, index)));
        }
        mml_layout_free(layout);
        let mut language = null_mut();
        let reading = taken(mml_node_read(node, string("eo-XX"), catalog, &mut language));
        format!("{status:?} {drawn} {reading} {} {:?}", taken(language), copied(node))
    };

    let mut formulas: Vec<Node> = formulas().into_iter().step_by(12).collect();
    formulas.extend(
        [
            "<math><msqrt><mi>x</mi><mo>+</mo><mn>1</mn></msqrt><mo>=</mo><mroot><mi>y</mi><mn>3</mn></mroot></math>",
            "<math><mtext>\u{5D0}\u{5D1} \u{4E00}</mtext><mfrac><mi>a</mi><mi>b</mi></mfrac><msup><mi>c</mi><mn>2</mn></msup></math>",
            "<math><munderover><mo>\u{2211}</mo><mi>i</mi><mi>n</mi></munderover><msub><mi id='a' href='#a'>a</mi><mi>i</mi></msub></math>",
        ]
        .map(|markup| parse(markup.as_bytes()).unwrap()),
    );
    let nodes: Vec<*mut MMLNode> = formulas.iter().map(built).collect();

    // One thread alone, with objects of its own.
    let alone = Calls::default();
    let (fonts, catalog) = objects(&alone);
    let expected: Vec<String> = nodes.iter().map(|&node| seen(node, fonts, catalog)).collect();
    free(&alone, fonts, catalog);
    assert!(expected.iter().filter(|seen| seen.starts_with("Ok ")).count() > nodes.len() / 2);
    let counted = |calls: &Calls| [&calls.measured, &calls.outlined, &calls.asked, &calls.composed].map(|count| count.load(Ordering::SeqCst));
    assert!(counted(&alone).iter().all(|&count| count > 0), "{:?}", counted(&alone));

    // Several, with the same objects, which none of them has used yet.
    const THREADS: usize = 8;
    let together = Calls::default();
    let (fonts, catalog) = objects(&together);
    let shared = Shared((nodes, fonts.cast_const(), catalog.cast_const()));
    let start = Barrier::new(THREADS);
    std::thread::scope(|scope| {
        for thread in 0..THREADS {
            let (shared, start, expected) = (&shared, &start, &expected);
            scope.spawn(move || {
                let (nodes, fonts, catalog) = shared.get();
                start.wait();
                for pass in 0..3 {
                    // Each thread starts elsewhere, so that no formula is always the same thread's first.
                    for step in 0..nodes.len() {
                        let index = (step + thread * 5 + pass) % nodes.len();
                        assert_eq!(seen(nodes[index], *fonts, *catalog), expected[index], "thread {thread}, formula {index}");
                    }
                }
            });
        }
    });
    let (nodes, ..) = shared.0;
    assert!(counted(&together).iter().zip(counted(&alone)).all(|(&together, alone)| together >= alone), "{:?}", counted(&together));
    nodes.iter().for_each(|&node| unsafe { mml_node_free(node) });
    free(&together, fonts, catalog);
}
