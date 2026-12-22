import CoachCore

/// What a change of position on a board should sound and feel like.
public enum MoveFeedback: String, CaseIterable, Sendable {
    case move, capture, check

    /// What going from `old` to `new` calls for, or nil for silence: a board
    /// that has just been set up, or one whose pieces stand where they were.
    ///
    /// - Parameter sliding: what the board slides into place for this change,
    ///   if anything: the move that led to `new`. It is what's heard when the
    ///   change isn't one move forward, e.g. stepping back through a game,
    ///   jumping to a moment in it or turning to a better move.
    public init?(from old: BoardState?, to new: BoardState?, sliding: MoveFeedback?) {
        guard let old, let new else { return nil }
        let before = Set(old.pieces), after = Set(new.pieces)
        guard before != after else { return nil }
        let gone = before.subtracting(after), arrived = after.subtracting(before)
        let mover = old.sideToMove
        let left = gone.filter { $0.side == mover }
        let taken = gone.filter { $0.side != mover }
        // One move: the side to move puts down what it picked up (one piece,
        // or two when castling) and takes at most one of the other's.
        let isOneMove = new.sideToMove != mover
            && (1...2).contains(left.count) && arrived.count == left.count
            && arrived.allSatisfy { $0.side == mover } && taken.count <= 1
        guard let kind = isOneMove ? (taken.isEmpty ? .move : .capture) : sliding else { return nil }
        self = new.inCheck ? .check : kind
    }
}
