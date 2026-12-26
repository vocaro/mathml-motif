import CMathMotif
import CoreGraphics
import Foundation

/// The Rust core that does the package's work, through its C interface (src/capi).
enum RustCore {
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
        return tree(node, at: -1)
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
        guard data.count <= Int(MML_LIMIT_MARKUP_BYTES), let name = encodingName(in: data),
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

    /// A parsed element, whose parser bounds its depth. `offset` is where it stands in the text of the
    /// token that it is a child of, in UTF-16 units, and negative for none.
    private static func tree(_ node: OpaquePointer, at offset: Int64) -> MathMLNode {
        var result = MathMLNode(name: string(mml_node_name(node)), text: string(mml_node_text(node)))
        withUnsafeMutablePointer(to: &result.attributes) { attributes in
            mml_node_each_attribute(node, attributes) { context, name, value in
                context!.assumingMemoryBound(to: [String: String].self).pointee[RustCore.string(name)] = RustCore.string(value)
            }
        }
        if offset >= 0 { result.tokenTextOffset = Int(offset) }
        let count = mml_node_child_count(node)
        var offsets = [Int64](repeating: -1, count: count)
        _ = mml_node_child_token_text_offsets_utf16(node, &offsets, count)
        result.children = (0..<count).map { tree(mml_node_child(node, $0), at: offsets[$0]) }
        return result
    }

    /// A tree as the core has it: what the core draws and reads of an app's tree, within the core's
    /// bounds on what is handed over.
    struct Tree: ~Copyable {
        fileprivate let tree: OpaquePointer?

        /// The tree, for the core to lay out or read. It is the core's until this value goes.
        var node: OpaquePointer? { mml_tree_node(tree) }

        /// The `src`s of its `mglyph`s, each once, in the markup's order.
        var sources: [String] { (0..<mml_tree_source_count(tree)).map { RustCore.string(mml_tree_source(tree, $0)) } }

        /// Whether all of it that matters is here: false when it is past the bounds on what is handed over.
        var isWhole: Bool { mml_tree_is_whole(tree) }

        deinit { mml_tree_free(tree) }
    }

    /// Hands `root` over. The core says of each element whether it has a use for it and for its children,
    /// so a tree in which one list of children is under many parents costs no more than the core's bounds.
    /// It is walked without recursing, for a tree deeper than the calling thread has stack for.
    static func tree(_ root: MathMLNode) -> Tree {
        let tree = mml_tree_new()
        /// Whether the core now has `node` open, with what it has apart from its children.
        func open(_ node: MathMLNode) -> Bool {
            guard with(node.name, { mml_tree_open(tree, $0) }) else { return false }
            for (name, value) in node.attributes {
                with(name) { name in with(value) { mml_tree_set_attribute(tree, name, $0) } }
            }
            if !node.text.isEmpty { with(node.text) { mml_tree_set_text(tree, $0) } }
            if let offset = node.tokenTextOffset { mml_tree_set_token_text_offset_utf16(tree, Int64(offset)) }
            return true
        }
        // The elements that are open, each with how many of its children were offered.
        var frames: [(node: MathMLNode, next: Int)] = open(root) ? [(root, 0)] : []
        while let last = frames.indices.last {
            if frames[last].next < frames[last].node.children.count, mml_tree_wants_child(tree) {
                let child = frames[last].node.children[frames[last].next]
                frames[last].next += 1
                if open(child) { frames.append((child, 0)) }
            } else {
                mml_tree_close(tree)
                frames.removeLast()
            }
        }
        return Tree(tree: tree)
    }
}
