//! What a library says of itself: the interface it has, its version, and what it was built with.

use crate::common::MMLString;
use crate::guard;

/// The number of the interface that this header declares. It differs between any two versions of the
/// interface whose declarations differ, in this header or in math_motif_windows.h.
pub const MML_ABI_VERSION: u32 = 3;

/// One bit each of what `mml_features` returns.
#[repr(C)]
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum MMLFeature {
    /// `mml_node_parse` reads MathML.
    Mathml = 1,
    /// `mml_node_parse_latex` reads LaTeX math.
    Latex = 2,
    /// The library decodes the legacy encodings that an XML declaration names. Without it, the host
    /// decodes them, and gives `mml_node_parse` UTF-8 or UTF-16.
    Encodings = 4,
    /// `mml_fonts_new_with_system_fallback` finds the system's fonts.
    SystemFonts = 8,
    /// The platform's XML parser reads MathML. On Android the host calls it, and `mml_node_parse`
    /// reads MathML only with `MML_FEATURE_MATHML`.
    NativeXml = 16,
    /// The platform segments text into grapheme clusters.
    NativeGraphemes = 32,
    /// The platform resolves the levels of bidirectional text.
    NativeBidi = 64,
    /// The host measures every glyph: `mml_face_new` needs `MMLFontData.ink`.
    NativeInk = 128,
}

/// The number of the interface that the library has. Compare it with the `MML_ABI_VERSION` that the
/// host was compiled with before any other call, and do not use a library that has another: its
/// structures and functions may differ from the header's.
#[unsafe(no_mangle)]
pub extern "C" fn mml_abi_version() -> u32 {
    guard!(0, MML_ABI_VERSION)
}

/// The library's version, such as "2.0.1". It lasts as long as the library is loaded.
#[unsafe(no_mangle)]
pub extern "C" fn mml_version() -> MMLString {
    guard!(MMLString::EMPTY, MMLString::lend(env!("CARGO_PKG_VERSION")))
}

/// What the library was built with: the sum of its `MMLFeature`s.
#[unsafe(no_mangle)]
pub extern "C" fn mml_features() -> u32 {
    guard!(0, {
        let has_native_xml = cfg!(all(feature = "native-xml", any(target_vendor = "apple", target_os = "windows", target_os = "android")));
        let reads_mathml = cfg!(any(feature = "rust-xml", all(feature = "native-xml", any(target_vendor = "apple", target_os = "windows"))));
        [
            (MMLFeature::Mathml, reads_mathml),
            (MMLFeature::Latex, cfg!(feature = "latex")),
            (MMLFeature::Encodings, cfg!(feature = "encodings") && (reads_mathml || has_native_xml)),
            (MMLFeature::SystemFonts, cfg!(feature = "system-fonts")),
            (MMLFeature::NativeXml, has_native_xml),
            (MMLFeature::NativeGraphemes, cfg!(all(feature = "native-graphemes", any(target_vendor = "apple", target_os = "windows", target_os = "android")))),
            (MMLFeature::NativeBidi, cfg!(all(feature = "native-bidi", any(target_os = "windows", target_os = "android")))),
            (MMLFeature::NativeInk, cfg!(feature = "native-ink")),
        ]
        .into_iter()
        .filter(|&(_, is_built)| is_built)
        .fold(0, |features, (feature, _)| features | feature as u32)
    })
}
