import CoachCore

/// Who has taken what, counted from the pieces left on the board, for the
/// strips beside the board in a game.
public struct Material: Equatable, Sendable {
    /// The pieces White has taken, cheapest first (pawns, then knights,
    /// bishops, rooks, a queen).
    public var takenByWhite: [PieceKind]
    /// The pieces Black has taken, cheapest first.
    public var takenByBlack: [PieceKind]
    /// White's material lead in pawns (pawn 1, knight and bishop 3, rook 5,
    /// queen 9); below zero when Black is ahead.
    public var whiteLead: Int

    public init(board: BoardState) {
        var counts: [Side: [PieceKind: Int]] = [.white: [:], .black: [:]]
        var points: [Side: Int] = [.white: 0, .black: 0]
        for p in board.pieces {
            counts[p.side, default: [:]][p.piece, default: 0] += 1
            points[p.side, default: 0] += Self.value(p.piece)
        }
        // A side's missing pieces are what the other side took. A promoted
        // pawn counts as taken, its new piece as an extra one (not a
        // negative capture).
        func missing(_ side: Side) -> [PieceKind] {
            Self.order.flatMap { kind in
                Array(repeating: kind, count: max(0, Self.start(kind) - (counts[side]?[kind] ?? 0)))
            }
        }
        takenByWhite = missing(.black)
        takenByBlack = missing(.white)
        whiteLead = (points[.white] ?? 0) - (points[.black] ?? 0)
    }

    public func taken(by side: Side) -> [PieceKind] {
        side == .white ? takenByWhite : takenByBlack
    }

    /// The side's lead in pawns, or nil when it isn't ahead.
    public func lead(of side: Side) -> Int? {
        let lead = side == .white ? whiteLead : -whiteLead
        return lead > 0 ? lead : nil
    }

    static let order: [PieceKind] = [.pawn, .knight, .bishop, .rook, .queen]

    static func start(_ kind: PieceKind) -> Int {
        switch kind {
        case .pawn: 8
        case .knight, .bishop, .rook: 2
        case .queen, .king: 1
        }
    }

    static func value(_ kind: PieceKind) -> Int {
        switch kind {
        case .pawn: 1
        case .knight, .bishop: 3
        case .rook: 5
        case .queen: 9
        case .king: 0
        }
    }
}
