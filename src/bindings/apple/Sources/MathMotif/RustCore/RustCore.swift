import CMathMotif
import CoreGraphics
import Foundation

/// The Rust core that does the package's work, through its C interface (src/capi).
enum RustCore {
    /// How deep a tree is handed over. The core refuses to lay out, and leaves out of a reading, what is
    /// deeper than this, so a host's deeper tree costs no more.
    private static let depth = MathLimits.depth + 2

    /// The version of the C interface that these sources are written for. It is a number of their own,
    /// and not the header's `MML_ABI_VERSION`: the header comes with the library.
    static let interfaceVersion: UInt32 = 3

    /// Why these sources cannot use a library with `version` of the interface, or nil when they can.
    static func mismatch(_ version: UInt32) -> String? {
        version == interfaceVersion ? nil : """
            The linked Math Motif core has version \(version) of its C interface, and this package needs version \(interfaceVersion). \
            Use the package and the core of one release, or build the core with scripts/build-rust-core.sh.
            """
    }

    /// The `MMLFeature`s of the linked library, once its interface is known to be the one of these sources.
    /// The library is linked into the app, so another interface is an error of the build, and ends the process.
    private static let features: UInt32 = {
        if let mismatch = mismatch(mml_abi_version()) { fatalError(mismatch) }
        return mml_features()
    }()

    /// Every way into the core begins with this.
    static func checkInterface() { _ = features }

    static func has(_ feature: MMLFeature) -> Bool { features & feature.rawValue != 0 }

    static func parse(_ data: Data, latex: Bool = false) throws -> MathMLNode {
        checkInterface()
        let data = latex || has(MML_FEATURE_ENCODINGS) ? data : try unicode(data)
        var node: OpaquePointer?, detail: OpaquePointer?
        let status = data.withUnsafeBytes {
            latex ? mml_node_parse_latex($0.baseAddress?.assumingMemoryBound(to: UInt8.self), $0.count, &node, &detail)
                : mml_node_parse($0.baseAddress?.assumingMemoryBound(to: UInt8.self), $0.count, &node, &detail)
        }
        defer { mml_node_free(node) }
        guard let node else { throw error(status, detail) }
        return tree(node, in: "")
    }

    /// `data`, as UTF-8 if its XML declaration names an encoding that is not Unicode's. Foundation has the
    /// tables for those, so the core is built without them. What else is wrong with a document the core finds.
    private static let xmlStart = Data("<?xml".utf8), xmlEnd = Data("?>".utf8), encodingLabel = Data("encoding".utf8)

    /// XML declarations use ASCII-compatible syntax. Read the encoding label from its bytes to
    /// avoid constructing a regular expression and a string for every legacy-encoded formula.
    private static func encodingName(in data: Data) -> String? {
        guard data.starts(with: xmlStart), let end = data.range(of: xmlEnd)?.lowerBound,
              var index = data[..<end].range(of: encodingLabel)?.upperBound else { return nil }
        func whitespace(_ byte: UInt8) -> Bool { byte == 0x20 || (0x09...0x0D).contains(byte) }
        while index < end && whitespace(data[index]) { index += 1 }
        guard index < end && data[index] == 0x3D else { return nil }
        index += 1
        while index < end && whitespace(data[index]) { index += 1 }
        guard index < end && (data[index] == 0x22 || data[index] == 0x27) else { return nil }
        let quote = data[index]
        index += 1
        guard let close = data[index..<end].firstIndex(of: quote) else { return nil }
        return String(decoding: data[index..<close], as: UTF8.self)
    }

    private static func unicode(_ data: Data) throws -> Data {
        guard data.count <= 4 * 1024 * 1024, let name = encodingName(in: data),
              !name.lowercased().hasPrefix("utf") else { return data }
        let encoding = CFStringConvertIANACharSetNameToEncoding(String(name) as CFString)
        guard encoding != kCFStringEncodingInvalidId,
              let text = String(data: data, encoding: .init(rawValue: CFStringConvertEncodingToNSStringEncoding(encoding))),
              // The declaration was read as ASCII, so in this encoding it must say the same.
              text.hasPrefix("<?xml") else { throw MathLayoutError.invalidMarkup("encoding") }
        // A byte order mark goes before what the declaration says.
        return Data([0xEF, 0xBB, 0xBF]) + Data(text.utf8)
    }

    /// The error for `status`, freeing `detail`.
    static func error(_ status: MMLStatus, _ detail: OpaquePointer?) -> MathLayoutError {
        let reason = text(taking: detail)
        switch status {
        case MML_STATUS_UNSUPPORTED: return .unsupported(reason)
        case MML_STATUS_LIMIT_EXCEEDED: return .limitExceeded
        case MML_STATUS_INVALID_MARKUP: return .invalidMarkup(reason)
        default: return .invalidMarkup("internal error")
        }
    }

    static func string(_ string: MMLString) -> String {
        guard let data = string.data else { return "" }
        return data.withMemoryRebound(to: UInt8.self, capacity: string.length) {
            String(decoding: UnsafeBufferPointer(start: $0, count: string.length), as: UTF8.self)
        }
    }

    /// What `text` says, freeing it.
    static func text(taking text: OpaquePointer?) -> String {
        defer { mml_text_free(text) }
        return string(mml_text_string(text))
    }

    /// Calls `body` with `string` as the core takes it, for the time of the call.
    static func with<Result>(_ string: String, _ body: (MMLString) throws -> Result) rethrows -> Result {
        var string = string
        return try string.withUTF8 { bytes in
            try bytes.withMemoryRebound(to: CChar.self) { try body(MMLString(data: $0.baseAddress, length: $0.count)) }
        }
    }

    /// A parsed element, whose parser bounds its depth. `text` is the token's that it is in.
    private static func tree(_ node: OpaquePointer, in text: String) -> MathMLNode {
        var result = MathMLNode(name: string(mml_node_name(node)), text: string(mml_node_text(node)))
        withUnsafeMutablePointer(to: &result.attributes) { attributes in
            mml_node_each_attribute(node, attributes) { context, name, value in
                context!.assumingMemoryBound(to: [String: String].self).pointee[RustCore.string(name)] = RustCore.string(value)
            }
        }
        let offset = mml_node_token_text_offset(node)
        if offset >= 0 {
            let place = text.utf8.index(text.startIndex, offsetBy: Int(offset), limitedBy: text.endIndex) ?? text.endIndex
            result.tokenTextOffset = text.utf16.distance(from: text.startIndex, to: place)
        }
        result.children = (0..<mml_node_child_count(node)).map { tree(mml_node_child(node, $0), in: result.text) }
        return result
    }

    /// A tree as the core has it.
    struct Tree: ~Copyable {
        let node: OpaquePointer?
        /// The `src`s of its `mglyph`s, each once, in the markup's order.
        let sources: [String]
        /// Whether all of it that matters is here: false when it is past the bounds on what is handed over.
        let isWhole: Bool

        deinit { mml_node_free(node) }
    }

    /// Elements that draw nothing and say nothing, whatever they hold.
    private static let silent: Set<String> = ["none", "mprescripts", "annotation", "annotation-xml"]
    private static let annotations: Set<String> = ["annotation", "annotation-xml"]

    /// An annotation that the core draws and reads where a `semantics` has Content MathML.
    private static func isPresentation(_ node: MathMLNode) -> Bool {
        guard node.name == "annotation-xml", !node.children.isEmpty, let encoding = node.attributes["encoding"] else { return false }
        return ["mathml-presentation", "application/mathml-presentation+xml"].contains(encoding.trimmingCharacters(in: .whitespacesAndNewlines).lowercased())
    }

    private static func isSilent(_ node: MathMLNode) -> Bool { silent.contains(node.name) && !isPresentation(node) }

    /// Hands `root` over. In a tree that a host builds, one list of children may be under many parents: it
    /// is in memory once, but the core has each element apart. So this stops, in document order, past
    /// several times the elements that the core lays out or reads, and past as much text as the parser
    /// accepts. It is walked without recursing, for a tree deeper than the calling thread has stack for.
    static func tree(_ root: MathMLNode) -> Tree {
        var sources: [String] = [], known: Set<String> = []
        var count = 1, bytes = 0, passed = 0
        func frame(_ source: MathMLNode, in text: String) -> Frame {
            if source.name == "mglyph", let name = source.attributes["src"], !name.isEmpty, known.insert(name).inserted { sources.append(name) }
            // The core copies these.
            bytes += isSilent(source) ? 0 : source.text.utf8.count + source.attributes.reduce(0) { $0 + $1.key.utf8.count + $1.value.utf8.count }
            return Frame(source: source, node: element(source, in: text))
        }
        var frames = [frame(root, in: "")]
        while true {
            let last = frames.count - 1
            let isWhole = count <= 4 * MathLimits.nodes && bytes <= 4 << 20
            if isWhole, frames.count < depth, let index = nextChild(of: frames[last], passing: &passed) {
                let child = frames[last].source.children[index]
                frames[last].next = index + 1
                if !annotations.contains(child.name) { frames[last].hasShown = true }
                count += 1
                frames.append(frame(child, in: frames[last].source.text))
                continue
            }
            let done = frames.removeLast().node
            guard let parent = frames.last else { return Tree(node: done, sources: sources, isWhole: isWhole) }
            mml_node_add_child(parent.node, done)
        }
    }

    /// An element that is being handed over.
    private struct Frame {
        let source: MathMLNode
        let node: OpaquePointer?
        var next = 0
        /// Whether a child that is no annotation was handed over.
        var hasShown = false
    }

    /// Where the next child is that the core has a use for. After the one that stands for a `semantics`
    /// that is the first annotation of Presentation MathML alone. `passed` bounds the search for it: one
    /// list of annotations may be under many parents.
    private static func nextChild(of frame: Frame, passing passed: inout Int) -> Int? {
        let children = frame.source.children
        guard frame.next < children.count, !isSilent(frame.source) else { return nil }
        guard frame.source.name == "semantics", frame.hasShown else { return frame.next }
        guard !annotations.contains(children[frame.next - 1].name) else { return nil }
        for index in frame.next..<children.count {
            guard passed <= 4 * MathLimits.nodes else { return nil }
            passed += 1
            if isPresentation(children[index]) { return index }
        }
        return nil
    }

    /// `source` without its children. `text` is its parent's.
    private static func element(_ source: MathMLNode, in text: String) -> OpaquePointer? {
        let node = with(source.name) { mml_node_new($0) }
        guard !isSilent(source) else { return node }
        for (name, value) in source.attributes {
            with(name) { name in with(value) { mml_node_set_attribute(node, name, $0) } }
        }
        if !source.text.isEmpty { with(source.text) { mml_node_set_text(node, $0) } }
        if let offset = source.tokenTextOffset {
            let units = text.utf16
            var place = units.index(units.startIndex, offsetBy: max(0, offset), limitedBy: units.endIndex) ?? units.endIndex
            // Inside a surrogate pair, before it.
            if place < units.endIndex, UTF16.isTrailSurrogate(units[place]), place > units.startIndex { place = units.index(before: place) }
            mml_node_set_token_text_offset(node, Int64(text.utf8.distance(from: text.startIndex, to: place)))
        }
        return node
    }
}
