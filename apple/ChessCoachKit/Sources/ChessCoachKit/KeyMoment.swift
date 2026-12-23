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
    /// What really happened in the game around the move: the moves just
    /// before it, the move, and what was played after it until things
    /// settled. Opens on the position before the move. Nil outside a game
    /// review, or when nothing was played after the move: `refutation` is all
    /// there is then.
    public private(set) var game: GameStretch?

    public var id: UInt32 { judgement.ply }
    public var ply: UInt32 { judgement.ply }
    public var fenBefore: String { judgement.fenBefore }

    /// The side the reader played, when it isn't the mover's: the lines'
    /// words and the headline are then told from that side ("They move ...").
    public let player: Side?

    /// - Parameters:
    ///   - player: the side the reader played; nil tells the moment from the
    ///     mover's side.
    ///   - review: a practice stretch's review, to show what was really
    ///     played after the move.
    public init(kind: Kind, judgement: MoveJudgement, player: Side? = nil, review: GameReview? = nil) {
        self.kind = kind
        self.judgement = judgement
        self.player = player
        let fen = judgement.fenBefore
        let reader = player ?? judgement.mover
        let played = (try? BoardPlayback.line(from: fen, moves: [judgement.played.uci] + judgement.refutation, player: reader))
        self.refutation = played ?? BoardPlayback(startFen: fen, steps: [])
        let best = try? BoardPlayback.line(from: fen, moves: judgement.shownBestLine, player: reader)
        self.bestLine = best ?? BoardPlayback(startFen: fen, steps: [])
        self.bestLineIsLikely = judgement.likelyBestLine != nil
        if let review, review.moves.last.map({ $0.ply > judgement.ply }) == true {
            self.game = GameStretch(review: review, ply: judgement.ply, player: reader)
        }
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
        if let player, player != judgement.mover { return judgement.headline(for: player) }
        return kind == .great ? "Finds the only move that holds" : judgement.headline
    }

    /// True when the move was the reader's own (or no side was given).
    public var isMine: Bool { player.map { $0 == judgement.mover } ?? true }

    /// How the position stood for the reader before and after the move:
    /// for their opponent's move, from the reader's side, not the mover's.
    public var standingBefore: String { judgement.standing(before: true, for: player) }
    public var standingAfter: String { judgement.standing(before: false, for: player) }

    /// The key moments and great moves of a review, in game order.
    /// - Parameter player: the side the reader played; their opponent's
    ///   moments are then told from the reader's side.
    public static func moments(in review: GameReview, player: Side? = nil) -> [KeyMoment] {
        func judgement(_ ply: UInt32) -> MoveJudgement? {
            let i = Int(ply)
            if i < review.moves.count, review.moves[i].ply == ply { return review.moves[i] }
            return review.moves.first { $0.ply == ply }
        }
        func moment(_ kind: Kind, _ j: MoveJudgement) -> KeyMoment {
            var m = KeyMoment(kind: kind, judgement: j, player: player)
            m.game = GameStretch(review: review, ply: j.ply, player: player ?? j.mover)
            return m
        }
        let misses = review.keyMoments.compactMap { judgement($0) }.map { moment(.miss, $0) }
        let great = review.greatMoves.compactMap { judgement($0) }.map { moment(.great, $0) }
        return (misses + great).sorted { $0.ply < $1.ply }
    }
}

/// A stretch of a reviewed game around one move, as it was really played:
/// a couple of moves before, the move, then what followed until the
/// material settled (a few moves at least, a handful at most).
public struct GameStretch: Hashable, Sendable {
    /// The moves on a board, opening on the position before the move.
    public var playback: BoardPlayback
    /// The review's index of the first move in `playback`.
    public let firstPly: Int
    /// The move itself, as an index into the review's moves.
    public let ply: Int
    /// The game's moves, for move numbers and sides.
    private let numbers: [UInt32]
    private let movers: [Side]

    /// Moves shown before the move, so it's clear how the game got there.
    public static let before = 2
    /// Moves shown after it: what followed until things settled, within
    /// these bounds.
    public static let fewestAfter = 2
    public static let mostAfter = 8

    public init?(review: GameReview, ply: UInt32, player: Side) {
        let moves = review.moves
        guard let at = moves.firstIndex(where: { $0.ply == ply }) else { return nil }
        let first = max(0, at - Self.before)
        let after = min(max(moves[at].gameNext.count, Self.fewestAfter), Self.mostAfter)
        let last = min(moves.count - 1, at + after)
        let slice = Array(moves[first...last])
        guard let line = try? BoardPlayback.line(from: slice[0].fenBefore, moves: slice.map(\.played.uci), player: player)
        else { return nil }
        var playback = line
        playback.go(to: at - first)
        self.playback = playback
        self.firstPly = first
        self.ply = at
        self.numbers = slice.map(\.moveNumber)
        self.movers = slice.map(\.mover)
    }

    /// The move just played on the board, as an index into the review's
    /// moves; nil at the start.
    public var currentPly: Int? { playback.index == 0 ? nil : firstPly + playback.index - 1 }

    /// True when nothing was played before the move: the board starts right
    /// before it.
    public var startsAtMove: Bool { ply == firstPly }

    /// "Before it · Black, move 15", "The move · White, move 16",
    /// "Then in the game · Black, move 16".
    public var title: String {
        guard let p = currentPly else { return startsAtMove ? "Before the move" : "A move before" }
        let i = p - firstPly
        let when = "\(movers[i].name), move \(numbers[i])"
        if p < ply { return "Before it · \(when)" }
        if p == ply { return "The move · \(when)" }
        return "Then in the game · \(when)"
    }

    /// Puts the board back on the position before the move.
    public mutating func reset() { playback.go(to: ply - firstPly) }
}

private func article(_ word: String) -> String {
    word.first.map { "aeiou".contains($0) } == true ? "an" : "a"
}
