import Foundation
import SwiftUI
import Testing
import ChessCoachKit
@testable import ChessCoachUI

// Renders the play screens and the game list to PNGs, from real games
// against the bot at a low depth and a hand-written chess.com fixture (no
// network). Runs only when SCREENSHOT_DIR is set, like Screenshots.swift.

@MainActor
@Suite(.enabled(if: screenshotDir != nil && netPath != nil, "set SCREENSHOT_DIR and fetch the network"), .serialized)
struct PlayScreenshots {
    @Test func playScreens() async throws {
        // One screenshot suite at a time: each runs its own engine, and on a
        // CI simulator two at once are slow enough to run out the clock.
        await ScreenshotTurn.begin()
        defer { ScreenshotTurn.end() }

        let dir = try #require(screenshotDir, "SCREENSHOT_DIR is set")
        try FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)

        let maia = repoRoot.appending(path: "nets")
        let service = try await CoachService.start(
            networkPath: netPath, threads: 2, hashMegabytes: 64,
            humanPlayersFolder: maia.path
        )
        try #require(
            service.humanPlayers != nil,
            "no Maia networks in \(maia.path): fetch them with scripts/fetch-maia.sh"
        )

        // The games live in a folder of their own under the temporary
        // folder (the simulator's is inside the test host's container).
        let folder = FileManager.default.temporaryDirectory
            .appending(path: "play-shots-\(UUID().uuidString)", directoryHint: .isDirectory)
        try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: folder) }
        let library = try GameLibrary.open(folder: folder.path)
        let defaults = try #require(
            UserDefaults(suiteName: "play-shots-\(UUID().uuidString)"), "a UserDefaults suite of its own"
        )
        let skill = SkillStore(url: nil)
        skill.setSeed(750, source: "chess.com rapid")

        var shallow = playReviewOptions()
        shallow.limits = SearchLimits(depth: 8, nodes: nil, movetimeMs: nil)
        shallow.deepen = SearchLimits(depth: 10, nodes: nil, movetimeMs: nil)
        func makeModel() -> PlayModel {
            let m = PlayModel(
                library: library, skill: skill, service: service, explainer: TemplateExplainer(),
                hintWriter: TemplateHintWriter(), defaults: defaults
            )
            m.reviewOptions = shallow
            m.minimumThinking = .zero
            return m
        }

        // Games brought in from chess.com, from a fixture.
        let games = GamesModel(
            library: library, skill: skill,
            importer: ChessComImporter(fetcher: ShotFetcher()),
            explainer: TemplateExplainer(), defaults: defaults
        )
        games.username = "TestPlayer"
        await games.importFromChessCom()
        #expect(games.games.count == 3, "the fixture's three games imported: \(games.importPhase)")

        // A finished game: a few moves, then resign, and its review.
        let finished = makeModel()
        finished.sideChoice = .white
        finished.chosenLevel = 800
        finished.startNewGame()
        try await until("the first game starts", model: finished) { finished.phase == .playing }
        try await play(["e2e4", "d1h5", "f1c4", "h5f7", "g1f3", "b1c3"], on: finished)
        finished.resign()
        try await until("the resigned game's review", model: finished) { finished.phase == .reviewed }
        // Recording runs every Maia network on each of the player's moves,
        // which is slow on a CI simulator. Not worth failing the screenshots
        // for: the review screen just lacks "Added to your level".
        do {
            try await until("the game counts toward the level", seconds: 300, model: finished) { finished.recorded }
        } catch {
            Issue.record("\(error)")
        }
        if let review = finished.review {
            for _ in 0..<200 where review.moments.contains(where: { review.explanation(for: $0) == nil }) {
                try await Task.sleep(for: .milliseconds(50))
            }
            #if os(macOS)
            review.selectedMomentID = review.moments.first?.id
            #endif
        } else {
            Issue.record("the finished game has no review: \(describe(finished))")
        }

        // A game in progress, as Black, with a piece picked up. It takes
        // whatever's on offer, so the strips show taken pieces and the move
        // list fills up; if that ends the game (a mate either way), it
        // tries again, and the last try plays just three quiet moves.
        var playing = makeModel()
        for attempt in 1...3 {
            if attempt > 1 { playing.disappeared(); playing = makeModel() }
            playing.sideChoice = .black
            playing.chosenLevel = nil
            playing.startNewGame()
            try await until("game \(attempt) starts", model: playing) { playing.phase == .playing }
            try await until("the bot's first move as White", model: playing) { playing.isPlayersTurn }
            if attempt < 3 {
                try await play(["e7e5", "b8c6", "g8f6", "f8c5", "d7d6", "c8g4", "e8g8"], on: playing, takes: true)
            } else {
                try await play(["e7e5", "b8c6", "g8f6"], on: playing)
            }
            if !playing.isOver { break }
            print("The game in progress ended (\(playing.status)) after \(playing.moves.count) moves; trying again")
        }
        if let from = playing.movable.sorted().first(where: { $0.name == "f8" }) ?? playing.movable.sorted().first {
            playing.tap(from)
        }

        // The setup screen, offering that game back.
        let setup = makeModel()
        #expect(setup.resumable != nil, "the game in progress is offered back: \(library.list().map(\.id))")
        games.refresh()

        // The import sheet after an import, into a library of its own so
        // the games come in as new.
        let other = folder.appending(path: "import", directoryHint: .isDirectory)
        let sheet = GamesModel(
            library: try GameLibrary.open(folder: other.path), skill: skill,
            importer: ChessComImporter(fetcher: ShotFetcher()),
            explainer: TemplateExplainer(), defaults: defaults
        )
        await sheet.importFromChessCom()
        #expect(sheet.importPhase != .idle && sheet.importPhase != .importing, "the sheet's import ran: \(sheet.importPhase)")

        // Mac screenshots are lagoon-play-mac-*, iPhone ones lagoon-play-*.
        let theme = ChessTheme.lagoon
        #if os(macOS)
        let size = CGSize(width: 1280, height: 860)
        let prefix = "lagoon-play-mac"
        #else
        let size = CGSize(width: 393, height: 852)
        let prefix = "lagoon-play"
        #endif
        for dark in [false, true] {
            let suffix = dark ? "-dark" : ""
            try await save(
                NavigationStack { PlayScreen(model: setup).hidingPhoneBar() }
                    .environment(\.chessTheme, theme).environment(\.animatesMoves, false),
                size: size, dark: dark, as: "\(prefix)-1-setup\(suffix)", in: dir
            )
            try await save(
                NavigationStack { PlayScreen(model: playing).hidingPhoneBar() }
                    .environment(\.chessTheme, theme).environment(\.animatesMoves, false),
                size: size, dark: dark, as: "\(prefix)-2-game\(suffix)", in: dir
            )
            #if os(iOS)
            // The phone turned sideways: the board fits the height, the
            // moves sit beside it.
            try await save(
                NavigationStack { PlayScreen(model: playing).hidingPhoneBar() }
                    .environment(\.chessTheme, theme).environment(\.animatesMoves, false),
                size: CGSize(width: size.height, height: size.width), dark: dark,
                as: "\(prefix)-2-game-sideways\(suffix)", in: dir, safeArea: sidewaysSafeArea
            )
            #endif
            try await save(
                NavigationStack { PlayScreen(model: finished).hidingPhoneBar() }
                    .environment(\.chessTheme, theme).environment(\.animatesMoves, false),
                size: size, dark: dark, as: "\(prefix)-3-review\(suffix)", in: dir
            )
            try await save(
                NavigationStack { GamesScreen(model: games, onResume: {}) }
                    .environment(\.chessTheme, theme).environment(\.animatesMoves, false),
                size: size, dark: dark, as: "\(prefix)-4-games\(suffix)", in: dir
            )
            try await save(
                ChessComImportSheet(model: sheet)
                    .environment(\.chessTheme, theme).environment(\.animatesMoves, false),
                size: size, dark: dark, as: "\(prefix)-5-import\(suffix)", in: dir
            )
        }
        // The same game with a hint up, after both taps: what the bot is
        // up to, where to look, and those squares marked on the board.
        if let selected = playing.selected { playing.tap(selected) }
        playing.askHint()
        try await until("the hint", model: playing) { !playing.hintLoading }
        #expect(playing.hint != nil, "a hint came: \(describe(playing))")
        if playing.canAskHint { playing.askHint() }
        for dark in [false, true] {
            let suffix = dark ? "-dark" : ""
            try await save(
                NavigationStack { PlayScreen(model: playing).hidingPhoneBar() }
                    .environment(\.chessTheme, theme).environment(\.animatesMoves, false),
                size: size, dark: dark, as: "\(prefix)-2b-hint\(suffix)", in: dir
            )
            #if os(iOS)
            try await save(
                NavigationStack { PlayScreen(model: playing).hidingPhoneBar() }
                    .environment(\.chessTheme, theme).environment(\.animatesMoves, false),
                size: CGSize(width: size.height, height: size.width), dark: dark,
                as: "\(prefix)-2b-hint-sideways\(suffix)", in: dir, safeArea: sidewaysSafeArea
            )
            #endif
        }
        // The whole app on the same games: Home with the unfinished game
        // offered back, and the Learn tab inside the app's tabs or sidebar.
        let app = CoachAppModel(
            skill: skill, library: library,
            learnProgress: LearnProgressStore(url: nil),
            practiceHistory: PracticeHistoryStore(url: nil),
            importer: ChessComImporter(fetcher: ShotFetcher()),
            explainer: TemplateExplainer(), defaults: defaults,
            makeService: { throw CancellationError() }
        )
        #expect(app.play.resumable != nil, "Home offers the unfinished game back")
        // The app view takes its look from the stored setting.
        let storedTheme = UserDefaults.standard.string(forKey: ChessSettings.themeKey)
        UserDefaults.standard.set(theme.id, forKey: ChessSettings.themeKey)
        defer { UserDefaults.standard.set(storedTheme, forKey: ChessSettings.themeKey) }
        for dark in [false, true] {
            let suffix = dark ? "-dark" : ""
            // Home on its own: on the iOS simulator a snapshot of the whole
            // tab view comes out blank, so the tabs are shot on the Mac only.
            try await save(
                NavigationStack { HomeScreen(model: app) }
                    .environment(\.chessTheme, theme).tint(theme.accent)
                    .environment(\.animatesMoves, false),
                size: size, dark: dark, as: "\(prefix)-6-home\(suffix)", in: dir
            )
            #if os(macOS)
            app.section = .learn
            try await save(
                CoachAppView(model: app).environment(\.animatesMoves, false),
                size: size, dark: dark, as: "\(prefix)-7-learn-tab\(suffix)", in: dir, settle: .seconds(3)
            )
            #endif
        }
        for name in ["1-setup", "2-game", "2b-hint", "3-review", "4-games", "5-import", "6-home"] {
            let file = dir.appending(path: "\(prefix)-\(name).png")
            #expect(FileManager.default.fileExists(atPath: file.path), "\(file.lastPathComponent) was written")
        }
        // Showing the screens may have started engine work again; stop it
        // before the folder goes.
        playing.disappeared()
        finished.disappeared()
        setup.disappeared()
        try? await Task.sleep(for: .milliseconds(500))
    }

    /// Plays each move in turn when it's legal (else the first legal move),
    /// waiting for the bot's reply after each. With `takes`, a move that
    /// takes a piece comes first, the most valuable piece first.
    private func play(_ moves: [String], on model: PlayModel, takes: Bool = false) async throws {
        for uci in moves {
            try await until("the player's turn before \(uci)", model: model) { model.isPlayersTurn || model.isOver }
            if model.isOver { return }
            let move = (takes ? capture(on: model) : nil)
                ?? model.legalMoves.first { $0.uci == uci } ?? model.legalMoves.first
            guard let move else {
                Issue.record("no legal move for the player: \(describe(model))")
                return
            }
            let before = model.state?.plies ?? 0
            model.play(move)
            try await until("the bot's reply to \(move.uci)", model: model) {
                (model.state?.plies ?? 0) >= before + 2 || model.isOver
            }
        }
        try await until("the bot stops thinking", model: model) { !model.botThinking }
    }

    /// The legal move that takes the most valuable piece, if any.
    private func capture(on model: PlayModel) -> BoardMove? {
        let value: [PieceKind: Int] = [.pawn: 1, .knight: 3, .bishop: 3, .rook: 5, .queen: 9]
        let theirs = Dictionary(
            (model.board?.pieces ?? []).filter { $0.side != model.player }.map { ($0.square, $0.piece) },
            uniquingKeysWith: { a, _ in a }
        )
        return model.legalMoves
            .filter { theirs[$0.to] != nil && $0.promotion == nil }
            .max { (value[theirs[$0.to]!] ?? 0) < (value[theirs[$1.to]!] ?? 0) }
    }

    /// Waits for `done`, for at most `seconds`. Gives up at once, saying
    /// why, when the model's game failed or the bot couldn't move.
    private func until(
        _ what: String, seconds: Double = 300, model: PlayModel? = nil, _ done: () -> Bool
    ) async throws {
        let deadline = Date().addingTimeInterval(seconds)
        while !done() {
            if let model {
                if case .failed(let message) = model.phase {
                    throw ShotFailed(description: "waiting for \(what): the game failed: \(message)")
                }
                if model.botFailed {
                    throw ShotFailed(description: "waiting for \(what): \(describe(model))")
                }
            }
            if Date() > deadline {
                let detail = model.map { describe($0) } ?? ""
                throw ShotFailed(description: "timed out after \(Int(seconds)) s waiting for \(what). \(detail)")
            }
            try await Task.sleep(for: .milliseconds(50))
        }
    }

    private func describe(_ model: PlayModel) -> String {
        "phase \(model.phase), status \"\(model.status)\", plies \(model.state?.plies ?? 0), "
            + "bot thinking \(model.botThinking), recorded \(model.recorded), notice \(model.notice ?? "none")"
    }
}

/// Why the screenshots stopped, in words that end up in the test log.
struct ShotFailed: Error, CustomStringConvertible {
    let description: String
}

extension View {
    /// Inline titles don't draw in a view snapshot, so phone screens are
    /// shown without their bar (as in Screenshots.swift).
    @ViewBuilder
    func hidingPhoneBar() -> some View {
        #if os(iOS)
        self.toolbar(.hidden, for: .navigationBar)
        #else
        self
        #endif
    }
}

/// chess.com's replies, written by hand in the shape its public API
/// documents, for a made-up player. Nothing is fetched.
struct ShotFetcher: HTTPFetching {
    func get(_ url: URL) async throws -> (Data, Int) {
        let base = "https://api.chess.com/pub/player/testplayer/games"
        let now = Date().timeIntervalSince1970
        func game(_ id: Int, _ white: (String, Int, String), _ black: (String, Int, String),
                  _ result: String, _ moves: String, _ time: String, daysAgo: Double) -> [String: Any] {
            [
                "url": "https://www.chess.com/game/live/\(id)",
                "pgn": "[Event \"Live Chess\"]\n[White \"\(white.0)\"]\n[Black \"\(black.0)\"]\n[Result \"\(result)\"]\n\n\(moves) \(result)\n",
                "end_time": Int(now - daysAgo * 86_400),
                "time_class": time,
                "rules": "chess",
                "white": ["username": white.0, "rating": white.1, "result": white.2],
                "black": ["username": black.0, "rating": black.1, "result": black.2],
            ]
        }
        let body: Any
        switch url.absoluteString {
        case "\(base)/archives":
            body = ["archives": ["\(base)/2026/11", "\(base)/2026/12"]]
        case "\(base)/2026/11":
            body = ["games": [
                game(3000000001, ("TestPlayer", 742, "checkmated"), ("rival_one", 768, "win"), "0-1",
                     "1. e4 e5 2. Nf3 Nc6 3. Bc4 Nd4 4. Nxe5 Qg5 5. Nxf7 Qxg2 6. Rf1 Qxe4+ 7. Be2 Nf3#",
                     "rapid", daysAgo: 9),
            ]]
        case "\(base)/2026/12":
            body = ["games": [
                game(3000000002, ("rival_two", 801, "win"), ("TestPlayer", 750, "resigned"), "1-0",
                     "1. d4 d5 2. c4 e6 3. Nc3 Nf6 4. Bg5 Be7 5. e3 O-O 6. Nf3 h6 7. Bh4 b6",
                     "blitz", daysAgo: 3),
                game(3000000003, ("TestPlayer", 755, "win"), ("rival_three", 731, "checkmated"), "1-0",
                     "1. e4 e5 2. Qh5 Nc6 3. Bc4 Nf6 4. Qxf7#",
                     "rapid", daysAgo: 1),
            ]]
        default:
            return (Data("{\"code\":0,\"message\":\"not found\"}".utf8), 404)
        }
        return (try JSONSerialization.data(withJSONObject: body), 200)
    }
}
