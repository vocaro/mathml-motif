//! Where the tests find their files. Fonts from the system come from macOS's font folder, or from
//! the folder that MATHML_FONT_DIRECTORY names, where other systems put copies of them (see
//! `scripts/fetch-test-fonts.sh`). Without that variable, a font that is not in macOS's folder is
//! looked for in `src/target/test-fonts`, where that script can put it. A test whose font is missing returns early, unless the font's
//! file name is in MATHML_REQUIRE_FONTS, separated by spaces: then it fails. The repository's own
//! files come from this checkout, or from MATHML_REPOSITORY, as on a device.

#![allow(dead_code)]

use std::path::PathBuf;

pub mod drawn;
pub mod fuzz;

const SYSTEM_DIRECTORY: &str = "/System/Library/Fonts";

/// The system font at `relative` to macOS's font folder, as `Supplemental/STIXTwoMath.otf`, or
/// the file of that name in MATHML_FONT_DIRECTORY when that is set; `None` if it is not there.
pub fn system_font(relative: &str) -> Option<PathBuf> {
    let name = relative.rsplit('/').next().unwrap_or(relative);
    let path = match std::env::var_os("MATHML_FONT_DIRECTORY") {
        Some(directory) => PathBuf::from(directory).join(name),
        None => PathBuf::from(SYSTEM_DIRECTORY).join(relative),
    };
    if path.is_file() {
        return Some(path);
    }
    // Fonts that no system has, as Noto Sans Arabic on macOS, come from the fetched folder.
    let fetched = repository().join("src/target/test-fonts").join(name);
    if std::env::var_os("MATHML_FONT_DIRECTORY").is_none() && fetched.is_file() {
        return Some(fetched);
    }
    let required = std::env::var("MATHML_REQUIRE_FONTS").unwrap_or_default();
    assert!(!required.split_whitespace().any(|font| font == name), "{name} is required but is not at {}", path.display());
    None
}

/// The repository's root: MATHML_REPOSITORY when set, as where a device has a copy of the files the
/// tests read, or else this checkout.
pub fn repository() -> PathBuf {
    if let Some(root) = std::env::var_os("MATHML_REPOSITORY") {
        return PathBuf::from(root);
    }
    let manifest = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
    manifest.ancestors().find(|directory| directory.join("src/Cargo.toml").is_file()).expect("the repository's root").into()
}

/// The bytes of the system font at `relative`, as `system_font` finds it.
pub fn read_system_font(relative: &str) -> Option<Vec<u8>> {
    std::fs::read(system_font(relative)?).ok()
}
