//! The structures and enums of the header are in Rust what a C compiler makes of the header: as large, with
//! each field at the same place and each value at the same number. On a 64-bit system they are also what
//! this file says, so that a change of one is a decision.

use std::mem::{align_of, offset_of, size_of};

use math_motif_c::common::*;
use math_motif_c::font::*;
use math_motif_c::layout::*;
use math_motif_c::speech::*;
use math_motif_c::version::*;

#[cfg(any(all(unix, not(target_os = "android")), windows))]
mod compiler;

struct Structure {
    name: &'static str,
    /// The size, the alignment and the offset of each field: here, and on a 64-bit system.
    layout: Vec<usize>,
    expected: Vec<usize>,
    fields: Vec<&'static str>,
}

macro_rules! structures {
    ($($name:ident: $size:literal, $alignment:literal { $($field:ident: $offset:literal),+ })+) => {
        fn structures() -> Vec<Structure> {
            vec![$(Structure {
                name: stringify!($name),
                layout: vec![size_of::<$name>(), align_of::<$name>(), $(offset_of!($name, $field)),+],
                expected: vec![$size, $alignment, $($offset),+],
                fields: vec![$(stringify!($field)),+],
            }),+]
        }
    };
}

// In the header's order.
structures! {
    MMLString: 16, 8 { data: 0, length: 8 }
    MMLRect: 32, 8 { x: 0, y: 8, width: 16, height: 24 }
    MMLPoint: 16, 8 { x: 0, y: 8 }
    MMLPathElement: 56, 8 { verb: 0, points: 8 }
    MMLFontData: 48, 8 { bytes: 0, length: 8, release: 16, ink: 24, context: 32, outline: 40 }
    MMLVariation: 16, 8 { tag: 0, value: 8 }
    MMLFallback: 32, 8 { context: 0, face_for: 8, face_named: 16, release: 24 }
    MMLImage: 56, 8 { source: 0, width: 16, height: 24, stretch: 32, italic_correction: 40, top_accent_attachment: 48 }
    MMLColor: 32, 8 { red: 0, green: 8, blue: 16, alpha: 24 }
    MMLStyle: 72, 8 { font_size: 0, color: 8, display: 40, script_forms: 41, device_scale: 48, images: 56, image_count: 64 }
    MMLMetrics: 40, 8 { width: 0, ascent: 8, descent: 16, axis_height: 24, widest_unbreakable_width: 32 }
    MMLRow: 40, 8 { origin: 0, width: 16, ascent: 24, descent: 32 }
    MMLTransform: 48, 8 { a: 0, b: 8, c: 16, d: 24, tx: 32, ty: 40 }
    MMLGlyphs: 136, 8 { face: 0, size: 8, glyphs: 16, positions: 24, count: 32, is_reflected: 40, reflection_width: 48, transform: 56, ink: 104 }
    MMLPath: 48, 8 { elements: 0, count: 8, is_filled: 16, line_width: 24, dashes: 32, dash_count: 40 }
    MMLImagePlace: 48, 8 { source: 0, rect: 16 }
    MMLContent: 136, 8 { glyphs: 0, rect: 0, path: 0, image: 0 }
    MMLCommand: 192, 8 { origin: 0, color: 16, kind: 48, content: 56 }
    MMLElement: 64, 8 { id: 0, href: 16, frame: 32 }
    MMLOrdinal: 32, 8 { index: 0, name: 16 }
    MMLVocabulary: 72, 8 { language: 0, words: 16, accents_before: 24, ordinals: 32, ordinal_count: 40, context: 48, compose: 56, release: 64 }
}

struct Enum {
    name: &'static str,
    size: usize,
    /// The last value, as C names it, with the number it has here and the number it is to have.
    last: &'static str,
    number: u32,
    expected: u32,
}

macro_rules! enums {
    ($($name:ident: $last:ident = $value:ident, $expected:literal)+) => {
        fn enums() -> Vec<Enum> {
            vec![$(Enum { name: stringify!($name), size: size_of::<$name>(), last: stringify!($last), number: $name::$value as u32, expected: $expected }),+]
        }
    };
}

// In the header's order.
enums! {
    MMLStatus: MML_STATUS_INTERNAL = Internal, 5
    MMLCommandKind: MML_COMMAND_KIND_IMAGE = Image, 3
    MMLPhrase: MML_PHRASE_RESULT = Result, 26
    MMLFeature: MML_FEATURE_NATIVE_INK = NativeInk, 128
    MMLPathVerb: MML_PATH_VERB_CLOSE = Close, 4
    MMLScriptPosition: MML_SCRIPT_POSITION_LEFT_SUPERSCRIPT = LeftSuperscript, 3
    MMLStretch: MML_STRETCH_VERTICAL = Vertical, 2
    MMLWord: MML_WORD_COUNT = Count, 116
}

#[cfg(target_pointer_width = "64")]
#[test]
fn a_64_bit_system_has_these_sizes_and_places() {
    let different: Vec<String> = structures()
        .iter()
        .filter(|structure| structure.layout != structure.expected)
        .map(|structure| format!("{}: {:?} {:?}, not {:?}", structure.name, structure.fields, structure.layout, structure.expected))
        .collect();
    assert!(different.is_empty(), "size, alignment and the offset of each field:\n{}", different.join("\n"));
    for value in enums() {
        assert_eq!((value.size, value.number), (4, value.expected), "{} and its last value, {}", value.name, value.last);
    }
}

#[cfg(not(target_os = "android"))]
fn is_of_a_name(character: char) -> bool {
    character.is_alphanumeric() || character == '_'
}

/// The name of each field that `body`, what is between the braces of a structure in C, declares.
#[cfg(not(target_os = "android"))]
fn fields(body: &str) -> Vec<String> {
    let (mut names, mut declaration, mut depth) = (Vec::new(), String::new(), 0);
    for character in body.chars() {
        depth += i32::from(character == '(') - i32::from(character == ')');
        if character != ';' || depth > 0 {
            declaration.push(character);
            continue;
        }
        // A pointer to a function has its name in `(*name)`. Any other has it last, before an array's length.
        let name = match declaration.split_once("(*") {
            Some((_, pointer)) => pointer.split(')').next(),
            None => declaration.split('[').next().and_then(|before| before.trim_end().rsplit(|character| !is_of_a_name(character)).next()),
        };
        names.push(name.expect("a field has a name").to_string());
        declaration.clear();
    }
    names
}

/// What `header` defines of a `kind`, as `struct`: the name of each, and what is between its braces.
#[cfg(not(target_os = "android"))]
fn defined(header: &str, kinds: &[&str]) -> Vec<(String, String)> {
    let code: Vec<&str> = header.lines().map(|line| line.split("//").next().unwrap()).collect();
    let code = code.join("\n");
    let mut found = Vec::new();
    for definition in code.split("typedef ").skip(1) {
        let Some((kind, rest)) = definition.split_once(' ') else { continue };
        let Some((name, rest)) = rest.split_once(" {") else { continue };
        if kinds.contains(&kind) && name.chars().all(is_of_a_name) {
            found.push((name.to_string(), rest.split('}').next().unwrap().to_string()));
        }
    }
    found
}

/// The lists above leave nothing of the header out.
#[cfg(not(target_os = "android"))]
#[test]
fn the_header_has_these_structures_and_enums() {
    let header = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/include/math_motif.h")).unwrap();
    let theirs: Vec<(String, Vec<String>)> = defined(&header, &["struct", "union"]).into_iter().map(|(name, body)| (name, fields(&body))).collect();
    let ours: Vec<(String, Vec<String>)> =
        structures().iter().map(|structure| (structure.name.to_string(), structure.fields.iter().map(|field| field.to_string()).collect())).collect();
    assert_eq!(ours, theirs);

    let theirs: Vec<(String, String)> = defined(&header, &["enum"])
        .into_iter()
        .map(|(name, body)| (name, body.split(',').filter_map(|value| value.split_whitespace().next()).next_back().unwrap().to_string()))
        .collect();
    let ours: Vec<(String, String)> = enums().iter().map(|value| (value.name.to_string(), value.last.to_string())).collect();
    assert_eq!(ours, theirs);
}

/// A C program that includes the header writes the sizes and the places that its compiler has.
#[cfg(any(all(unix, not(target_os = "android")), windows))]
#[test]
fn a_c_compiler_lays_the_header_out_as_rust_does() {
    use std::fmt::Write;
    use std::path::Path;
    use std::process::Command;

    let (mut program, mut ours) = (String::new(), String::new());
    let number = |value: &str| format!("(unsigned long long)({value})");
    for structure in structures() {
        let name = structure.name;
        let places: Vec<String> = structure.fields.iter().map(|field| number(&format!("offsetof({name}, {field})"))).collect();
        let values = [number(&format!("sizeof({name})")), number(&format!("_Alignof({name})"))].into_iter().chain(places).collect::<Vec<_>>().join(", ");
        writeln!(program, "    printf(\"{name}{}\\n\", {values});", " %llu".repeat(structure.layout.len())).unwrap();
        writeln!(ours, "{name}{}", structure.layout.iter().map(|value| format!(" {value}")).collect::<String>()).unwrap();
    }
    for value in enums() {
        writeln!(program, "    printf(\"{} %llu %llu\\n\", {}, {});", value.name, number(&format!("sizeof({})", value.name)), number(value.last)).unwrap();
        writeln!(ours, "{} {} {}", value.name, value.size, value.number).unwrap();
    }
    let program = format!("#include <stddef.h>\n#include <stdio.h>\n\n#include \"math_motif.h\"\n\nint main(void) {{\n{program}    return 0;\n}}\n");

    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let directory = Path::new(env!("CARGO_TARGET_TMPDIR"));
    let (source, built) = (directory.join("structures.c"), directory.join("structures"));
    std::fs::write(&source, program).unwrap();
    #[cfg(unix)]
    {
        let mut compile = Command::new("cc");
        compile.args(["-std=c11", "-Wall", "-Wextra", "-pedantic", "-Werror", "-I"]).arg(root.join("include"));
        compiler::succeed(compile.arg(&source).arg("-o").arg(&built));
    }
    #[cfg(windows)]
    let built = {
        let mut compile = compiler::cl();
        compile.args(["/std:c11", "/I"]).arg(root.join("include")).arg(&source);
        compiler::succeed(compile.arg(format!("/Fo{}\\", directory.display())).arg(format!("/Fe{}", built.with_extension("exe").display())));
        built.with_extension("exe")
    };
    let theirs = compiler::succeed(&mut Command::new(&built));
    assert_eq!(theirs.replace("\r\n", "\n"), ours);
}
