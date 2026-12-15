/// One position worth stopping at in a review: a mistake, or a move only the
/// engine's first choice would have found.
public struct KeyMoment: Identifiable, Hashable, Sendable {
    public enum Kind: Hashable, Sendable {
        /// An inaccuracy, mistake or blunder.
        case miss
        /// The only good move, and it was played.
        case great
    }

    public let kind: Kind
    public let judgement: MoveJudgement
    /// From the position before the move: the move played, then the
    /// opponent's best reply and what follows. Empty for great moves.
    public let refutation: BoardPlayback
    /// From the position before the move: the engine's line.
    public let bestLine: BoardPlayback

    public var id: UInt32 { judgement.ply }
    public var ply: UInt32 { judgement.ply }
    public var fenBefore: String { judgement.fenBefore }

    public init(kind: Kind, judgement: MoveJudgement) {
        self.kind = kind
        self.judgement = judgement
        let fen = judgement.fenBefore
        let played = (try? BoardPlayback.line(from: fen, moves: [judgement.played.uci] + judgement.refutation))
        self.refutation = played ?? BoardPlayback(startFen: fen, steps: [])
        let best = try? BoardPlayback.line(from: fen, moves: judgement.bestLine)
        self.bestLine = best ?? BoardPlayback(startFen: fen, steps: [])
    }

    /// "12... Nf6, a blunder" or "20. Rxe6, the only good move".
    public var title: String {
        switch kind {
        case .miss: "\(judgement.label)\(judgement.verdict.symbol), \(article(judgement.verdict.name)) \(judgement.verdict.name)"
        case .great: "\(judgement.label)!, the only good move"
        }
    }

    /// One plain sentence on what happened, built from the engine's facts.
    public var summary: String {
        let j = judgement
        switch kind {
        case .great:
            return "\(j.mover.name) found \(j.played.san), the one move that holds."
        case .miss:
            var s = "\(j.played.san) dropped \(j.mover.name)'s winning chances from "
                + "\(percent(j.winChanceBefore)) to \(percent(j.winChanceAfter))."
            if let best = j.best {
                s += " Better was \(best.san)."
            }
            return s
        }
    }

    /// The key moments and great moves of a review, in game order.
    public static func moments(in review: GameReview) -> [KeyMoment] {
        func judgement(_ ply: UInt32) -> MoveJudgement? {
            let i = Int(ply)
            if i < review.moves.count, review.moves[i].ply == ply { return review.moves[i] }
            return review.moves.first { $0.ply == ply }
        }
        let misses = review.keyMoments.compactMap { judgement($0) }.map { KeyMoment(kind: .miss, judgement: $0) }
        let great = review.greatMoves.compactMap { judgement($0) }.map { KeyMoment(kind: .great, judgement: $0) }
        return (misses + great).sorted { $0.ply < $1.ply }
    }
}

private func percent(_ chance: Float) -> String {
    "\(Int((chance * 100).rounded()))%"
}

private func article(_ word: String) -> String {
    word.first.map { "aeiou".contains($0) } == true ? "an" : "a"
}
