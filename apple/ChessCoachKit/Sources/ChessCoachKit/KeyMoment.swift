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
    /// From the position before the move: the better move and what follows,
    /// with the replies a player at their level would most likely make when
    /// known ([`MoveJudgement.shownBestLine`]).
    public let bestLine: BoardPlayback
    /// True when `bestLine` follows likely replies at the player's level.
    public let bestLineIsLikely: Bool

    public var id: UInt32 { judgement.ply }
    public var ply: UInt32 { judgement.ply }
    public var fenBefore: String { judgement.fenBefore }

    public init(kind: Kind, judgement: MoveJudgement) {
        self.kind = kind
        self.judgement = judgement
        let fen = judgement.fenBefore
        let played = (try? BoardPlayback.line(from: fen, moves: [judgement.played.uci] + judgement.refutation))
        self.refutation = played ?? BoardPlayback(startFen: fen, steps: [])
        let best = try? BoardPlayback.line(from: fen, moves: judgement.shownBestLine)
        self.bestLine = best ?? BoardPlayback(startFen: fen, steps: [])
        self.bestLineIsLikely = judgement.likelyBestLine != nil
    }

    /// "12... Nf6, a blunder" or "20. Rxe6, the only good move", for
    /// players who read notation.
    public var title: String {
        switch kind {
        case .miss: "\(judgement.label), \(article(judgement.verdict.name)) \(judgement.verdict.name)"
        case .great: "\(judgement.label), the only good move"
        }
    }

    /// The label on the moment's tag: "Big mistake", "Great find", ...
    public var tag: String {
        kind == .great ? "Great find" : judgement.verdict.plainName
    }

    /// What went wrong (or right), in a few plain words, from the engine's
    /// reading of the move: "Leaves a piece to be taken".
    public var headline: String {
        kind == .great ? "Finds the only move that holds" : judgement.headline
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

private func article(_ word: String) -> String {
    word.first.map { "aeiou".contains($0) } == true ? "an" : "a"
}
