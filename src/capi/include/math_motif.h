// The C interface to the Math Motif core. Generated from src/capi/src by cbindgen: do not edit.
// doc/developer-guide.md#c-interface says how to build the library and how to regenerate this file.
//
// Lengths are in points, with y up. Text is UTF-8 with a length, and need not end in a zero byte;
// malformed UTF-8 reads with U+FFFD in place of what is wrong with it.
//
// Every `mml_*_free` and `mml_face_release` accepts NULL. Other functions given NULL for an object
// do nothing, and return zero, NULL or MML_STATUS_INVALID_ARGUMENT, except that
// `mml_node_add_child` without a parent frees the child, `mml_node_token_text_offset` returns -1,
// and NULL for a catalog is the built-in vocabularies. What a function returns as a `const` pointer
// or an MMLString, other than a face to release, belongs to the object it came from. It lasts as
// long as that does, or until that is changed: `mml_node_set_text`, `mml_node_set_attribute`,
// `mml_node_add_child` and `mml_text_append` may replace or move what was lent before.
//
// Where the library takes the number of an enum's value from a host, in an argument or in a
// structure that the host fills, any number is safe: the place says what comes of one that is none
// of the values.
//
// Objects may be used from several threads at once, except an MMLNode that is being changed, an
// MMLTree that is being handed an element and an MMLText that is being added to. No function keeps
// what it is given after it returns, except as it says. A callback must return: it may not throw
// or jump past its caller. It may call this library, but may not change or free what the function
// that called it was given.
//
// A defect in the library that the library catches does not end the process. The function returns
// MML_STATUS_INTERNAL where it returns a status, and elsewhere what it returns when it has nothing:
// NULL, zero, false, an empty string, or -1 for an offset or an index. What it hands out through
// its arguments is NULL or zero then, and the library can still be used.


#ifndef MATH_MOTIF_H
#define MATH_MOTIF_H

#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>

// The number of the interface that this header declares. It differs between any two versions of the
// interface whose declarations differ, in this header or in math_motif_windows.h.
#define MML_ABI_VERSION 3

// How many elements deep a formula may be. `mml_node_parse` and `mml_layout_new` refuse a deeper
// one with `MML_STATUS_LIMIT_EXCEEDED`, and a reading leaves out what is deeper.
#define MML_LIMIT_DEPTH 64

// How many elements a formula may have, those inside tokens included.
#define MML_LIMIT_NODES 20000

// How many UTF-16 units of token text a formula may have.
#define MML_LIMIT_TEXT_LENGTH 50000

// How many grid positions and cell comparisons the tables of a formula may take, spans included.
#define MML_LIMIT_TABLE_WORK 200000

// How many UTF-16 units of text and parts of rows one pass of breaking text into lines may shape
// and assemble.
#define MML_LIMIT_TEXT_WORK 2000000

// How many points the width, the ascent or the descent of a formula may reach.
#define MML_LIMIT_EXTENT 50000

// How many bytes of markup `mml_node_parse` and `mml_node_parse_latex` read.
#define MML_LIMIT_MARKUP_BYTES 4194304

// How many variation settings `mml_face_new` reads.
#define MML_LIMIT_VARIATIONS 64

// How many elements deep an `MMLTree` takes a host's tree: past `MML_LIMIT_DEPTH`, so that the
// library refuses to lay out a tree that is too deep, and reads it aloud without what is deeper,
// as it does one that was parsed.
#define MML_LIMIT_TREE_DEPTH 66

// How many elements an `MMLTree` takes: several times `MML_LIMIT_NODES`, since not every element
// of a tree is laid out or read.
#define MML_LIMIT_TREE_NODES 80000

// How many bytes of text, attribute names and attribute values an `MMLTree` takes: as much as
// the parser reads.
#define MML_LIMIT_TREE_BYTES 4194304

// What came of parsing or laying out.
typedef enum MMLStatus {
    MML_STATUS_OK,
    // An element that is not laid out, which the detail names. Show the formula's `alttext`.
    MML_STATUS_UNSUPPORTED,
    // Deeper, larger or longer than the bounds on untrusted input.
    MML_STATUS_LIMIT_EXCEEDED,
    // Not MathML that can be read: an element with the wrong number of children, or XML that does
    // not parse. The detail says what is wrong.
    MML_STATUS_INVALID_MARKUP,
    // A required argument is NULL.
    MML_STATUS_INVALID_ARGUMENT,
    // A defect in this library. Nothing was returned, and the library can still be used.
    MML_STATUS_INTERNAL,
} MMLStatus;

// Which member of `MMLContent` a command has.
typedef enum MMLCommandKind {
    MML_COMMAND_KIND_GLYPHS,
    // A rectangle to fill.
    MML_COMMAND_KIND_RECT,
    MML_COMMAND_KIND_PATH,
    MML_COMMAND_KIND_IMAGE,
} MMLCommandKind;

// The phrases a vocabulary composes: the parts that each is given, already read, then what `number`
// and `flag` are. They are zero and false for the others. A part is empty where the formula leaves
// it out or the bounds do. `mml_builtin_compose` takes one as a number.
typedef enum MMLPhrase {
    // Any number of parts to join, such as a row's. Leave empty ones out.
    MML_PHRASE_JOIN,
    // The accent's word and its base. `flag`: the word goes before the base.
    MML_PHRASE_ACCENT,
    // `number`: the column, which may be negative.
    MML_PHRASE_COLUMN,
    // The alignment's word. `number`: which it is, from 0 for `MML_WORD_ALIGNMENT_LEFT`.
    MML_PHRASE_ALIGNMENT,
    // The radicand and the index's ordinal.
    MML_PHRASE_ORDINAL_ROOT,
    // The numerator and the denominator. `flag`: both are single tokens.
    MML_PHRASE_FRACTION,
    MML_PHRASE_SQUARED,
    MML_PHRASE_CUBED,
    // The base. `number`: how many primes.
    MML_PHRASE_PRIMED,
    // The base and the exponent. `flag`: the exponent is a single token.
    MML_PHRASE_POWER,
    // The base and the script.
    MML_PHRASE_SUBSCRIPTED,
    // The radicand. `flag`: it is more than a single token, so say where it ends.
    MML_PHRASE_SQUARE_ROOT,
    MML_PHRASE_CUBE_ROOT,
    // The radicand and the index.
    MML_PHRASE_ROOT,
    // The base and the script.
    MML_PHRASE_UNDER,
    MML_PHRASE_OVER,
    // The base, the lower limit and the upper limit.
    MML_PHRASE_LIMITS,
    // The script. `number`: an `MMLScriptPosition`. `flag`: it is a single token.
    MML_PHRASE_SCRIPT,
    // `number`: how many rows.
    MML_PHRASE_TABLE,
    // `number`: which row of a table or stack, from 1.
    MML_PHRASE_ROW,
    // `number`: how many rows of digits.
    MML_PHRASE_STACK,
    // The carries or borrows over a row, joined.
    MML_PHRASE_CARRIES,
    // The carry.
    MML_PHRASE_CROSSED_OUT,
    // `number`: how many rows of working.
    MML_PHRASE_LONG_DIVISION,
    MML_PHRASE_DIVISOR,
    MML_PHRASE_DIVIDEND,
    MML_PHRASE_RESULT,
} MMLPhrase;

// One bit each of what `mml_features` returns.
typedef enum MMLFeature {
    // `mml_node_parse` reads MathML.
    MML_FEATURE_MATHML = 1,
    // `mml_node_parse_latex` reads LaTeX math.
    MML_FEATURE_LATEX = 2,
    // The library decodes the legacy encodings that an XML declaration names. Without it, the host
    // decodes them, and gives `mml_node_parse` UTF-8 or UTF-16.
    MML_FEATURE_ENCODINGS = 4,
    // `mml_fonts_new_with_system_fallback` finds the system's fonts.
    MML_FEATURE_SYSTEM_FONTS = 8,
    // The platform's XML parser reads MathML. On Android the host calls it, and `mml_node_parse`
    // reads MathML only with `MML_FEATURE_MATHML`.
    MML_FEATURE_NATIVE_XML = 16,
    // The platform segments text into grapheme clusters.
    MML_FEATURE_NATIVE_GRAPHEMES = 32,
    // The platform resolves the levels of bidirectional text.
    MML_FEATURE_NATIVE_BIDI = 64,
    // The host measures every glyph: `mml_face_new` needs `MMLFontData.ink`.
    MML_FEATURE_NATIVE_INK = 128,
} MMLFeature;

// What an element of a path does: the number in `MMLPathElement.verb`.
typedef enum MMLPathVerb {
    // To `points[0]`.
    MML_PATH_VERB_MOVE,
    // To `points[0]`.
    MML_PATH_VERB_LINE,
    // A quadratic Bézier by `points[0]` to `points[1]`.
    MML_PATH_VERB_QUAD,
    // A cubic Bézier by `points[0]` and `points[1]` to `points[2]`.
    MML_PATH_VERB_CURVE,
    // Back to where the last move went.
    MML_PATH_VERB_CLOSE,
} MMLPathVerb;

// The corner of an `mmultiscripts` base that a script is at.
typedef enum MMLScriptPosition {
    MML_SCRIPT_POSITION_RIGHT_SUBSCRIPT,
    MML_SCRIPT_POSITION_RIGHT_SUPERSCRIPT,
    MML_SCRIPT_POSITION_LEFT_SUBSCRIPT,
    MML_SCRIPT_POSITION_LEFT_SUPERSCRIPT,
} MMLScriptPosition;

// The axis along which an `mo` that is an image stretches.
typedef enum MMLStretch {
    MML_STRETCH_NONE,
    MML_STRETCH_HORIZONTAL,
    MML_STRETCH_VERTICAL,
} MMLStretch;

// The words a vocabulary has one by one: an index into `MMLVocabulary.words`.
typedef enum MMLWord {
    // The symbols, as `speech::Symbols` has them.
    MML_WORD_PLUS,
    MML_WORD_MINUS,
    MML_WORD_PLUS_OR_MINUS,
    MML_WORD_MINUS_OR_PLUS,
    MML_WORD_TIMES,
    MML_WORD_DIVIDED_BY,
    MML_WORD_SLASH,
    MML_WORD_EQUALS,
    MML_WORD_NOT_EQUAL,
    MML_WORD_LESS,
    MML_WORD_GREATER,
    MML_WORD_LESS_OR_EQUAL,
    MML_WORD_GREATER_OR_EQUAL,
    MML_WORD_APPROXIMATELY,
    MML_WORD_EQUIVALENT,
    MML_WORD_SIMILAR,
    MML_WORD_PROPORTIONAL,
    MML_WORD_RIGHT_ARROW,
    MML_WORD_LEFT_ARROW,
    MML_WORD_IMPLIES,
    MML_WORD_IF_AND_ONLY_IF,
    MML_WORD_ELEMENT,
    MML_WORD_NOT_ELEMENT,
    MML_WORD_SUBSET,
    MML_WORD_SUBSET_OR_EQUAL,
    MML_WORD_UNION,
    MML_WORD_INTERSECTION,
    MML_WORD_SUM,
    MML_WORD_PRODUCT,
    MML_WORD_INTEGRAL,
    MML_WORD_CONTOUR_INTEGRAL,
    MML_WORD_PARTIAL,
    MML_WORD_NABLA,
    MML_WORD_SQUARE_ROOT,
    MML_WORD_PRIME,
    MML_WORD_DOUBLE_PRIME,
    MML_WORD_FACTORIAL,
    MML_WORD_PERCENT,
    MML_WORD_DEGREES,
    MML_WORD_INFINITY,
    MML_WORD_OPEN_PAREN,
    MML_WORD_CLOSE_PAREN,
    MML_WORD_OPEN_BRACKET,
    MML_WORD_CLOSE_BRACKET,
    MML_WORD_OPEN_BRACE,
    MML_WORD_CLOSE_BRACE,
    MML_WORD_VERTICAL_BAR,
    MML_WORD_DOUBLE_VERTICAL_BAR,
    MML_WORD_OPEN_ANGLE,
    MML_WORD_CLOSE_ANGLE,
    MML_WORD_ELLIPSIS,
    MML_WORD_FOR_ALL,
    MML_WORD_EXISTS,
    MML_WORD_NOT,
    MML_WORD_AND,
    MML_WORD_OR,
    // Accents, over or under a base.
    MML_WORD_ACCENT_HAT,
    MML_WORD_ACCENT_TILDE,
    MML_WORD_ACCENT_BAR,
    MML_WORD_ACCENT_UNDERBAR,
    MML_WORD_ACCENT_DOT,
    MML_WORD_ACCENT_DOUBLE_DOT,
    MML_WORD_ACCENT_VECTOR,
    MML_WORD_ACCENT_CHECK,
    MML_WORD_ACCENT_BREVE,
    MML_WORD_ACCENT_OVERBRACE,
    MML_WORD_ACCENT_UNDERBRACE,
    // Zero to nine.
    MML_WORD_DIGIT0,
    MML_WORD_DIGIT1,
    MML_WORD_DIGIT2,
    MML_WORD_DIGIT3,
    MML_WORD_DIGIT4,
    MML_WORD_DIGIT5,
    MML_WORD_DIGIT6,
    MML_WORD_DIGIT7,
    MML_WORD_DIGIT8,
    MML_WORD_DIGIT9,
    // The characters of a number.
    MML_WORD_POINT,
    MML_WORD_COMMA,
    MML_WORD_SPACE,
    MML_WORD_COLON,
    MML_WORD_SEMICOLON,
    // Elementary math: introductions to a column and to the alignment, an `msline` as wide as its stack, and a row of carries.
    MML_WORD_COLUMN,
    MML_WORD_ALIGNMENT,
    MML_WORD_FULL_WIDTH,
    MML_WORD_CARRIES_OR_BORROWS,
    // The alignments of a stack.
    MML_WORD_ALIGNMENT_LEFT,
    MML_WORD_ALIGNMENT_CENTER,
    MML_WORD_ALIGNMENT_RIGHT,
    MML_WORD_ALIGNMENT_DECIMAL_POINT,
    // Where a carry stands.
    MML_WORD_LOCATION_WEST,
    MML_WORD_LOCATION_NORTH_WEST,
    MML_WORD_LOCATION_NORTH,
    MML_WORD_LOCATION_NORTH_EAST,
    MML_WORD_LOCATION_EAST,
    MML_WORD_LOCATION_SOUTH_EAST,
    MML_WORD_LOCATION_SOUTH,
    MML_WORD_LOCATION_SOUTH_WEST,
    // How a carry strikes out its digit.
    MML_WORD_STRIKE_UPWARD_DIAGONAL,
    MML_WORD_STRIKE_DOWNWARD_DIAGONAL,
    MML_WORD_STRIKE_VERTICAL,
    MML_WORD_STRIKE_HORIZONTAL,
    // The notations of a long division, by `longdivstyle`.
    MML_WORD_FRAME_LEFT_TOP,
    MML_WORD_FRAME_STACKED_RIGHT_RIGHT,
    MML_WORD_FRAME_MEDIUM_STACKED_RIGHT_RIGHT,
    MML_WORD_FRAME_SHORT_STACKED_RIGHT_RIGHT,
    MML_WORD_FRAME_RIGHT_TOP,
    MML_WORD_FRAME_LEFT_SLASH_RIGHT,
    MML_WORD_FRAME_LEFT_PAREN_RIGHT,
    MML_WORD_FRAME_COLON_RIGHT_EQUALS_RIGHT,
    MML_WORD_FRAME_STACKED_LEFT_LEFT,
    MML_WORD_FRAME_STACKED_LEFT_LINE_TOP,
    // The end of a stack, an `msline`, a column or row with nothing in it, and the end of a long division.
    MML_WORD_END_STACK,
    MML_WORD_LINE,
    MML_WORD_BLANK,
    MML_WORD_END_LONG_DIVISION,
    // How many words there are.
    MML_WORD_COUNT,
} MMLWord;

// The vocabularies a reading may choose from.
typedef struct MMLCatalog MMLCatalog;

// One instance of a font: its bytes, its index in them and its variation settings. Counted
// references share it.
typedef struct MMLFace MMLFace;

// The faces formulas are drawn with, and where to look past them.
typedef struct MMLFonts MMLFonts;

// A formula laid out in rows, with what to draw for each. It never changes.
typedef struct MMLLayout MMLLayout;

// One MathML element, with its attributes, text and children.
typedef struct MMLNode MMLNode;

// Text that the caller owns, or that a callback writes.
typedef struct MMLText MMLText;

// A tree that a host hands over from a tree of its own, one element at a time. It takes what the
// library draws and reads and nothing else, and no more than the bounds on untrusted input allow,
// however large the host's tree is: there, one list of children may be under many parents, which
// takes memory once, and here each element is apart.
//
// Walk the host's tree in document order, without recursing if it may be deeper than the thread
// has stack for:
//
// - `mml_tree_open` for an element. Where it returns false the tree has all that it needs of the
//   element, and the walk goes on with the element's next sibling.
// - Where it returns true, `mml_tree_set_attribute` for each attribute, `mml_tree_set_text` and, for
//   an `malignmark` in a token, `mml_tree_set_token_text_offset`, all before the first child.
// - Before each child, `mml_tree_wants_child`. Where it returns false, pass over the children
//   that are left.
// - `mml_tree_close`, once for each `mml_tree_open` that returned true.
//
// `mml_tree_node` then lends the tree, for `mml_layout_new` and `mml_node_read`. Lay it out only if
// `mml_tree_is_whole`. Ask the host for the image of each `mml_tree_source`, for `MMLStyle.images`.
//
// Of `none`, `mprescripts` and an annotation the tree keeps the name alone, and of a `semantics`
// the children up to the one that stands for it and the annotation of Presentation MathML that
// may be drawn in that one's place.
typedef struct MMLTree MMLTree;

// Text that belongs to someone else.
typedef struct MMLString {
    // UTF-8, or NULL when `length` is zero.
    const char *data;
    // Bytes.
    size_t length;
} MMLString;

// A rectangle from its least corner.
typedef struct MMLRect {
    double x;
    double y;
    double width;
    double height;
} MMLRect;

typedef struct MMLPoint {
    double x;
    double y;
} MMLPoint;

typedef struct MMLPathElement {
    // An `MMLPathVerb`. The paths of a layout have no other number here.
    uint32_t verb;
    // Those the verb does not name are zero.
    struct MMLPoint points[3];
} MMLPathElement;

// A font file's bytes.
typedef struct MMLFontData {
    const uint8_t *bytes;
    size_t length;
    // NULL to copy the bytes. Nothing then tells the host when `context` is no longer used: with
    // `ink` or `outline`, it must stay valid until the last reference to the face is gone, those
    // of fonts and layouts included. Otherwise the bytes are used where they are, and must stay
    // there unchanged, and `context` valid, until `release` is called with `context`: once, on any
    // thread, also when no face is made.
    void (*release)(void *context);
    // NULL to measure glyphs by their outlines in a Rust ink build. Native ink builds require this
    // callback for every face. It also supports pictures and Apple's `hvgl` outlines in Rust builds:
    // sets `ink` to what `glyph` covers, in design units with y up, or returns false for nothing.
    // Any thread may call it, and several at once, also for the same glyph. It may itself lay out
    // with this face.
    bool (*ink)(void *context, uint16_t glyph, struct MMLRect *ink);
    void *context;
    // NULL to read outlines from the font in a Rust ink build. A native ink build without this callback
    // draws the sign of a root and its bar apart, and leaves a root's index where the font's constants put
    // it. Calls `add` with `path` and the elements of `glyph`'s outline, in order and in one call or more,
    // in design units with y up, or returns false for a glyph without an outline. An element whose verb
    // is no `MMLPathVerb` leaves the glyph without one. Any thread may call it, and several at once, also
    // for the same glyph. It may itself lay out with this face.
    bool (*outline)(void *context,
                    uint16_t glyph,
                    void *path,
                    void (*add)(void *path, const struct MMLPathElement *elements, size_t count));
} MMLFontData;

// A font variation setting, in user coordinates.
typedef struct MMLVariation {
    // The axis's tag as a big-endian number: 0x77676874 for `wght`.
    uint32_t tag;
    double value;
} MMLVariation;

// Where a host finds faces for what its own faces lack. The functions may be called by any thread
// that lays out, by several at once. Each returns a reference that layout releases, or NULL when
// there is no such face, and should return the same face for the same font.
typedef struct MMLFallback {
    void *context;
    // A face with a glyph for `character`, a Unicode scalar value.
    const struct MMLFace *(*face_for)(void *context, uint32_t character);
    // The installed font with exactly this PostScript, full or family name, for an `mglyph` with
    // `fontfamily` and `index`. Never another in its place. May be NULL.
    const struct MMLFace *(*face_named)(void *context, struct MMLString name, bool bold, bool italic);
    // Called with `context` once, on any thread, when nothing uses it any more. May be NULL.
    void (*release)(void *context);
} MMLFallback;

// What layout needs to know of an `mglyph`'s image, in points. Start from `mml_image`.
typedef struct MMLImage {
    // The `mglyph`'s `src`, exactly as the markup has it.
    struct MMLString source;
    double width;
    double height;
    // An `MMLStretch`. Any other number is `MML_STRETCH_NONE`.
    uint32_t stretch;
    // Added after the image, and where a superscript starts. Ignored, as is the accent's place,
    // unless it is from zero through the width: NaN for none.
    double italic_correction;
    // Where an accent centers over the image, from its left edge.
    double top_accent_attachment;
} MMLImage;

// sRGB components, not premultiplied: from 0 through 1 for a color within sRGB. A style's color
// is neither checked nor clamped, and commands return its components unchanged, also outside that
// range. The colors that markup names are within it.
typedef struct MMLColor {
    double red;
    double green;
    double blue;
    double alpha;
} MMLColor;

// What a host asks of a formula. Start from `mml_style`.
typedef struct MMLStyle {
    // Points; kept within 1 through 1000.
    double font_size;
    struct MMLColor color;
    // Display style for the whole formula, as `display="block"` asks.
    bool display;
    // Whether scripts take the font's script forms (OpenType's `ssty`).
    bool script_forms;
    // Output pixels per point, from 1/64 through 64, to apply the MATH table's Device corrections
    // at. Any other value, such as 0, ignores them.
    double device_scale;
    // The images that `mglyph`s name by `src`. One that is not here is its `alt` text.
    const struct MMLImage *images;
    size_t image_count;
} MMLStyle;

// The size of a layout, from the left end of its first row's baseline.
typedef struct MMLMetrics {
    double width;
    double ascent;
    // Down through the last row.
    double descent;
    // How far the math axis is above the baseline.
    double axis_height;
    // The width of the widest unit that cannot break: the least maximum width at which no row
    // overflows.
    double widest_unbreakable_width;
} MMLMetrics;

// One row of a layout.
typedef struct MMLRow {
    // The left end of its baseline, from the layout's.
    struct MMLPoint origin;
    double width;
    double ascent;
    double descent;
} MMLRow;

// Maps (x, y) to (ax + cy + tx, bx + dy + ty).
typedef struct MMLTransform {
    double a;
    double b;
    double c;
    double d;
    double tx;
    double ty;
} MMLTransform;

// Glyphs of one face at one size.
typedef struct MMLGlyphs {
    // For `mml_layout_face`.
    size_t face;
    // Points per em.
    double size;
    const uint16_t *glyphs;
    // Each glyph's origin, from the command's.
    const struct MMLPoint *positions;
    size_t count;
    // Whether to draw the run mirrored, each x becoming `reflection_width` - x.
    bool is_reflected;
    double reflection_width;
    // Applied to each glyph about its own origin; the identity for most runs.
    struct MMLTransform transform;
    // What the glyphs cover as drawn, reflected where the run is, from the command's origin. Empty
    // without ink, as for a space.
    struct MMLRect ink;
} MMLGlyphs;

typedef struct MMLPath {
    const struct MMLPathElement *elements;
    size_t count;
    // Whether to fill the path, by the nonzero rule, rather than stroke it.
    bool is_filled;
    // For strokes, which have round caps and joins.
    double line_width;
    // Lengths to stroke and skip in turn; none for a solid line.
    const double *dashes;
    size_t dash_count;
} MMLPath;

// An image to scale to `rect`. The command's color fills an image that is a mask.
typedef struct MMLImagePlace {
    // The `mglyph`'s `src`.
    struct MMLString source;
    struct MMLRect rect;
} MMLImagePlace;

// What to draw: the member that the command's `kind` names.
typedef union MMLContent {
    struct MMLGlyphs glyphs;
    struct MMLRect rect;
    struct MMLPath path;
    struct MMLImagePlace image;
} MMLContent;

// One thing to draw.
typedef struct MMLCommand {
    // What the coordinates in `content` are from, itself from the left end of the row's baseline.
    struct MMLPoint origin;
    struct MMLColor color;
    enum MMLCommandKind kind;
    union MMLContent content;
} MMLCommand;

// Where a row draws a marked element: one with an `id` or an `href`.
typedef struct MMLElement {
    // The element's `id`; empty without one.
    struct MMLString id;
    // Its `href`, as the markup has it; empty without one.
    struct MMLString href;
    // Its box, made larger to cover what it draws, from the left end of the row's baseline.
    struct MMLRect frame;
} MMLElement;

// An ordinal for the root of an index: "4" and "fourth".
typedef struct MMLOrdinal {
    struct MMLString index;
    struct MMLString name;
} MMLOrdinal;

// A host's vocabulary. doc/user-guide.md#custom-vocabularies says what one must supply. Its strings are copied.
typedef struct MMLVocabulary {
    // A BCP 47 tag: a language, and perhaps a script, a region and variants.
    struct MMLString language;
    // `MML_WORD_COUNT` words by `MMLWord`.
    const struct MMLString *words;
    // Accents that are said before their base: bit 0 for `MML_WORD_ACCENT_HAT`, bit 1 for the next.
    uint32_t accents_before;
    // May be none: an index without an ordinal is read by `MML_PHRASE_ROOT`.
    const struct MMLOrdinal *ordinals;
    size_t ordinal_count;
    void *context;
    // Appends a phrase to `result`, as long in proportion as its parts. May be called by any
    // thread, by several at once.
    void (*compose)(void *context,
                    enum MMLPhrase phrase,
                    const struct MMLString *parts,
                    size_t part_count,
                    int64_t number,
                    bool flag,
                    struct MMLText *result);
    // Called with `context` once, on any thread, when nothing uses it any more. May be NULL.
    void (*release)(void *context);
} MMLVocabulary;

#ifdef __cplusplus
extern "C" {
#endif // __cplusplus

// The number of the interface that the library has. Compare it with the `MML_ABI_VERSION` that the
// host was compiled with before any other call, and do not use a library that has another: its
// structures and functions may differ from the header's.
uint32_t mml_abi_version(void);

// The library's version, such as "2.0.1". It lasts as long as the library is loaded.
struct MMLString mml_version(void);

// What the library was built with: the sum of its `MMLFeature`s.
uint32_t mml_features(void);

// The string at `text`, which ends in a zero byte.
struct MMLString mml_string(const char *text);

struct MMLString mml_text_string(const struct MMLText *text);

// Adds to the end of `text`. `addition` must not be the string of `text` itself, or a part of it.
void mml_text_append(struct MMLText *text, struct MMLString addition);

void mml_text_free(struct MMLText *text);

// Parses a MathML document or fragment: UTF-8, UTF-16, or the encoding its XML declaration names.
// On success `*result` is a tree to free with `mml_node_free`; otherwise it is NULL, and
// `*detail`, unless `detail` is NULL, may be a text to free with `mml_text_free`.
enum MMLStatus mml_node_parse(const uint8_t *data,
                              size_t length,
                              struct MMLNode **result,
                              struct MMLText **detail);

// Parses UTF-8 LaTeX math. Returns unsupported when this parser is absent from the build.
// Ownership and errors are as for `mml_node_parse`.
enum MMLStatus mml_node_parse_latex(const uint8_t *data,
                                    size_t length,
                                    struct MMLNode **result,
                                    struct MMLText **detail);

// An element without attributes, text or children, such as `mfrac`. Free it with `mml_node_free`,
// or give it to `mml_node_add_child`.
struct MMLNode *mml_node_new(struct MMLString name);

// Frees an element and its descendants. Never free a child: it belongs to its parent.
void mml_node_free(struct MMLNode *node);

// Sets the attribute with this local name.
void mml_node_set_attribute(struct MMLNode *node, struct MMLString name, struct MMLString value);

// Sets the text of a token (`mi`, `mn`, `mo`, `mtext` or `ms`). U+FFFC marks where each `mglyph`
// child stands in it; children without one follow the text.
void mml_node_set_text(struct MMLNode *node, struct MMLString text);

// Places an `malignmark` in the text of the token it is a child of, in bytes of UTF-8 from its
// start. A negative offset, as without this call, places it after the text.
void mml_node_set_token_text_offset(struct MMLNode *node, int64_t offset);

// Adds `child`, a tree that the caller owns, after the children `parent` has, and takes it: do not use
// or free it afterward. Without a parent, `child` is freed. A node is not added to itself, and stays
// the caller's.
void mml_node_add_child(struct MMLNode *parent,
                        struct MMLNode *child);

// The element's local name.
struct MMLString mml_node_name(const struct MMLNode *node);

// A token's text, with U+FFFC where each `mglyph` stands.
struct MMLString mml_node_text(const struct MMLNode *node);

// Where an `malignmark` stands in its token's text, in bytes of UTF-8, or -1.
int64_t mml_node_token_text_offset(const struct MMLNode *node);

// Where the children of `token` stand in its text, in UTF-16 units: for each of its first `count`
// children, in their order, the place of an `malignmark` or -1 for a child without one. `offsets`
// has room for `count` numbers. Returns how many were written: `count`, or the number of children
// where that is less.
size_t mml_node_child_token_text_offsets_utf16(const struct MMLNode *token,
                                               int64_t *offsets,
                                               size_t count);

// Calls `visit` with each attribute's local name and value, in the order of their names.
void mml_node_each_attribute(const struct MMLNode *node,
                             void *context,
                             void (*visit)(void *context,
                                           struct MMLString name,
                                           struct MMLString value));

size_t mml_node_child_count(const struct MMLNode *node);

// The child at `index`, NULL past the last. It belongs to `node`.
const struct MMLNode *mml_node_child(const struct MMLNode *node, size_t index);

// A tree to hand a host's tree over to. Free it with `mml_tree_free`.
struct MMLTree *mml_tree_new(void);

// Frees a tree, with the node and the strings that it lent.
void mml_tree_free(struct MMLTree *tree);

// Offers the next element in document order: the root first, then a child of the element that is
// open. Returns whether the element is now open, to be given what it has and then closed with
// `mml_tree_close`. False means that the tree has all that it needs of the element, which may be
// its name alone or nothing. A tree has one root.
bool mml_tree_open(struct MMLTree *tree, struct MMLString name);

// Sets the attribute with this local name of the element that is open.
void mml_tree_set_attribute(struct MMLTree *tree, struct MMLString name, struct MMLString value);

// Sets the text of the element that is open, a token, as `mml_node_set_text` does.
void mml_tree_set_text(struct MMLTree *tree, struct MMLString text);

// Places the element that is open, an `malignmark`, in the text of the token it is a child of, in
// bytes of UTF-8 from its start. The place is kept within the text, so a negative offset is its
// start, and one inside a character is before that character. Without this call the mark stands
// after the text.
void mml_tree_set_token_text_offset(struct MMLTree *tree, int64_t offset);

// As `mml_tree_set_token_text_offset`, for an offset in UTF-16 units. One inside a surrogate pair is
// before that pair.
void mml_tree_set_token_text_offset_utf16(struct MMLTree *tree,
                                          int64_t offset);

// Whether the element that is open takes another child. Ask before each child that the host has
// for it, and after its attributes: false means that the tree has no use for the children that are
// left, or is past its bounds.
bool mml_tree_wants_child(struct MMLTree *tree);

// Closes the element that is open. The one it is a child of is open again.
void mml_tree_close(struct MMLTree *tree);

// The tree, once its root is closed, and NULL before. It belongs to `tree`.
const struct MMLNode *mml_tree_node(const struct MMLTree *tree);

// Whether the tree has all of the host's tree that the library draws or reads: false once it has
// taken more than `MML_LIMIT_TREE_NODES` elements or `MML_LIMIT_TREE_BYTES` bytes of text and
// attributes, after which it takes no more. Report a tree that is not whole as
// `MML_STATUS_LIMIT_EXCEEDED` instead of laying it out. A reading of it leaves out what is missing.
bool mml_tree_is_whole(const struct MMLTree *tree);

// How many different `src` the `mglyph`s of the tree have.
size_t mml_tree_source_count(const struct MMLTree *tree);

// The `src` at `index`, in document order, empty past the last. It belongs to `tree`.
struct MMLString mml_tree_source(const struct MMLTree *tree, size_t index);

// The face at `index` of a font file or collection, with at most `MML_LIMIT_VARIATIONS` variation
// settings; those with values that are not finite are dropped. NULL when it is no font. Release it
// with `mml_face_release`.
const struct MMLFace *mml_face_new(struct MMLFontData data,
                                   uint32_t index,
                                   const struct MMLVariation *variations,
                                   size_t variation_count);

// The index of the face with this PostScript name in a font file or collection, or -1.
int64_t mml_font_index_named(const uint8_t *bytes, size_t length, struct MMLString name);

// Adds a reference to `face`, and returns it.
const struct MMLFace *mml_face_retain(const struct MMLFace *face);

// Drops a reference to `face`.
void mml_face_release(const struct MMLFace *face);

// The bytes `face` was made from, to draw with exactly the font a formula was laid out with.
const uint8_t *mml_face_data(const struct MMLFace *face, size_t *length);

// The face's index in its bytes.
uint32_t mml_face_index(const struct MMLFace *face);

// How many variation settings the face has.
size_t mml_face_variation_count(const struct MMLFace *face);

// The variation setting at `index`, zero past the last.
struct MMLVariation mml_face_variation(const struct MMLFace *face, size_t index);

// Fonts to lay out with. The first face is the math font; a character it lacks takes the first of
// the others that has it, then `fallback`'s, which may be NULL. NULL without a face, or with a NULL
// among the faces. The faces are retained, and `fallback` is copied. Free it with `mml_fonts_free`.
struct MMLFonts *mml_fonts_new(const struct MMLFace *const *faces,
                               size_t count,
                               const struct MMLFallback *fallback);

// `mml_fonts_new` with the operating system's own choice of fallback fonts. The first use reads the
// list of installed fonts, so keep the result. NULL also where the library was built without the
// `system-fonts` feature.
struct MMLFonts *mml_fonts_new_with_system_fallback(const struct MMLFace *const *faces,
                                                    size_t count);

void mml_fonts_free(struct MMLFonts *fonts);

// An image that does not stretch, without corrections.
struct MMLImage mml_image(struct MMLString source, double width, double height);

// Black inline math at `font_size` points, with script forms, without images.
struct MMLStyle mml_style(double font_size);

// Lays out a formula, usually a `math` element, and breaks it into rows no wider than
// `maximum_width` (INFINITY for no limit), the first no wider than `first_row_maximum_width` (NaN
// for the same). On success `*result` is a layout to free with `mml_layout_free`; otherwise it is
// NULL, and `*detail`, unless `detail` is NULL, may be a text to free with `mml_text_free`.
enum MMLStatus mml_layout_new(const struct MMLNode *node,
                              const struct MMLFonts *fonts,
                              const struct MMLStyle *style,
                              double maximum_width,
                              double first_row_maximum_width,
                              struct MMLLayout **result,
                              struct MMLText **detail);

void mml_layout_free(struct MMLLayout *layout);

struct MMLMetrics mml_layout_metrics(const struct MMLLayout *layout);

size_t mml_layout_row_count(const struct MMLLayout *layout);

// The row at `index`, zero past the last.
struct MMLRow mml_layout_row(const struct MMLLayout *layout, size_t index);

// What to draw for the row at `index`, in order, and in `*count` how many there are.
const struct MMLCommand *mml_layout_commands(const struct MMLLayout *layout,
                                             size_t index,
                                             size_t *count);

// Where the row at `index` draws the marked elements, those with an `id` or an `href`, in document
// order, and in `*count` how many places there are. An element has a place on each line it is on:
// each row it breaks over, and each line it is on of a part that wraps, as a numerator may. One
// that is drawn twice, as an operator repeated where a line breaks is, has both places, and one
// that the row does not draw has none.
const struct MMLElement *mml_layout_elements(const struct MMLLayout *layout,
                                             size_t index,
                                             size_t *count);

// How many faces the layout's glyphs are of.
size_t mml_layout_face_count(const struct MMLLayout *layout);

// The face that `MMLGlyphs.face` numbers, NULL past the last: the very one the host made, where it
// did. It belongs to the layout, unless retained.
const struct MMLFace *mml_layout_face(const struct MMLLayout *layout, size_t index);

// `count` vocabularies of a host's, ahead of the built-in ones. The first for a tag wins. One with a
// malformed tag, a word missing or no `compose` is left out, and released. Free the catalog with
// `mml_catalog_free`.
struct MMLCatalog *mml_catalog_new(const struct MMLVocabulary *vocabularies,
                                   size_t count);

void mml_catalog_free(struct MMLCatalog *catalog);

// How many vocabularies a catalog has; NULL is the built-in ones.
size_t mml_catalog_language_count(const struct MMLCatalog *catalog);

// The tag of the vocabulary at `index`, empty past the last.
struct MMLString mml_catalog_language(const struct MMLCatalog *catalog, size_t index);

// Reads a formula aloud in the vocabulary for `locale`, a BCP 47 tag or a POSIX or ICU identifier:
// that of its exact language, script, region and variants, else of its language, else English.
// `catalog` may be NULL for the built-in vocabularies. `*language`, unless `language` is NULL, is the
// tag of the vocabulary that was used. Free both texts with `mml_text_free`. What is past the bounds
// on untrusted input is left out.
struct MMLText *mml_node_read(const struct MMLNode *node,
                              struct MMLString locale,
                              const struct MMLCatalog *catalog,
                              struct MMLText **language);

// Supplies the words of an exact built-in language tag, with accent placement. The returned
// strings are borrowed from the built-in vocabulary. `words` has room for MML_WORD_COUNT
// strings. Returns false, and writes nothing, for an unknown tag.
bool mml_builtin_words(struct MMLString language,
                       struct MMLString *words,
                       uint32_t *accents_before);

// An ordinal of the exact built-in language tag, with an empty index past the last.
struct MMLOrdinal mml_builtin_ordinal(struct MMLString language, size_t index);

// Composes already-read parts with an exact built-in language's rules. `phrase` is an `MMLPhrase`.
// Free the result with mml_text_free. Returns NULL for an unknown language or a `phrase` that is no
// `MMLPhrase`, and empty text for parts or a `number` that the phrase does not take.
struct MMLText *mml_builtin_compose(struct MMLString language,
                                    uint32_t phrase,
                                    const struct MMLString *parts,
                                    size_t part_count,
                                    int64_t number,
                                    bool flag);

#ifdef __cplusplus
}  // extern "C"
#endif  // __cplusplus

#endif  /* MATH_MOTIF_H */
