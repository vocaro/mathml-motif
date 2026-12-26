import CMathMotif
import CoreGraphics
import CoreText
import Foundation

/// A math font as CoreText has it, shared by every layout that uses it. The Rust core reads its
/// MATH table.
///
/// Apple platforms ship STIX Two Math (SIL Open Font License 1.1): macOS in
/// `/System/Library/Fonts/Supplemental`, iOS among its Unicode-support fonts, which is also the
/// font WebKit's MathML uses there. It is not bundled. A font without a MATH table still lays
/// out, with the core's built-in constants and drawn stretchy operators.
final class MathFont: @unchecked Sendable {
    /// PostScript names tried in order when the caller names no font.
    static let defaultNames = ["STIXTwoMath-Regular", "STIXTwoMath", "LatinModernMath-Regular", "CambriaMath"]
    /// The last resort when no math font is installed: a serif text font.
    static let fallbackName = "TimesNewRomanPSMT"

    /// The font at 1 point. CTFont is immutable and thread-safe.
    let base: CTFont
    private init(base: CTFont) { self.base = base }

    private static let cacheLock = NSLock()
    nonisolated(unsafe) private static var cache: [String: MathFont] = [:]

    /// The named font when it is installed (an exact PostScript-name match), else the platform's
    /// math font, else a serif fallback.
    static func named(_ name: String?, variations: [UInt32: CGFloat] = [:]) -> MathFont {
        // Include every effective instance/configuration input; cached fonts are immutable.
        let axes = variations.filter { $0.value.isFinite }.sorted { $0.key < $1.key }.prefix(Int(MML_LIMIT_VARIATIONS))
        let key = (name ?? "") + "|" + axes.map { "\($0.key)=\($0.value)" }.joined(separator: ",")
        cacheLock.lock(); defer { cacheLock.unlock() }
        if let font = cache[key] { return font }
        let candidates = (name.map { [$0] } ?? []) + defaultNames + [fallbackName]
        var chosen: CTFont?
        for candidate in candidates {
            let font = CTFontCreateWithName(candidate as CFString, 1, nil)
            if CTFontCopyPostScriptName(font) as String == candidate { chosen = font; break }
        }
        var base = chosen ?? CTFontCreateWithName(fallbackName as CFString, 1, nil)
        if !axes.isEmpty {
            let requested = Dictionary(uniqueKeysWithValues: axes.map { (NSNumber(value: $0.key), NSNumber(value: Double($0.value))) })
            let descriptor = CTFontDescriptorCreateWithAttributes([kCTFontVariationAttribute: requested] as CFDictionary)
            base = CTFontCreateCopyWithAttributes(base, 1, nil, descriptor)
        }
        let font = MathFont(base: base)
        if cache.count > 16 { cache.removeAll() }
        cache[key] = font
        return font
    }
}
