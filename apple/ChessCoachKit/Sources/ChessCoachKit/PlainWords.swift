/// Words for the screens that a new player can read: no notation, no move
/// symbols, no percentages. Everything here comes from the engine's verdicts
/// and facts; this only chooses the words.
public enum PlainWords {
    /// How a position stands for one side, from that side's chance of
    /// winning (0 to 1): "winning", "a bit better", "about equal", ...
    public static func standing(_ chance: Double) -> String {
        switch chance {
        case 0.9...: "winning"
        case 0.7..<0.9: "clearly better"
        case 0.57..<0.7: "a bit better"
        case 0.43..<0.57: "about equal"
        case 0.3..<0.43: "a bit worse"
        case 0.1..<0.3: "clearly worse"
        default: "losing"
        }
    }

    /// "White won", "Black won", "Draw", or nil when the game has no result.
    public static func result(_ headers: GameHeaders) -> String? {
        switch headers.result {
        case "1-0": "White won"
        case "0-1": "Black won"
        case "1/2-1/2": "Draw"
        default: nil
        }
    }

    /// "1 big mistake, 2 mistakes", or "No mistakes" for a clean game.
    public static func mistakes(_ summary: SideSummary) -> String {
        var parts: [String] = []
        if summary.blunders > 0 { parts.append(count(summary.blunders, "big mistake")) }
        if summary.mistakes > 0 { parts.append(count(summary.mistakes, "mistake")) }
        if summary.inaccuracies > 0 { parts.append(count(summary.inaccuracies, "slip")) }
        return parts.isEmpty ? "No mistakes" : parts.joined(separator: ", ")
    }

    static func count(_ n: UInt32, _ noun: String) -> String {
        "\(n) \(noun)\(n == 1 ? "" : "s")"
    }
}

extension Verdict {
    /// The label shown on a move's tag: "Big mistake", "Could be better", ...
    public var plainName: String {
        switch self {
        case .best: "Best move"
        case .excellent: "Excellent"
        case .good: "Good move"
        case .inaccuracy: "Could be better"
        case .mistake: "Mistake"
        case .blunder: "Big mistake"
        }
    }

    /// A short sentence for the player who just made this move.
    public var reaction: String {
        switch self {
        case .best: "That's the best move!"
        case .excellent: "Excellent move!"
        case .good: "Good move."
        case .inaccuracy: "Playable, but there was something better."
        case .mistake: "That's a mistake."
        case .blunder: "That's a big mistake."
        }
    }
}

extension MoveJudgement {
    /// What went wrong, in a few plain words, from the engine's reading of
    /// the move: "Leaves a piece where it can be taken". Good moves get the
    /// verdict's reaction instead.
    public var headline: String {
        guard verdict.isError else { return verdict.reaction }
        switch miss {
        case .allowedMate?: return "Lets them force checkmate"
        case .hungPiece?: return "Leaves a piece where it can be taken"
        case .ignoredThreat?: return "Leaves their threat unanswered"
        case .allowedTactic?: return "Walks into a trick"
        case .missedMate?: return "Misses a checkmate"
        case .missedTactic?: return "Misses a chance to win something"
        case .letThemDraw?: return "Lets them escape with a draw"
        case .positional?, nil: return "A stronger move was there"
        }
    }

    /// A few words on the move, from the reader's side: their own move gets
    /// the usual headline; the other side's says whose it was.
    public func headline(for player: Side?) -> String {
        guard let player, mover != player else { return headline }
        switch verdict {
        case .best: return "They found the best move"
        case .excellent: return "An excellent move by them"
        case .good: return "A good move by them"
        case .inaccuracy: return "They had something better"
        case .mistake: return "A mistake by them"
        case .blunder: return "A big mistake by them"
        }
    }

    /// How the better move would most likely play out against an opponent
    /// at the player's level, when the review worked that out.
    public var likelyBestLine: [String]? {
        guard let best, let line = human?.bestLikelyLine, !line.uci.isEmpty else { return nil }
        return [best.uci] + line.uci
    }

    /// The better move and what follows, as shown on the board: the replies a
    /// player at their level would most likely make when known, otherwise the
    /// strongest replies. The words explain the same line.
    public var shownBestLine: [String] { likelyBestLine ?? bestLine }

    /// "Black, move 12".
    public var whoAndWhen: String { "\(mover.name), move \(moveNumber)" }

    /// How the position stood for the mover before and after the move.
    public var standingBefore: String { PlainWords.standing(Double(winChanceBefore)) }
    public var standingAfter: String { PlainWords.standing(Double(winChanceAfter)) }

    /// How the position stood for `player` (the mover when nil) before or
    /// after the move.
    public func standing(before: Bool, for player: Side?) -> String {
        let chance = Double(before ? winChanceBefore : winChanceAfter)
        return PlainWords.standing(player.map { $0 == mover } ?? true ? chance : 1 - chance)
    }
}
