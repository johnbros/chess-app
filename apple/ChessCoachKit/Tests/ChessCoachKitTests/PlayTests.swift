import Foundation
import Testing
@testable import ChessCoachKit
#if canImport(FoundationNetworking)
import FoundationNetworking
#endif

/// A fresh library in a temporary folder.
func tempLibrary() throws -> (GameLibrary, URL) {
    let folder = FileManager.default.temporaryDirectory.appending(path: "games-\(UUID().uuidString)")
    return (try GameLibrary.open(folder: folder.path), folder)
}

/// Waits until `done` is true, checking every 50 ms, for at most `seconds`.
@MainActor
func waitUntil(seconds: Double = 120, _ done: () -> Bool) async throws {
    let deadline = Date().addingTimeInterval(seconds)
    while !done() {
        if Date() > deadline { throw WaitTimedOut() }
        try await Task.sleep(for: .milliseconds(50))
    }
}

struct WaitTimedOut: Error {}

/// Answers chess.com's addresses from fixtures, as chess.com documents its
/// replies; nothing is fetched.
struct FixtureFetcher: HTTPFetching {
    var replies: [String: (String, Int)]
    var failure: URLError.Code?

    func get(_ url: URL) async throws -> (Data, Int) {
        if let failure { throw URLError(failure) }
        guard let (body, status) = replies[url.absoluteString] else {
            return (Data("{\"code\":0,\"message\":\"not found\"}".utf8), 404)
        }
        return (Data(body.utf8), status)
    }
}

enum ChessComFixtures {
    static let archivesURL = "https://api.chess.com/pub/player/testplayer/games/archives"
    static let archives = """
    {"archives": [
      "https://api.chess.com/pub/player/testplayer/games/2026/10",
      "https://api.chess.com/pub/player/testplayer/games/2026/11",
      "https://api.chess.com/pub/player/testplayer/games/2026/12"
    ]}
    """
    static let november = """
    {"games": [{
      "url": "https://www.chess.com/game/live/2000000001",
      "pgn": "[Event \\"Live Chess\\"]\\n[White \\"TestPlayer\\"]\\n[Black \\"rival_one\\"]\\n[Result \\"1-0\\"]\\n\\n1. e4 e5 2. Qh5 Nc6 3. Bc4 Nf6 4. Qxf7# 1-0\\n",
      "end_time": 1764000000, "time_class": "rapid", "rules": "chess",
      "white": {"rating": 760, "result": "win", "username": "TestPlayer"},
      "black": {"rating": 744, "result": "checkmated", "username": "rival_one"}
    }]}
    """
    static let december = """
    {"games": [{
      "url": "https://www.chess.com/game/live/2000000002",
      "pgn": "[Event \\"Live Chess\\"]\\n[White \\"rival_two\\"]\\n[Black \\"testplayer\\"]\\n[Result \\"1-0\\"]\\n\\n1. d4 d5 2. c4 1-0\\n",
      "end_time": 1765500000, "time_class": "blitz", "rules": "chess",
      "white": {"rating": 801, "result": "win", "username": "rival_two"},
      "black": {"rating": 770, "result": "resigned", "username": "testplayer"}
    }, {
      "url": "https://www.chess.com/game/live/2000000003",
      "pgn": "[Event \\"Chess960\\"]\\n\\n1. e4 *\\n",
      "end_time": 1765600000, "time_class": "blitz", "rules": "chess960",
      "white": {"rating": 801, "result": "win", "username": "rival_two"},
      "black": {"rating": 770, "result": "resigned", "username": "testplayer"}
    }]}
    """
    static var replies: [String: (String, Int)] {
        [
            archivesURL: (archives, 200),
            "https://api.chess.com/pub/player/testplayer/games/2026/11": (november, 200),
            "https://api.chess.com/pub/player/testplayer/games/2026/12": (december, 200),
        ]
    }
}

struct PlayWordsTests {
    @Test func gamesInPlainWords() {
        #expect(PlayWords.level(786) == "about 790")
        #expect(PlayWords.moves(plies: 1) == "1 move")
        #expect(PlayWords.moves(plies: 68) == "34 moves")
        #expect(PlayWords.result(.drew) == "Draw")
        #expect(PlayWords.result(nil) == "Unfinished")
        #expect(PlayWords.ending(.checkmate, result: .won) == "You checkmated them")
        #expect(PlayWords.ending(.resigned, result: .lost) == "You resigned")
        #expect(PlayWords.headline(GameOver(reason: .checkmate, winner: .black), player: .black) == "You won!")
        #expect(PlayWords.headline(GameOver(reason: .repetition, winner: nil), player: .white) == "It's a draw")
        #expect(PlayWords.timeClass("rapid") == "Rapid")

        let now = Date(timeIntervalSince1970: 1_765_900_000)
        #expect(PlayWords.date(1_765_900_000 - 60, now: now) == "Today")
        #expect(PlayWords.date(1_765_900_000 - 86_400, now: now) == "Yesterday")
    }
}

@MainActor
struct ChessComImportTests {
    func model(_ fetcher: FixtureFetcher) throws -> (GamesModel, URL, UserDefaults) {
        let (library, folder) = try tempLibrary()
        let defaults = UserDefaults(suiteName: "play-tests-\(UUID().uuidString)")!
        let model = GamesModel(library: library, importer: ChessComImporter(fetcher: fetcher), defaults: defaults)
        return (model, folder, defaults)
    }

    @Test func importsTheNewestTwoMonthsOnce() async throws {
        let (model, folder, defaults) = try model(FixtureFetcher(replies: ChessComFixtures.replies))
        defer { try? FileManager.default.removeItem(at: folder) }
        #expect(model.games.isEmpty)
        #expect(!model.canImport)
        model.username = " TestPlayer "
        #expect(model.canImport)
        await model.importFromChessCom()
        #expect(model.importPhase == .done(ChessComImport(added: 2, alreadyHad: 0, notStandard: 1, unreadable: 0, tooOld: 0)))
        #expect(model.games.map(\.id) == ["chesscom-live-2000000002", "chesscom-live-2000000001"])
        let lost = model.games[0]
        #expect(lost.player == .black)
        #expect(lost.result == .lost)
        #expect(PlayWords.opponent(lost) == "rival_two (801)")
        #expect(PlayWords.ending(lost.end, result: lost.result) == "You resigned")
        #expect(defaults.string(forKey: GamesModel.usernameKey) == "TestPlayer")
        #expect(GamesModel.importWords(ChessComImport(added: 2, alreadyHad: 0, notStandard: 1, unreadable: 0, tooOld: 0))
            == "Added 2 games from chess.com. Left out 1 game of other kinds of chess.")

        await model.importFromChessCom()
        #expect(model.importPhase == .done(ChessComImport(added: 0, alreadyHad: 2, notStandard: 1, unreadable: 0, tooOld: 0)))
        #expect(model.games.count == 2)

        model.delete(model.games[1])
        #expect(model.games.count == 1)

        // The username is remembered.
        let again = GamesModel(library: model.library, defaults: defaults)
        #expect(again.username == "TestPlayer")
    }

    @Test func friendlyErrors() async throws {
        let (missing, f1, _) = try model(FixtureFetcher(replies: [:]))
        defer { try? FileManager.default.removeItem(at: f1) }
        missing.username = "nobody_here"
        await missing.importFromChessCom()
        #expect(missing.importPhase == .failed("No chess.com player called nobody_here."))

        let (offline, f2, _) = try model(FixtureFetcher(replies: [:], failure: .notConnectedToInternet))
        defer { try? FileManager.default.removeItem(at: f2) }
        offline.username = "testplayer"
        await offline.importFromChessCom()
        #expect(offline.importPhase == .failed(ChessComImportError.offline.message))

        let (garbled, f3, _) = try model(FixtureFetcher(replies: [ChessComFixtures.archivesURL: ("<html>", 200)]))
        defer { try? FileManager.default.removeItem(at: f3) }
        garbled.username = "testplayer"
        await garbled.importFromChessCom()
        #expect(garbled.importPhase == .failed(ChessComImportError.badReply.message))

        let (bad, f4, _) = try model(FixtureFetcher(replies: [:]))
        defer { try? FileManager.default.removeItem(at: f4) }
        bad.username = "a/b"
        #expect(!bad.canImport)
        await bad.importFromChessCom()
        #expect(bad.importPhase == .failed(ChessComImportError.badUsername.message))
    }
}

/// A real game against the bot. Needs Stockfish's and Maia's networks in nets/.
@MainActor
@Suite(.enabled(if: networkPath != nil && HumanPlayersLocator.find() != nil, "needs the networks in nets/"), .serialized)
struct PlayModelTests {
    @Test func playSaveResumeResignAndReview() async throws {
        let service = try await CoachService.start(networkPath: networkPath, threads: 1, hashMegabytes: 16)
        let (library, folder) = try tempLibrary()
        defer { try? FileManager.default.removeItem(at: folder) }
        let defaults = UserDefaults(suiteName: "play-tests-\(UUID().uuidString)")!
        let skill = SkillStore(url: nil)
        skill.setSeed(750, source: "test")
        var shallow = playReviewOptions()
        shallow.limits = SearchLimits(depth: 6, nodes: nil, movetimeMs: nil)
        shallow.deepen = nil

        func makeModel() -> PlayModel {
            let m = PlayModel(library: library, skill: skill, service: service, explainer: TemplateExplainer(), defaults: defaults)
            m.reviewOptions = shallow
            m.minimumThinking = .zero
            return m
        }

        let model = makeModel()
        #expect(model.resumable == nil)
        #expect(model.playerLevelWords?.hasPrefix("about ") == true)
        #expect((400...1900).contains(model.matchedLevel))
        model.sideChoice = .white
        model.chosenLevel = 800
        model.startNewGame()
        try await waitUntil { model.phase == .playing }
        #expect(model.isPlayersTurn)
        #expect(model.opponentWords == "Bot, about 800")
        #expect(!model.flipped)

        // Tap the e-pawn, then e4.
        model.tap(Square("e2")!)
        #expect(model.targets == [Square("e3")!, Square("e4")!])
        model.tap(Square("e4")!)
        #expect(model.state?.plies == 1)
        try await waitUntil { model.state?.plies == 2 && !model.botThinking }
        #expect(model.isPlayersTurn)
        #expect(model.lastMove != nil)
        let position = model.state?.fen
        model.disappeared()

        // Closed mid-game: a new screen offers it back, as it was.
        let again = makeModel()
        let offered = try #require(again.resumable)
        #expect(offered.plies == 2)
        #expect(offered.botLevel == 800)
        #expect(offered.fen == position)
        let games = GamesModel(library: library, skill: skill, defaults: defaults)
        #expect(games.unfinished?.id == offered.id)
        again.resume()
        try await waitUntil { again.phase == .playing }
        #expect(again.state?.fen == position)

        again.resign()
        #expect(again.isOver)
        #expect(again.status == "The bot won")
        try await waitUntil { again.phase == .reviewed }
        let review = try #require(again.review)
        #expect(review.review?.moves.count == 2)
        try await waitUntil { again.recorded }
        #expect(skill.summary.games == 1)
        #expect(skill.summary.ratedResults == 1)

        // In the list: finished, reviewed, recorded; reopening is instant.
        games.refresh()
        let row = try #require(games.games.first)
        #expect(row.result == .lost)
        #expect(row.end == .resigned)
        #expect(row.hasReview)
        #expect(row.recorded)
        #expect(PlayWords.opponent(row) == "Bot, about 800")
        let opened = games.open(row)
        opened.load()
        try await waitUntil(seconds: 10) { opened.phase == .ready }
        #expect(opened.review?.review?.moves.count == 2)
        #expect(skill.summary.games == 1, "not recorded twice")

        // A new game when none is unfinished, then another that ends it.
        again.backToSetup()
        #expect(again.phase == .setup)
        #expect(again.resumable == nil)
        again.startNewGame()
        try await waitUntil { again.phase == .playing }
        again.disappeared()
        let third = makeModel()
        #expect(third.resumable != nil)
        third.startNewGame()
        try await waitUntil { third.phase == .playing }
        third.disappeared()
        let list = library.list()
        #expect(list.filter { !$0.isFinished }.count == 1)
        #expect(list.filter { $0.end == .resigned }.count == 2)
        // The second game was ended by the third: it isn't brought back.
        again.appeared()
        #expect(again.phase == .setup)
    }

    /// "Play again" as Black while the last game is still being recorded:
    /// the bot still opens the new game, and the old game's recording
    /// doesn't mark the new one.
    @Test func playAgainWhileTheLastGameIsBeingRecorded() async throws {
        let service = try await CoachService.start(networkPath: networkPath, threads: 1, hashMegabytes: 16)
        let (library, folder) = try tempLibrary()
        defer { try? FileManager.default.removeItem(at: folder) }
        let defaults = UserDefaults(suiteName: "play-tests-\(UUID().uuidString)")!
        let skill = SkillStore(url: nil)
        skill.setSeed(750, source: "test")
        let model = PlayModel(library: library, skill: skill, service: service, explainer: TemplateExplainer(), defaults: defaults)
        var shallow = playReviewOptions()
        shallow.limits = SearchLimits(depth: 6, nodes: nil, movetimeMs: nil)
        shallow.deepen = nil
        model.reviewOptions = shallow
        model.minimumThinking = .zero
        let gate = Gate()
        model.beforeRecord = { await gate.wait() }

        model.sideChoice = .white
        model.chosenLevel = 800
        model.startNewGame()
        try await waitUntil { model.phase == .playing }
        model.tap(Square("e2")!)
        model.tap(Square("e4")!)
        try await waitUntil { model.state?.plies == 2 && model.isPlayersTurn }
        model.resign()
        try await waitUntil { model.phase == .reviewed }
        // The first game's engine work is now held inside its recording.
        try await waitUntil(seconds: 30) { gate.waiting }
        model.beforeRecord = nil

        model.backToSetup()
        model.sideChoice = .black
        model.startNewGame()
        try await waitUntil { model.phase == .playing }
        try await waitUntil(seconds: 60) { model.state?.plies == 1 && model.isPlayersTurn }
        #expect(model.status == "Your move", "the bot opened the new game")

        gate.open()
        try await waitUntil(seconds: 60) { skill.summary.games == 1 }
        try await Task.sleep(for: .milliseconds(500))
        #expect(model.phase == .playing, "the old game's work left the new game's phase alone")
        #expect(!model.recorded, "the old game's recording didn't mark the new game")
        #expect(model.state?.over == nil)
        #expect(library.list().filter { $0.recorded }.count == 1)
        model.disappeared()
    }
}

/// Holds an async caller until `open()`.
@MainActor
final class Gate {
    private(set) var waiting = false
    private var opened = false
    private var continuation: CheckedContinuation<Void, Never>?

    func wait() async {
        if opened { return }
        waiting = true
        await withCheckedContinuation { continuation = $0 }
    }

    func open() {
        opened = true
        continuation?.resume()
        continuation = nil
    }
}
