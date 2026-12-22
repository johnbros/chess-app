import AVFoundation
import SwiftUI
import Testing
import ChessCoachKit
@testable import ChessCoachUI

// Puts a board in a real window, plays moves on it, and listens for what it
// asks the speaker and the vibration motor for.

@MainActor
@Suite(.serialized)
struct BoardFeedbackTests {
    /// 1. e4 d5 2. exd5 Qxd5 3. Nc3 Qe5+, ending in check.
    @MainActor @Observable
    final class Game {
        var line: BoardPlayback
        init() throws {
            line = try BoardPlayback.line(
                from: "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1",
                moves: ["e4", "d5", "exd5", "Qxd5", "Nc3", "Qe5+"]
            )
        }
    }

    @MainActor
    final class Heard {
        var sounds: [MoveFeedback] = []
        var vibrations: [MoveFeedback] = []
        var feedback: BoardFeedback {
            BoardFeedback(sound: { self.sounds.append($0) }, vibrate: { self.vibrations.append($0) })
        }
    }

    struct GameBoard: View {
        let game: Game
        var small = false
        var body: some View {
            if small {
                MiniBoard(fen: game.line.fen, flipped: false, lastMove: game.line.lastMove)
            } else {
                BoardView(
                    board: try? boardState(fen: game.line.fen), lastMove: game.line.lastMove, animatesLastMove: true
                )
            }
        }
    }

    /// Settings of this test's own, so it neither reads nor changes real ones.
    private func settings() throws -> UserDefaults {
        try #require(UserDefaults(suiteName: "feedback-\(UUID().uuidString)"))
    }

    private func change(_ game: Game, on screen: LiveScreen, _ change: (inout BoardPlayback) -> Void) async throws {
        change(&game.line)
        try await screen.settle(.milliseconds(300))
    }

    /// Steps forward and waits for the move to be noticed, on a busy machine too.
    private func step(_ game: Game, on screen: LiveScreen, until noticed: () -> Bool) async throws {
        try await change(game, on: screen) { $0.stepForward() }
        for _ in 0..<100 where !noticed() { try await screen.settle(.milliseconds(50)) }
        // A slow machine can notice it only now, and a move within 120 ms of
        // that is quiet on purpose: let it pass before the next.
        try await screen.settle(.milliseconds(200))
    }

    @Test func movesAreHeardAndFelt() async throws {
        await ScreenshotTurn.begin()
        defer { ScreenshotTurn.end() }
        let game = try Game(), heard = Heard(), settings = try settings()
        let screen = LiveScreen(
            GameBoard(game: game).environment(\.boardFeedback, heard.feedback).defaultAppStorage(settings)
        )
        defer { screen.close() }
        try await screen.settle()
        #expect(heard.sounds.isEmpty && heard.vibrations.isEmpty, "a board that opens is quiet")

        for n in 1...6 { try await step(game, on: screen) { heard.sounds.count == n } }
        let played: [MoveFeedback] = [.move, .move, .capture, .capture, .move, .check]
        #expect(heard.sounds == played)
        #expect(heard.vibrations == played)

        // Back to the start nothing slides, so nothing's heard.
        try await change(game, on: screen) { $0.goToStart() }
        #expect(heard.sounds == played)

        // Each switch turns off its own.
        settings.set(false, forKey: ChessSettings.soundKey)
        try await step(game, on: screen) { heard.vibrations.count == 7 }
        #expect(heard.sounds == played)
        #expect(heard.vibrations == played + [.move])
        settings.set(true, forKey: ChessSettings.soundKey)
        settings.set(false, forKey: ChessSettings.vibrationKey)
        try await step(game, on: screen) { heard.sounds.count == 7 }
        #expect(heard.sounds == played + [.move])
        #expect(heard.vibrations == played + [.move])
    }

    /// Dragging along the chart races through the game.
    @Test func racingThroughAGameIsQuiet() async throws {
        await ScreenshotTurn.begin()
        defer { ScreenshotTurn.end() }
        let game = try Game(), heard = Heard()
        let screen = LiveScreen(
            GameBoard(game: game).environment(\.boardFeedback, heard.feedback).defaultAppStorage(try settings())
        )
        defer { screen.close() }
        try await screen.settle()
        for _ in 0..<6 {
            game.line.stepForward()
            try await screen.settle(.milliseconds(20))
        }
        try await screen.settle(.milliseconds(300))
        #expect(heard.sounds.count < 6 && heard.vibrations.count == heard.sounds.count)
    }

    @Test func boardsInListsAreQuiet() async throws {
        await ScreenshotTurn.begin()
        defer { ScreenshotTurn.end() }
        let game = try Game(), heard = Heard()
        let screen = LiveScreen(
            GameBoard(game: game, small: true)
                .environment(\.boardFeedback, heard.feedback).defaultAppStorage(try settings())
        )
        defer { screen.close() }
        try await screen.settle()
        for _ in 0..<3 { try await change(game, on: screen) { $0.stepForward() } }
        #expect(heard.sounds.isEmpty && heard.vibrations.isEmpty)
    }

    @Test(arguments: MoveFeedback.allCases) func everySoundLoads(_ move: MoveFeedback) throws {
        let url = try #require(BoardSounds.url(for: move), "\(move).wav is in the bundle")
        let player = try AVAudioPlayer(contentsOf: url)
        #expect(player.duration > 0.1 && player.duration < 0.5)
    }

    #if os(iOS)
    /// Ambient is what keeps to the silent switch and leaves music playing.
    @Test func leavesMusicAndTheSilentSwitchAlone() async {
        await BoardSounds.shared.play(.move)
        #expect(AVAudioSession.sharedInstance().category == .ambient)
    }
    #endif
}
