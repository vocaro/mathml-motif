# Shared layout regressions

`shared-layout.tsv` holds named cases drawn from the Apple table, line-breaking,
RTL, script, legacy glyph, image, variation and enclosure suites. The same cases run through the
core's layout and the public layouts on Apple, Android and Windows. Fields are the case ID, font file
(from `../fonts`), optional weight-axis value, maximum width and first row maximum width (`-` means omitted),
MathML, and the reference geometry. At 20 units, the reference geometry comprises
width, ascent, descent, axis height and widest unbreakable width, followed by the
five metrics of each row (origin x, origin y downward, width, ascent and descent).
The provider resolves `shared-icon` to a black 8 × 4 pixel image at unit scale, with horizontal stretching, italic correction 2 and accent attachment 4. All other sources fall back to their `alt` text.
Rows are separated by semicolons; metrics by commas. The reference was measured
through the portable C++ binding with the pinned font files. Geometry tolerance
is 0.01 units. Raster checks permit two device pixels of antialiasing and grid
quantization; they check containment and repeated rendering.

For corpus coverage the bindings also consume the existing pinned
`../Corpus` manifests. These cases check bounded deterministic geometry and the
three specified invalid-markup outcomes, with the existing Apple corpus tests
also checking raster containment. The corpus is robustness coverage; with platform
font fallback the exact geometry may differ.

`shared-adversarial.tsv` tests the host parser, reading and layout APIs with
hostile MathML and LaTeX. Each tab-separated row has a case ID, input format
(`xml` or `latex`), expected outcome, prefix, repeated fragment, suffix,
and repeat count. Concatenating the prefix, the repeated fragment and the suffix
produces the exact input. This keeps multi-megabyte budget cases compact.

A `layout` case must lay out, an `invalid` case must report invalid markup, and
a `limit` case must report the public resource-limit error. `bounded` cases
allow layout or a typed refusal so that platform parser differences do not
obscure robustness regressions. Successful layouts must have finite, bounded
geometry and draw into a fixed 64 × 64 pixel context on platforms with raster
support. Successful parses are also read twice. The fixture includes 48 fixed
character mutations of six XML and LaTeX seeds, generated with a pseudorandom
seed of `0x4d415448`. The cases are checked in so that every binding encounters
identical inputs without relying on language-specific random number generators.

`shared-trees.tsv` has trees that each binding builds from its own nodes, with no markup: one at
each bound on a formula and on a tree that an app builds, and one past it. Each tab-separated row
has a case ID, the expected outcome, the English reading (`-` means not checked, and an empty field
means that nothing is read), the number of `mrow` elements nested between the `math` root and the
parent, the parent's name, how often the parent lists the leaf, the leaf's name, a fragment of the
leaf's text and its repeat count, and the name of the leaf's attribute (`-` means none), a fragment
of its value and its repeat count. The parent lists one leaf node again and again, as an app's tree
may list one node under many parents, where the binding has nodes that can be shared.

A `layout` case must lay out and a `limit` case must report the public resource-limit error. The
reading is checked for both: a tree past a bound is read without what is past it. The `text` cases
set a small `mathsize`, which keeps their width inside its own bound. The `handed` cases are at
the bounds on what is handed to the core: an `maction` draws one child and is handed all of them,
and an attribute counts by its bytes of UTF-8.

`src/core/tests/shared_fixtures.rs` runs `shared-layout.tsv` and `shared-adversarial.tsv` in the
core's own tests. The core draws no pixels, so that test checks the ink of the drawing commands
instead. `src/capi/tests/tree.rs` runs `shared-trees.tsv` through the C interface, where a host's
tree is handed over. Every line must be a case: the files have no comments or blank lines. The
number of cases is in the Rust test and in the test of each binding (Swift, Kotlin, C# and C++), so
change all five when adding or removing one.
