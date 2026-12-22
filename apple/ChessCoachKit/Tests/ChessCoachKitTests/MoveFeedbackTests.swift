import Foundation
import Testing
@testable import ChessCoachKit

@Suite struct MoveFeedbackTests {
    /// The feedback for playing `move` from `fen`.
    private func playing(_ move: String, from fen: String) throws -> MoveFeedback? {
        let line = try BoardPlayback.line(from: fen, moves: [move])
        #expect(line.steps.count == 1, "\(move) is legal")
        return MoveFeedback(
            from: try boardState(fen: fen), to: try boardState(fen: line.steps[0].fenAfter), sliding: nil
        )
    }

    @Test(arguments: [
        ("e2e4", startFen, MoveFeedback.move),
        // Castling moves two pieces.
        ("e1g1", "r3k2r/8/8/8/8/8/8/R3K2R w KQkq - 0 1", .move),
        ("e8c8", "r3k2r/8/8/8/8/8/8/R3K2R b KQkq - 0 1", .move),
        ("e4d5", "4k3/8/8/3p4/4P3/8/8/4K3 w - - 0 1", .capture),
        // En passant: the pawn taken isn't on the square moved to.
        ("e5d6", "4k3/8/8/3pP3/8/8/8/4K3 w - d6 0 1", .capture),
        // Promoting, quietly and by taking.
        ("a7a8n", "8/P3k3/8/8/8/8/8/4K3 w - - 0 1", .move),
        ("a7b8n", "1r6/P3k3/8/8/8/8/8/4K3 w - - 0 1", .capture),
        ("a1a8", "4k3/8/8/8/8/8/8/R3K3 w - - 0 1", .check),
        // A capture that checks is a check.
        ("a1a8", "r3k3/8/8/8/8/8/8/R3K3 w - - 0 1", .check),
    ])
    func oneMove(_ move: String, _ fen: String, _ expected: MoveFeedback) throws {
        #expect(try playing(move, from: fen) == expected)
    }

    @Test func silentUnlessAPieceMoves() throws {
        let start = try boardState(fen: startFen)
        #expect(MoveFeedback(from: nil, to: start, sliding: .move) == nil)
        #expect(MoveFeedback(from: start, to: nil, sliding: .move) == nil)
        #expect(MoveFeedback(from: start, to: start, sliding: .move) == nil)
        // The same pieces with other counters: nothing moved.
        let recounted = try boardState(fen: startFen.replacingOccurrences(of: " 0 1", with: " 3 9"))
        #expect(MoveFeedback(from: start, to: recounted, sliding: .move) == nil)
        // Another position altogether, put up without a slide.
        let other = try boardState(fen: "4k3/8/8/3p4/4P3/8/8/4K3 w - - 0 1")
        #expect(MoveFeedback(from: start, to: other, sliding: nil) == nil)
    }

    /// Back a move, or a jump: a piece slides in, and it sounds like the move it shows.
    @Test func steppingBackAndJumping() throws {
        var line = try BoardPlayback.line(from: startFen, moves: ["e4", "d5", "exd5", "Qxd5", "Nc3"])
        func board(_ index: Int) throws -> BoardState {
            line.go(to: index)
            return try boardState(fen: line.fen)
        }
        let boards = try (0...5).map(board)
        #expect((1...5).map { MoveFeedback(from: boards[$0 - 1], to: boards[$0], sliding: .move) }
            == [.move, .move, .capture, .capture, .move])
        #expect(MoveFeedback(from: boards[4], to: boards[3], sliding: .move) == .move)
        #expect(MoveFeedback(from: boards[0], to: boards[5], sliding: .move) == .move)
        #expect(MoveFeedback(from: boards[0], to: boards[5], sliding: nil) == nil)
        // A jump to a capture, which the board can only know from the line.
        #expect(MoveFeedback(from: boards[5], to: boards[4], sliding: .capture) == .capture)
        #expect((1...5).filter { line.go(to: $0); return line.lastMoveTakes } == [3, 4])
        #expect(MoveFeedback(from: boards[1], to: boards[0], sliding: nil) == nil)
    }
}
