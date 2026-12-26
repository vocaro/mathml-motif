//! Faces, and the stacks of them that formulas are laid out with.

use std::ffi::c_void;
use std::sync::Arc;

#[cfg(feature = "system-fonts")]
use math_motif::font::SystemFonts;
use math_motif::font::{MeasureInk, ReadOutline, Bounds, Face, Fallback, FontBytes, FontStack};
use math_motif::geometry::Path;
use read_fonts::types::Tag;

use crate::common::{Context, MMLString, free, lend_slice, own, slice};
use crate::guard;
use crate::layout::{MMLPathElement, MMLRect, add_path_element};

/// One instance of a font: its bytes, its index in them and its variation settings. Counted
/// references share it.
pub struct MMLFace {
    _private: [u8; 0],
}

/// A font variation setting, in user coordinates.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct MMLVariation {
    /// The axis's tag as a big-endian number: 0x77676874 for `wght`.
    pub tag: u32,
    pub value: f64,
}

/// A font file's bytes.
#[repr(C)]
pub struct MMLFontData {
    pub bytes: *const u8,
    pub length: usize,
    /// NULL to copy the bytes. Nothing then tells the host when `context` is no longer used: with
    /// `ink` or `outline`, it must stay valid until the last reference to the face is gone, those
    /// of fonts and layouts included. Otherwise the bytes are used where they are, and must stay
    /// there unchanged, and `context` valid, until `release` is called with `context`: once, on any
    /// thread, also when no face is made.
    pub release: Option<unsafe extern "C" fn(context: *mut c_void)>,
    /// NULL to measure glyphs by their outlines in a Rust ink build. Native ink builds require this
    /// callback for every face. It also supports pictures and Apple's `hvgl` outlines in Rust builds:
    /// sets `ink` to what `glyph` covers, in design units with y up, or returns false for nothing.
    /// Any thread may call it, and several at once, also for the same glyph. It may itself lay out
    /// with this face.
    pub ink: Option<unsafe extern "C" fn(context: *mut c_void, glyph: u16, ink: *mut MMLRect) -> bool>,
    pub context: *mut c_void,
    /// NULL to read outlines from the font in a Rust ink build. A native ink build without this callback
    /// draws the sign of a root and its bar apart, and leaves a root's index where the font's constants put
    /// it. Calls `add` with `path` and the elements of `glyph`'s outline, in order and in one call or more,
    /// in design units with y up, or returns false for a glyph without an outline. An element whose verb
    /// is no `MMLPathVerb` leaves the glyph without one. Any thread may call it, and several at once, also
    /// for the same glyph. It may itself lay out with this face.
    pub outline: Option<
        unsafe extern "C" fn(
            context: *mut c_void,
            glyph: u16,
            path: *mut c_void,
            add: unsafe extern "C" fn(path: *mut c_void, elements: *const MMLPathElement, count: usize),
        ) -> bool,
    >,
}

/// What a host's `outline` adds to, behind the `path` it is given.
struct HostOutline {
    path: Path,
    /// Whether every element so far had a verb that is one.
    is_valid: bool,
}

impl HostOutline {
    /// # Safety
    /// `path` must be NULL or what `outline` was called with.
    unsafe fn at<'a>(path: *mut c_void) -> Option<&'a mut HostOutline> {
        unsafe { path.cast::<HostOutline>().as_mut() }
    }
}

/// Adds what a host's `outline` hands over to the `HostOutline` that `path` is.
unsafe extern "C" fn add_elements(path: *mut c_void, elements: *const MMLPathElement, count: usize) {
    guard!(unsafe { HostOutline::at(path) }.map_or((), |outline| outline.is_valid = false), {
        let Some(outline) = (unsafe { HostOutline::at(path) }) else { return };
        for element in unsafe { slice(elements, count) } {
            outline.is_valid &= add_path_element(&mut outline.path, element);
        }
    })
}

struct SharedBytes {
    bytes: *const u8,
    length: usize,
    _context: Arc<Context>,
}

// The bytes do not change, as `MMLFontData` requires.
unsafe impl Send for SharedBytes {}
unsafe impl Sync for SharedBytes {}

impl AsRef<[u8]> for SharedBytes {
    fn as_ref(&self) -> &[u8] {
        unsafe { slice(self.bytes, self.length) }
    }
}

/// The face at `index` of a font file or collection, with at most `MML_LIMIT_VARIATIONS` variation
/// settings; those with values that are not finite are dropped. NULL when it is no font. Release it
/// with `mml_face_release`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn mml_face_new(data: MMLFontData, index: u32, variations: *const MMLVariation, variation_count: usize) -> *const MMLFace {
    guard!(std::ptr::null(), {
        // Whatever comes of the rest, the context is released with the last thing that has it.
        let context = Arc::new(Context { pointer: data.context, release: data.release });
        let bytes: FontBytes = match data.release {
            Some(_) => Arc::new(SharedBytes { bytes: data.bytes, length: data.length, _context: context.clone() }),
            None => Arc::new(unsafe { slice(data.bytes, data.length) }.to_vec()),
        };
        let variations: Vec<(Tag, f64)> = unsafe { slice(variations, variation_count) }.iter().map(|axis| (Tag::from_u32(axis.tag), axis.value)).collect();
        let outlines = context.clone();
        let host_outline = data.outline.map(|read| -> ReadOutline {
            Box::new(move |glyph| {
                let mut outline = HostOutline { path: Path::new(), is_valid: true };
                let has_outline = unsafe { read(outlines.pointer, glyph, (&raw mut outline).cast(), add_elements) };
                (has_outline && outline.is_valid).then_some(outline.path)
            })
        });
        let host_ink = data.ink.map(|measure| -> MeasureInk {
            Box::new(move |glyph| {
                let mut ink = MMLRect { x: 0.0, y: 0.0, width: 0.0, height: 0.0 };
                let is_drawn = unsafe { measure(context.pointer, glyph, &mut ink) };
                is_drawn.then_some(Bounds { x: ink.x, y: ink.y, width: ink.width, height: ink.height })
            })
        });
        let face = Face::from_bytes_with_ink(bytes, index, &variations, host_ink);
        let face = match host_outline {
            Some(read) => face.map(|face| face.with_outline(read)),
            None => face,
        };
        lend(face.map(Arc::new))
    })
}

/// The index of the face with this PostScript name in a font file or collection, or -1.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn mml_font_index_named(bytes: *const u8, length: usize, name: MMLString) -> i64 {
    guard!(-1, Face::index_named(unsafe { slice(bytes, length) }, &unsafe { name.text() }).map_or(-1, i64::from))
}

/// Adds a reference to `face`, and returns it.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn mml_face_retain(face: *const MMLFace) -> *const MMLFace {
    guard!(std::ptr::null(), {
        if !face.is_null() {
            unsafe { Arc::increment_strong_count(face.cast::<Face>()) };
        }
        face
    })
}

/// Drops a reference to `face`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn mml_face_release(face: *const MMLFace) {
    guard!((), drop(unsafe { take(face) }))
}

/// The bytes `face` was made from, to draw with exactly the font a formula was laid out with.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn mml_face_data(face: *const MMLFace, length: *mut usize) -> *const u8 {
    guard!(unsafe { lend_slice(&[], length) }, {
        let data = unsafe { face.cast::<Face>().as_ref() }.map_or(&[][..], Face::data);
        unsafe { lend_slice(data, length) }
    })
}

/// The face's index in its bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn mml_face_index(face: *const MMLFace) -> u32 {
    guard!(0, unsafe { face.cast::<Face>().as_ref() }.map_or(0, Face::index))
}

/// How many variation settings the face has.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn mml_face_variation_count(face: *const MMLFace) -> usize {
    guard!(0, unsafe { face.cast::<Face>().as_ref() }.map_or(0, |face| face.variations().len()))
}

const NO_VARIATION: MMLVariation = MMLVariation { tag: 0, value: 0.0 };

/// The variation setting at `index`, zero past the last.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn mml_face_variation(face: *const MMLFace, index: usize) -> MMLVariation {
    guard!(NO_VARIATION, {
        let setting = unsafe { face.cast::<Face>().as_ref() }.and_then(|face| face.variations().get(index));
        setting.map_or(NO_VARIATION, |&(tag, value)| MMLVariation { tag: u32::from_be_bytes(tag.to_be_bytes()), value })
    })
}

/// A reference for C to own.
pub(crate) fn lend(face: Option<Arc<Face>>) -> *const MMLFace {
    face.map_or(std::ptr::null(), |face| Arc::into_raw(face).cast())
}

/// The reference that C gives up.
///
/// # Safety
/// `face` must be NULL or a reference from [`lend`] or `mml_face_retain`, not used again.
unsafe fn take(face: *const MMLFace) -> Option<Arc<Face>> {
    (!face.is_null()).then(|| unsafe { Arc::from_raw(face.cast()) })
}

/// Where a host finds faces for what its own faces lack. The functions may be called by any thread
/// that lays out, by several at once. Each returns a reference that layout releases, or NULL when
/// there is no such face, and should return the same face for the same font.
#[repr(C)]
pub struct MMLFallback {
    pub context: *mut c_void,
    /// A face with a glyph for `character`, a Unicode scalar value.
    pub face_for: Option<unsafe extern "C" fn(context: *mut c_void, character: u32) -> *const MMLFace>,
    /// The installed font with exactly this PostScript, full or family name, for an `mglyph` with
    /// `fontfamily` and `index`. Never another in its place. May be NULL.
    pub face_named: Option<unsafe extern "C" fn(context: *mut c_void, name: MMLString, bold: bool, italic: bool) -> *const MMLFace>,
    /// Called with `context` once, on any thread, when nothing uses it any more. May be NULL.
    pub release: Option<unsafe extern "C" fn(context: *mut c_void)>,
}

struct HostFallback {
    face_for: Option<unsafe extern "C" fn(*mut c_void, u32) -> *const MMLFace>,
    face_named: Option<unsafe extern "C" fn(*mut c_void, MMLString, bool, bool) -> *const MMLFace>,
    context: Context,
}

impl Fallback for HostFallback {
    fn face_for(&self, character: char) -> Option<Arc<Face>> {
        unsafe { take(self.face_for?(self.context.pointer, character.into())) }
    }

    fn face_named(&self, name: &str, bold: bool, italic: bool) -> Option<Arc<Face>> {
        unsafe { take(self.face_named?(self.context.pointer, MMLString::lend(name), bold, italic)) }
    }
}

/// The faces formulas are drawn with, and where to look past them.
pub struct MMLFonts(pub(crate) FontStack);

/// # Safety
/// `faces` must have `count` faces or NULLs.
unsafe fn stack(faces: *const *const MMLFace, count: usize) -> Option<FontStack> {
    let mut faces = unsafe { slice(faces, count) }.iter().map(|&face| unsafe { take(mml_face_retain(face)) });
    let primary = FontStack::new(faces.next()??);
    faces.try_fold(primary, |stack, face| Some(stack.with_face(face?)))
}

/// Fonts to lay out with. The first face is the math font; a character it lacks takes the first of
/// the others that has it, then `fallback`'s, which may be NULL. NULL without a face, or with a NULL
/// among the faces. The faces are retained, and `fallback` is copied. Free it with `mml_fonts_free`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn mml_fonts_new(faces: *const *const MMLFace, count: usize, fallback: *const MMLFallback) -> *mut MMLFonts {
    guard!(std::ptr::null_mut(), {
        let fallback = unsafe { fallback.as_ref() }.map(|host| HostFallback {
            face_for: host.face_for,
            face_named: host.face_named,
            context: Context { pointer: host.context, release: host.release },
        });
        let stack = unsafe { stack(faces, count) };
        own(stack.map(|stack| {
            MMLFonts(match fallback {
                Some(fallback) => stack.with_fallback(Arc::new(fallback)),
                None => stack,
            })
        }))
    })
}

/// `mml_fonts_new` with the operating system's own choice of fallback fonts. The first use reads the
/// list of installed fonts, so keep the result. NULL also where the library was built without the
/// `system-fonts` feature.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn mml_fonts_new_with_system_fallback(faces: *const *const MMLFace, count: usize) -> *mut MMLFonts {
    guard!(std::ptr::null_mut(), {
        #[cfg(feature = "system-fonts")]
        {
            let stack = unsafe { stack(faces, count) };
            own(stack.map(|stack| MMLFonts(stack.with_fallback(Arc::new(SystemFonts::new())))))
        }
        #[cfg(not(feature = "system-fonts"))]
        {
            let _ = (faces, count);
            std::ptr::null_mut()
        }
    })
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn mml_fonts_free(fonts: *mut MMLFonts) {
    guard!((), unsafe { free(fonts) })
}
