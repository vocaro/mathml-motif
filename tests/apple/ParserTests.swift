import Foundation
@testable import MathMotif
import Testing

/// `MathMLNode.parse(xml:)`: what it reads, what it drops, and what it refuses.
@Suite(.timeLimit(.minutes(10))) struct ParserTests {
    @Test("testLaTeXMatchesMathML") func testLaTeXMatchesMathML() throws {
        let latex = try MathMLNode.parse(latex: #"\frac{a}{b^2}"#)
        let mathml = try parse("<math><mfrac><mi>a</mi><msup><mi>b</mi><mn>2</mn></msup></mfrac></math>")
        #expect(latex == mathml)
        #expect(latex.accessibilityDescription == mathml.accessibilityDescription)
        #expect(throws: MathLayoutError.self) { try MathMLNode.parse(latex: #"\frac{a}"#) }
    }

    private func parse(_ xml: String, encoding: String.Encoding = .utf8) throws -> MathMLNode {
        try MathMLNode.parse(xml: try #require(xml.data(using: encoding)))
    }

    private func assertInvalid(_ xml: String, _ message: String = "", sourceLocation: SourceLocation = #_sourceLocation) {
        let error = #expect(throws: (any Error).self, Comment(rawValue: message.isEmpty ? xml : message),
                            sourceLocation: sourceLocation) { try parse(xml) }
        if let error {
            if case .invalidMarkup = error as? MathLayoutError {} else {
                Issue.record("\(xml): expected invalidMarkup, got \(error)", sourceLocation: sourceLocation)
            }
        }
    }

    @Test("testPredefinedAndNumericReferences") @MainActor func testPredefinedAndNumericReferences() throws {
        let parsed = try parse("<math><mo>&lt;</mo><mo>&gt;</mo><mo>&amp;</mo><ms>&quot;&apos;</ms><mi>&#x3B1;</mi><mi>&#945;</mi><mi>&#x1D465;</mi></math>")
        #expect(parsed.children.map(\.text) == ["<", ">", "&", "\"'", "α", "α", "𝑥"])
    }

    @Test("testNamedEntitiesAreRefusedRatherThanDropped") @MainActor func testNamedEntitiesAreRefusedRatherThanDropped() {
        // Only XML's own entities are known. Dropping `&alpha;` would draw a different formula.
        assertInvalid("<math><mi>&alpha;</mi></math>")
        assertInvalid("<math><mi>f</mi><mo>&ApplyFunction;</mo><mi>x</mi></math>")
        assertInvalid("<math><mtext>a&nbsp;b</mtext></math>")
    }

    @Test("testCDATACommentsAndProcessingInstructions") @MainActor func testCDATACommentsAndProcessingInstructions() throws {
        let parsed = try parse("<?xml version=\"1.0\"?><!-- lead --><math><mtext>a<![CDATA[ < ]]>b</mtext><!-- c --><mi>x<!-- c -->y</mi><?pi data?><mn>1</mn></math>")
        #expect(parsed.children.map(\.name) == ["mtext", "mi", "mn"])
        #expect(parsed.children.map(\.text) == ["a < b", "xy", "1"])
    }

    @Test("testTextOutsideTokensIsDropped") @MainActor func testTextOutsideTokensIsDropped() throws {
        let parsed = try parse("<math>stray<mrow> text <mi>x</mi> more </mrow><annotation>note</annotation></math>")
        #expect(parsed.text == "")
        #expect(parsed.children.map(\.text) == ["", ""])
        #expect(parsed.children[0].children == [MathMLNode(name: "mi", text: "x")])
    }

    @Test("testTokenTextIsKeptVerbatimForLayoutToNormalize") @MainActor func testTokenTextIsKeptVerbatimForLayoutToNormalize() throws {
        let parsed = try parse("<math><mi> x </mi><mtext>a  b\n\tc</mtext></math>")
        #expect(parsed.children.map(\.text) == [" x ", "a  b\n\tc"])
    }

    @Test("testElementsInsideTokensJoinTheTokensText") @MainActor func testElementsInsideTokensJoinTheTokensText() throws {
        let parsed = try parse("<math><mi>a<mglyph src=\"g.png\" alt=\"g\"/>b</mi><mtext>x<span><b>y</b></span>z</mtext></math>")
        #expect(parsed.children.map(\.name) == ["mi", "mtext"], "a token's element children are not its siblings")
        #expect(parsed.children[0].children.map(\.name) == ["mglyph"])
        #expect(parsed.children[1].children.map(\.name) == ["span"], "only the token's direct children are kept")
        #expect(parsed.children[1].text.filter { "xyz".contains($0) } == "xyz")
    }

    @Test("testAttributesKeepTheirValuesAndLoseNamespacePrefixes") @MainActor func testAttributesKeepTheirValuesAndLoseNamespacePrefixes() throws {
        let parsed = try parse("""
        <m:math xmlns:m="http://www.w3.org/1998/Math/MathML" xmlns:xlink="http://www.w3.org/1999/xlink" display="block" \
        alttext="a &lt; b"><m:mi mathvariant="bold" xlink:href="#x" id="i1">x</m:mi></m:math>
        """)
        #expect(parsed.attributes == ["display": "block", "alttext": "a < b"])
        #expect(parsed.children[0].attributes == ["mathvariant": "bold", "href": "#x", "id": "i1"])
    }

    @Test @MainActor func attributesOfOtherNamespacesAreIgnored() throws {
        let parsed = try parse("""
        <math xmlns:d="urn:x"><mi d:mathcolor="red" mathcolor="blue" d:mathsize="40px" xml:id="i">x</mi>\
        <mi mathcolor="blue" d:mathcolor="red">y</mi></math>
        """)
        #expect(parsed.children.map(\.attributes) == [["mathcolor": "blue", "id": "i"], ["mathcolor": "blue"]])
    }

    @Test("testPrefixedDefaultAndAbsentNamespacesReadTheSame") @MainActor func testPrefixedDefaultAndAbsentNamespacesReadTheSame() throws {
        let plain = try parse("<math><mfrac><mi>a</mi><mn>2</mn></mfrac></math>")
        let defaulted = try parse("<math xmlns=\"http://www.w3.org/1998/Math/MathML\"><mfrac><mi>a</mi><mn>2</mn></mfrac></math>")
        let prefixed = try parse("<mml:math xmlns:mml=\"http://www.w3.org/1998/Math/MathML\"><mml:mfrac><mml:mi>a</mml:mi><mml:mn>2</mml:mn></mml:mfrac></mml:math>")
        #expect(plain == defaulted)
        #expect(plain == prefixed)
    }

    @Test("testAnyRootElementIsReturned") @MainActor func testAnyRootElementIsReturned() throws {
        #expect(try parse("<mrow><mi>x</mi></mrow>") == MathMLNode(name: "mrow", children: [MathMLNode(name: "mi", text: "x")]))
        #expect(try parse("<math/>") == MathMLNode(name: "math"))
    }

    @Test("testEncodings") @MainActor func testEncodings() throws {
        let expected = MathMLNode(name: "math", children: [MathMLNode(name: "mi", text: "α"), MathMLNode(name: "mo", text: "−")])
        let body = "<math><mi>α</mi><mo>−</mo></math>"
        #expect(try parse(body) == expected)
        #expect(try parse("\u{FEFF}" + body) == expected, "UTF-8 with a byte order mark")
        #expect(try parse("<?xml version=\"1.0\" encoding=\"UTF-16\"?>" + body, encoding: .utf16) == expected)
        #expect(try MathMLNode.parse(xml: Data("<?xml version=\"1.0\" encoding=\"ISO-8859-1\"?><math><mi>\u{E9}</mi></math>".unicodeScalars.map { UInt8($0.value) })) == MathMLNode(name: "math", children: [MathMLNode(name: "mi", text: "é")]))
        // Legacy encodings supported by both decoding backends.
        for (name, encoding, text) in [("Shift_JIS", CFStringEncodings.shiftJIS, "漢字"), ("Big5", .big5, "漢字"), ("EUC-KR", .EUC_KR, "한글"),
                                       ("windows-1251", .windowsCyrillic, "мир")] {
            let encoding = String.Encoding(rawValue: CFStringConvertEncodingToNSStringEncoding(CFStringEncoding(encoding.rawValue)))
            let document = "<?xml version='1.0' encoding = '\(name)'?><math><mtext>\(text)</mtext></math>"
            #expect(try parse(document, encoding: encoding) == MathMLNode(name: "math", children: [MathMLNode(name: "mtext", text: text)]), Comment(rawValue: name))
        }
        // A document type declaration is refused in those too, and so are bytes that are not what they are declared to be.
        for document in [Data("<?xml version='1.0' encoding='Big5'?><!DOCTYPE math><math/>".utf8), Data("<?xml version='1.0' encoding='klingon'?><math/>".utf8),
                         Data("<?xml version='1.0' encoding='Shift_JIS'?><math><mi>".utf8) + [0x81] + Data("</mi></math>".utf8),
                         Data("<?xml version='1.0' encoding='UTF-16'?><math/>".utf8)] {
            #expect(throws: MathLayoutError.self, Comment(rawValue: String(decoding: document, as: UTF8.self))) { try MathMLNode.parse(xml: document) }
        }
    }

    @Test("testMalformedDocumentsThrowInvalidMarkup") @MainActor func testMalformedDocumentsThrowInvalidMarkup() {
        let documents = [
            "", " ", "not xml", "<math>", "<math><mi>x</math>", "<math><mi>x</mn></math>", "</math>",
            "<math><mi>x</mi></math><math/>", "<math><mi>x</mi></math>trailing", "<math><mi a=\"1\" a=\"2\">x</mi></math>",
            "<math><mi a=1>x</mi></math>", "<math><mi>&#0;</mi></math>", "<math><mi>&#x110000;</mi></math>",
            "<math><mi>a & b</mi></math>", "<math><mi>a < b</mi></math>",
        ]
        for document in documents { assertInvalid(document) }
    }

    /// The XML parser rejects document type declarations. See doc/user-guide.md#bounds.
    @Test("testDocumentTypeDeclarationsAreRefused") @MainActor func testDocumentTypeDeclarationsAreRefused() {
        let internalSubset = #"<!DOCTYPE math [<!ENTITY a "aaaa">]><math><mi>&a;</mi></math>"#
        let external = #"<!DOCTYPE math PUBLIC "-//W3C//DTD MathML 3.0//EN" "http://www.w3.org/Math/DTD/mathml3/mathml3.dtd"><math><mi>x</mi></math>"#
        for document in [internalSubset, external, "<?xml version=\"1.0\"?>\n" + internalSubset, "\u{FEFF}" + internalSubset] {
            assertInvalid(document)
        }
    }

    /// The refusal has to hold in every encoding XMLParser reads, not only where the bytes of
    /// "<!DOCTYPE" are ASCII.
    @Test("testDocumentTypeDeclarationsAreRefusedInUTF16") @MainActor func testDocumentTypeDeclarationsAreRefusedInUTF16() throws {
        let document = #"<?xml version="1.0" encoding="UTF-16"?><!DOCTYPE math [<!ENTITY a "block">]><math display="&a;"><mi>&a;</mi></math>"#
        for (name, encoding) in [("UTF-16", String.Encoding.utf16), ("UTF-16LE", .utf16LittleEndian), ("UTF-16BE", .utf16BigEndian)] {
            let data = try #require(document.data(using: encoding))
            let error = #expect(throws: (any Error).self, "a \(name) document type declaration was accepted") {
                try MathMLNode.parse(xml: data)
            }
            if let error {
                if case .invalidMarkup = error as? MathLayoutError {} else { Issue.record("expected invalidMarkup, got \(error)") }
            }
            // Nor may its entities reach the tree, expanded (attributes) or silently dropped (text).
            if let parsed = try? MathMLNode.parse(xml: data) {
                #expect(parsed.attributes["display"] == nil, "\(name): an entity expanded into an attribute")
                #expect(parsed.children.first?.text != "", "\(name): an entity reference vanished from token text")
            }
        }
    }

    @Test("testInputLargerThanFourMebibytesIsRefused") @MainActor func testInputLargerThanFourMebibytesIsRefused() throws {
        let limit = 4 * 1024 * 1024
        let open = "<math><!--", close = "--><mi>x</mi></math>"
        let padded = open + String(repeating: "p", count: limit - open.utf8.count - close.utf8.count) + close
        #expect(padded.utf8.count == limit)
        #expect(try parse(padded).children == [MathMLNode(name: "mi", text: "x")], "exactly 4 MiB is read")
        #expect(throws: MathLayoutError.limitExceeded) { try parse(open + "p" + padded.dropFirst(open.count)) }
    }

    @Test("testDepthLimitIsExactlySixtyFourLevels") @MainActor func testDepthLimitIsExactlySixtyFourLevels() throws {
        func nested(_ levels: Int) -> String {
            // `levels` elements deep: math, then mrows, then the mi.
            "<math>" + String(repeating: "<mrow>", count: levels - 2) + "<mi>x</mi>" + String(repeating: "</mrow>", count: levels - 2) + "</math>"
        }
        #expect(throws: Never.self) { try parse(nested(MathLimits.depth)) }
        #expect(throws: MathLayoutError.limitExceeded) { try parse(nested(MathLimits.depth + 1)) }
        // What the parser accepts, layout accepts: the two bounds agree.
        let deepest = try parse(nested(MathLimits.depth))
        #expect(throws: Never.self) { try MathLayout(deepest, style: MathStyle(fontSize: 17, color: black)) }
    }

    @Test("testNodeLimitIsExactlyTwentyThousandElements") @MainActor func testNodeLimitIsExactlyTwentyThousandElements() throws {
        func wide(_ elements: Int) -> String { "<math>" + String(repeating: "<mi>x</mi>", count: elements - 1) + "</math>" }
        #expect(try parse(wide(MathLimits.nodes)).children.count == MathLimits.nodes - 1)
        #expect(throws: MathLayoutError.limitExceeded) { try parse(wide(MathLimits.nodes + 1)) }
        // Elements inside tokens count too.
        let glyphs = "<math><mi>" + String(repeating: "<mglyph/>", count: MathLimits.nodes) + "</mi></math>"
        #expect(throws: MathLayoutError.limitExceeded) { try parse(glyphs) }
    }

    @Test("testMarksOfALongTokenArePlacedFromOneReadingOfItsText") @MainActor func testMarksOfALongTokenArePlacedFromOneReadingOfItsText() throws {
        // Each mark's place is counted in UTF-16 units when the token is parsed, and in bytes when it is
        // handed back to the core.
        func exercise(_ characters: Int, _ marks: Int) throws {
            let parsed = try parse("<math><mtext>" + String(repeating: "𝒜", count: characters) + String(repeating: "<malignmark/>", count: marks) + "</mtext></math>")
            let token = try #require(parsed.children.first)
            #expect(token.children.count == marks)
            #expect(token.children.allSatisfy { $0.tokenTextOffset == 2 * characters })
            let isWhole = RustCore.tree(parsed).isWhole
            #expect(isWhole)
        }
        try assertCPUScaling(factor: 12, "marks in a long token", baseline: { try exercise(25_000, 2_000) }, larger: { try exercise(100_000, 8_000) })
    }
}
