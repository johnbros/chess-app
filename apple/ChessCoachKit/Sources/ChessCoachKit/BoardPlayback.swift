/// A start position and a line of moves, stepped through one move at a time.
/// The board shows `fen`; `lastMove` is the move that led to it.
public struct BoardPlayback: Hashable, Sendable {
    public let startFen: String
    public let steps: [LineStep]
    /// How many steps have been played, from 0 to `steps.count`.
    public private(set) var index: Int

    public init(startFen: String, steps: [LineStep], index: Int = 0) {
        self.startFen = startFen
        self.steps = steps
        self.index = min(max(index, 0), steps.count)
    }

    /// Plays `moves` (SAN or UCI, mixed is fine) from `fen`. Stops at the
    /// first move that isn't legal, so a stale line can't break the board.
    public static func line(from fen: String, moves: [String]) throws -> BoardPlayback {
        BoardPlayback(startFen: fen, steps: try playLine(fen: fen, moves: moves))
    }

    /// Plays a whole game from `fen`, with each move's words told from
    /// `player`'s side: "You move" for theirs, "They move" for the other side's.
    public static func line(from fen: String, moves: [String], player: Side) throws -> BoardPlayback {
        BoardPlayback(startFen: fen, steps: try playLineFor(fen: fen, moves: moves, player: player))
    }

    public var fen: String { index == 0 ? startFen : steps[index - 1].fenAfter }
    /// The step that produced the current position, if any.
    public var currentStep: LineStep? { index == 0 ? nil : steps[index - 1] }
    public var lastMove: MoveSquares? { currentStep.flatMap { MoveSquares(uci: $0.uci) } }
    /// True when `lastMove` took a piece.
    public var lastMoveTakes: Bool { currentStep?.san.contains("x") ?? false }
    /// The next move to be played, for an arrow or a hint.
    public var nextStep: LineStep? { index < steps.count ? steps[index] : nil }

    public var isAtStart: Bool { index == 0 }
    public var isAtEnd: Bool { index == steps.count }

    public mutating func stepForward() { if index < steps.count { index += 1 } }
    public mutating func stepBack() { if index > 0 { index -= 1 } }
    public mutating func goToStart() { index = 0 }
    public mutating func goToEnd() { index = steps.count }
    public mutating func go(to newIndex: Int) { index = min(max(newIndex, 0), steps.count) }

    /// The move on the board with its number: "12. Nf3", "12... Nc6".
    public var currentNotation: String? {
        guard let step = currentStep else { return nil }
        let before = index == 1 ? startFen : steps[index - 2].fenAfter
        let number = before.split(separator: " ").last ?? "1"
        return "\(number)\(before.sideToMove == .white ? "." : "...") \(step.san)"
    }

    /// "12. Nf3 Nc6 13. d4" style text for the whole line, starting from the
    /// move number and side in `startFen`.
    public var notation: String {
        let fields = startFen.split(separator: " ")
        var number = fields.count > 5 ? Int(fields[5]) ?? 1 : 1
        var whiteToMove = fields.count > 1 ? fields[1] == "w" : true
        var parts: [String] = []
        for (i, step) in steps.enumerated() {
            if whiteToMove {
                parts.append("\(number). \(step.san)")
            } else if i == 0 {
                parts.append("\(number)... \(step.san)")
            } else {
                parts.append(step.san)
            }
            if !whiteToMove { number += 1 }
            whiteToMove.toggle()
        }
        return parts.joined(separator: " ")
    }
}
