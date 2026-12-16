// Small conveniences on the types generated from the Rust core. The bindings
// themselves are generated into Generated/ by scripts/build-xcframework.sh.
import Foundation

extension Side {
    public var other: Side { self == .white ? .black : .white }
    public var name: String { self == .white ? "White" : "Black" }
}

extension Verdict {
    /// "best", "blunder", ...
    public var name: String { verdictName(verdict: self) }
    /// "!", "?!", "?", "??" or "" for quiet moves.
    public var symbol: String { verdictSymbol(verdict: self) }
    public var isError: Bool { self == .inaccuracy || self == .mistake || self == .blunder }
}

extension MissKind {
    public var name: String { missName(miss: self) }
}

extension Score {
    /// "+1.20", "-0.35", "#3", "#-2", from the side to move.
    public var display: String { scoreDisplay(score: self) }
    /// Chance of winning for the side the score belongs to, 0 to 1.
    public var winChance: Double { CoachCore.winChance(score: self) }
}

extension MoveJudgement: Identifiable {
    public var id: UInt32 { ply }

    /// "12. Nf3" for White, "12... Nf6" for Black.
    public var label: String {
        "\(moveNumber)\(mover == .white ? "." : "...") \(played.san)"
    }
}

extension GameHeaders {
    /// "Alice vs Bob", with ratings when known.
    public var title: String {
        func player(_ name: String?, _ elo: UInt16?) -> String {
            let n = name?.isEmpty == false ? name! : "?"
            return elo.map { "\(n) (\($0))" } ?? n
        }
        return "\(player(white, whiteElo)) vs \(player(black, blackElo))"
    }
}

extension BoardMove: Identifiable {
    public var id: String { uci }
}

extension PlacedPiece: Identifiable {
    public var id: String { square }
}

extension EngineLine: Identifiable {
    public var id: UInt32 { rank }
}

extension ReviewOptions {
    /// The core's defaults: depth 14, three lines, five key moments per side.
    public static var standard: ReviewOptions { defaultReviewOptions() }

    /// Shallower, for phones and for quick looks.
    public static var quick: ReviewOptions {
        var o = defaultReviewOptions()
        o.limits = SearchLimits(depth: 10, nodes: nil, movetimeMs: nil)
        return o
    }
}

extension CoachError {
    /// The core's own message, for showing to the player.
    public var message: String {
        switch self {
        case .EngineNotReady(let message), .EngineFailed(let message), .BadPosition(let message),
             .BadPgn(let message), .IllegalMove(let message), .ExplainFailed(let message),
             .BadLevel(let message):
            return message
        case .ReviewFinished:
            return "This review has already finished."
        }
    }
}

/// A readable message for any error, using the core's text where there is one.
public func userMessage(for error: any Error) -> String {
    if let error = error as? CoachError { return error.message }
    return error.localizedDescription
}
