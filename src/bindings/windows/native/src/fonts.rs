//! The fonts formulas are laid out and drawn with on Windows, which DirectWrite finds.

use std::collections::HashMap;
use std::ffi::c_void;
use std::sync::{Arc, Mutex, OnceLock};

use math_motif_c::common::MMLString;
use math_motif_c::font::{MMLFace, MMLFallback, MMLFontData, MMLFonts, MMLVariation, mml_face_new, mml_face_release, mml_face_retain, mml_fonts_free, mml_fonts_new};
use math_motif_c::guard;
use math_motif_c::layout::{MMLPathElement, MMLPathVerb, MMLPoint, MMLRect};
use math_motif_c::limits::MML_LIMIT_VARIATIONS;

use windows::Win32::Graphics::Direct2D::Common::*;
use windows::Win32::Graphics::DirectWrite::*;
use windows::core::{BOOL, HSTRING, Interface, PCWSTR, implement, w};
use windows_numerics::Vector2;

/// The most characters whose fallback face is remembered.
const REMEMBERED_CHARACTERS: usize = 4_096;
/// The most names whose face is remembered.
const REMEMBERED_NAMES: usize = 128;

/// PostScript names tried in order when the caller names no font: those of the Swift package, the
/// last of which Windows comes with.
const DEFAULT_NAMES: [&str; 4] = ["STIXTwoMath-Regular", "STIXTwoMath", "LatinModernMath-Regular", "CambriaMath"];
/// The last resort when no math font is installed: a serif text font.
const FALLBACK_NAME: &str = "TimesNewRomanPSMT";

/// Tables of glyphs that the core cannot measure: pictures in place of outlines.
const UNREAD: [&[u8; 4]; 3] = [b"CBDT", b"sbix", b"SVG "];

/// A DirectWrite object in a place that threads share. DirectWrite's factory, faces and fallback are
/// free-threaded.
pub(crate) struct Shared<T>(pub T);

unsafe impl<T> Send for Shared<T> {}
unsafe impl<T> Sync for Shared<T> {}

/// DirectWrite's shared factory, or `None` where there is none to be had.
pub(crate) fn factory() -> Option<&'static IDWriteFactory3> {
    static FACTORY: OnceLock<Option<Shared<IDWriteFactory3>>> = OnceLock::new();
    FACTORY.get_or_init(|| unsafe { DWriteCreateFactory::<IDWriteFactory3>(DWRITE_FACTORY_TYPE_SHARED) }.ok().map(Shared)).as_ref().map(|shared| &shared.0)
}

/// A table's tag as DirectWrite numbers them: its first letter in the low byte.
fn table_tag(name: &[u8; 4]) -> u32 {
    u32::from_le_bytes(*name)
}

/// One font as both sides have it: DirectWrite's, which finds and draws it, and the core's, which
/// shapes and measures with the same bytes.
pub(crate) struct Face {
    pub direct: IDWriteFontFace,
    /// A reference to the core's face.
    pub core: *const MMLFace,
    /// Whether the font has layers of color, which are drawn one by one.
    pub is_colored: bool,
}

unsafe impl Send for Face {}
unsafe impl Sync for Face {}

impl Drop for Face {
    fn drop(&mut self) {
        unsafe { mml_face_release(self.core) }
    }
}

/// What the core's face keeps: the stream its bytes are read through, the piece of it that holds them,
/// and the face that measures its glyphs.
struct Kept {
    stream: IDWriteFontFileStream,
    fragment: *mut c_void,
    direct: IDWriteFontFace,
}

unsafe extern "C" fn release_kept(context: *mut c_void) {
    guard!((), {
        let kept = unsafe { Box::from_raw(context.cast::<Kept>()) };
        unsafe { kept.stream.ReleaseFileFragment(kept.fragment) };
    })
}

/// What a glyph covers, from DirectWrite's metrics of it, in design units with y up.
unsafe extern "C" fn measure_ink(context: *mut c_void, glyph: u16, ink: *mut MMLRect) -> bool {
    guard!(false, {
        let kept = unsafe { &*context.cast::<Kept>() };
        let mut metrics = DWRITE_GLYPH_METRICS::default();
        if unsafe { kept.direct.GetDesignGlyphMetrics(&glyph, 1, &mut metrics, false) }.is_err() {
            return false;
        }
        let width = metrics.advanceWidth as f64 - metrics.leftSideBearing as f64 - metrics.rightSideBearing as f64;
        let top = metrics.verticalOriginY as f64 - metrics.topSideBearing as f64;
        let bottom = metrics.verticalOriginY as f64 - metrics.advanceHeight as f64 + metrics.bottomSideBearing as f64;
        if !(width > 0.0 && top > bottom) {
            if !cfg!(feature = "native-ink") { return false; }
            unsafe { ink.write(MMLRect { x: 0.0, y: 0.0, width: 0.0, height: 0.0 }) };
            return true;
        }
        unsafe { ink.write(MMLRect { x: metrics.leftSideBearing as f64, y: bottom, width, height: top - bottom }) };
        true
    })
}

/// Hands an outline to the core as DirectWrite draws it. The core's y goes up and DirectWrite's down.
#[implement(ID2D1SimplifiedGeometrySink)]
struct Outline {
    path: *mut c_void,
    add: unsafe extern "C" fn(*mut c_void, *const MMLPathElement, usize),
}

impl Outline {
    fn element(&self, verb: MMLPathVerb, points: [Vector2; 3]) {
        let points = points.map(|point| MMLPoint { x: point.X as f64, y: -point.Y as f64 });
        unsafe { (self.add)(self.path, &MMLPathElement { verb: verb as u32, points }, 1) };
    }
}

impl ID2D1SimplifiedGeometrySink_Impl for Outline_Impl {
    fn SetFillMode(&self, _: D2D1_FILL_MODE) {}

    fn SetSegmentFlags(&self, _: D2D1_PATH_SEGMENT) {}

    fn BeginFigure(&self, start: &Vector2, _: D2D1_FIGURE_BEGIN) {
        self.element(MMLPathVerb::Move, [*start, Vector2::default(), Vector2::default()]);
    }

    fn AddLines(&self, points: *const Vector2, count: u32) {
        for index in 0..count as usize {
            self.element(MMLPathVerb::Line, [unsafe { *points.add(index) }, Vector2::default(), Vector2::default()]);
        }
    }

    fn AddBeziers(&self, curves: *const D2D1_BEZIER_SEGMENT, count: u32) {
        for index in 0..count as usize {
            let curve = unsafe { *curves.add(index) };
            self.element(MMLPathVerb::Curve, [curve.point1, curve.point2, curve.point3]);
        }
    }

    fn EndFigure(&self, _: D2D1_FIGURE_END) {
        self.element(MMLPathVerb::Close, [Vector2::default(); 3]);
    }

    fn Close(&self) -> windows::core::Result<()> {
        Ok(())
    }
}

/// A glyph's outline from DirectWrite, in design units.
unsafe extern "C" fn read_outline(context: *mut c_void, glyph: u16, path: *mut c_void, add: unsafe extern "C" fn(*mut c_void, *const MMLPathElement, usize)) -> bool {
    guard!(false, {
        let kept = unsafe { &*context.cast::<Kept>() };
        let mut metrics = DWRITE_FONT_METRICS::default();
        unsafe { kept.direct.GetMetrics(&mut metrics) };
        let sink: ID2D1SimplifiedGeometrySink = Outline { path, add }.into();
        unsafe { kept.direct.GetGlyphRunOutline(metrics.designUnitsPerEm as f32, &glyph, None, None, 1, false, false, &sink) }.is_ok()
    })
}

impl Face {
    /// The core's face of the font's own file, read where DirectWrite has it. `None` when the core
    /// cannot read the font.
    pub(crate) fn new(direct: IDWriteFontFace) -> Option<Face> {
        unsafe {
            let mut count = 0;
            direct.GetFiles(&mut count, None).ok()?;
            let mut files: Vec<Option<IDWriteFontFile>> = vec![None; count as usize];
            direct.GetFiles(&mut count, Some(files.as_mut_ptr())).ok()?;
            let file = files.into_iter().next()??;
            let (mut key, mut key_size) = (std::ptr::null_mut(), 0);
            file.GetReferenceKey(&mut key, &mut key_size).ok()?;
            let stream = file.GetLoader().ok()?.CreateStreamFromKey(key, key_size).ok()?;
            let size = stream.GetFileSize().ok()?;
            let (mut start, mut fragment) = (std::ptr::null_mut(), std::ptr::null_mut());
            stream.ReadFileFragment(&mut start, 0, size, &mut fragment).ok()?;
            let has_table = |name: &[u8; 4]| {
                let (mut data, mut size, mut context, mut exists) = (std::ptr::null_mut(), 0, std::ptr::null_mut(), BOOL(0));
                let found = direct.TryGetFontTable(table_tag(name), &mut data, &mut size, &mut context, &mut exists).is_ok() && exists.as_bool();
                if found {
                    direct.ReleaseFontTable(context);
                }
                found
            };
            let is_unread = cfg!(feature = "native-ink") || UNREAD.iter().any(|name| has_table(name));
            let is_colored = has_table(b"COLR");
            let variations = variations(&direct);
            let kept = Box::into_raw(Box::new(Kept { stream, fragment, direct: direct.clone() }));
            let data = MMLFontData { bytes: start.cast(), length: size as usize, release: Some(release_kept), ink: is_unread.then_some(measure_ink as _), outline: is_unread.then_some(read_outline as _), context: kept.cast() };
            let core = mml_face_new(data, direct.GetIndex(), variations.as_ptr(), variations.len());
            (!core.is_null()).then_some(Face { direct, core, is_colored })
        }
    }
}

/// The variation settings of a face, as the core takes them: tags as big-endian numbers.
fn variations(face: &IDWriteFontFace) -> Vec<MMLVariation> {
    let Ok(face) = face.cast::<IDWriteFontFace5>() else { return Vec::new() };
    unsafe {
        let mut values = vec![DWRITE_FONT_AXIS_VALUE::default(); (face.GetFontAxisValueCount() as usize).min(MML_LIMIT_VARIATIONS)];
        if values.is_empty() || face.GetFontAxisValues(&mut values).is_err() {
            return Vec::new();
        }
        values.iter().map(|axis| MMLVariation { tag: axis.axisTag.0.swap_bytes(), value: axis.value as f64 }).collect()
    }
}

/// `face` at these variation settings, where it has the axes; `face` itself without settings or axes.
fn varied(face: IDWriteFontFace, variations: &[MMLVariation]) -> IDWriteFontFace {
    let settings: Vec<_> = variations.iter().filter(|axis| axis.value.is_finite()).take(MML_LIMIT_VARIATIONS).map(|axis| DWRITE_FONT_AXIS_VALUE { axisTag: DWRITE_FONT_AXIS_TAG(axis.tag.swap_bytes()), value: axis.value as f32 }).collect();
    if settings.is_empty() {
        return face;
    }
    let instance = || unsafe {
        let resource = face.cast::<IDWriteFontFace5>().ok()?.GetFontResource().ok()?;
        resource.CreateFontFace(DWRITE_FONT_SIMULATIONS_NONE, &settings).ok()?.cast::<IDWriteFontFace>().ok()
    };
    instance().unwrap_or(face)
}

/// The installed font with a property of this value: its PostScript name, for one.
fn installed(factory: &IDWriteFactory3, property: DWRITE_FONT_PROPERTY_ID, value: &str) -> Option<IDWriteFontFace> {
    let value = HSTRING::from(value);
    let wanted = DWRITE_FONT_PROPERTY { propertyId: property, propertyValue: PCWSTR(value.as_ptr()), localeName: w!("") };
    unsafe {
        let found = factory.GetSystemFontSet().ok()?.GetMatchingFonts2(&[wanted]).ok()?;
        if found.GetFontCount() == 0 {
            return None;
        }
        found.GetFontFaceReference(0).ok()?.CreateFontFace().ok()?.cast().ok()
    }
}

/// The font of a family in a style, by the family's exact name.
fn installed_in_family(factory: &IDWriteFactory3, family: &str, bold: bool, italic: bool) -> Option<IDWriteFontFace> {
    let weight = if bold { DWRITE_FONT_WEIGHT_BOLD } else { DWRITE_FONT_WEIGHT_NORMAL };
    let style = if italic { DWRITE_FONT_STYLE_ITALIC } else { DWRITE_FONT_STYLE_NORMAL };
    unsafe {
        let found = factory.GetSystemFontSet().ok()?.GetMatchingFonts(&HSTRING::from(family), weight, DWRITE_FONT_STRETCH_NORMAL, style).ok()?;
        if found.GetFontCount() == 0 {
            return None;
        }
        found.GetFontFaceReference(0).ok()?.CreateFontFace().ok()?.cast().ok()
    }
}

/// One character for DirectWrite to find a font for.
#[implement(IDWriteTextAnalysisSource)]
struct Text {
    units: Vec<u16>,
}

impl IDWriteTextAnalysisSource_Impl for Text_Impl {
    fn GetTextAtPosition(&self, position: u32, text: *mut *mut u16, length: *mut u32) -> windows::core::Result<()> {
        let rest = self.units.get(position as usize..).unwrap_or(&[]);
        unsafe {
            text.write(if rest.is_empty() { std::ptr::null_mut() } else { rest.as_ptr().cast_mut() });
            length.write(rest.len() as u32);
        }
        Ok(())
    }

    fn GetTextBeforePosition(&self, position: u32, text: *mut *mut u16, length: *mut u32) -> windows::core::Result<()> {
        let before = self.units.get(..position as usize).filter(|before| !before.is_empty());
        unsafe {
            text.write(before.map_or(std::ptr::null_mut(), |before| before.as_ptr().cast_mut()));
            length.write(before.map_or(0, |before| before.len() as u32));
        }
        Ok(())
    }

    fn GetParagraphReadingDirection(&self) -> DWRITE_READING_DIRECTION {
        DWRITE_READING_DIRECTION_LEFT_TO_RIGHT
    }

    fn GetLocaleName(&self, _position: u32, length: *mut u32, name: *mut *mut u16) -> windows::core::Result<()> {
        unsafe {
            length.write(0);
            name.write(w!("").as_ptr().cast_mut());
        }
        Ok(())
    }

    fn GetNumberSubstitution(&self, _position: u32, length: *mut u32, substitution: windows::core::OutRef<'_, IDWriteNumberSubstitution>) -> windows::core::Result<()> {
        unsafe { length.write(0) };
        substitution.write(None)
    }
}

/// What the core asks for fonts. It outlives the fonts it was made for by the core's own reference.
pub(crate) struct Source {
    factory: Shared<IDWriteFactory3>,
    fallback: Option<Shared<IDWriteFontFallback>>,
    primary: Arc<Face>,
    state: Mutex<State>,
}

#[derive(Default)]
struct State {
    /// One face for each font, kept: there are no more than the system has installed.
    faces: HashMap<String, Option<Arc<Face>>>,
    characters: HashMap<u32, Option<Arc<Face>>>,
    /// By name, bold and italic.
    named: HashMap<(String, bool, bool), Option<Arc<Face>>>,
    /// By the core's face.
    known: HashMap<usize, Arc<Face>>,
}

impl Source {
    fn state(&self) -> std::sync::MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    /// DirectWrite's font for a face of a layout with these fonts.
    pub(crate) fn face(&self, core: *const MMLFace) -> Option<Arc<Face>> {
        if core == self.primary.core {
            return Some(self.primary.clone());
        }
        self.state().known.get(&(core as usize)).cloned()
    }

    fn face_for(&self, character: u32) -> Option<Arc<Face>> {
        if let Some(known) = self.state().characters.get(&character) {
            return known.clone();
        }
        let face = self.mapped(char::from_u32(character)?).and_then(|font| self.shared(font));
        let mut state = self.state();
        if state.characters.len() >= REMEMBERED_CHARACTERS {
            state.characters.clear();
        }
        state.characters.insert(character, face.clone());
        face
    }

    /// The font DirectWrite falls back to for a character, or `None` when no font has it.
    fn mapped(&self, character: char) -> Option<IDWriteFontFace> {
        let mut units = [0u16; 2];
        let units = character.encode_utf16(&mut units).to_vec();
        let length = units.len() as u32;
        let text: IDWriteTextAnalysisSource = Text { units }.into();
        let (mut mapped, mut font, mut scale) = (0, None, 1.0);
        unsafe {
            let fallback = &self.fallback.as_ref()?.0;
            fallback.MapCharacters(&text, 0, length, None, PCWSTR::null(), DWRITE_FONT_WEIGHT_NORMAL, DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_STRETCH_NORMAL, &mut mapped, &mut font, &mut scale).ok()?;
            font?.CreateFontFace().ok()
        }
    }

    fn face_named(&self, name: &str, bold: bool, italic: bool) -> Option<Arc<Face>> {
        let key = (name.to_string(), bold, italic);
        if let Some(known) = self.state().named.get(&key) {
            return known.clone();
        }
        let factory = &self.factory.0;
        // A PostScript or full name is one font; a family has one for each style.
        let font = installed(factory, DWRITE_FONT_PROPERTY_ID_POSTSCRIPT_NAME, name)
            .or_else(|| installed(factory, DWRITE_FONT_PROPERTY_ID_FULL_NAME, name))
            .or_else(|| installed_in_family(factory, name, bold, italic));
        let face = font.and_then(|font| self.shared(font));
        let mut state = self.state();
        if state.named.len() >= REMEMBERED_NAMES {
            state.named.clear();
        }
        state.named.insert(key, face.clone());
        face
    }

    /// The one face that is kept for a font.
    fn shared(&self, font: IDWriteFontFace) -> Option<Arc<Face>> {
        let key = identity(&font);
        if let Some(known) = self.state().faces.get(&key) {
            return known.clone();
        }
        let face = Face::new(font).map(Arc::new);
        let mut state = self.state();
        // Another thread may have been first.
        if let Some(known) = state.faces.get(&key) {
            return known.clone();
        }
        state.faces.insert(key, face.clone());
        if let Some(face) = &face {
            state.known.insert(face.core as usize, face.clone());
        }
        face
    }
}

/// What tells one font from another: the key of its file, which face of it it is, and its variation
/// settings.
fn identity(font: &IDWriteFontFace) -> String {
    let mut identity = String::new();
    unsafe {
        let mut count = 1;
        let mut file = None;
        let (mut key, mut size) = (std::ptr::null_mut(), 0u32);
        if font.GetFiles(&mut count, Some(&mut file)).is_ok() && file.as_ref().is_some_and(|file: &IDWriteFontFile| file.GetReferenceKey(&mut key, &mut size).is_ok()) && !key.is_null() {
            for byte in std::slice::from_raw_parts(key.cast::<u8>(), size as usize) {
                identity.push_str(&format!("{byte:02x}"));
            }
        }
        identity.push_str(&format!("|{}", font.GetIndex()));
    }
    for axis in variations(font) {
        identity.push_str(&format!("|{:08x}={}", axis.tag, axis.value));
    }
    identity
}

unsafe extern "C" fn source_face_for(context: *mut c_void, character: u32) -> *const MMLFace {
    guard!(std::ptr::null(), {
        let source = unsafe { &*context.cast::<Source>() };
        source.face_for(character).map_or(std::ptr::null(), |face| unsafe { mml_face_retain(face.core) })
    })
}

unsafe extern "C" fn source_face_named(context: *mut c_void, name: MMLString, bold: bool, italic: bool) -> *const MMLFace {
    guard!(std::ptr::null(), {
        let source = unsafe { &*context.cast::<Source>() };
        let name = if name.data.is_null() { &[][..] } else { unsafe { std::slice::from_raw_parts(name.data.cast::<u8>(), name.length) } };
        let name = String::from_utf8_lossy(name);
        source.face_named(&name, bold, italic).map_or(std::ptr::null(), |face| unsafe { mml_face_retain(face.core) })
    })
}

unsafe extern "C" fn source_release(context: *mut c_void) {
    guard!((), drop(unsafe { Arc::from_raw(context.cast::<Source>()) }))
}

/// The fonts a formula is laid out and drawn with: a math font, and the fonts DirectWrite falls back
/// to for characters it lacks. Keep it for as long as a layout made with it is drawn.
pub struct MMLWFonts {
    fonts: *mut MMLFonts,
    pub(crate) source: Arc<Source>,
}

unsafe impl Send for MMLWFonts {}
unsafe impl Sync for MMLWFonts {}

impl Drop for MMLWFonts {
    fn drop(&mut self) {
        unsafe { mml_fonts_free(self.fonts) }
    }
}

/// Fonts whose math font is `font`. `None` when the core cannot read it.
fn fonts(factory: &IDWriteFactory3, font: IDWriteFontFace) -> Option<MMLWFonts> {
    let primary = Arc::new(Face::new(font)?);
    let fallback = factory.cast::<IDWriteFactory2>().ok().and_then(|factory| unsafe { factory.GetSystemFontFallback() }.ok()).map(Shared);
    let source = Arc::new(Source { factory: Shared(factory.clone()), fallback, primary: primary.clone(), state: Mutex::default() });
    let host = MMLFallback {
        context: Arc::into_raw(source.clone()).cast_mut().cast(),
        face_for: Some(source_face_for),
        face_named: Some(source_face_named),
        release: Some(source_release),
    };
    let fonts = unsafe { mml_fonts_new(&primary.core, 1, &host) };
    (!fonts.is_null()).then_some(MMLWFonts { fonts, source })
}

/// Fonts for C to own, or NULL for none.
fn own(fonts: Option<MMLWFonts>) -> *mut MMLWFonts {
    fonts.map_or(std::ptr::null_mut(), |fonts| Box::into_raw(Box::new(fonts)))
}

/// # Safety
/// `text` must have `length` bytes, and `variations` `variation_count` settings.
unsafe fn arguments<'a>(text: MMLString, variations: *const MMLVariation, variation_count: usize) -> (String, &'a [MMLVariation]) {
    let bytes = if text.data.is_null() { &[][..] } else { unsafe { std::slice::from_raw_parts(text.data.cast::<u8>(), text.length) } };
    let variations = if variations.is_null() { &[][..] } else { unsafe { std::slice::from_raw_parts(variations, variation_count) } };
    (String::from_utf8_lossy(bytes).into_owned(), variations)
}

/// Fonts whose math font is the installed font with this PostScript name, with these variation settings
/// if it has the axes. Without a name, or a font of that name, it is the first that is installed of
/// STIX Two Math, Latin Modern Math and Cambria Math, which Windows comes with, and without those a
/// serif. NULL only where DirectWrite gives no font at all. Free it with `mmlw_fonts_free`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn mmlw_fonts_new(name: MMLString, variations: *const MMLVariation, variation_count: usize) -> *mut MMLWFonts {
    guard!(std::ptr::null_mut(), {
        let (name, variations) = unsafe { arguments(name, variations, variation_count) };
        own(named_fonts(&name, variations))
    })
}

/// Fonts whose math font is the installed font with this PostScript name, or the first of the defaults.
fn named_fonts(name: &str, variations: &[MMLVariation]) -> Option<MMLWFonts> {
    let factory = factory()?;
    let names = (!name.is_empty()).then_some(name).into_iter().chain(DEFAULT_NAMES).chain([FALLBACK_NAME]);
    // A font that the core cannot read is as one that is not installed.
    names.filter_map(|name| installed(factory, DWRITE_FONT_PROPERTY_ID_POSTSCRIPT_NAME, name)).find_map(|font| fonts(factory, varied(font, variations)))
}

/// Fonts whose math font is the face at `index` of the font file at `path`, which need not be
/// installed. NULL when it is no font file.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn mmlw_fonts_new_from_file(path: MMLString, index: u32, variations: *const MMLVariation, variation_count: usize) -> *mut MMLWFonts {
    guard!(std::ptr::null_mut(), {
        let (path, variations) = unsafe { arguments(path, variations, variation_count) };
        own(file_fonts(&path, index, variations))
    })
}

/// Fonts whose math font is the face at `index` of the font file at `path`, if it is one.
fn file_fonts(path: &str, index: u32, variations: &[MMLVariation]) -> Option<MMLWFonts> {
    let factory = factory()?;
    let font = unsafe {
        let file = factory.CreateFontFileReference(&HSTRING::from(path), None).ok()?;
        let (mut is_supported, mut file_type, mut face_type, mut count) = (BOOL(0), DWRITE_FONT_FILE_TYPE_UNKNOWN, DWRITE_FONT_FACE_TYPE_UNKNOWN, 0);
        file.Analyze(&mut is_supported, &mut file_type, Some(&mut face_type), &mut count).ok()?;
        if !is_supported.as_bool() || index >= count {
            return None;
        }
        factory.CreateFontFace(face_type, &[Some(file)], index, DWRITE_FONT_SIMULATIONS_NONE).ok()?
    };
    fonts(factory, varied(font, variations))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn mmlw_fonts_free(fonts: *mut MMLWFonts) {
    guard!((), {
        if !fonts.is_null() {
            drop(unsafe { Box::from_raw(fonts) });
        }
    })
}

/// The fonts as `mml_layout_new` takes them. They belong to `fonts`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn mmlw_fonts_core(fonts: *const MMLWFonts) -> *const MMLFonts {
    guard!(std::ptr::null(), unsafe { fonts.as_ref() }.map_or(std::ptr::null(), |fonts| fonts.fonts.cast_const()))
}
