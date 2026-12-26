//! What the seeded tests share (`fuzz.rs` and `line_breaking_fuzz.rs`, the core's own copies of
//! `tests/apple/FuzzTests.swift` and `LineBreakingFuzzTests.swift`): the random numbers their
//! generators draw, a checksum that tells whether two generators made the same tree, the fonts
//! and images they lay out with, threads with a stack of a given size, and a guard on how CPU
//! time grows.
//!
//! The tests of the C interface include `common` too, so this file uses the standard library and
//! the core and no other crate: a test that needs the thread's clock, which `libc` reads, brings
//! its own.

use std::sync::Arc;
use std::time::Duration;

use math_motif::font::{Face, FontStack};
use math_motif::layout::{Image, Images};
use math_motif::mathml::Node;

/// SplitMix64: the same numbers for the same seed on every machine, and the ones the Swift
/// generators draw, so that a seed is the same formula in both suites.
#[derive(Clone, Debug)]
pub struct Random {
    pub state: u64,
}

impl Random {
    /// The numbers of `seed` as `MathFuzzer` in `FuzzTests.swift` starts them.
    pub fn of_trees(seed: u64) -> Random {
        Random { state: seed.wrapping_mul(0x9E37_79B9_7F4A_7C15).wrapping_add(0xD1B5_4A32_D192_ED03) }
    }

    /// The numbers of `seed` as `Random` in `LineBreakingFuzzTests.swift` starts them: mixed once, so
    /// that the streams of two seeds in a row are not one stream a step apart.
    pub fn of_formulas(seed: u64) -> Random {
        let mut random = Random { state: seed };
        random.state = random.next() ^ 0xD1B5_4A32_D192_ED03;
        random
    }

    pub fn next(&mut self) -> u64 {
        self.state = self.state.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.state;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    /// A number under `bound`, or zero when there is none.
    pub fn below(&mut self, bound: usize) -> usize {
        (self.next() % bound.max(1) as u64) as usize
    }

    /// True `percent` times in a hundred.
    pub fn chance(&mut self, percent: usize) -> bool {
        self.below(100) < percent
    }

    pub fn pick<T: Copy>(&mut self, items: &[T]) -> T {
        items[self.below(items.len())]
    }
}

/// FNV-1a, 64 bits.
pub fn hash(bytes: impl IntoIterator<Item = u8>) -> u64 {
    bytes.into_iter().fold(0xcbf2_9ce4_8422_2325, |hash, byte| (hash ^ u64::from(byte)).wrapping_mul(0x100_0000_01b3))
}

/// A checksum of a tree: of every element's name, attributes in the order of their names, text and
/// number of children, in document order, each text with its length in bytes before it.
pub fn checksum(root: &Node) -> u64 {
    let mut bytes = Vec::new();
    let field = |bytes: &mut Vec<u8>, tag: char, text: &str| {
        bytes.extend(format!("{tag}{}:", text.len()).bytes());
        bytes.extend(text.bytes());
    };
    let mut pending = vec![root];
    while let Some(node) = pending.pop() {
        field(&mut bytes, 'N', &node.name);
        bytes.extend(format!("A{}", node.attributes.len()).bytes());
        for (name, value) in &node.attributes {
            field(&mut bytes, 'K', name);
            field(&mut bytes, 'V', value);
        }
        field(&mut bytes, 'T', &node.text);
        bytes.extend(format!("C{}", node.children.len()).bytes());
        pending.extend(node.children.iter().rev());
    }
    hash(bytes)
}

/// The checksum of the checksums of `trees`, in order: one number for all that a generator makes of
/// a range of seeds.
pub fn checksum_of_all(trees: impl IntoIterator<Item = Node>) -> u64 {
    hash(trees.into_iter().flat_map(|tree| checksum(&tree).to_be_bytes()))
}

fn face(file: &str) -> Option<Arc<Face>> {
    Some(Arc::new(Face::new(Arc::from(super::read_system_font(file)?), 0, &[])?))
}

/// STIX Two Math, then Noto Sans Hebrew and Noto Sans Arabic where they are, for the Hebrew words
/// and the Arabic digits the generators write. A character that none of them has is drawn as the
/// math font's `.notdef`. `None` without the math font.
pub fn fonts() -> Option<FontStack> {
    let mut fonts = FontStack::new(face("Supplemental/STIXTwoMath.otf")?);
    for file in ["NotoSansHebrew-Regular.ttf", "NotoSansArabic-Regular.ttf"] {
        if let Some(face) = face(file) {
            fonts = fonts.with_face(face);
        }
    }
    Some(fonts)
}

/// Images by `src`, each with its width and height in points.
pub fn images(sizes: &[(&str, f64, f64)]) -> Images {
    sizes.iter().map(|&(source, width, height)| (source.to_string(), Image::new(width, height))).collect()
}

/// Runs `body` on a thread with `stack` bytes of stack, or the least the system gives a thread,
/// and returns what it returns.
pub fn on_thread<T: Send>(stack: usize, body: impl FnOnce() -> T + Send) -> T {
    std::thread::scope(|scope| {
        let thread = std::thread::Builder::new().stack_size(stack).spawn_scoped(scope, body).expect("a thread");
        thread.join().unwrap_or_else(|panic| std::panic::resume_unwind(panic))
    })
}

/// Fails unless `larger` takes under `factor` times the CPU time of `baseline` in one of three
/// paired samples: a guard on how work grows, which no machine's speed decides. One interrupted or
/// cold sample does not fail it, and work that grows too fast is slow in all three. `cpu_time` is
/// the time the thread has run so far.
#[track_caller]
pub fn assert_cpu_scaling(cpu_time: fn() -> Duration, factor: f64, label: &str, mut baseline: impl FnMut(), mut larger: impl FnMut()) {
    let measure = |work: &mut dyn FnMut()| {
        let start = cpu_time();
        work();
        (cpu_time() - start).as_secs_f64()
    };
    // Fonts and whatever else is made on first use, before the shapes are compared.
    baseline();
    let mut ratios = Vec::new();
    for _ in 0..3 {
        let before = measure(&mut baseline);
        let large = measure(&mut larger);
        let after = measure(&mut baseline);
        let reference = (before + after) / 2.0;
        assert!(reference > 0.0, "{label}: the clock is too coarse");
        ratios.push(large / reference);
    }
    assert!(ratios.iter().copied().fold(f64::INFINITY, f64::min) < factor, "{label}: CPU time grew by {ratios:?}, and may by {factor}");
}
