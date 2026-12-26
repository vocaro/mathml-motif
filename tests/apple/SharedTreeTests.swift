import CoreGraphics
import Foundation
import MathMotif
import Testing

/// Trees built from nodes, one at each bound on a formula and on a tree that an app builds, and one
/// past it. Every binding builds the same trees from the same fixture.
@Suite(.timeLimit(.minutes(10))) struct SharedTreeTests {
    @Test @MainActor func sharedTrees() throws {
        let fixture = try #require(Bundle.module.url(forResource: "shared-trees", withExtension: "tsv",
                                                       subdirectory: "ExternalFixtures/layout"))
        let lines = try String(contentsOf: fixture, encoding: .utf8).split(separator: "\n")
        #expect(lines.count == 15)
        var layouts = 0
        var refusals = 0
        for line in lines {
            let fields = line.split(separator: "\t", omittingEmptySubsequences: false).map(String.init)
            try #require(fields.count == 12)
            let label = Comment(rawValue: fields[0])
            func repeated(_ text: Int, _ count: Int) throws -> String { String(repeating: fields[text], count: try #require(Int(fields[count]))) }
            let attributes = fields[9] == "-" ? [:] : [fields[9]: try repeated(10, 11)]
            // One leaf, listed as often as the case says.
            let leaf = MathMLNode(name: fields[6], attributes: attributes, text: try repeated(7, 8))
            var body = MathMLNode(name: fields[4], children: Array(repeating: leaf, count: try #require(Int(fields[5]))))
            for _ in 0..<(try #require(Int(fields[3]))) { body = MathMLNode(name: "mrow", children: [body]) }
            let root = MathMLNode(name: "math", children: [body])
            let outcome: String
            do {
                _ = try MathLayout(root, style: MathStyle(fontSize: 20, color: black))
                outcome = "layout"
                layouts += 1
            } catch let error as MathLayoutError {
                switch error {
                case .invalidMarkup: outcome = "invalid"
                case .limitExceeded: outcome = "limit"
                case .unsupported: outcome = "unsupported"
                }
                refusals += 1
            }
            #expect(outcome == fields[1], label)
            if fields[2] != "-" {
                #expect(root.accessibilityDescription(locale: Locale(identifier: "en")).text == fields[2], label)
            }
        }
        #expect(layouts == 7)
        #expect(refusals == 8)
        print("Shared tree fixture: \(layouts) layouts, \(refusals) typed refusals")
    }
}
