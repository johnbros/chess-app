import Foundation
import Testing
@testable import ChessCoachKit

/// The engine tests need Stockfish's network: set CHESS_COACH_NET, or run
/// scripts/fetch-net.sh so it is in nets/ at the repository root.
let networkPath: String? = {
    if let path = NetworkLocator.find() { return path }
    let nets = URL(fileURLWithPath: #filePath)
        .deletingLastPathComponent().deletingLastPathComponent()
        .deletingLastPathComponent().deletingLastPathComponent()
        .deletingLastPathComponent()
        .appending(path: "nets/\(NetworkLocator.fileName)")
    return FileManager.default.fileExists(atPath: nets.path) ? nets.path : nil
}()

let quickOptions: ReviewOptions = {
    var o = ReviewOptions.standard
    o.limits = SearchLimits(depth: 8, nodes: nil, movetimeMs: nil)
    return o
}()

@Suite(.enabled(if: networkPath != nil, "needs Stockfish's network file"), .serialized)
struct EngineTests {
    @Test func reviewsTheScholarsTrap() async throws {
        let service = try await CoachService.start(networkPath: networkPath, threads: 1, hashMegabytes: 16)
        let progress = ProgressLog()
        let review = try await service.review(pgn: try sample("scholars-trap.pgn"), options: quickOptions) {
            progress.add($0)
        }
        #expect(review.moves.count == 7)
        #expect(review.keyMoments.contains(5))
        #expect(progress.last?.analysed == progress.last?.total)

        let moments = KeyMoment.moments(in: review)
        let nf6 = try #require(moments.first { $0.ply == 5 })
        #expect(nf6.kind == .miss)
        #expect(nf6.judgement.played.san == "Nf6")
        #expect(nf6.judgement.miss == .allowedMate)
        #expect(nf6.refutation.steps.map(\.san).prefix(2) == ["Nf6", "Qxf7#"])
        #expect(nf6.title.hasPrefix("3... Nf6"))
        #expect(!nf6.bestLine.steps.isEmpty)

        let text = try await TemplateExplainer().explain(nf6.judgement.explainRequest())
        #expect(text.text.hasPrefix("This lets them checkmate you."))
        #expect(text.explainer == "template")
        #expect(text.tip != nil)
        #expect(checkExplanation(request: nf6.judgement.explainRequest(), text: text.text).isEmpty)

        // Black's blunder, read by the player who had White.
        let theirs = try await TemplateExplainer().explain(nf6.judgement.explainRequest(player: .white))
        #expect(theirs.text.hasPrefix("This lets you checkmate them."))

        // The same moment for the player who had White: told from White's
        // side, so Black's mate-allowing move leaves White winning.
        let forWhite = try #require(KeyMoment.moments(in: review, player: .white).first { $0.ply == 5 })
        #expect(!forWhite.isMine)
        #expect(nf6.standingAfter == "losing")
        #expect(forWhite.standingAfter == "winning")
        #expect(forWhite.refutation.steps.first?.words.hasPrefix("They") == true)

        // What happened is the game itself: two moves before, the move, and
        // what was really played after it.
        var game = try #require(nf6.game)
        #expect(game.playback.steps.map(\.san) == ["Nc6", "Bc4", "Nf6", "Qxf7#"])
        #expect(game.playback.index == 2, "opens on the position before the move")
        #expect(game.title == "Before it · White, move 3")
        game.playback.stepForward()
        #expect(game.title == "The move · Black, move 3")
        #expect(game.playback.currentStep?.words.hasPrefix("You") == true)
        game.playback.stepForward()
        #expect(game.title == "Then in the game · White, move 4")
        game.playback.goToStart()
        #expect(game.title == "A move before")
        game.reset()
        #expect(game.playback.index == 2)
        // Told from White's side, Black's move is theirs.
        let whiteGame = try #require(forWhite.game)
        #expect(whiteGame.playback.steps[2].words.hasPrefix("They"))

        // A model explainer writes from the moves; the draft is its fallback.
        let prompt = modelPrompt(request: nf6.judgement.explainRequest())
        #expect(prompt.draft == text)
        #expect(!prompt.prompt.contains(text.text))
        #expect(prompt.prompt.contains("The idea: to"))
        #expect(prompt.prompt.contains("Checkmate!"))
    }

    @Test func judgesAMoveInAPosition() async throws {
        let service = try await CoachService.start(networkPath: networkPath, threads: 1, hashMegabytes: 16)
        // After 1. e4 e5 2. Qh5 Nc6 3. Bc4: Nf6 allows mate, g6 holds.
        let fen = "r1bqkbnr/pppp1ppp/2n5/4p2Q/2B1P3/8/PPPP1PPP/RNB1K1NR b KQkq - 3 3"
        let bad = try await service.judge(fen: fen, move: "Nf6", options: quickOptions)
        #expect(bad.verdict == .blunder)
        let good = try await service.judge(fen: fen, move: "g6", options: quickOptions)
        #expect(!good.verdict.isError)
        await #expect(throws: CoachError.self) {
            try await service.judge(fen: fen, move: "Ke3", options: quickOptions)
        }
        let lines = try await service.analyse(fen: fen, limits: quickOptions.limits, lines: 2)
        #expect(lines.count == 2)
    }

    @MainActor @Test func reviewModelFlow() async throws {
        let service = try await CoachService.start(networkPath: networkPath, threads: 1, hashMegabytes: 16)
        let model = ReviewModel(options: quickOptions, explainer: TemplateExplainer(), service: service)
        model.pgnText = try sample("scholars-trap.pgn")
        await model.reviewNow()
        #expect(model.phase == .done)
        #expect(model.selectedMoment != nil)
        #expect(model.moments.allSatisfy { model.explanation(for: $0) != nil })

        // Saying which side you were rewords the explanations: Black's
        // blunder, read by White, is told as "they".
        let blunder = try #require(model.moments.first { $0.judgement.mover == .black && $0.kind == .miss })
        #expect(model.explanation(for: blunder)?.text.hasPrefix("This lets them checkmate you.") == true)
        model.setPlayer(.white)
        #expect(model.player == .white)
        for _ in 0..<200 {
            if model.explanation(for: blunder)?.text.hasPrefix("This lets you checkmate them.") == true { break }
            try await Task.sleep(for: .milliseconds(25))
        }
        #expect(model.explanation(for: blunder)?.text.hasPrefix("This lets you checkmate them.") == true)

        model.pgnText = "this is not a game"
        await model.reviewNow()
        guard case .failed = model.phase else {
            Issue.record("expected a failure, got \(model.phase)")
            return
        }
    }

    @MainActor @Test func reviewedGamesBuildTheSkillProfile() async throws {
        let nets = URL(fileURLWithPath: #filePath)
            .deletingLastPathComponent().deletingLastPathComponent()
            .deletingLastPathComponent().deletingLastPathComponent()
            .deletingLastPathComponent().appending(path: "nets").path
        let service = try await CoachService.start(
            networkPath: networkPath, threads: 1, hashMegabytes: 16, humanPlayersFolder: nets
        )
        guard service.humanPlayers != nil else { return }  // Maia not fetched
        let file = FileManager.default.temporaryDirectory.appending(path: "skill-\(UUID().uuidString).json")
        defer { try? FileManager.default.removeItem(at: file) }
        let skill = SkillStore(url: file)
        skill.setSeed(750, source: "chess.com rapid")
        #expect(skill.level != nil)

        let model = ReviewModel(options: quickOptions, explainer: TemplateExplainer(), service: service, skill: skill)
        model.pgnText = try sample("club-game.pgn")
        await model.reviewNow()
        #expect(model.phase == .done)
        // Pitched at the profile's level, not the game's ratings.
        #expect(model.review?.options.level == skill.level)
        model.setPlayer(.white)
        for _ in 0..<400 where model.recordedSide == nil {
            try await Task.sleep(for: .milliseconds(50))
        }
        #expect(model.recordedSide == .white)
        #expect(skill.summary.games == 1)
        #expect(skill.summary.moves > 10)
        // Saved, and loaded back.
        let again = SkillStore(url: file)
        #expect(again.summary == skill.summary)

        // Picking the other side swaps the game over; "Both" takes it out.
        model.setPlayer(.black)
        for _ in 0..<400 where model.recordedSide != .black {
            try await Task.sleep(for: .milliseconds(50))
        }
        #expect(skill.summary.games == 1)
        model.setPlayer(nil)
        #expect(model.recordedSide == nil)
        #expect(skill.summary.games == 0)
    }

    /// "Explain this move" on a move that is not a key moment: the
    /// opponent's good move, told to the player as theirs.
    @MainActor @Test func anyMoveIsExplainedOnRequest() async throws {
        let service = try await CoachService.start(networkPath: networkPath, threads: 1, hashMegabytes: 16)
        let model = ReviewModel(options: quickOptions, explainer: TemplateExplainer(), service: service)
        model.pgnText = try sample("club-game.pgn")
        await model.reviewNow()
        #expect(model.phase == .done)
        model.setPlayer(.black)
        let review = try #require(model.review)
        let keyPlies = Set(model.moments.map(\.ply))
        // A good White move that is not a key moment.
        let move = try #require(review.moves.first {
            $0.mover == .white && !$0.verdict.isError && !keyPlies.contains($0.ply) && $0.moveNumber > 5
        })
        #expect(model.explanation(for: move) == nil)
        model.explainMove(move)
        for _ in 0..<200 where model.explanation(for: move) == nil {
            try await Task.sleep(for: .milliseconds(25))
        }
        let theirs = try #require(model.explanation(for: move))
        #expect(!theirs.text.isEmpty)
        #expect(!model.isExplaining(move))
        #expect(!theirs.text.contains(" your \(move.played.san)"))

        // Changing sides rewrites it, now as the player's own move.
        model.setPlayer(.white)
        for _ in 0..<400 where model.explanation(for: move) == nil || model.explanation(for: move) == theirs {
            try await Task.sleep(for: .milliseconds(25))
        }
        let mine = try #require(model.explanation(for: move))
        #expect(mine != theirs)
        #expect(!model.isExplaining(move))
    }

    @MainActor @Test func replacingAReviewKeepsTheNewOne() async throws {
        let service = try await CoachService.start(networkPath: networkPath, threads: 1, hashMegabytes: 16)
        let model = ReviewModel(options: quickOptions, explainer: TemplateExplainer(), service: service)
        model.pgnText = try sample("club-game.pgn")
        model.startReview()
        try await Task.sleep(for: .milliseconds(150))
        model.pgnText = try sample("scholars-trap.pgn")
        model.startReview()
        for _ in 0..<600 where model.phase != .done {
            try await Task.sleep(for: .milliseconds(50))
        }
        #expect(model.phase == .done)
        #expect(model.review?.moves.count == 7)
        // The first review's late updates must not undo the second.
        try await Task.sleep(for: .milliseconds(300))
        #expect(model.phase == .done)
        #expect(model.review?.moves.count == 7)
    }

    @MainActor @Test func yourMoveFlow() async throws {
        let service = try await CoachService.start(networkPath: networkPath, threads: 1, hashMegabytes: 16)
        let fen = "r1bqkbnr/pppp1ppp/2n5/4p2Q/2B1P3/8/PPPP1PPP/RNB1K1NR b KQkq - 3 3"
        let model = YourMoveModel(fen: fen, service: service, options: quickOptions, explainer: TemplateExplainer())
        #expect(model.side == .black)
        model.tap(Square("g8")!)
        #expect(model.targets == [Square("f6")!, Square("e7")!, Square("h6")!])
        model.tap(Square("f6")!)
        for _ in 0..<200 where model.judgement == nil {
            try await Task.sleep(for: .milliseconds(50))
        }
        let j = try #require(model.judgement)
        #expect(j.played.san == "Nf6")
        #expect(j.verdict == .blunder)
        #expect(model.playback.index == 1)
        model.stepForward()
        #expect(model.playback.currentStep?.san == "Qxf7#")
        model.reset()
        #expect(model.state == .choosing)
    }
}

/// Collects progress callbacks from another thread.
final class ProgressLog: @unchecked Sendable {
    private let lock = NSLock()
    private var items: [ReviewProgress] = []
    func add(_ p: ReviewProgress) { lock.withLock { items.append(p) } }
    var last: ReviewProgress? { lock.withLock { items.last } }
}
