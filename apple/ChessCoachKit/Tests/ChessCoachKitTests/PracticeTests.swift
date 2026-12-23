import Foundation
import Testing
@testable import ChessCoachKit

/// The Maia networks, for the bot: $CHESS_COACH_MAIA, or nets/ (or
/// nets/nets/) at the repository root.
let maiaFolder: String? = {
    if let env = ProcessInfo.processInfo.environment["CHESS_COACH_MAIA"], !env.isEmpty { return env }
    let root = URL(fileURLWithPath: #filePath)
        .deletingLastPathComponent().deletingLastPathComponent()
        .deletingLastPathComponent().deletingLastPathComponent()
        .deletingLastPathComponent()
    for path in ["nets", "nets/nets"] {
        let dir = root.appending(path: path)
        if FileManager.default.fileExists(atPath: dir.appending(path: "maia-1100.pb.gz").path) { return dir.path }
    }
    return nil
}()

@MainActor
struct PracticeTests {
    @Test func theBundledPositionsAreThere() {
        let all = practicePositions()
        #expect(all.count >= 200)
        #expect(practicePositionsSource().contains("CC0"))
        #expect(Set(all.map(\.phase)).count == 3)
        #expect(all.allSatisfy { (3...7).contains($0.length) && $0.source.hasPrefix("https://lichess.org/") })
    }

    @Test func picksMoveWithTheDifficultyAndDontRepeat() async {
        let skill = SkillStore(url: nil)
        skill.setSeed(750, source: "test")
        let history = PracticeHistoryStore(url: nil)
        var seed: UInt64 = 0
        let model = PracticeModel(
            service: nil, skill: skill, history: history, difficulty: .rightForYou,
            seeds: {
                seed += 1
                return seed
            },
            makeService: noEngine
        )
        #expect(model.stage == .ready)
        let right = try! #require(model.pick)
        #expect(right.windowLow <= 750 && right.windowHigh >= 750)
        #expect(model.levelWords?.hasPrefix("about ") == true)
        #expect(model.positionWords?.contains("·") == true)
        #expect(model.positionWords?.contains("moves") == false)
        model.choose(.harder)
        let harder = try! #require(model.pick)
        #expect(harder.windowLow > right.windowLow)
        #expect(harder.botLevel > right.botLevel)
        model.choose(.easier)
        #expect(model.pick!.botLevel < right.botLevel)
        // Without an engine it can't start, and says nothing went wrong.
        model.begin()
        #expect(model.stage == .ready)
        #expect(model.isStartingEngine)
        for _ in 0..<100 where model.isStartingEngine { await Task.yield() }
        #expect(!model.isStartingEngine)
        #expect(model.stage == .ready)
        #expect(model.engineProblem == nil)

        history.record(PracticeRecord(
            id: right.position.id, phase: right.position.phase, area: right.position.area,
            difficulty: .rightForYou, moves: 3, errors: 0, blunders: 0
        ))
        #expect(history.count == 1)
        #expect(history.cleanRecent(5) == 1)
        for s in 0..<20 {
            let p = pickPracticePosition(tracker: skill.skillTracker, history: history.history,
                                         difficulty: .rightForYou, seed: UInt64(s))
            #expect(p?.position.id != right.position.id)
        }
    }

    @Test func aLessonPlayOutBecomesAStretch() throws {
        let lesson = try #require(learnUnits().flatMap(\.lessons).first { lesson in
            lesson.steps.contains { if case .playOut = $0 { true } else { false } }
        })
        guard case .playOut(let step)? = lesson.steps.first(where: { if case .playOut = $0 { true } else { false } })
        else { Issue.record("no play-out step"); return }

        // No profile: the step's bot, or a default one.
        let plain = StretchSetup.playOut(step, skill: nil, topics: lesson.topics, seed: 3)
        #expect(plain.fen == step.fen)
        #expect(plain.leadIn == step.leadIn)
        #expect(plain.moves == step.moves)
        #expect(plain.goal == step.goal.stretchGoal)
        #expect(plain.botLevel == (step.bot ?? StretchSetup.defaultPlayOutBot))
        #expect(plain.options.level == nil)
        #expect(plain.teach.isEmpty)
        #expect(plain.teachTopics.count == lesson.topics.count)
        #expect(plain.teachTopics.allSatisfy { !$0.isEmpty && $0 == $0.lowercased() })

        // With a profile: judged at the player's level, the bot at their
        // challenge level unless the step sets one, teaching their areas.
        let skill = SkillStore(url: nil)
        skill.setSeed(1200, source: "test")
        let fitted = StretchSetup.playOut(step, skill: skill, seed: 3)
        #expect(fitted.options.level == skill.level)
        #expect(fitted.botLevel == (step.bot ?? skill.challenge.level))
        #expect(fitted.teach == skill.teachingAreas)
        var noBot = step
        noBot.bot = nil
        #expect(StretchSetup.playOut(noBot, skill: skill).botLevel == skill.challenge.level)
        #expect(StretchSetup.playOut(noBot, level: nil, challenge: 3000).botLevel == 2600)
        #expect(lessonTopicName(topic: .backRank) == "back_rank")
    }

    @Test func theHistoryIsSavedAndLoaded() throws {
        let folder = FileManager.default.temporaryDirectory.appending(path: "practice-\(UUID().uuidString)")
        defer { try? FileManager.default.removeItem(at: folder) }
        let file = folder.appending(path: "practice-history.json")
        let history = PracticeHistoryStore(url: file)
        let p = practicePositions()[0]
        history.record(PracticeRecord(id: p.id, phase: p.phase, area: p.area, difficulty: .harder,
                                      moves: 4, errors: 1, blunders: 1))
        #expect(FileManager.default.fileExists(atPath: file.path))
        let again = PracticeHistoryStore(url: file)
        #expect(again.count == 1)
        #expect(again.records == history.records)

        try "{\"version\": 7}".write(to: file, atomically: true, encoding: .utf8)
        let fresh = PracticeHistoryStore(url: file)
        #expect(fresh.count == 0)
        let kept = try FileManager.default.contentsOfDirectory(atPath: folder.path)
        #expect(kept.contains { $0.contains("unreadable") })
    }
}

@MainActor
@Suite(.enabled(if: networkPath != nil && maiaFolder != nil, "needs Stockfish's network and the Maia networks"),
       .serialized)
struct StretchTests {
    func service() async throws -> CoachService {
        try await CoachService.start(networkPath: networkPath, threads: 1, hashMegabytes: 16,
                                     humanPlayersFolder: maiaFolder)
    }

    var quick: ReviewOptions {
        var o = StretchModel.defaultOptions
        o.limits = SearchLimits(depth: 6, nodes: nil, movetimeMs: nil)
        return o
    }

    func wait(_ model: StretchModel, until done: (StretchModel) -> Bool) async throws {
        for _ in 0..<600 where !done(model) {
            try await Task.sleep(for: .milliseconds(50))
        }
    }

    /// A lesson-style play-out: a goal, a lead-in, the player as Black.
    @Test func aStretchPlaysOutAndIsReviewed() async throws {
        let service = try await service()
        var finished: StretchReport?
        let setup = StretchSetup(
            fen: "rnbqkbnr/pppp1ppp/8/4p3/4P3/8/PPPP1PPP/RNBQKBNR w KQkq - 0 2",
            leadIn: ["Nf3"], moves: 2, botLevel: 800, goal: .keepAdvantage, seed: 5,
            teach: [.tactics], teachTopics: ["fork"], options: quick
        )
        let model = StretchModel(setup: setup, service: service, explainer: TemplateExplainer(), pacing: .zero) {
            finished = $0
        }
        #expect(model.player == .black, "the player is the side to move after the lead-in")
        model.start()
        try await wait(model) { $0.stage == .yourMove }
        #expect(model.player == .black)
        #expect(model.flipped)
        #expect(model.moveNumber == 1)
        #expect(model.lastMove == MoveSquares(uci: "g1f3"))
        #expect(model.movable.contains(Square("b8")!))

        // Tap the knight, see where it can go, and play it.
        model.tap(Square("b8")!)
        #expect(model.targets == [Square("a6")!, Square("c6")!])
        model.tap(Square("c6")!)
        #expect(model.stage == .botThinking)
        try await wait(model) { $0.stage != .botThinking }
        #expect(model.stage == .yourMove)
        #expect(model.lastBotMove != nil)
        #expect(model.moveNumber == 2)

        let move = try #require(model.legalMoves.first { $0.san == "Nf6" } ?? model.legalMoves.first)
        model.play(move)
        try await wait(model) { $0.stage == .done || $0.report != nil && $0.stage != .reviewing }
        #expect(model.stage == .done)
        let report = try #require(model.report)
        #expect(finished == report)
        #expect(report.moves.count == 2)
        #expect(report.moves[0].judgement.played.san == "Nc6")
        #expect(report.goal == .keepAdvantage)
        #expect(report.goalMet != nil)
        #expect(!report.headline.isEmpty)
        #expect(model.explanation != nil)
        #expect(model.keyMove != nil)
        #expect(model.moments.count <= 2)
        #expect(model.replay.steps.count == 3)
        #expect(model.replay.steps.first?.san == "Nc6")

        // Every move gets its own words, not just the key one.
        try await wait(model) { $0.explaining.isEmpty }
        for move in report.moves {
            #expect(move.explanation != nil, "the core writes fallback words for each move")
            #expect(model.explanation(for: move)?.text.isEmpty == false)
            #expect(!model.isExplaining(move))
        }
    }

    /// A round against the bot that turns on one of its slips as well as on
    /// the player's own first move: "Where it turned" names both, and the
    /// words about the bot's move are written like the player's.
    @Test func resultsSayWhereItTurned() async throws {
        let service = try await service()
        var found: StretchModel?
        // The bot's moves depend on the seed: try some until it slips.
        for seed in UInt64(1)...20 where found == nil {
            let setup = StretchSetup(
                fen: "3k3r/N1p2pp1/2p1pn1p/8/3P4/P7/1PP4P/R5K1 w - - 1 24",
                leadIn: [], moves: 4, botLevel: 600, goal: nil, seed: seed,
                teach: [], teachTopics: [], options: quick
            )
            let model = StretchModel(setup: setup, service: service, explainer: TemplateExplainer(), pacing: .zero)
            model.start()
            var plan = ["b4", "a4", "Nxc6+", "Nxb8"]
            for _ in 0..<3000 where model.stage != .done {
                if case .failed(let message) = model.stage { Issue.record("failed: \(message)"); return }
                if model.stage == .yourMove {
                    let next = plan.isEmpty ? nil : plan.removeFirst()
                    model.play(try #require(model.legalMoves.first { $0.san == next } ?? model.legalMoves.first))
                }
                try await Task.sleep(for: .milliseconds(20))
            }
            // One with a move after it, so there's something to replay.
            let last = model.report?.review.moves.last?.ply ?? 0
            if model.turns.contains(where: { !$0.mine && $0.ply < last }) { found = model }
        }
        let model = try #require(found, "the bot slipped in none of the rounds")
        let last = try #require(model.report?.review.moves.last?.ply)
        let slip = try #require(model.turns.first { !$0.mine && $0.ply < last })
        #expect(slip.headline.hasPrefix("Their reply to your move \(slip.number)"))
        #expect(slip.chanceAfter > slip.chanceBefore, "their slip helps the player")
        #expect(model.move(for: slip) == nil)
        try await wait(model) { $0.explaining.isEmpty }
        #expect(model.explanation(at: slip.ply)?.text.isEmpty == false)

        // On the board: told as "they", with what was really played next.
        let moment = try #require(model.moment(for: slip))
        #expect(!moment.isMine)
        #expect(moment.standingBefore != moment.standingAfter)
        #expect(moment.game != nil)
        #expect(moment.game?.playback.steps.last?.san != slipMove(model, slip), "the moves after it are there")

        // The player's own first mistake, opened: nothing came before it.
        let first = try #require(model.report?.moves.first)
        #expect(model.moment(for: first)?.game?.startsAtMove != false)
    }

    private func slipMove(_ model: StretchModel, _ swing: StretchSwing) -> String? {
        model.judgement(for: swing)?.played.san
    }

    /// The screen goes away mid-stretch (another tab) and comes back.
    @Test func aPausedStretchCarriesOn() async throws {
        let service = try await service()
        let setup = StretchSetup(
            fen: "rnbqkbnr/pppp1ppp/8/4p3/4P3/8/PPPP1PPP/RNBQKBNR w KQkq - 0 2",
            leadIn: ["Nf3"], moves: 3, botLevel: 800, goal: nil, seed: 9,
            teach: [], teachTopics: [], options: quick
        )
        let model = StretchModel(setup: setup, service: service, explainer: TemplateExplainer(), pacing: .zero)
        // Away during the lead-in: it hands over once back.
        model.start()
        model.pause()
        try await Task.sleep(for: .milliseconds(100))
        #expect(model.stage == .leadIn)
        model.resume()
        try await wait(model) { $0.stage == .yourMove }
        #expect(model.stage == .yourMove)

        // Away while the bot thinks: its move shows once back.
        let first = try #require(model.legalMoves.first { $0.san == "Nc6" })
        model.play(first)
        model.pause()
        try await Task.sleep(for: .milliseconds(300))
        #expect(model.stage == .botThinking, "nothing moves on while the screen is away")
        model.resume()
        try await wait(model) { $0.stage != .botThinking }
        #expect(model.stage == .yourMove)
        #expect(model.playerMoves == 1)
        #expect(model.lastMove != MoveSquares(uci: "b8c6"), "the bot's answer is on the board")

        // A move made just as the screen went away, before the engine took
        // it: the core gets it once back.
        model.pause()
        let second = try #require(model.legalMoves.first)
        model.play(second)
        #expect(model.stage == .botThinking)
        try await Task.sleep(for: .milliseconds(200))
        #expect(model.stage == .botThinking)
        model.resume()
        try await wait(model) { $0.stage != .botThinking }
        #expect(model.stage == .yourMove)
        #expect(model.playerMoves == 2)

        // A cancelled stretch stays put.
        model.cancel()
        #expect(model.isCancelled)
        model.resume()
        #expect(model.stage == .yourMove)
    }

    @Test func practiceRecordsTheFinishedStretch() async throws {
        let service = try await service()
        let skill = SkillStore(url: nil)
        skill.setSeed(800, source: "test")
        let history = PracticeHistoryStore(url: nil)
        var seed: UInt64 = 40
        let model = PracticeModel(service: service, skill: skill, history: history, explainer: TemplateExplainer(),
                                  options: quick, difficulty: .rightForYou, pacing: .zero) {
            seed += 1
            return seed
        }
        let pick = try #require(model.pick)
        model.begin()
        let stretch = try #require(model.stretch)
        // The position's length is a first guess, worked out again as the
        // stretch goes, and not shown.
        #expect(stretch.target == Int(pick.position.length))
        #expect(stretch.setup.untilSettled)
        #expect(!stretch.showsLength)
        // Play the first legal move every turn until it's reviewed.
        for _ in 0..<1200 where stretch.stage != .done {
            if case .failed(let message) = stretch.stage { Issue.record("failed: \(message)"); break }
            if stretch.stage == .yourMove, let m = stretch.legalMoves.first {
                stretch.play(m)
            }
            try await Task.sleep(for: .milliseconds(50))
        }
        #expect(stretch.stage == .done)
        #expect(history.count == 1)
        #expect(history.records.first?.id == pick.position.id)
        #expect(model.finished == 1)
        // It counts a little toward the rating.
        for _ in 0..<200 where skill.summary.practice == 0 {
            try await Task.sleep(for: .milliseconds(50))
        }
        #expect(skill.summary.practice == 1)
        #expect(skill.summary.games == 0)
        model.next()
        #expect(model.stage == .playing)
        #expect(model.pick?.position.id != pick.position.id)
        model.leave()
    }
}
