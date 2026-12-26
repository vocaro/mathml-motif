//! The bounds on untrusted input, as the header states them. The core defines its own in
//! `math_motif::limits`, and the bounds on a tree that a host hands over follow from those. cbindgen
//! reads a number and no path into another crate, so each is written out here, and this file does not
//! compile when one differs from its definition.

use math_motif::font::face::MAX_VARIATIONS;
use math_motif::limits;

/// How many elements deep a formula may be. `mml_node_parse` and `mml_layout_new` refuse a deeper
/// one with `MML_STATUS_LIMIT_EXCEEDED`, and a reading leaves out what is deeper.
pub const MML_LIMIT_DEPTH: usize = 64;
/// How many elements a formula may have, those inside tokens included.
pub const MML_LIMIT_NODES: usize = 20_000;
/// How many UTF-16 units of token text a formula may have.
pub const MML_LIMIT_TEXT_LENGTH: usize = 50_000;
/// How many grid positions and cell comparisons the tables of a formula may take, spans included.
pub const MML_LIMIT_TABLE_WORK: usize = 200_000;
/// How many UTF-16 units of text and parts of rows one pass of breaking text into lines may shape
/// and assemble.
pub const MML_LIMIT_TEXT_WORK: usize = 2_000_000;
/// How many points the width, the ascent or the descent of a formula may reach.
pub const MML_LIMIT_EXTENT: usize = 50_000;
/// How many bytes of markup `mml_node_parse` and `mml_node_parse_latex` read.
pub const MML_LIMIT_MARKUP_BYTES: usize = 4_194_304;
/// How many variation settings `mml_face_new` reads.
pub const MML_LIMIT_VARIATIONS: usize = 64;

/// How many elements deep an `MMLTree` takes a host's tree: past `MML_LIMIT_DEPTH`, so that the
/// library refuses to lay out a tree that is too deep, and reads it aloud without what is deeper,
/// as it does one that was parsed.
pub const MML_LIMIT_TREE_DEPTH: usize = 66;
/// How many elements an `MMLTree` takes: several times `MML_LIMIT_NODES`, since not every element
/// of a tree is laid out or read.
pub const MML_LIMIT_TREE_NODES: usize = 80_000;
/// How many bytes of text, attribute names and attribute values an `MMLTree` takes: as much as
/// the parser reads.
pub const MML_LIMIT_TREE_BYTES: usize = 4_194_304;

const _: () = {
    assert!(MML_LIMIT_DEPTH == limits::DEPTH);
    assert!(MML_LIMIT_NODES == limits::NODES);
    assert!(MML_LIMIT_TEXT_LENGTH == limits::TEXT_LENGTH);
    assert!(MML_LIMIT_TABLE_WORK == limits::TABLE_WORK);
    assert!(MML_LIMIT_TEXT_WORK == limits::TEXT_WORK);
    assert!(MML_LIMIT_EXTENT as f64 == limits::EXTENT);
    assert!(MML_LIMIT_MARKUP_BYTES == limits::MARKUP_BYTES);
    assert!(MML_LIMIT_VARIATIONS == MAX_VARIATIONS);
    assert!(MML_LIMIT_TREE_DEPTH == limits::DEPTH + 2);
    assert!(MML_LIMIT_TREE_NODES == 4 * limits::NODES);
    assert!(MML_LIMIT_TREE_BYTES == limits::MARKUP_BYTES);
};
