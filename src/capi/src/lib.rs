//! The C interface to the Math Motif core. `include/math_motif.h` is generated from these files
//! and documents it; `tests/header.rs` keeps it current.
//!
//! Each `unsafe` function requires what the header says of its arguments: pointers that are NULL or
//! valid, objects from this interface that have not been freed, and callbacks that any thread may call.
#![allow(clippy::missing_safety_doc)]

#[cfg(all(target_os = "android", feature = "native-xml"))]
mod android_xml;
pub mod common;
pub mod font;
pub mod layout;
pub mod limits;
pub mod node;
#[cfg(test)]
mod panics;
pub mod speech;
pub mod tree;
mod units;
pub mod version;
