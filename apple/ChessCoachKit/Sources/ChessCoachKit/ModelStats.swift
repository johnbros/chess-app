import Foundation

/// How Apple's on-device model is doing on this device: how many answers it
/// wrote, how many took a second try, and how often the app fell back to its
/// own wording, with why. Kept on the device only, in user defaults, and
/// shown in the settings menu; nothing is sent anywhere.
public final class ModelStats: @unchecked Sendable {
    public static let shared = ModelStats()

    /// Why the app's own wording was shown in place of the model's.
    public enum Fallback: String, CaseIterable, Sendable {
        /// The answer said something the moves don't back, every try.
        case wrongClaims = "said something the moves don't back"
        /// Too long, or copied from the prompt, every try.
        case wordy = "too long or copied its instructions"
        /// Apple's safety check stopped the answer.
        case guardrail = "stopped by Apple's safety check"
        /// The prompt was too long for the model.
        case tooLong = "prompt too long"
        /// The model was busy or asked to slow down.
        case busy = "model busy"
        /// The model isn't on this device yet, or can't run now.
        case unavailable = "model not available"
        /// An empty answer.
        case empty = "empty answer"
        /// Anything else the model threw.
        case other = "other error"
    }

    public enum Kind: String, Sendable {
        case explanation, hint
    }

    private let defaults: UserDefaults
    private let lock = NSLock()
    private static let prefix = "modelStats."
    /// The latest fallbacks, newest first, for a screenshot.
    private static let recentLimit = 10

    public init(defaults: UserDefaults = .standard) {
        self.defaults = defaults
    }

    private func key(_ kind: Kind, _ name: String) -> String { "\(Self.prefix)\(kind.rawValue).\(name)" }

    private func bump(_ key: String) {
        lock.lock()
        defer { lock.unlock() }
        defaults.set(defaults.integer(forKey: key) + 1, forKey: key)
    }

    /// The model wrote it. `tries` counts the first answer as 1. `cut`: only
    /// the opening of its answer was shown, because the rest had a problem.
    public func answered(_ kind: Kind, tries: Int, cut: Bool = false) {
        bump(key(kind, "answered"))
        if tries > 1 { bump(key(kind, "retried")) }
        if cut { bump(key(kind, "cut")) }
    }

    /// The app's own wording was shown, and why. `detail` is the checker's
    /// or the model's own words, kept for the recent list.
    public func fellBack(_ kind: Kind, _ why: Fallback, detail: String = "") {
        bump(key(kind, "fallback.\(why)"))
        lock.lock()
        defer { lock.unlock() }
        var recent = defaults.stringArray(forKey: Self.prefix + "recent") ?? []
        let when = Date().formatted(date: .abbreviated, time: .shortened)
        let line = detail.isEmpty ? "\(when), \(kind.rawValue): \(why.rawValue)" : "\(when), \(kind.rawValue): \(why.rawValue) (\(detail))"
        recent.insert(line, at: 0)
        defaults.set(Array(recent.prefix(Self.recentLimit)), forKey: Self.prefix + "recent")
    }

    public func count(_ kind: Kind, _ name: String) -> Int { defaults.integer(forKey: key(kind, name)) }
    public func fallbacks(_ kind: Kind, _ why: Fallback) -> Int { count(kind, "fallback.\(why)") }
    public func fallbacks(_ kind: Kind) -> Int { Fallback.allCases.reduce(0) { $0 + fallbacks(kind, $1) } }
    public var recent: [String] { defaults.stringArray(forKey: Self.prefix + "recent") ?? [] }

    /// Lines for the settings menu: "Explanations: 41 by the model (3 on a
    /// second try), 1 in the app's words", then each reason that happened.
    public var summary: [String] {
        var lines: [String] = []
        for kind in [Kind.explanation, .hint] {
            let answered = count(kind, "answered"), retried = count(kind, "retried"), fell = fallbacks(kind)
            let name = kind == .explanation ? "Explanations" : "Hints"
            lines.append("\(name): \(answered) by the model (\(retried) on another try), \(fell) in the app's words")
            if count(kind, "cut") > 0 { lines.append("  \(count(kind, "cut")) shortened") }
            for why in Fallback.allCases where fallbacks(kind, why) > 0 {
                lines.append("  \(fallbacks(kind, why)) \(why.rawValue)")
            }
        }
        return lines
    }

    public func reset() {
        lock.lock()
        defer { lock.unlock() }
        for key in defaults.dictionaryRepresentation().keys where key.hasPrefix(Self.prefix) {
            defaults.removeObject(forKey: key)
        }
    }
}
