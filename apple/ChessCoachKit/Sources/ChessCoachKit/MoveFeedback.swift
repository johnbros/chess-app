import CoachCore

/// What a change of position on a board should sound and feel like.
public enum MoveFeedback: String, CaseIterable, Sendable {
    case move, capture, check

    /// What going from `old` to `new` calls for, or nil for silence: a board
    /// that has just been set up, or one whose pieces stand where they were.
    ///
    /// - Parameter slides: the board slides a piece into place for this
    ///   change even if it isn't one move forward, e.g. stepping back
    ///   through a game or jumping to a moment in it. That sounds like a plain
    ///   move, or like check.
    public init?(from old: BoardState?, to new: BoardState?, slides: Bool) {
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
        guard isOneMove || slides else { return nil }
        if new.inCheck {
            self = .check
        } else if isOneMove && !taken.isEmpty {
            self = .capture
        } else {
            self = .move
        }
    }
}
