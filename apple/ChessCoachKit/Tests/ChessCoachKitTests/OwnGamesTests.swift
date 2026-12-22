import Foundation
import Testing
@testable import ChessCoachKit

/// The sample progress: 24 games by the app's bot, its level raised from 600
/// to 900 as the dates go, taken in as one player's (docs/OWN_GAMES.md says
/// how it was made).
func sampleProgress(_ name: String) throws -> URL {
    let file = URL(fileURLWithPath: #filePath)
        .deletingLastPathComponent().deletingLastPathComponent()
        .deletingLastPathComponent().deletingLastPathComponent()
        .deletingLastPathComponent()
        .appending(path: "samples/progress/\(name)")
    let copy = FileManager.default.temporaryDirectory.appending(path: "\(UUID().uuidString)-\(name)")
    try FileManager.default.copyItem(at: file, to: copy)
    return copy
}

/// 22 December 2026, noon UTC: two days after the sample's last game.
private let today = Date(timeIntervalSince1970: 1_797_940_800)

@MainActor
struct OwnGamesTests {
    private func sample() throws -> OwnGamesStore {
        OwnGamesStore(url: try sampleProgress("own-games.json"), clock: { today })
    }

    @Test func theReportSaysWhatKeepsHappening() throws {
        let own = try sample()
        #expect(own.gameCount == 24)
        #expect(own.report.games == 20)
        #expect(own.report.wins + own.report.losses + own.report.draws == 20)
        let first = try #require(own.report.findings.first)
        #expect(!first.title.isEmpty && first.detail.hasSuffix(".") && !first.tip.isEmpty)
        #expect(own.report.blundersBefore != nil)
        // An empty store says nothing rather than something wrong.
        let empty = OwnGamesStore(url: nil)
        #expect(empty.report.findings.isEmpty && empty.counts().ready == 0)
    }

    @Test func practiceStartsWithTheirOwnPositions() throws {
        let own = try sample()
        let skill = SkillStore(url: nil)
        skill.setSeed(750, source: "test")
        let model = PracticeModel(
            skill: skill, history: PracticeHistoryStore(url: nil), own: own, difficulty: .rightForYou,
            seeds: { 5 }, makeService: noEngine
        )
        #expect(model.source == .ownMistakes)
        #expect(model.stage == .ready)
        let mistake = try #require(model.mistake)
        #expect(model.pick?.position == mistake.position)
        let words = OwnWords.intro(mistake, now: today)
        #expect(words.hasPrefix("From your game against the bot on "))
        #expect(!words.contains(mistake.position.pitfall ?? "?"), "it doesn't say what they played")

        // The player can turn to other people's games, and back.
        model.choose(.otherGames)
        #expect(model.mistake == nil && model.stage == .ready)
        #expect(model.pick?.position.source.hasPrefix("https://lichess.org/") == true)
        model.choose(.ownMistakes)
        #expect(model.mistake != nil)
    }

    @Test func aFindingNarrowsPracticeToWhatWorksOnIt() throws {
        let own = try sample()
        let skill = SkillStore(url: nil)
        let model = PracticeModel(
            skill: skill, history: PracticeHistoryStore(url: nil), own: own, difficulty: .rightForYou,
            seeds: { 5 }, makeService: noEngine
        )
        let finding = try #require(own.report.findings.first { own.counts(for: $0.kind).ready > 0 })
        model.practise(finding)
        #expect(model.finding == finding && model.source == .ownMistakes)
        let id = try #require(model.mistake?.id)
        model.pickNext()
        #expect(own.counts(for: finding.kind).ready == 1 || model.mistake?.id != id)
        model.clearFinding()
        #expect(model.finding == nil && model.stage == .ready)

        // Nothing of their own to work on it: positions for the same area.
        let bare = PracticeModel(
            skill: skill, history: PracticeHistoryStore(url: nil), own: OwnGamesStore(url: nil),
            difficulty: .rightForYou, seeds: { 5 }, makeService: noEngine
        )
        bare.practise(finding)
        #expect(bare.source == .otherGames)
        #expect(bare.pick?.position.area == finding.area)
    }

    @Test func nothingDueSaysWhenTheNextOneIs() throws {
        let own = OwnGamesStore(url: try sampleProgress("own-games.json"), clock: { Date(timeIntervalSince1970: 0) })
        #expect(own.counts().ready == 0 && own.counts().next != nil)
        let model = PracticeModel(
            skill: SkillStore(url: nil), history: PracticeHistoryStore(url: nil), own: own, seeds: { 5 },
            makeService: noEngine
        )
        #expect(model.source == .otherGames)
        model.choose(.ownMistakes)
        #expect(model.stage == .caughtUp)
        model.pickNext(early: true)
        #expect(model.stage == .ready && model.mistake?.early == true)
        #expect(OwnWords.back(Int64(today.timeIntervalSince1970) + 3 * 86_400, now: today) == "in 3 days")
        #expect(OwnWords.back(Int64(today.timeIntervalSince1970) + 86_400, now: today) == "tomorrow")
    }

    @Test func aNewDayOffersWhatCameDue() throws {
        let now = Clock(Date(timeIntervalSince1970: 0))
        let own = OwnGamesStore(url: try sampleProgress("own-games.json"), clock: { now.date })
        let model = PracticeModel(
            skill: SkillStore(url: nil), history: PracticeHistoryStore(url: nil), own: own, seeds: { 5 },
            clock: { now.date }, makeService: noEngine
        )
        model.choose(.ownMistakes)
        #expect(model.stage == .caughtUp)
        model.playOtherGames()
        #expect(model.source == .otherGames && model.stage == .ready)
        // Their own choice of other games holds for the day they made it.
        now.date = today
        model.choose(.otherGames)
        model.checkDue()
        #expect(model.source == .otherGames)
        now.date = today + 86_400
        model.checkDue()
        #expect(model.source == .ownMistakes && model.mistake != nil)
    }

    @Test func triesAreKeptAndDeletedGamesForgotten() throws {
        let file = try sampleProgress("own-games.json")
        defer { try? FileManager.default.removeItem(at: file) }
        let own = OwnGamesStore(url: file, clock: { today })
        let before = own.counts()
        let m = try #require(own.pick())
        let slip = try #require(m.position.pitfall)
        let result = try #require(own.record(m, firstMove: slip, verdict: .good))
        #expect(!result.right && result.sameMove)
        let missed = OwnMistakeResult(mistake: m, result: result, now: today)
        #expect(missed.headline == "The same slip as in the game")
        #expect(missed.words == "It comes back tomorrow.")
        let other = try #require(own.pick(seen: [m.id]))
        let good = try #require(own.record(other, firstMove: other.position.goodMoves[0], verdict: .good))
        #expect(good.right)
        let got = OwnMistakeResult(mistake: other, result: good, now: today)
        #expect(got.headline == "You got it this time")
        #expect(got.words.hasPrefix("In the game you ") && got.words.hasSuffix("It comes back in 3 days."))
        #expect(own.counts().ready == before.ready - 2)
        // Saved, and read back.
        #expect(OwnGamesStore(url: file, clock: { today }).counts() == own.counts())
        own.forget(gameID: other.gameId)
        #expect(own.gameCount == 23)
        #expect(OwnGamesStore(url: file, clock: { today }).gameCount == 23)
    }

    @Test func theLevelOverTimeEndsAtTodays() throws {
        let skill = SkillStore(url: try sampleProgress("skill-profile.json"))
        let points = skill.levelHistory()
        #expect(points.count > 15)
        #expect(points.last?.estimate == skill.summary.overall)
        #expect(zip(points, points.dropFirst()).allSatisfy { $0.at < $1.at })
        #expect(skill.levelChangeWords(now: today).hasPrefix("Up about "))
        #expect(SkillStore(url: nil).levelChangeWords().hasPrefix("A few more games"))
    }
}

/// Games looked through by the engine, without opening them.
@Suite(.enabled(if: networkPath != nil && maiaFolder != nil, "needs Stockfish's and Maia's network files"), .serialized)
@MainActor
struct LookThroughTests {
    @Test func gamesAreLookedThroughNewestFirstWhileThePlayerIsFree() async throws {
        let (library, folder) = try tempLibrary()
        defer { try? FileManager.default.removeItem(at: folder) }
        // The scholar's mate the slow way: Black's last move is the blunder.
        let moves = "1. e4 e5 2. Nc3 a6 3. Bc4 a5 4. Qh5 Nc6 5. a3 Nf6 6. Qxf7# 1-0"
        // Two chess.com games of theirs, with Black in the newer one.
        func json(_ id: Int, white: String, black: String, end: Int) throws -> [String: Any] {
            [
                "url": "https://www.chess.com/game/live/\(id)",
                "pgn": "[White \"\(white)\"]\n[Black \"\(black)\"]\n[Result \"1-0\"]\n\n\(moves)",
                "end_time": end, "time_class": "rapid", "rules": "chess",
                "white": ["rating": 760, "result": "win", "username": white],
                "black": ["rating": 744, "result": "checkmated", "username": black],
            ]
        }
        let month = try JSONSerialization.data(withJSONObject: ["games": [
            try json(1, white: "TestPlayer", black: "rival", end: 1_796_000_000),
            try json(2, white: "rival", black: "TestPlayer", end: 1_797_000_000),
        ]])
        let december = "https://api.chess.com/pub/player/testplayer/games/2026/12"
        let fetcher = FixtureFetcher(replies: [
            ChessComFixtures.archivesURL: ("{\"archives\": [\"\(december)\"]}", 200),
            december: (String(decoding: month, as: UTF8.self), 200),
        ])
        let own = OwnGamesStore(url: nil, clock: { today })
        let skill = SkillStore(url: nil)
        let defaults = try #require(UserDefaults(suiteName: "look-\(UUID().uuidString)"))
        let games = GamesModel(library: library, skill: skill, own: own, importer: ChessComImporter(fetcher: fetcher),
                               explainer: TemplateExplainer(), defaults: defaults)
        games.username = "TestPlayer"
        await games.importFromChessCom()
        #expect(games.games.count == 2, "\(games.importPhase)")

        let service = try await CoachService.start(
            networkPath: networkPath, threads: 1, hashMegabytes: 16, humanPlayersFolder: maiaFolder
        )
        let look = LookThroughModel(library: library, own: own, skill: skill) { service }
        look.options.limits = SearchLimits(depth: 6, nodes: nil, movetimeMs: nil)
        look.busyPause = .milliseconds(20)
        await look.refresh()
        #expect(look.waiting == 2 && look.nextCount == 2 && !look.isRunning)

        // The player is in the middle of a game: it waits.
        let busy = Flag()
        look.isBusy = { busy.on }
        look.start()
        try await Task.sleep(for: .milliseconds(300))
        #expect(look.isRunning && library.list().allSatisfy { !$0.hasReview })
        busy.on = false
        await look.finished()
        #expect(look.phase == .idle && look.waiting == 0 && !look.isRunning)
        #expect(library.list().allSatisfy { $0.hasReview && $0.recorded })
        #expect(own.gameCount == 2)
        #expect(skill.summary.games == 2)
        // Both sides of the same game: each position is the player's own move.
        #expect(own.report.wins == 1 && own.report.losses == 1)
        // By the day they were played, not the day they were looked at.
        #expect(skill.levelHistory().map(\.at) == [1_796_000_000, 1_797_000_000])

        // Deleting a game takes its positions with it.
        let black = try #require(library.list().first { $0.player == .black })
        games.delete(black)
        #expect(own.gameCount == 1)
        await look.refresh()
        #expect(own.gameCount == 1)
    }

    @Test func anOwnPositionIsJudgedByItsFirstMove() async throws {
        let service = try await CoachService.start(
            networkPath: networkPath, threads: 1, hashMegabytes: 16, humanPlayersFolder: maiaFolder
        )
        let own = OwnGamesStore(url: try sampleProgress("own-games.json"), clock: { today })
        let skill = SkillStore(url: nil)
        skill.setSeed(750, source: "test")
        var options = StretchModel.defaultOptions
        options.limits = SearchLimits(depth: 8, nodes: nil, movetimeMs: nil)
        let history = PracticeHistoryStore(url: nil)
        let model = PracticeModel(
            service: service, skill: skill, history: history, own: own, explainer: TemplateExplainer(),
            options: options, pacing: .zero, seeds: { 7 }
        )
        let mistake = try #require(model.mistake)
        model.begin()
        let stretch = try #require(model.stretch)
        try await waitUntil { stretch.stage == .yourMove }
        #expect(stretch.fen == mistake.position.fen)
        let best = try #require(stretch.legalMoves.first { $0.san == mistake.position.best })
        stretch.play(best)
        try await waitUntil { stretch.stage == .yourMove || stretch.stage == .done }
        stretch.stopEarly()
        try await waitUntil { stretch.stage == .done }
        #expect(model.ownResult?.result.right == true)
        #expect(model.finished == 1)
        // Already seen, so it says nothing about their level.
        #expect(skill.summary.practice == 0 && history.count == 0)
        model.next()
        #expect(model.mistake?.id != mistake.id && model.ownResult == nil)
        model.leave()
    }
}

private final class Clock {
    var date: Date
    init(_ date: Date) { self.date = date }
}

@MainActor
private final class Flag {
    var on = true
}
