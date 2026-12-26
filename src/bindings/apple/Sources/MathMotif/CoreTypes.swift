import CMathMotif
import CoreGraphics
import Foundation

/// The core's bounds on untrusted input, as its header has them.
enum MathLimits {
    static let depth = Int(MML_LIMIT_DEPTH)
    static let nodes = Int(MML_LIMIT_NODES)
    static let textLength = Int(MML_LIMIT_TEXT_LENGTH)
    static let extent = CGFloat(MML_LIMIT_EXTENT)
}

struct MathLines {
    var rows: [(box: MathBox, origin: CGPoint, elements: [MathLayout.Element])]
    var width: CGFloat = 0
    var ascent: CGFloat = 0
    var descent: CGFloat = 0
    var widestUnbreakable: CGFloat
    var axisHeight: CGFloat
}

public enum MathStackAlignment: String, CaseIterable, Sendable {
    case left, center, right, decimalPoint = "decimalpoint"
}

public enum CarryLocation: String, CaseIterable, Sendable {
    case w, nw, n, ne, e, se, s, sw
}

public enum LongDivision: String, CaseIterable, Sendable {
    case leftTop = "lefttop", stackedRightRight = "stackedrightright"
    case mediumStackedRightRight = "mediumstackedrightright", shortStackedRightRight = "shortstackedrightright"
    case rightTop = "righttop", leftSlashRight = "left/\\right", leftParenRight = "left)(right"
    case colonRightEqualsRight = ":right=right", stackedLeftLeft = "stackedleftleft"
    case stackedLeftLineTop = "stackedleftlinetop"
}
