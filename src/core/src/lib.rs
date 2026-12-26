// The README is the crate's documentation, and its examples are doc tests, which `cargo test` compiles
// and runs, also from the package that crates.io receives: they must not need a file that is not in
// it. They read LaTeX and MathML and measure ink themselves, so they are tested only in a build that
// does all of that.
#![cfg_attr(
    any(not(doctest), all(feature = "latex", feature = "rust-xml", not(feature = "native-ink"))),
    doc = include_str!("../README.md")
)]

mod bidi;
mod defaults;
pub mod display;
pub mod error;
pub mod font;
pub mod geometry;
mod grapheme;
#[cfg(feature = "latex")]
pub mod latex;
pub mod layout;
pub mod length;
pub mod limits;
pub mod mathml;
pub mod operator;
pub mod semantics;
pub mod speech;
pub mod text;
pub mod variant;

pub use error::Error;
