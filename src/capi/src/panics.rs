//! A panic in any function that C calls comes back as a status, NULL or zero, with nothing handed out, and
//! the library goes on working. `guard!` panics here on request, before the function's own work, which
//! shows what each function returns then. `tests/guard.rs` holds this file to every exported function.

use std::ffi::c_void;
use std::ptr::{dangling_mut, null, null_mut};

use crate::common::*;
use crate::font::*;
use crate::layout::*;
use crate::node::*;
use crate::speech::*;
use crate::tree::*;
use crate::version::*;

#[path = "../../core/tests/common/mod.rs"]
mod common;

/// What `call` returns when the first guarded body that it runs panics.
fn panicking<T>(call: impl FnOnce() -> T) -> T {
    PANICS_NEXT.set(true);
    let result = call();
    assert!(!PANICS_NEXT.replace(false), "no guard ran");
    result
}

/// What an exported function returns when it panics.
macro_rules! tripped {
    ($function:ident($($argument:expr),*)) => {
        panicking(|| unsafe { $function($($argument),*) })
    };
}

fn string(text: &str) -> MMLString {
    MMLString { data: text.as_ptr().cast(), length: text.len() }
}

fn is_empty(string: MMLString) -> bool {
    string.data.is_null() && string.length == 0
}

fn font(name: &str) -> Vec<u8> {
    std::fs::read(common::repository().join("tests/fixtures/ExternalFixtures/fonts").join(name)).unwrap()
}

fn face(bytes: &[u8], outline: MMLFontData) -> *const MMLFace {
    let face = unsafe { mml_face_new(MMLFontData { bytes: bytes.as_ptr(), length: bytes.len(), ..outline }, 0, null(), 0) };
    assert!(!face.is_null());
    face
}

const PLAIN: MMLFontData = MMLFontData { bytes: null(), length: 0, release: None, ink: None, context: null_mut(), outline: None };

fn parsed(markup: &str) -> *mut MMLNode {
    let mut node = null_mut();
    assert_eq!(unsafe { mml_node_parse(markup.as_ptr(), markup.len(), &mut node, null_mut()) }, MMLStatus::Ok);
    node
}

fn laid_out(node: *const MMLNode, fonts: *const MMLFonts) -> *mut MMLLayout {
    let mut layout = null_mut();
    assert_eq!(unsafe { mml_layout_new(node, fonts, &mml_style(20.0), f64::INFINITY, f64::NAN, &mut layout, null_mut()) }, MMLStatus::Ok);
    layout
}

unsafe extern "C" fn count_attribute(context: *mut c_void, _: MMLString, _: MMLString) {
    unsafe { *context.cast::<usize>() += 1 };
}

unsafe extern "C" fn compose(_: *mut c_void, _: MMLPhrase, _: *const MMLString, _: usize, _: i64, _: bool, _: *mut MMLText) {}

#[test]
#[allow(unused_unsafe)]
fn every_function_returns_from_a_panic() {
    let bytes = font("MathMLBidiTest.ttf");
    let markup = "<math><mi id='a'>x</mi><mo>+</mo><mn>1</mn></math>";
    unsafe {
        // The library says nothing of itself.
        assert_eq!((tripped!(mml_abi_version()), tripped!(mml_features())), (0, 0));
        assert!(is_empty(tripped!(mml_version())));

        // Texts.
        assert!(is_empty(tripped!(mml_string(c"abc".as_ptr()))));
        let text = MMLText::new("a".to_string());
        tripped!(mml_text_append(text, string("b")));
        assert!(is_empty(tripped!(mml_text_string(text))));
        tripped!(mml_text_free(text));
        assert_eq!(mml_text_string(text).length, 1, "neither added to nor freed");
        mml_text_free(text);

        // Trees. What a function hands out is NULL, whatever was there.
        let (mut node, mut detail) = (dangling_mut(), dangling_mut());
        assert_eq!(tripped!(mml_node_parse(markup.as_ptr(), markup.len(), &mut node, &mut detail)), MMLStatus::Internal);
        assert!(node.is_null() && detail.is_null());
        assert_eq!(tripped!(mml_node_parse(markup.as_ptr(), markup.len(), null_mut(), null_mut())), MMLStatus::Internal);
        let (mut node, mut detail) = (dangling_mut(), dangling_mut());
        assert_eq!(tripped!(mml_node_parse_latex(markup.as_ptr(), markup.len(), &mut node, &mut detail)), MMLStatus::Internal);
        assert!(node.is_null() && detail.is_null());
        assert_eq!(tripped!(mml_node_parse_latex(markup.as_ptr(), markup.len(), null_mut(), null_mut())), MMLStatus::Internal);
        assert!(tripped!(mml_node_new(string("mi"))).is_null());
        let (node, child) = (parsed(markup), mml_node_new(string("mtext")));
        let first = mml_node_child(node, 0).cast_mut();
        mml_node_set_token_text_offset(first, 1);
        tripped!(mml_node_set_attribute(first, string("href"), string("b")));
        tripped!(mml_node_set_text(first, string("y")));
        tripped!(mml_node_set_token_text_offset(first, 0));
        tripped!(mml_node_add_child(node, child));
        tripped!(mml_node_free(node));
        let mut attributes = 0usize;
        tripped!(mml_node_each_attribute(first, (&raw mut attributes).cast(), Some(count_attribute)));
        assert_eq!(attributes, 0);
        mml_node_each_attribute(first, (&raw mut attributes).cast(), Some(count_attribute));
        assert_eq!((attributes, mml_node_text(first).length, mml_node_token_text_offset(first), mml_node_child_count(node)), (1, 1, 1, 3), "nothing was changed");
        assert!(is_empty(tripped!(mml_node_name(first))) && is_empty(tripped!(mml_node_text(first))));
        assert_eq!((tripped!(mml_node_token_text_offset(first)), tripped!(mml_node_child_count(node))), (-1, 0));
        let mut places = [7i64; 3];
        assert_eq!((tripped!(mml_node_child_token_text_offsets_utf16(node, places.as_mut_ptr(), 3)), places), (0, [7; 3]), "nothing was written");
        assert!(tripped!(mml_node_child(node, 0)).is_null());
        // The child was not taken.
        mml_node_free(child);

        // A tree that is handed over. Nothing is opened, set or closed, and nothing is lent.
        assert!(tripped!(mml_tree_new()).is_null());
        let tree = mml_tree_new();
        assert!(!tripped!(mml_tree_open(tree, string("math"))));
        assert!(mml_tree_open(tree, string("math")));
        assert!(!tripped!(mml_tree_wants_child(tree)));
        assert!(mml_tree_wants_child(tree) && mml_tree_open(tree, string("mtext")));
        tripped!(mml_tree_set_attribute(tree, string("href"), string("b")));
        tripped!(mml_tree_set_text(tree, string("y")));
        mml_tree_set_text(tree, string("ab"));
        assert!(mml_tree_open(tree, string("mglyph")));
        mml_tree_set_attribute(tree, string("src"), string("a"));
        mml_tree_close(tree);
        assert!(mml_tree_open(tree, string("malignmark")));
        tripped!(mml_tree_set_token_text_offset(tree, 1));
        tripped!(mml_tree_set_token_text_offset_utf16(tree, 1));
        mml_tree_close(tree);
        tripped!(mml_tree_close(tree));
        assert!(mml_tree_node(tree).is_null(), "the token is still open");
        mml_tree_close(tree);
        mml_tree_close(tree);
        tripped!(mml_tree_free(tree));
        assert!(tripped!(mml_tree_node(tree)).is_null() && !tripped!(mml_tree_is_whole(tree)));
        assert_eq!(tripped!(mml_tree_source_count(tree)), 0);
        assert!(is_empty(tripped!(mml_tree_source(tree, 0))));
        let token = mml_node_child(mml_tree_node(tree), 0);
        let mut attributes = 0usize;
        mml_node_each_attribute(token, (&raw mut attributes).cast(), Some(count_attribute));
        assert_eq!((attributes, mml_node_text(token).length, mml_node_child_count(token), mml_node_token_text_offset(mml_node_child(token, 1))), (0, 2, 2, -1), "nothing was changed");
        assert!(mml_tree_is_whole(tree) && mml_tree_source_count(tree) == 1 && mml_tree_source(tree, 0).length == 1);
        mml_tree_free(tree);

        // Faces and fonts.
        assert!(tripped!(mml_face_new(MMLFontData { bytes: bytes.as_ptr(), length: bytes.len(), ..PLAIN }, 0, null(), 0)).is_null());
        assert_eq!(tripped!(mml_font_index_named(bytes.as_ptr(), bytes.len(), string("MathMLBidiTest-Regular"))), -1);
        let variation = MMLVariation { tag: 0x7767_6874, value: 650.0 };
        let face = mml_face_new(MMLFontData { bytes: bytes.as_ptr(), length: bytes.len(), ..PLAIN }, 0, &variation, 1);
        assert!(tripped!(mml_face_retain(face)).is_null());
        tripped!(mml_face_release(face));
        let mut length = 7;
        assert!(tripped!(mml_face_data(face, &mut length)).is_null() && length == 0);
        assert!(tripped!(mml_face_data(face, null_mut())).is_null());
        assert_eq!((tripped!(mml_face_index(face)), tripped!(mml_face_variation_count(face)), tripped!(mml_face_variation(face, 0)).tag), (0, 0, 0));
        assert!(tripped!(mml_fonts_new(&face, 1, null())).is_null());
        assert!(tripped!(mml_fonts_new_with_system_fallback(&face, 1)).is_null());
        let fonts = mml_fonts_new(&face, 1, null());
        tripped!(mml_fonts_free(fonts));

        // Layouts.
        let image = tripped!(mml_image(string("a"), 1.0, 2.0));
        assert!(is_empty(image.source) && (image.width, image.height, image.stretch) == (0.0, 0.0, 0) && image.italic_correction.is_nan());
        let style = tripped!(mml_style(20.0));
        assert!((style.font_size, style.color.alpha, style.image_count) == (0.0, 0.0, 0) && style.images.is_null());
        let style = mml_style(20.0);
        let (mut layout, mut detail) = (dangling_mut(), dangling_mut());
        assert_eq!(tripped!(mml_layout_new(node, fonts, &style, f64::INFINITY, f64::NAN, &mut layout, &mut detail)), MMLStatus::Internal);
        assert!(layout.is_null() && detail.is_null());
        assert_eq!(tripped!(mml_layout_new(node, fonts, &style, f64::INFINITY, f64::NAN, null_mut(), null_mut())), MMLStatus::Internal);
        let layout = laid_out(node, fonts);
        tripped!(mml_layout_free(layout));
        assert_eq!((tripped!(mml_layout_metrics(layout)).width, tripped!(mml_layout_row_count(layout)), tripped!(mml_layout_row(layout, 0)).width), (0.0, 0, 0.0));
        let mut count = 7;
        assert!(tripped!(mml_layout_commands(layout, 0, &mut count)).is_null() && count == 0);
        count = 7;
        assert!(tripped!(mml_layout_elements(layout, 0, &mut count)).is_null() && count == 0);
        assert!(tripped!(mml_layout_commands(layout, 0, null_mut())).is_null() && tripped!(mml_layout_elements(layout, 0, null_mut())).is_null());
        assert_eq!(tripped!(mml_layout_face_count(layout)), 0);
        assert!(tripped!(mml_layout_face(layout, 0)).is_null());

        // Speech.
        let mut words = [MMLString::EMPTY; MMLWord::Count as usize];
        let mut before = 7;
        assert!(!tripped!(mml_builtin_words(string("en"), words.as_mut_ptr(), &mut before)));
        assert!(before == 7 && words.iter().all(|&word| is_empty(word)), "nothing was written");
        assert!(is_empty(tripped!(mml_builtin_ordinal(string("en"), 0)).index));
        assert!(tripped!(mml_builtin_compose(string("en"), MMLPhrase::Join as u32, [string("a")].as_ptr(), 1, 0, false)).is_null());
        assert!(mml_builtin_words(string("en"), words.as_mut_ptr(), &mut before));
        let vocabulary = MMLVocabulary { language: string("eo"), words: words.as_ptr(), accents_before: before, ordinals: null(), ordinal_count: 0, context: null_mut(), compose: Some(compose), release: None };
        assert!(tripped!(mml_catalog_new(&vocabulary, 1)).is_null());
        let catalog = mml_catalog_new(&vocabulary, 1);
        tripped!(mml_catalog_free(catalog));
        assert_eq!(tripped!(mml_catalog_language_count(catalog)), 0);
        assert!(is_empty(tripped!(mml_catalog_language(catalog, 0))));
        let mut language = dangling_mut();
        assert!(tripped!(mml_node_read(node, string("en"), catalog, &mut language)).is_null() && language.is_null());
        assert!(tripped!(mml_node_read(node, string("en"), catalog, null_mut())).is_null());

        // Every object is as it was: what was not freed above is used, and freed now.
        let mut count = 0;
        assert!(!mml_layout_commands(layout, 0, &mut count).is_null() && count == 3);
        assert_eq!((mml_layout_elements(layout, 0, &mut count), count).1, 1);
        assert_eq!((mml_layout_face(layout, 0), mml_face_variation_count(face), mml_catalog_language_count(catalog)), (face, 1, 1 + mml_catalog_language_count(null())));
        let reading = mml_node_read(node, string("en"), catalog, &mut language);
        assert_eq!((mml_text_string(reading).length, mml_text_string(language).length), ("x plus 1".len(), 2));
        for text in [reading, language] {
            mml_text_free(text);
        }
        mml_catalog_free(catalog);
        mml_layout_free(layout);
        mml_fonts_free(fonts);
        mml_face_release(face);
        mml_node_free(node);
    }
}

/// A panic where a host's `outline` hands its elements over leaves the glyph without an outline, and the
/// layout that asked for it is made all the same.
#[test]
fn a_panic_inside_a_callback_stays_inside_the_layout() {
    type Add = unsafe extern "C" fn(*mut c_void, *const MMLPathElement, usize);
    unsafe extern "C" fn outline(context: *mut c_void, _: u16, path: *mut c_void, add: Add) -> bool {
        let line = |verb, x| MMLPathElement { verb: verb as u32, points: [MMLPoint { x, y: x }, MMLPoint { x: 0.0, y: 0.0 }, MMLPoint { x: 0.0, y: 0.0 }] };
        let elements = [line(MMLPathVerb::Move, 0.0), line(MMLPathVerb::Line, 500.0), line(MMLPathVerb::Line, 900.0)];
        unsafe {
            add(path, elements.as_ptr(), 2);
            PANICS_NEXT.set(*context.cast::<bool>());
            add(path, elements[2..].as_ptr(), 1);
        }
        assert!(!PANICS_NEXT.get());
        true
    }
    // A font with a MATH table: the core strokes a sign of its own for one without.
    let bytes = font("radical-rulethickness8000.otf");
    for mut panics in [false, true] {
        let face = face(&bytes, MMLFontData { outline: Some(outline), context: (&raw mut panics).cast(), ..PLAIN });
        unsafe {
            let fonts = mml_fonts_new(&face, 1, null());
            let node = parsed("<math><msqrt><mspace width='1em' height='1em'/></msqrt></math>");
            let layout = laid_out(node, fonts);
            let mut count = 0;
            let commands = std::slice::from_raw_parts(mml_layout_commands(layout, 0, &mut count), count);
            assert_eq!(commands.iter().any(|command| command.kind == MMLCommandKind::Path), !panics);
            mml_layout_free(layout);
            mml_node_free(node);
            mml_fonts_free(fonts);
            mml_face_release(face);
        }
    }
}
