// Math Motif lays out presentation MathML with an OpenType MATH font, draws it with Direct2D and
// reads it aloud. This header is the whole C++ package: it wraps the C interface of the Rust core
// (math_motif.h) and, on Windows, what the Windows library has beside it (math_motif_windows.h).
// Link it with math_motif_windows.dll's import library.
//
// Text is UTF-8 in std::string, everywhere. Lengths are in the units of the style's font size, usually
// device-independent pixels, and y grows downward, as it does in Direct2D.
#ifndef MATH_MOTIF_HPP
#define MATH_MOTIF_HPP

#include <algorithm>
#include <cmath>
#include <cstddef>
#include <cstdint>
#include <fstream>
#include <functional>
#include <iterator>
#include <limits>
#include <map>
#include <memory>
#include <mutex>
#include <optional>
#include <set>
#include <stdexcept>
#include <string>
#include <string_view>
#include <system_error>
#include <utility>
#include <vector>

#if defined(_WIN32)
#ifndef NOMINMAX
#define NOMINMAX
#endif
#include <d2d1.h>
#endif

#include "math_motif.h"
#if defined(_WIN32)
#include "math_motif_windows.h"
#endif

namespace math_motif {

// MARK: Errors

/// Why a formula was not parsed or laid out.
class LayoutError : public std::runtime_error {
 public:
  using std::runtime_error::runtime_error;
};

/// An element the engine does not lay out; callers show `alttext` instead.
class Unsupported : public LayoutError {
 public:
  explicit Unsupported(std::string element) : LayoutError("unsupported element: " + element), element_(std::move(element)) {}

  /// The element's name.
  const std::string &element() const noexcept { return element_; }

 private:
  std::string element_;
};

/// Deeper, larger or longer than the engine's bounds on untrusted input.
class LimitExceeded : public LayoutError {
 public:
  LimitExceeded() : LayoutError("limit exceeded") {}
};

/// Markup that is not MathML the engine can read: an element with the wrong number of children, or
/// XML that does not parse.
class InvalidMarkup : public LayoutError {
 public:
  explicit InvalidMarkup(std::string reason) : LayoutError("invalid markup: " + reason), reason_(std::move(reason)) {}

  /// What is wrong, as the core says; "encoding" for a document in an encoding Windows lacks.
  const std::string &reason() const noexcept { return reason_; }

 private:
  std::string reason_;
};

// MARK: Tree

/// A presentation-MathML element, independent of any XML parser. Token elements (`mi`, `mn`, `mo`,
/// `mtext`, `ms`) carry their character data in `text` and their element children, with their
/// attributes, in `children`; other elements carry their content in `children`.
///
/// An `mglyph` in a token marks its place in `text` with one U+FFFC OBJECT REPLACEMENT CHARACTER, in
/// document order: `<mi>a<mglyph src="s" alt="t"/>b</mi>` is the text "a", U+FFFC, "b" with one `mglyph`
/// child. An embedded `malignmark` records its position in `token_text_offset`. A host that builds
/// nodes from its own DOM should do the same. Where it does not, `mglyph` children beyond the markers
/// go after the text, in order, and a marker with no `mglyph` left for it is ignored.
///
/// A node owns its children, so a copy is deep. A tree may be very deep: destroying, copying and
/// comparing one are loops, not recursion.
class Node {
 public:
  /// Local name in the MathML namespace, such as `mfrac`.
  std::string name;

  /// Attributes by local name.
  std::map<std::string, std::string> attributes;

  std::vector<Node> children;

  std::string text;

  /// An embedded `malignmark`'s position in its parent token's raw text, in bytes of UTF-8: the core's
  /// own unit, unlike the UTF-16 units that Swift and Kotlin count. A position is clamped to the text and
  /// rounded down inside a character. `nullopt` places a marker after the displayed token content,
  /// appended `mglyph` children included, before an `ms` token's closing quote.
  std::optional<std::size_t> token_text_offset;

  Node() = default;

  explicit Node(std::string element, std::map<std::string, std::string> attribute_map = {}, std::vector<Node> child_nodes = {},
                std::string token_text = {}, std::optional<std::size_t> text_offset = std::nullopt)
      : name(std::move(element)),
        attributes(std::move(attribute_map)),
        children(std::move(child_nodes)),
        text(std::move(token_text)),
        token_text_offset(text_offset) {}

  Node(const Node &other) : name(other.name), attributes(other.attributes), text(other.text), token_text_offset(other.token_text_offset) {
    struct Pair {
      const Node *from;
      Node *to;
    };
    std::vector<Pair> pending{{&other, this}};
    while (!pending.empty()) {
      Pair pair = pending.back();
      pending.pop_back();
      pair.to->children.resize(pair.from->children.size());
      for (std::size_t index = 0; index < pair.from->children.size(); index++) {
        const Node &from = pair.from->children[index];
        Node &to = pair.to->children[index];
        to.name = from.name;
        to.attributes = from.attributes;
        to.text = from.text;
        to.token_text_offset = from.token_text_offset;
        pending.push_back({&from, &to});
      }
    }
  }

  Node(Node &&other) noexcept
      : name(std::move(other.name)),
        attributes(std::move(other.attributes)),
        children(std::move(other.children)),
        text(std::move(other.text)),
        token_text_offset(other.token_text_offset) {}

  Node &operator=(const Node &other) {
    if (this != &other) {
      Node copy(other);
      *this = std::move(copy);
    }
    return *this;
  }

  Node &operator=(Node &&other) noexcept {
    if (this != &other) {
      name = std::move(other.name);
      attributes = std::move(other.attributes);
      children = std::move(other.children);
      text = std::move(other.text);
      token_text_offset = other.token_text_offset;
    }
    return *this;
  }

  /// Frees the descendants in a loop, so that a tree deeper than the stack destroys.
  ~Node() {
    if (children.empty()) return;
    std::vector<Node> pending = std::move(children);
    children.clear();
    while (!pending.empty()) {
      Node last = std::move(pending.back());
      pending.pop_back();
      for (Node &child : last.children) pending.push_back(std::move(child));
      last.children.clear();
    }
  }

  /// Parses a MathML document or fragment (`<math>...</math>`), for callers that have no DOM of their
  /// own: the bytes of a document in UTF-8, UTF-16 or the encoding its XML declaration names. On Windows
  /// that includes the legacy encodings that Windows has tables for. Namespaces are resolved and
  /// dropped, so a prefixed `<m:math>` reads the same. Only XML's predefined and numeric character
  /// references are known. Document type declarations are refused, so no entity can expand and nothing
  /// external loads; depth and node count are bounded. An `mglyph` in a token becomes a child and one
  /// U+FFFC in the token's text, as above.
  /// @throws LayoutError
  static Node parse(std::string_view xml);
  /// Parses UTF-8 LaTeX math. Throws LayoutError when the parser is omitted.
  static Node parse_latex(std::string_view latex);

  /// Compares in a loop, so that a tree thousands of levels deep compares.
  bool operator==(const Node &other) const {
    std::vector<std::pair<const Node *, const Node *>> pending{{this, &other}};
    while (!pending.empty()) {
      auto [a, b] = pending.back();
      pending.pop_back();
      if (a == b) continue;
      if (a->name != b->name || a->text != b->text || a->token_text_offset != b->token_text_offset || a->attributes != b->attributes ||
          a->children.size() != b->children.size()) {
        return false;
      }
      for (std::size_t index = 0; index < a->children.size(); index++) pending.push_back({&a->children[index], &b->children[index]});
    }
    return true;
  }

  bool operator!=(const Node &other) const { return !(*this == other); }

 private:
  static Node parse_input(std::string_view input, bool latex);
};

// MARK: Style

/// A color in sRGB, from 0 through 1 in each component, not premultiplied. Black by default.
struct Color {
  float red = 0;
  float green = 0;
  float blue = 0;
  float alpha = 1;
};

/// A renderer-specific image operator stretch axis; it does not itself enable stretching.
enum class ImageStretch { horizontal, vertical };

/// An intrinsic size in the layout's units.
struct Size {
  float width = 0;
  float height = 0;
};

/// A rectangle in the layout's units, from its left and top edges: y grows downward.
struct Rect {
  float x = 0;
  float y = 0;
  float width = 0;
  float height = 0;
};

/// An `mglyph` image and its intrinsic size in the layout's units, independent of its pixel dimensions.
/// `width` and `height` in the markup override this size; a single dimension preserves its aspect
/// ratio. Percentages and unitless multiples refer to this size.
///
/// The constructor snapshots the pixels. Image copies and layouts share that immutable snapshot. Pixels
/// are four bytes each, blue, green, red and alpha, with the colors multiplied by the alpha, or, for a
/// mask, one byte of alpha each, a shape that is filled with its token's color. Rows go from the top,
/// `stride` bytes apart.
class Image {
 public:
  using Pixels = std::shared_ptr<const std::vector<std::uint8_t>>;

  /// `scale` is pixels per unit. For example, a 40-by-20 image at scale 2 occupies 20 by 10. A
  /// nonpositive or nonfinite scale, or a resulting size that is nonpositive or nonfinite, falls back
  /// to one pixel per unit. `italic_correction` is the physical right-side script clearance in
  /// intrinsic logical units, added to the image advance, and `top_accent_attachment` the accent
  /// attachment x from the physical left image edge, which RTL placement does not mirror; finite values
  /// from zero through the logical width are accepted, and others ignored. Source metrics apply only to
  /// a token containing exactly one image. `stretch` is a renderer extension for an image-only `mo`: the
  /// `mo`'s `imagestretchdirection` attribute takes precedence, followed by operator text, then this
  /// hint. Direction alone never enables stretching: `stretchy="true"` remains required.
  /// @throws std::invalid_argument if there are no pixels, a side is zero, or `pixels` is too small for them.
  Image(Pixels data, std::uint32_t pixel_width, std::uint32_t pixel_height, std::uint32_t row_bytes, bool is_alpha_mask, float scale = 1,
        std::optional<ImageStretch> direction = std::nullopt, std::optional<float> italic = std::nullopt,
        std::optional<float> accent = std::nullopt)
      : Image(std::move(data), pixel_width, pixel_height, row_bytes, is_alpha_mask,
              Size{std::isfinite(scale) && scale > 0 ? static_cast<float>(pixel_width) / scale : 0.0f,
                   std::isfinite(scale) && scale > 0 ? static_cast<float>(pixel_height) / scale : 0.0f},
              direction, italic, accent) {}

  /// An explicit intrinsic size, which may have a different aspect ratio from the pixels. If either
  /// dimension is nonpositive or nonfinite, both fall back to pixel dimensions.
  Image(Pixels data, std::uint32_t pixel_width, std::uint32_t pixel_height, std::uint32_t row_bytes, bool is_alpha_mask, Size logical,
        std::optional<ImageStretch> direction = std::nullopt, std::optional<float> italic = std::nullopt,
        std::optional<float> accent = std::nullopt)
      : pixels_(nullptr),
        width_(pixel_width),
        height_(pixel_height),
        stride_(row_bytes),
        is_mask_(is_alpha_mask),
        stretch_(direction) {
    const std::uint64_t bytes_per_pixel = is_alpha_mask ? 1 : 4;
    if (!data || pixel_width == 0 || pixel_height == 0 || row_bytes < std::uint64_t{pixel_width} * bytes_per_pixel ||
        data->size() < std::uint64_t{row_bytes} * (pixel_height - 1) + std::uint64_t{pixel_width} * bytes_per_pixel) {
      throw std::invalid_argument("image pixels");
    }
    pixels_ = std::make_shared<const std::vector<std::uint8_t>>(*data);
    const bool is_valid = std::isfinite(logical.width) && logical.width > 0 && std::isfinite(logical.height) && logical.height > 0;
    logical_size_ = is_valid ? logical : Size{static_cast<float>(pixel_width), static_cast<float>(pixel_height)};
    const auto bounded = [this](std::optional<float> metric) -> std::optional<float> {
      if (metric && std::isfinite(*metric) && *metric >= 0 && *metric <= logical_size_.width) return metric;
      return std::nullopt;
    };
    italic_correction_ = bounded(italic);
    top_accent_attachment_ = bounded(accent);
  }

  const Pixels &pixels() const noexcept { return pixels_; }
  std::uint32_t width() const noexcept { return width_; }
  std::uint32_t height() const noexcept { return height_; }
  std::uint32_t stride() const noexcept { return stride_; }

  /// Whether the pixels are one byte of alpha each, a shape filled with its token's color.
  bool is_mask() const noexcept { return is_mask_; }

  Size logical_size() const noexcept { return logical_size_; }
  std::optional<ImageStretch> stretch() const noexcept { return stretch_; }
  std::optional<float> italic_correction() const noexcept { return italic_correction_; }
  std::optional<float> top_accent_attachment() const noexcept { return top_accent_attachment_; }

 private:
  Pixels pixels_;
  std::uint32_t width_;
  std::uint32_t height_;
  std::uint32_t stride_;
  bool is_mask_;
  Size logical_size_;
  std::optional<ImageStretch> stretch_;
  std::optional<float> italic_correction_;
  std::optional<float> top_accent_attachment_;
};

/// Resolves an `mglyph`'s `src` to its image.
///
/// Layout calls it on the thread that lays out, at most once for each distinct `src` in a formula,
/// before it lays out, and passes `src` as written: resolving it against the document's base URL is
/// left to the host, and so is refusing what the document may not read, since `src` is as untrusted as
/// the markup. Returning nothing draws the `mglyph`'s `alt` text instead.
using ImageProvider = std::function<std::optional<Image>(const std::string &source)>;

/// What a host asks of a formula.
struct Style {
  explicit Style(float size = 16) : font_size(size) {}

  /// The surrounding text's font size.
  float font_size;

  Color color;

  /// `display="block"` (or `displaystyle="true"` at the root).
  bool is_display = false;

  /// PostScript name of an installed OpenType MATH font, for which the variations below are used if it
  /// has the axes. Empty, or a font that is not installed, is the first that is installed of STIX Two
  /// Math, Latin Modern Math and Cambria Math, which Windows comes with, and without those a serif. A
  /// font without a MATH table still lays out, with built-in constants and drawn stretchy operators.
  /// Elsewhere than Windows there are no installed fonts: use `font_file`.
  std::string font_name;

  /// The path of a font file, in UTF-8, which need not be installed. It wins over `font_name`.
  std::string font_file;

  /// Which face of `font_file` a collection has.
  std::uint32_t font_face_index = 0;

  /// OpenType variation-axis tags (0x77676874 for `wght`) to values in user coordinates.
  std::map<std::uint32_t, float> font_variations;

  /// Opt-in MATH Device corrections at this fixed number of output pixels per unit. `nullopt` ignores
  /// Device records. Valid scales are 1/64 through 64; invalid values act as `nullopt`. PPEM is the
  /// nearest integer to the inherited font size times this scale. Layout geometry is fixed during
  /// construction and remains the same when drawn into another target.
  std::optional<float> math_device_scale;

  /// Images for `mglyph` elements with `src`; empty uses their `alt` text. Legacy font/index glyphs
  /// resolve independently of this provider.
  ImageProvider image_provider;
};

// MARK: Plumbing

namespace detail {

inline MMLString view(std::string_view text) { return MMLString{text.empty() ? nullptr : text.data(), text.size()}; }

inline std::string to_string(MMLString text) { return text.data && text.length ? std::string(text.data, text.length) : std::string(); }

/// Refuses a library whose C interface has another `version` than the header this was compiled with.
inline void check_interface(std::uint32_t version) {
  if (version == MML_ABI_VERSION) return;
  throw LayoutError("the Math Motif library has version " + std::to_string(version) + " of its C interface, and this program was compiled for version " +
                    std::to_string(MML_ABI_VERSION) + "; use the headers and the library of one release");
}

/// Asks the loaded library for its interface, once. Every way into the library begins with this.
inline void check_library() {
  // After an exception the next call asks again, and throws again.
  static const bool is_checked = (check_interface(mml_abi_version()), true);
  static_cast<void>(is_checked);
}

struct NodeDeleter {
  void operator()(MMLNode *node) const noexcept { mml_node_free(node); }
};
using NodeHandle = std::unique_ptr<MMLNode, NodeDeleter>;

/// The exception for what the core answered, which frees `detail`.
[[noreturn]] inline void fail(MMLStatus status, MMLText *detail) {
  const std::string reason = detail ? to_string(mml_text_string(detail)) : std::string();
  mml_text_free(detail);
  switch (status) {
    case MML_STATUS_UNSUPPORTED:
      throw Unsupported(reason);
    case MML_STATUS_LIMIT_EXCEEDED:
      throw LimitExceeded();
    case MML_STATUS_INVALID_MARKUP:
      throw InvalidMarkup(reason);
    default:
      throw InvalidMarkup("internal error");
  }
}

struct TreeDeleter {
  void operator()(MMLTree *tree) const noexcept { mml_tree_free(tree); }
};
using TreeHandle = std::unique_ptr<MMLTree, TreeDeleter>;

/// Hands `root` over to the core: an `MMLTree` holds what the core draws and reads of it, within the
/// core's bounds on what is handed over. The core says of each element whether it has a use for it and
/// for its children, so a tree with one element under many parents costs no more than those bounds. It
/// walks without recursing, for a tree deeper than the calling thread has stack for.
inline TreeHandle hand(const Node &root) {
  TreeHandle tree(mml_tree_new());
  if (!tree) throw InvalidMarkup("internal error");
  // Whether the core now has `node` open, with what it has apart from its children.
  const auto open = [&tree](const Node &node) {
    if (!mml_tree_open(tree.get(), view(node.name))) return false;
    for (const auto &[name, value] : node.attributes) mml_tree_set_attribute(tree.get(), view(name), view(value));
    if (!node.text.empty()) mml_tree_set_text(tree.get(), view(node.text));
    if (node.token_text_offset) {
      const std::uint64_t most = static_cast<std::uint64_t>(std::numeric_limits<std::int64_t>::max());
      mml_tree_set_token_text_offset(tree.get(), static_cast<std::int64_t>(std::min<std::uint64_t>(*node.token_text_offset, most)));
    }
    return true;
  };
  // The elements that are open, each with how many of its children were offered.
  std::vector<std::pair<const Node *, std::size_t>> frames;
  if (open(root)) frames.push_back({&root, 0});
  while (!frames.empty()) {
    const Node *last = frames.back().first;
    if (frames.back().second < last->children.size() && mml_tree_wants_child(tree.get())) {
      const Node &child = last->children[frames.back().second++];
      if (open(child)) frames.push_back({&child, 0});
    } else {
      mml_tree_close(tree.get());
      frames.pop_back();
    }
  }
  return tree;
}

/// Reads a tree that the parser made, whose depth it bounds.
inline void convert(const MMLNode *from, Node &to) {
  to.name = to_string(mml_node_name(from));
  to.text = to_string(mml_node_text(from));
  const std::int64_t offset = mml_node_token_text_offset(from);
  if (offset >= 0) to.token_text_offset = static_cast<std::size_t>(offset);
  struct Visit {
    Node *node;
    bool is_failed;
  } visit{&to, false};
  mml_node_each_attribute(from, &visit, [](void *context, MMLString key, MMLString value) {
    auto *self = static_cast<Visit *>(context);
    try {
      self->node->attributes[to_string(key)] = to_string(value);
    } catch (...) {
      self->is_failed = true;
    }
  });
  if (visit.is_failed) throw std::bad_alloc();
  const std::size_t count = mml_node_child_count(from);
  to.children.resize(count);
  for (std::size_t index = 0; index < count; index++) convert(mml_node_child(from, index), to.children[index]);
}

// MARK: Fonts

/// What tells one font from another.
struct FontKey {
  std::string name;
  std::string file;
  std::uint32_t index;
  std::map<std::uint32_t, float> variations;

  bool operator==(const FontKey &other) const {
    return index == other.index && name == other.name && file == other.file && variations == other.variations;
  }
};

/// The fonts a formula is laid out and drawn with, which the core and, on Windows, the library share.
class Fonts {
 public:
  Fonts(const Fonts &) = delete;
  Fonts &operator=(const Fonts &) = delete;

  ~Fonts() {
#if defined(_WIN32)
    mmlw_fonts_free(windows_);
#else
    mml_fonts_free(core_);
#endif
  }

  /// The fonts that `style` names, kept for the next layout: a small number are, and are read once.
  /// @throws InvalidMarkup("font") if the font cannot be read.
  static std::shared_ptr<Fonts> with(const Style &style) {
    FontKey key{style.font_name, style.font_file, style.font_face_index, style.font_variations};
    {
      std::lock_guard<std::mutex> guard(cache().lock);
      for (const auto &entry : cache().entries) {
        if (entry.first == key) return entry.second;
      }
    }
    std::shared_ptr<Fonts> made = make(key);
    std::lock_guard<std::mutex> guard(cache().lock);
    // Another thread may have been first; then these are freed once nothing uses them.
    for (const auto &entry : cache().entries) {
      if (entry.first == key) return entry.second;
    }
    if (cache().entries.size() >= 16) cache().entries.clear();
    cache().entries.emplace_back(std::move(key), made);
    return made;
  }

  const MMLFonts *core() const noexcept {
#if defined(_WIN32)
    return mmlw_fonts_core(windows_);
#else
    return core_;
#endif
  }

#if defined(_WIN32)
  const MMLWFonts *windows() const noexcept { return windows_; }
#endif

 private:
  struct Cache {
    std::mutex lock;
    std::vector<std::pair<FontKey, std::shared_ptr<Fonts>>> entries;
  };

  static Cache &cache() {
    static Cache shared;
    return shared;
  }

  static std::shared_ptr<Fonts> make(const FontKey &key) {
    std::vector<MMLVariation> variations;
    for (const auto &[tag, value] : key.variations) variations.push_back(MMLVariation{tag, static_cast<double>(value)});
#if defined(_WIN32)
    MMLWFonts *fonts = key.file.empty() ? mmlw_fonts_new(view(key.name), variations.data(), variations.size())
                                        : mmlw_fonts_new_from_file(view(key.file), key.index, variations.data(), variations.size());
    if (!fonts) throw InvalidMarkup("font");
    return std::shared_ptr<Fonts>(new Fonts(fonts));
#else
    if (key.file.empty()) throw InvalidMarkup("font");
    std::ifstream file(key.file, std::ios::binary);
    if (!file) throw InvalidMarkup("font");
    const std::vector<std::uint8_t> bytes((std::istreambuf_iterator<char>(file)), std::istreambuf_iterator<char>());
    // No release: the core copies the bytes.
    const MMLFontData data{bytes.data(), bytes.size(), nullptr, nullptr, nullptr, nullptr};
    const MMLFace *face = mml_face_new(data, key.index, variations.data(), variations.size());
    if (!face) throw InvalidMarkup("font");
    MMLFonts *fonts = mml_fonts_new(&face, 1, nullptr);
    mml_face_release(face);
    if (!fonts) throw InvalidMarkup("font");
    return std::shared_ptr<Fonts>(new Fonts(fonts));
#endif
  }

#if defined(_WIN32)
  explicit Fonts(MMLWFonts *windows) : windows_(windows) {}
  MMLWFonts *windows_;
#else
  explicit Fonts(MMLFonts *core) : core_(core) {}
  MMLFonts *core_;
#endif
};

}  // namespace detail

inline Node Node::parse(std::string_view xml) { return parse_input(xml, false); }
inline Node Node::parse_latex(std::string_view latex) { return parse_input(latex, true); }
inline Node Node::parse_input(std::string_view xml, bool latex) {
  detail::check_library();
  static const std::uint8_t none = 0;
  const std::uint8_t *data = xml.empty() ? &none : reinterpret_cast<const std::uint8_t *>(xml.data());
  MMLNode *parsed = nullptr;
  MMLText *message = nullptr;
#if defined(_WIN32)
  const MMLStatus status = latex ? mml_node_parse_latex(data, xml.size(), &parsed, &message) : mmlw_node_parse(data, xml.size(), &parsed, &message);
#else
  const MMLStatus status = latex ? mml_node_parse_latex(data, xml.size(), &parsed, &message) : mml_node_parse(data, xml.size(), &parsed, &message);
#endif
  if (!parsed) detail::fail(status, message);
  mml_text_free(message);
  detail::NodeHandle owner(parsed);
  Node root;
  detail::convert(parsed, root);
  return root;
}

// MARK: Layout

/// A laid-out formula. Immutable and thread-safe: lay out off the main thread, draw anywhere. A copy is
/// cheap and shares what the original has: the core's layout and the fonts, which draw in the native
/// library.
///
/// It is one row unless the markup forces a line break or a host width or `math maxwidth` requires one.
/// Its box covers everything it draws, and each row's box everything that row draws, as laid out.
/// Direct2D antialiases, so a host that clips to a box allows a device pixel around it.
///
/// Lengths are in the units of the style's font size, and y grows downward.
class Layout {
 public:
  /// Where a row draws a marked element: one with an `id` or an `href`.
  struct Element {
    /// The element's `id`; none when it has none, or an empty one.
    std::optional<std::string> id;

    /// The element's `href`, as the markup has it (`xlink:href` is read as `href`); none when it has
    /// none, or an empty one.
    std::optional<std::string> href;

    /// The element's box from the left end of its row's baseline, as a row is from the layout's: the
    /// box it was laid out in, made larger to cover what it draws.
    Rect frame;
  };

  /// One line of a formula.
  struct Row {
    /// The left end of this row's baseline, from the layout's baseline origin.
    float origin_x;

    /// The same, downward: positive for a row below the first.
    float origin_y;

    /// The row's own box: `width` wide, `ascent` above and `descent` below its baseline.
    float width;
    float ascent;
    float descent;

    /// Where the row draws the marked elements, those with an `id` or an `href`, in document order:
    /// what a host needs to follow a click on a link (MathML 3, 6.4.4), or to put an assistive
    /// technology's cursor round a part of the formula. An element has a place on each line it is on:
    /// on each row it breaks over, and on each line of a part that wraps, as a numerator or a table
    /// cell may. An operator that is repeated where a line breaks (`linebreakstyle="duplicate"`) has
    /// both of its places. An element that the row does not draw has none: one on another row, in an
    /// `mphantom`, not the selected child of its `maction`, or a space without a background.
    std::vector<Element> elements;
  };

  /// Lays out `root`, usually a `math` element (whose `display="block"` also selects display style).
  /// @throws Unsupported for elements outside presentation MathML's common subset.
  /// @throws LimitExceeded, InvalidMarkup
  ///
  /// Rows are no wider than `maximum_width`, and the first no wider than `first_row_maximum_width`:
  /// the space left on the text line where an inline formula starts. Lines break where the markup forces
  /// them (`linebreak="newline"`, whatever the width) and otherwise at operators, at relations sooner
  /// than sums and at sums sooner than products (MathML 3, 3.1.7). Only a unit that cannot break makes a
  /// row wider: see `widest_unbreakable_width`. A top-level `math`'s valid `maxwidth` can further narrow
  /// either host width, never enlarge it. Percentages and unitless multiples use the finite host
  /// `maximum_width` as reference; absolute and font-relative lengths also work with an unbounded host.
  Layout(const Node &root, const Style &style, float maximum_width = std::numeric_limits<float>::infinity(),
         std::optional<float> first_row_maximum_width = std::nullopt) {
    detail::check_library();
    // A font that the core cannot read is as one that is not there.
    std::shared_ptr<detail::Fonts> fonts = detail::Fonts::with(style);
    const detail::TreeHandle tree = detail::hand(root);
    if (!mml_tree_is_whole(tree.get())) throw LimitExceeded();
    auto state = std::make_shared<State>();
    state->fonts = std::move(fonts);
    if (style.image_provider) {
      const std::size_t sources = mml_tree_source_count(tree.get());
      for (std::size_t index = 0; index < sources; index++) {
        const std::string source = detail::to_string(mml_tree_source(tree.get(), index));
        if (std::optional<Image> image = style.image_provider(source)) state->images.push_back({source, std::move(*image)});
      }
    }
    std::vector<MMLImage> placed;
    for (const auto &[source, image] : state->images) {
      MMLImage entry = mml_image(detail::view(source), image.logical_size().width, image.logical_size().height);
      entry.stretch = !image.stretch() ? MML_STRETCH_NONE : *image.stretch() == ImageStretch::horizontal ? MML_STRETCH_HORIZONTAL : MML_STRETCH_VERTICAL;
      entry.italic_correction = image.italic_correction() ? static_cast<double>(*image.italic_correction()) : std::nan("");
      entry.top_accent_attachment = image.top_accent_attachment() ? static_cast<double>(*image.top_accent_attachment()) : std::nan("");
      placed.push_back(entry);
    }

    MMLStyle native = mml_style(static_cast<double>(style.font_size));
    native.color = MMLColor{style.color.red, style.color.green, style.color.blue, style.color.alpha};
    native.display = style.is_display;
    native.script_forms = true;
    native.device_scale = style.math_device_scale ? static_cast<double>(*style.math_device_scale) : 0.0;
    native.images = placed.data();
    native.image_count = placed.size();

    MMLText *message = nullptr;
    const MMLStatus status = mml_layout_new(mml_tree_node(tree.get()), state->fonts->core(), &native, static_cast<double>(maximum_width),
                                            first_row_maximum_width ? static_cast<double>(*first_row_maximum_width) : std::nan(""),
                                            &state->layout, &message);
    if (!state->layout) detail::fail(status, message);
    mml_text_free(message);

    const MMLMetrics metrics = mml_layout_metrics(state->layout);
    width_ = static_cast<float>(metrics.width);
    ascent_ = static_cast<float>(metrics.ascent);
    descent_ = static_cast<float>(metrics.descent);
    axis_height_ = static_cast<float>(metrics.axis_height);
    widest_unbreakable_width_ = static_cast<float>(metrics.widest_unbreakable_width);
    const std::size_t count = mml_layout_row_count(state->layout);
    for (std::size_t index = 0; index < count; index++) {
      const MMLRow row = mml_layout_row(state->layout, index);
      rows_.push_back(Row{static_cast<float>(row.origin.x), static_cast<float>(-row.origin.y), static_cast<float>(row.width),
                          static_cast<float>(row.ascent), static_cast<float>(row.descent), {}});
      std::size_t marked = 0;
      const MMLElement *elements = mml_layout_elements(state->layout, index, &marked);
      // The core has an empty text for an attribute the element does not have, and its y is up.
      const auto text = [](MMLString value) { return value.length ? std::optional<std::string>(detail::to_string(value)) : std::nullopt; };
      for (std::size_t element = 0; element < marked; element++) {
        const MMLRect frame = elements[element].frame;
        rows_.back().elements.push_back(Element{text(elements[element].id), text(elements[element].href),
                                                Rect{static_cast<float>(frame.x), static_cast<float>(-(frame.y + frame.height)),
                                                     static_cast<float>(frame.width), static_cast<float>(frame.height)}});
      }
    }
#if defined(_WIN32)
    for (const auto &[source, image] : state->images) {
      MMLWPicture picture{};
      picture.source = detail::view(source);
      picture.pixels = image.pixels()->data();
      picture.width = image.width();
      picture.height = image.height();
      picture.stride = image.stride();
      picture.is_mask = image.is_mask();
      state->pictures.push_back(picture);
    }
#endif
    state_ = std::move(state);
  }

  /// The width of the formula.
  float width() const noexcept { return width_; }

  /// Its height above the first row's baseline.
  float ascent() const noexcept { return ascent_; }

  /// Its height below the first row's baseline, down through the last row.
  float descent() const noexcept { return descent_; }

  /// How far the math axis is above the baseline, at the style's font size (the MATH table's AxisHeight).
  float axis_height() const noexcept { return axis_height_; }

  /// The width of the widest unit that cannot break: the narrowest `maximum_width` at which no row
  /// overflows. When it is more than the `maximum_width` given, a row is wider than that, and a host
  /// scales the formula. Tables, fractions, radicals and enclosures count as they were laid out:
  /// wrapped as far as the width given asked, and where a row overflows all the same, as far as they go,
  /// so that a formula laid out again at this width fits it. A smaller authored `maxwidth` must also be
  /// removed or enlarged for that retry; this report does not override it.
  float widest_unbreakable_width() const noexcept { return widest_unbreakable_width_; }

  /// The lines of the formula, top to bottom. The reference is valid while this layout owns it; a
  /// copied Row retains its metrics independently. One, unless the markup forces a break or a host width or
  /// `math maxwidth` requires one.
  const std::vector<Row> &rows() const noexcept { return rows_; }

#if defined(_WIN32)
  /// Draws every row at its origin from (`x`, `y`), the left end of the first row's baseline unless
  /// that row is indented, into `target`, between its BeginDraw and EndDraw. One thread draws to a
  /// target at a time. The target's transform and other state are as they were afterward.
  /// @throws std::system_error with the HRESULT that Direct2D or DirectWrite failed with.
  void draw(ID2D1RenderTarget *target, float x, float y) const {
    for (std::size_t index = 0; index < rows_.size(); index++) draw_row(index, target, x + rows_[index].origin_x, y + rows_[index].origin_y);
  }

  /// Draws the row at `index` alone: what a host does to put an inline formula's rows on consecutive
  /// text lines. The row's baseline starts at (`x`, `y`).
  void draw_row(std::size_t index, ID2D1RenderTarget *target, float x, float y) const {
    if (index >= rows_.size()) throw std::out_of_range("no such row");
    check(mmlw_layout_draw_row(state_->layout, state_->fonts->windows(), index, target, x, y, state_->pictures.data(),
                               state_->pictures.size()));
  }

  /// Draws the formula into a new buffer for a host without a render target: `height` rows of `width`
  /// pixels from the top, four bytes each, blue, green, red and alpha, with the colors multiplied by the
  /// alpha. The first row's baseline starts at (`x`, `y`) in the layout's units, of which each is `scale`
  /// pixels, over `background`.
  /// @throws std::system_error as `draw` does.
  std::vector<std::uint8_t> render(std::uint32_t pixel_width, std::uint32_t pixel_height, float x, float y, float scale,
                                   Color background) const {
    std::vector<std::uint8_t> pixels(std::size_t{pixel_width} * pixel_height * 4);
    if (pixels.empty()) return pixels;
    check(mmlw_layout_render(state_->layout, state_->fonts->windows(), pixel_width, pixel_height, x, y, scale,
                             MMLColor{background.red, background.green, background.blue, background.alpha}, state_->pictures.data(),
                             state_->pictures.size(), pixels.data()));
    return pixels;
  }
#endif

 private:
  struct State {
    ~State() { mml_layout_free(layout); }

    // The fonts are in use until the layout is freed.
    std::shared_ptr<detail::Fonts> fonts;
    MMLLayout *layout = nullptr;
    std::vector<std::pair<std::string, Image>> images;
#if defined(_WIN32)
    std::vector<MMLWPicture> pictures;
#endif
  };

#if defined(_WIN32)
  static void check(std::int32_t result) {
    if (result < 0) throw std::system_error(result, std::system_category());
  }
#endif

  float width_ = 0;
  float ascent_ = 0;
  float descent_ = 0;
  float axis_height_ = 0;
  float widest_unbreakable_width_ = 0;
  std::vector<Row> rows_;
  std::shared_ptr<const State> state_;
};

// MARK: Speech

/// A spoken reading of a formula and the language it is written in.
struct Reading {
  std::string text;

  /// Actual selected BCP 47 vocabulary tag, including a supported region, script or variant.
  /// Unsupported locales use the base language or a whole-reading English fallback ("en"). Literal
  /// author text may use a different language; it is never translated.
  std::string language;

  bool operator==(const Reading &other) const { return text == other.text && language == other.language; }
  bool operator!=(const Reading &other) const { return !(*this == other); }
};

/// The four corners of an `mmultiscripts` base, independent of reading order.
enum class ScriptPosition {
  right_subscript = MML_SCRIPT_POSITION_RIGHT_SUBSCRIPT,
  right_superscript = MML_SCRIPT_POSITION_RIGHT_SUPERSCRIPT,
  left_subscript = MML_SCRIPT_POSITION_LEFT_SUBSCRIPT,
  left_superscript = MML_SCRIPT_POSITION_LEFT_SUPERSCRIPT,
};

/// The phrases a vocabulary composes: the parts that each is given, already read, then what `number`
/// and `flag` are. They are zero and false for the others. A part is empty where the formula leaves it
/// out or the bounds do.
///
/// - `join`: any number of parts to join, such as a row's. Leave empty ones out.
/// - `accent`: the accent's word and its base. `flag`: the word goes before the base.
/// - `column`: `number` is the column, which may be negative.
/// - `alignment`: the alignment's word. `number`: which it is, from 0 for `Word::alignment_left`.
/// - `ordinal_root`: the radicand and the index's ordinal.
/// - `fraction`: the numerator and the denominator. `flag`: both are single tokens.
/// - `primed`: the base. `number`: how many primes.
/// - `power`: the base and the exponent. `flag`: the exponent is a single token.
/// - `subscripted`: the base and the script.
/// - `square_root`: the radicand. `flag`: it is more than a single token, so say where it ends.
/// - `root`: the radicand and the index.
/// - `under`, `over`: the base and the script.
/// - `limits`: the base, the lower limit and the upper limit.
/// - `script`: the script. `number`: a `ScriptPosition`. `flag`: it is a single token.
/// - `table`: `number` is how many rows.
/// - `row`: `number` is which row of a table or stack, from 1.
/// - `stack`: `number` is how many rows of digits.
/// - `carries`: the carries or borrows over a row, joined. `crossed_out`: the carry.
/// - `long_division`: `number` is how many rows of working.
enum class Phrase {
    join = MML_PHRASE_JOIN,
    accent = MML_PHRASE_ACCENT,
    column = MML_PHRASE_COLUMN,
    alignment = MML_PHRASE_ALIGNMENT,
    ordinal_root = MML_PHRASE_ORDINAL_ROOT,
    fraction = MML_PHRASE_FRACTION,
    squared = MML_PHRASE_SQUARED,
    cubed = MML_PHRASE_CUBED,
    primed = MML_PHRASE_PRIMED,
    power = MML_PHRASE_POWER,
    subscripted = MML_PHRASE_SUBSCRIPTED,
    square_root = MML_PHRASE_SQUARE_ROOT,
    cube_root = MML_PHRASE_CUBE_ROOT,
    root = MML_PHRASE_ROOT,
    under = MML_PHRASE_UNDER,
    over = MML_PHRASE_OVER,
    limits = MML_PHRASE_LIMITS,
    script = MML_PHRASE_SCRIPT,
    table = MML_PHRASE_TABLE,
    row = MML_PHRASE_ROW,
    stack = MML_PHRASE_STACK,
    carries = MML_PHRASE_CARRIES,
    crossed_out = MML_PHRASE_CROSSED_OUT,
    long_division = MML_PHRASE_LONG_DIVISION,
    divisor = MML_PHRASE_DIVISOR,
    dividend = MML_PHRASE_DIVIDEND,
    result = MML_PHRASE_RESULT,
};

/// The words a vocabulary has one by one.
enum class Word {
    plus = MML_WORD_PLUS,
    minus = MML_WORD_MINUS,
    plus_or_minus = MML_WORD_PLUS_OR_MINUS,
    minus_or_plus = MML_WORD_MINUS_OR_PLUS,
    times = MML_WORD_TIMES,
    divided_by = MML_WORD_DIVIDED_BY,
    slash = MML_WORD_SLASH,
    equals = MML_WORD_EQUALS,
    not_equal = MML_WORD_NOT_EQUAL,
    less = MML_WORD_LESS,
    greater = MML_WORD_GREATER,
    less_or_equal = MML_WORD_LESS_OR_EQUAL,
    greater_or_equal = MML_WORD_GREATER_OR_EQUAL,
    approximately = MML_WORD_APPROXIMATELY,
    equivalent = MML_WORD_EQUIVALENT,
    similar = MML_WORD_SIMILAR,
    proportional = MML_WORD_PROPORTIONAL,
    right_arrow = MML_WORD_RIGHT_ARROW,
    left_arrow = MML_WORD_LEFT_ARROW,
    implies = MML_WORD_IMPLIES,
    if_and_only_if = MML_WORD_IF_AND_ONLY_IF,
    element = MML_WORD_ELEMENT,
    not_element = MML_WORD_NOT_ELEMENT,
    subset = MML_WORD_SUBSET,
    subset_or_equal = MML_WORD_SUBSET_OR_EQUAL,
    set_union = MML_WORD_UNION,
    intersection = MML_WORD_INTERSECTION,
    sum = MML_WORD_SUM,
    product = MML_WORD_PRODUCT,
    integral = MML_WORD_INTEGRAL,
    contour_integral = MML_WORD_CONTOUR_INTEGRAL,
    partial = MML_WORD_PARTIAL,
    nabla = MML_WORD_NABLA,
    square_root = MML_WORD_SQUARE_ROOT,
    prime = MML_WORD_PRIME,
    double_prime = MML_WORD_DOUBLE_PRIME,
    factorial = MML_WORD_FACTORIAL,
    percent = MML_WORD_PERCENT,
    degrees = MML_WORD_DEGREES,
    infinity = MML_WORD_INFINITY,
    open_paren = MML_WORD_OPEN_PAREN,
    close_paren = MML_WORD_CLOSE_PAREN,
    open_bracket = MML_WORD_OPEN_BRACKET,
    close_bracket = MML_WORD_CLOSE_BRACKET,
    open_brace = MML_WORD_OPEN_BRACE,
    close_brace = MML_WORD_CLOSE_BRACE,
    vertical_bar = MML_WORD_VERTICAL_BAR,
    double_vertical_bar = MML_WORD_DOUBLE_VERTICAL_BAR,
    open_angle = MML_WORD_OPEN_ANGLE,
    close_angle = MML_WORD_CLOSE_ANGLE,
    ellipsis = MML_WORD_ELLIPSIS,
    for_all = MML_WORD_FOR_ALL,
    exists = MML_WORD_EXISTS,
    logical_not = MML_WORD_NOT,
    logical_and = MML_WORD_AND,
    logical_or = MML_WORD_OR,
    accent_hat = MML_WORD_ACCENT_HAT,
    accent_tilde = MML_WORD_ACCENT_TILDE,
    accent_bar = MML_WORD_ACCENT_BAR,
    accent_underbar = MML_WORD_ACCENT_UNDERBAR,
    accent_dot = MML_WORD_ACCENT_DOT,
    accent_double_dot = MML_WORD_ACCENT_DOUBLE_DOT,
    accent_vector = MML_WORD_ACCENT_VECTOR,
    accent_check = MML_WORD_ACCENT_CHECK,
    accent_breve = MML_WORD_ACCENT_BREVE,
    accent_overbrace = MML_WORD_ACCENT_OVERBRACE,
    accent_underbrace = MML_WORD_ACCENT_UNDERBRACE,
    digit0 = MML_WORD_DIGIT0,
    digit1 = MML_WORD_DIGIT1,
    digit2 = MML_WORD_DIGIT2,
    digit3 = MML_WORD_DIGIT3,
    digit4 = MML_WORD_DIGIT4,
    digit5 = MML_WORD_DIGIT5,
    digit6 = MML_WORD_DIGIT6,
    digit7 = MML_WORD_DIGIT7,
    digit8 = MML_WORD_DIGIT8,
    digit9 = MML_WORD_DIGIT9,
    point = MML_WORD_POINT,
    comma = MML_WORD_COMMA,
    space = MML_WORD_SPACE,
    colon = MML_WORD_COLON,
    semicolon = MML_WORD_SEMICOLON,
    column = MML_WORD_COLUMN,
    alignment = MML_WORD_ALIGNMENT,
    full_width = MML_WORD_FULL_WIDTH,
    carries_or_borrows = MML_WORD_CARRIES_OR_BORROWS,
    alignment_left = MML_WORD_ALIGNMENT_LEFT,
    alignment_center = MML_WORD_ALIGNMENT_CENTER,
    alignment_right = MML_WORD_ALIGNMENT_RIGHT,
    alignment_decimal_point = MML_WORD_ALIGNMENT_DECIMAL_POINT,
    location_west = MML_WORD_LOCATION_WEST,
    location_north_west = MML_WORD_LOCATION_NORTH_WEST,
    location_north = MML_WORD_LOCATION_NORTH,
    location_north_east = MML_WORD_LOCATION_NORTH_EAST,
    location_east = MML_WORD_LOCATION_EAST,
    location_south_east = MML_WORD_LOCATION_SOUTH_EAST,
    location_south = MML_WORD_LOCATION_SOUTH,
    location_south_west = MML_WORD_LOCATION_SOUTH_WEST,
    strike_upward_diagonal = MML_WORD_STRIKE_UPWARD_DIAGONAL,
    strike_downward_diagonal = MML_WORD_STRIKE_DOWNWARD_DIAGONAL,
    strike_vertical = MML_WORD_STRIKE_VERTICAL,
    strike_horizontal = MML_WORD_STRIKE_HORIZONTAL,
    frame_left_top = MML_WORD_FRAME_LEFT_TOP,
    frame_stacked_right_right = MML_WORD_FRAME_STACKED_RIGHT_RIGHT,
    frame_medium_stacked_right_right = MML_WORD_FRAME_MEDIUM_STACKED_RIGHT_RIGHT,
    frame_short_stacked_right_right = MML_WORD_FRAME_SHORT_STACKED_RIGHT_RIGHT,
    frame_right_top = MML_WORD_FRAME_RIGHT_TOP,
    frame_left_slash_right = MML_WORD_FRAME_LEFT_SLASH_RIGHT,
    frame_left_paren_right = MML_WORD_FRAME_LEFT_PAREN_RIGHT,
    frame_colon_right_equals_right = MML_WORD_FRAME_COLON_RIGHT_EQUALS_RIGHT,
    frame_stacked_left_left = MML_WORD_FRAME_STACKED_LEFT_LEFT,
    frame_stacked_left_line_top = MML_WORD_FRAME_STACKED_LEFT_LINE_TOP,
    end_stack = MML_WORD_END_STACK,
    line = MML_WORD_LINE,
    blank = MML_WORD_BLANK,
    end_long_division = MML_WORD_END_LONG_DIVISION,
};

/// How many words there are.
constexpr std::size_t word_count = MML_WORD_COUNT;

/// One language's way of reading a formula aloud. The speaker walks the tree and hands each construct's
/// spoken parts to `compose`, so every language puts its own words in its own order: "x squared" is "x au
/// carre", "x vector" is "vecteur x". Nothing here is optional: a language that lacked a word would
/// otherwise borrow another's in the middle of a reading. doc/user-guide.md#custom-vocabularies says what a vocabulary
/// must supply.
///
/// The core calls these from any thread, and several at once, so they must not change anything. An
/// exception from `compose` leaves its phrase out; one from the others leaves the vocabulary out of its
/// catalog.
class Vocabulary {
 public:
  virtual ~Vocabulary() = default;

  /// BCP 47 tag of the language: a language, and perhaps a script, a region and variants.
  virtual std::string language() const = 0;

  /// Every `Word`. A vocabulary with one missing or empty is left out of a catalog.
  virtual std::map<Word, std::string> words() const = 0;

  /// The accents, of `Word::accent_hat` through `Word::accent_underbrace`, that are said before their base.
  virtual std::set<Word> accents_before() const { return {}; }

  /// Ordinals for the roots of indices: "4" to "fourth". An index without one is read by `Phrase::root`.
  virtual std::map<std::string, std::string> ordinal_roots() const { return {}; }

  /// Composes a phrase of parts that are already read, as long in proportion as they are. It must not
  /// read the formula again or translate author text.
  virtual std::string compose(Phrase phrase, const std::vector<std::string> &parts, std::int64_t number, bool flag) const = 0;
};

/// Inherits every word and composition from an explicit base. Override compose for regional phrases.
class RegionalVocabulary : public Vocabulary {
 public:
  RegionalVocabulary(std::string language, std::shared_ptr<const Vocabulary> base, std::map<Word, std::string> overrides = {})
      : language_(std::move(language)), base_(std::move(base)), overrides_(std::move(overrides)) {
    if (!base_) throw std::invalid_argument("A regional vocabulary requires a base");
  }

  std::string language() const override { return language_; }
  std::map<Word, std::string> words() const override {
    auto words = base_->words();
    for (const auto &[word, text] : overrides_) words[word] = text;
    return words;
  }
  std::set<Word> accents_before() const override { return base_->accents_before(); }
  std::map<std::string, std::string> ordinal_roots() const override { return base_->ordinal_roots(); }
  std::string compose(Phrase phrase, const std::vector<std::string> &parts, std::int64_t number, bool flag) const override {
    return base_->compose(phrase, parts, number, flag);
  }

 private:
  std::string language_;
  std::shared_ptr<const Vocabulary> base_;
  std::map<Word, std::string> overrides_;
};

/// A complete built-in vocabulary, selected by its exact supported tag.
class BuiltInVocabulary final : public Vocabulary {
 public:
  explicit BuiltInVocabulary(std::string language) : language_(std::move(language)) {
    detail::check_library();
    MMLString words[MML_WORD_COUNT];
    std::uint32_t before = 0;
    if (!mml_builtin_words(detail::view(language_), words, &before)) throw std::invalid_argument("Unknown built-in vocabulary: " + language_);
    for (std::size_t index = 0; index < word_count; index++) words_[static_cast<Word>(index)] = detail::to_string(words[index]);
    const auto first = static_cast<std::size_t>(Word::accent_hat);
    const auto last = static_cast<std::size_t>(Word::accent_underbrace);
    for (std::size_t index = first; index <= last; index++)
      if (before & (std::uint32_t{1} << (index - first))) accents_.insert(static_cast<Word>(index));
    for (std::size_t index = 0;; index++) {
      const MMLOrdinal ordinal = mml_builtin_ordinal(detail::view(language_), index);
      if (!ordinal.index.length) break;
      ordinals_.emplace(detail::to_string(ordinal.index), detail::to_string(ordinal.name));
    }
  }

  std::string language() const override { return language_; }
  std::map<Word, std::string> words() const override { return words_; }
  std::set<Word> accents_before() const override { return accents_; }
  std::map<std::string, std::string> ordinal_roots() const override { return ordinals_; }
  std::string compose(Phrase phrase, const std::vector<std::string> &parts, std::int64_t number, bool flag) const override {
    if (static_cast<unsigned>(phrase) > static_cast<unsigned>(MML_PHRASE_RESULT)) return {};
    std::vector<MMLString> texts;
    texts.reserve(parts.size());
    for (const auto &part : parts) texts.push_back(detail::view(part));
    const std::unique_ptr<MMLText, decltype(&mml_text_free)> result(
        mml_builtin_compose(detail::view(language_), static_cast<std::uint32_t>(phrase), texts.data(), texts.size(), number, flag), &mml_text_free);
    return detail::to_string(mml_text_string(result.get()));
  }

 private:
  std::string language_;
  std::map<Word, std::string> words_;
  std::set<Word> accents_;
  std::map<std::string, std::string> ordinals_;
};

namespace detail {

/// What the core hands back to `compose`: the vocabulary, which the core releases with it.
struct VocabularyContext {
  std::shared_ptr<const Vocabulary> vocabulary;
};

inline void compose_callback(void *context, MMLPhrase phrase, const MMLString *parts, std::size_t part_count, std::int64_t number,
                             bool flag, MMLText *result) noexcept {
  // No exception crosses into the core: a phrase that fails is left out.
  try {
    const auto *held = static_cast<const VocabularyContext *>(context);
    if (!held || !held->vocabulary || static_cast<unsigned>(phrase) > static_cast<unsigned>(MML_PHRASE_RESULT)) return;
    std::vector<std::string> read;
    read.reserve(part_count);
    for (std::size_t index = 0; index < part_count; index++) read.push_back(to_string(parts[index]));
    const std::string phrase_text = held->vocabulary->compose(static_cast<Phrase>(phrase), read, number, flag);
    mml_text_append(result, view(phrase_text));
  } catch (...) {
  }
}

inline void release_callback(void *context) noexcept {
  try {
    delete static_cast<VocabularyContext *>(context);
  } catch (...) {
  }
}

}  // namespace detail

/// Immutable, per-call vocabulary selection. Custom entries precede the built-ins; the first complete
/// entry for a canonical tag wins. There is no mutable process-wide registration. Vocabularies are
/// trusted code: keep generated output bounded by the spoken operands.
///
/// Invalid tags and incomplete vocabularies are ignored, allowing selection to fall back before the tree
/// is read. Tags support language, optional script and region, and BCP 47 variants. Extensions are voice
/// preferences, not independent vocabularies; they are stripped from requested locales.
///
/// A copy shares the core's catalog, which is freed with the last of them.
class VocabularyCatalog {
 public:
  /// A catalog of `vocabularies` ahead of the built-in ones. A null one is left out.
  explicit VocabularyCatalog(const std::vector<std::shared_ptr<const Vocabulary>> &vocabularies = {}) {
    detail::check_library();
    if (!vocabularies.empty()) {
      const std::size_t first_accent = static_cast<std::size_t>(Word::accent_hat);
      const std::size_t last_accent = static_cast<std::size_t>(Word::accent_underbrace);
      std::vector<std::string> texts;
      texts.reserve(vocabularies.size() * (1 + word_count));
      std::vector<std::string> ordinal_texts;
      std::vector<std::uint32_t> accents(vocabularies.size(), 0);
      std::vector<std::size_t> ordinal_counts(vocabularies.size(), 0);
      for (std::size_t index = 0; index < vocabularies.size(); index++) {
        const Vocabulary *vocabulary = vocabularies[index].get();
        if (!vocabulary) {
          texts.resize(texts.size() + 1 + word_count);
          continue;
        }
        texts.push_back(vocabulary->language());
        const std::map<Word, std::string> words = vocabulary->words();
        for (std::size_t word = 0; word < word_count; word++) {
          const auto found = words.find(static_cast<Word>(word));
          texts.push_back(found == words.end() ? std::string() : found->second);
        }
        // Bit 0 for the first accent, bit 1 for the next.
        for (const Word accent : vocabulary->accents_before()) {
          const std::size_t place = static_cast<std::size_t>(accent);
          if (place >= first_accent && place <= last_accent) accents[index] |= std::uint32_t{1} << (place - first_accent);
        }
        for (const auto &[key, name] : vocabulary->ordinal_roots()) {
          ordinal_texts.push_back(key);
          ordinal_texts.push_back(name);
          ordinal_counts[index]++;
        }
      }
      std::vector<MMLString> strings;
      for (const std::string &text : texts) strings.push_back(detail::view(text));
      std::vector<MMLOrdinal> ordinals;
      for (std::size_t index = 0; index + 1 < ordinal_texts.size(); index += 2) {
        ordinals.push_back(MMLOrdinal{detail::view(ordinal_texts[index]), detail::view(ordinal_texts[index + 1])});
      }
      std::vector<std::unique_ptr<detail::VocabularyContext>> contexts;
      for (const auto &vocabulary : vocabularies) {
        contexts.push_back(vocabulary ? std::make_unique<detail::VocabularyContext>(detail::VocabularyContext{vocabulary}) : nullptr);
      }
      std::vector<MMLVocabulary> made(vocabularies.size());
      std::size_t next_ordinal = 0;
      for (std::size_t index = 0; index < vocabularies.size(); index++) {
        const std::size_t stride = 1 + word_count;
        MMLVocabulary &entry = made[index];
        entry.language = strings[index * stride];
        entry.words = &strings[index * stride + 1];
        entry.accents_before = accents[index];
        entry.ordinals = ordinals.data() + next_ordinal;
        entry.ordinal_count = ordinal_counts[index];
        next_ordinal += ordinal_counts[index];
        // Without its object a vocabulary has no `compose`, and the core leaves it out.
        entry.context = contexts[index].get();
        entry.compose = contexts[index] ? detail::compose_callback : nullptr;
        entry.release = detail::release_callback;
      }
      // The core owns the contexts from here, also those of the vocabularies it leaves out.
      for (auto &context : contexts) context.release();
      MMLCatalog *catalog = mml_catalog_new(made.data(), made.size());
      catalog_ = std::shared_ptr<MMLCatalog>(catalog, [](MMLCatalog *owned) { mml_catalog_free(owned); });
    }
    const std::size_t count = mml_catalog_language_count(catalog_.get());
    for (std::size_t index = 0; index < count; index++) languages_.push_back(detail::to_string(mml_catalog_language(catalog_.get(), index)));
  }

  /// Actual voice tags of the selectable complete vocabularies, in registration order.
  const std::vector<std::string> &languages() const noexcept { return languages_; }

  /// The built-in vocabularies alone.
  static const VocabularyCatalog &standard() {
    static const VocabularyCatalog catalog;
    return catalog;
  }

  /// The core's catalog, null for the built-in vocabularies alone. It lasts as long as this does.
  const MMLCatalog *native() const noexcept { return catalog_.get(); }

 private:
  std::shared_ptr<MMLCatalog> catalog_;
  std::vector<std::string> languages_;
};

/// All built-in language and variant tags, such as "en", "fr", "de", "es", "it" and "en-GB".
inline std::vector<std::string> supported_locales() { return VocabularyCatalog::standard().languages(); }

/// Reads the formula in the vocabulary for `locale`, a BCP 47 tag or a POSIX or ICU identifier: a
/// supported variant, then its base language, then English for the entire reading. `Reading::language`
/// identifies the vocabulary actually used, so a host can select a matching voice. `catalog` adds
/// complete vocabularies or regional overrides of a host's; selection happens once before traversal,
/// and missing terminology never inserts another language into the reading. Bounded like layout:
/// content past the bounds is left out.
inline Reading read(const Node &node, std::string_view locale = "en", const VocabularyCatalog &catalog = VocabularyCatalog::standard()) {
  detail::check_library();
  const detail::TreeHandle tree = detail::hand(node);
  MMLText *language = nullptr;
  MMLText *text = mml_node_read(mml_tree_node(tree.get()), detail::view(locale), catalog.native(), &language);
  Reading reading;
  if (text && language) {
    reading = Reading{detail::to_string(mml_text_string(text)), detail::to_string(mml_text_string(language))};
  } else {
    reading = Reading{"", "en"};
  }
  mml_text_free(text);
  mml_text_free(language);
  return reading;
}

}  // namespace math_motif

#endif
