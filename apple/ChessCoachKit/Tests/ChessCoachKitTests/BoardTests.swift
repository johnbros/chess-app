import Foundation
import Testing
@testable import ChessCoachKit

let startFen = "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1"

/// Reads a PGN from samples/ at the repository root.
func sample(_ name: String) throws -> String {
    let root = URL(fileURLWithPath: #filePath)
        .deletingLastPathComponent()  // ChessCoachKitTests
        .deletingLastPathComponent()  // Tests
        .deletingLastPathComponent()  // ChessCoachKit
        .deletingLastPathComponent()  // apple
        .deletingLastPathComponent()  // repository root
    return try String(contentsOf: root.appending(path: "samples/\(name)"), encoding: .utf8)
}

@Suite struct SquareTests {
    @Test func parsesNames() {
        #expect(Square("a1") == Square(file: 0, rank: 0))
        #expect(Square("h8")?.name == "h8")
        #expect(Square("e4")?.isLight == true)
        #expect(Square("a1")?.isLight == false)
        #expect(Square("i1") == nil)
        #expect(Square("a9") == nil)
        #expect(Square("e") == nil)
        #expect(Square.all.count == 64)
    }

    @Test func movesFromUci() {
        let m = MoveSquares(uci: "e7e8q")
        #expect(m?.from == Square("e7"))
        #expect(m?.to == Square("e8"))
        #expect(MoveSquares(uci: "e2") == nil)
    }

    @Test func geometryFlips() {
        let white = BoardGeometry()
        #expect(white.square(row: 0, column: 0) == Square("a8"))
        #expect(white.square(row: 7, column: 7) == Square("h1"))
        #expect(white.bottomFiles == Array("abcdefgh"))
        #expect(white.leftRanks == [8, 7, 6, 5, 4, 3, 2, 1])

        let black = BoardGeometry(flipped: true)
        #expect(black.square(row: 0, column: 0) == Square("h1"))
        #expect(black.square(row: 7, column: 7) == Square("a8"))
        for sq in Square.all {
            #expect(black.square(row: black.row(of: sq), column: black.column(of: sq)) == sq)
            #expect(white.square(row: white.row(of: sq), column: white.column(of: sq)) == sq)
        }
    }
}

@Suite struct CoreBridgeTests {
    @Test func boardStateOfStart() throws {
        let state = try boardState(fen: startFen)
        #expect(state.pieces.count == 32)
        #expect(state.sideToMove == .white)
        #expect(!state.inCheck)
        #expect(try legalMoves(fen: startFen).count == 20)
    }

    @Test func badFenThrows() {
        #expect(throws: CoachError.self) { try boardState(fen: "not a position") }
    }

    @Test func playbackStepsThroughALine() throws {
        var line = try BoardPlayback.line(from: startFen, moves: ["e4", "e7e5", "Nf3", "Qxz9", "Nc6"])
        // Stops at the first illegal move.
        #expect(line.steps.map(\.san) == ["e4", "e5", "Nf3"])
        #expect(line.notation == "1. e4 e5 2. Nf3")
        #expect(line.isAtStart && line.fen == startFen && line.lastMove == nil)
        line.stepForward()
        #expect(line.lastMove == MoveSquares(uci: "e2e4"))
        line.goToEnd()
        #expect(line.isAtEnd && line.nextStep == nil)
        line.stepForward()
        #expect(line.index == 3)
        line.stepBack()
        #expect(line.currentStep?.san == "e5")
        #expect(line.currentNotation == "1... e5")
        line.stepForward()
        #expect(line.currentNotation == "2. Nf3")
        line.goToStart()
        #expect(line.currentNotation == nil)
    }

    @Test func notationFromBlackToMove() throws {
        let fen = "rnbqkbnr/pppppppp/8/8/4P3/8/PPPP1PPP/RNBQKBNR b KQkq - 0 1"
        let line = try BoardPlayback.line(from: fen, moves: ["e5", "Nf3"])
        #expect(line.notation == "1... e5 2. Nf3")
    }

    @Test func importsSamples() throws {
        let game = try importPgn(pgn: try sample("scholars-trap.pgn"))
        #expect(game.moves.map(\.san) == ["e4", "e5", "Qh5", "Nc6", "Bc4", "Nf6", "Qxf7#"])
        #expect(game.headers.whiteElo == 750)
        #expect(game.headers.title == "Sample White (750) vs Sample Black (760)")

        let many = importPgnGames(pgn: try sample("games.pgn"))
        #expect(many.games.count > 1)
        #expect(many.errors.isEmpty)
    }

    @Test func displayHelpers() {
        #expect(Verdict.blunder.symbol == "??")
        #expect(Verdict.blunder.isError && !Verdict.good.isError)
        #expect(Score.mate(moves: 1).winChance == 1)
        #expect(Side.white.other == .black)
    }
}

@Suite struct MaterialTests {
    @Test func startHasNothingTaken() throws {
        let m = Material(board: try boardState(fen: startFen))
        #expect(m.takenByWhite.isEmpty && m.takenByBlack.isEmpty)
        #expect(m.lead(of: .white) == nil && m.lead(of: .black) == nil)
    }

    @Test func countsTakenPiecesAndTheLead() throws {
        // White has taken a knight and a pawn, Black a pawn.
        let fen = "r1bqkb1r/pppp1ppp/5n2/8/4P3/8/PPP2PPP/RNBQKBNR b KQkq - 0 5"
        let m = Material(board: try boardState(fen: fen))
        #expect(m.takenByWhite == [.pawn, .knight])
        #expect(m.takenByBlack == [.pawn])
        #expect(m.lead(of: .white) == 3)
        #expect(m.lead(of: .black) == nil)
        #expect(m.taken(by: .black) == [.pawn])
    }

    @Test func aPromotedPawnIsNotANegativeCapture() throws {
        // White promoted to a second queen; Black lost its queen.
        let fen = "4k3/8/8/8/8/8/PPPPPPP1/QN1QKBNR w K - 0 40"
        let m = Material(board: try boardState(fen: fen))
        #expect(m.takenByBlack == [.pawn, .bishop, .rook])
        #expect(!m.takenByBlack.contains(.queen))
    }
}
