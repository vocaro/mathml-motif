//! The markup tree: parsed, built by a host, and read back.

use std::ffi::c_void;

use math_motif::mathml::Node;
#[cfg(any(feature = "rust-xml", all(feature = "native-xml", any(target_vendor = "apple", target_os = "windows"))))]
use math_motif::mathml::parse;

use crate::common::{MMLStatus, MMLString, MMLText, finish, free, internal, own};
use crate::guard;
use crate::units;
#[cfg(any(feature = "latex", feature = "rust-xml", all(feature = "native-xml", any(target_vendor = "apple", target_os = "windows"))))]
use crate::common::slice;

/// One MathML element, with its attributes, text and children.
pub struct MMLNode {
    _private: [u8; 0],
}

/// # Safety
/// `node` must be NULL or lent or given by this interface.
pub(crate) unsafe fn node<'a>(node: *const MMLNode) -> Option<&'a Node> {
    unsafe { node.cast::<Node>().as_ref() }
}

/// Parses a MathML document or fragment: UTF-8, UTF-16, or the encoding its XML declaration names.
/// On success `*result` is a tree to free with `mml_node_free`; otherwise it is NULL, and
/// `*detail`, unless `detail` is NULL, may be a text to free with `mml_text_free`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn mml_node_parse(data: *const u8, length: usize, result: *mut *mut MMLNode, detail: *mut *mut MMLText) -> MMLStatus {
    guard!(unsafe { internal(result, detail) }, unsafe {
        finish::<Node>(result.cast(), detail, || {
            #[cfg(any(feature = "rust-xml", all(feature = "native-xml", any(target_vendor = "apple", target_os = "windows"))))]
            { parse(slice(data, length)) }
            #[cfg(not(any(feature = "rust-xml", all(feature = "native-xml", any(target_vendor = "apple", target_os = "windows")))))]
            { let _ = (data, length); Err(math_motif::Error::Unsupported("MathML parser unavailable".into())) }
        })
    })
}

/// Parses UTF-8 LaTeX math. Returns unsupported when this parser is absent from the build.
/// Ownership and errors are as for `mml_node_parse`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn mml_node_parse_latex(data: *const u8, length: usize, result: *mut *mut MMLNode, detail: *mut *mut MMLText) -> MMLStatus {
    guard!(unsafe { internal(result, detail) }, unsafe {
        finish::<Node>(result.cast(), detail, || {
            #[cfg(feature = "latex")]
            { math_motif::latex::parse(slice(data, length)) }
            #[cfg(not(feature = "latex"))]
            { let _ = (data, length); Err(math_motif::Error::Unsupported("LaTeX parser unavailable".into())) }
        })
    })
}

/// An element without attributes, text or children, such as `mfrac`. Free it with `mml_node_free`,
/// or give it to `mml_node_add_child`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn mml_node_new(name: MMLString) -> *mut MMLNode {
    guard!(std::ptr::null_mut(), own(Some(Node::new(unsafe { name.text() }))).cast())
}

/// Frees an element and its descendants. Never free a child: it belongs to its parent.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn mml_node_free(node: *mut MMLNode) {
    guard!((), unsafe { free(node.cast::<Node>()) })
}

/// Sets the attribute with this local name.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn mml_node_set_attribute(node: *mut MMLNode, name: MMLString, value: MMLString) {
    guard!((), {
        if let Some(node) = unsafe { node.cast::<Node>().as_mut() } {
            node.attributes.insert(unsafe { name.text() }.into_owned(), unsafe { value.text() }.into_owned());
        }
    })
}

/// Sets the text of a token (`mi`, `mn`, `mo`, `mtext` or `ms`). U+FFFC marks where each `mglyph`
/// child stands in it; children without one follow the text.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn mml_node_set_text(node: *mut MMLNode, text: MMLString) {
    guard!((), {
        if let Some(node) = unsafe { node.cast::<Node>().as_mut() } {
            node.text = unsafe { text.text() }.into_owned();
        }
    })
}

/// Places an `malignmark` in the text of the token it is a child of, in bytes of UTF-8 from its
/// start. A negative offset, as without this call, places it after the text.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn mml_node_set_token_text_offset(node: *mut MMLNode, offset: i64) {
    guard!((), {
        if let Some(node) = unsafe { node.cast::<Node>().as_mut() } {
            node.token_text_offset = usize::try_from(offset).ok();
        }
    })
}

/// Adds `child`, a tree that the caller owns, after the children `parent` has, and takes it: do not use
/// or free it afterward. Without a parent, `child` is freed. A node is not added to itself, and stays
/// the caller's.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn mml_node_add_child(parent: *mut MMLNode, child: *mut MMLNode) {
    guard!((), {
        if child.is_null() || child == parent {
            return;
        }
        let child = *unsafe { Box::from_raw(child.cast::<Node>()) };
        if let Some(parent) = unsafe { parent.cast::<Node>().as_mut() } {
            parent.children.push(child);
        }
    })
}

/// The element's local name.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn mml_node_name(node: *const MMLNode) -> MMLString {
    guard!(MMLString::EMPTY, unsafe { self::node(node) }.map_or(MMLString::EMPTY, |node| MMLString::lend(&node.name)))
}

/// A token's text, with U+FFFC where each `mglyph` stands.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn mml_node_text(node: *const MMLNode) -> MMLString {
    guard!(MMLString::EMPTY, unsafe { self::node(node) }.map_or(MMLString::EMPTY, |node| MMLString::lend(&node.text)))
}

/// Where an `malignmark` stands in its token's text, in bytes of UTF-8, or -1.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn mml_node_token_text_offset(node: *const MMLNode) -> i64 {
    guard!(-1, unsafe { self::node(node) }.and_then(|node| node.token_text_offset).map_or(-1, |offset| offset as i64))
}

/// Where the children of `token` stand in its text, in UTF-16 units: for each of its first `count`
/// children, in their order, the place of an `malignmark` or -1 for a child without one. `offsets`
/// has room for `count` numbers. Returns how many were written: `count`, or the number of children
/// where that is less.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn mml_node_child_token_text_offsets_utf16(token: *const MMLNode, offsets: *mut i64, count: usize) -> usize {
    guard!(0, {
        let Some(token) = (unsafe { self::node(token) }) else { return 0 };
        if offsets.is_null() {
            return 0;
        }
        let count = count.min(token.children.len());
        let offsets = unsafe { std::slice::from_raw_parts_mut(offsets, count) };
        let mut known = None;
        for (place, child) in offsets.iter_mut().zip(&token.children) {
            *place = child.token_text_offset.map_or(-1, |offset| {
                units::units_before(&token.text, known.get_or_insert_with(|| units::index(&token.text)), offset) as i64
            });
        }
        count
    })
}

/// Calls `visit` with each attribute's local name and value, in the order of their names.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn mml_node_each_attribute(
    node: *const MMLNode,
    context: *mut c_void,
    visit: Option<unsafe extern "C" fn(context: *mut c_void, name: MMLString, value: MMLString)>,
) {
    guard!((), {
        if let (Some(node), Some(visit)) = (unsafe { self::node(node) }, visit) {
            for (name, value) in &node.attributes {
                unsafe { visit(context, MMLString::lend(name), MMLString::lend(value)) };
            }
        }
    })
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn mml_node_child_count(node: *const MMLNode) -> usize {
    guard!(0, unsafe { self::node(node) }.map_or(0, |node| node.children.len()))
}

/// The child at `index`, NULL past the last. It belongs to `node`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn mml_node_child(node: *const MMLNode, index: usize) -> *const MMLNode {
    guard!(std::ptr::null(), unsafe { self::node(node) }.and_then(|node| node.children.get(index)).map_or(std::ptr::null(), |child| std::ptr::from_ref(child).cast()))
}
