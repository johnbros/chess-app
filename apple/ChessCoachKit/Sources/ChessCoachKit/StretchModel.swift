import Foundation
import Observation

/// A few moves against the bot from a position, then a review: the board
/// state for practice's "your move" stretches and for a lesson's play-out
/// step. Give it a `StretchSetup` (a FEN with optional lead-in moves, the
/// number of the player's moves, the bot's level and a lesson's goal), call
/// `start()`, and pass the player's taps to `tap(_:)`. When the stretch ends
/// the moves are reviewed and `onFinish` gets the report.
///
/// Engine work (the bot's moves, the review) runs on `CoachService`'s queue;
/// the review analyses positions while the player thinks. Call `cancel()`
/// when the screen goes away.
@MainActor
@Observable
public final class StretchModel {
    public enum Stage: Equatable, Sendable {
        /// Setting up.
        case starting
        /// Playing the lead-in moves on the board.
        case leadIn
        /// The player's turn.
        case yourMove
        /// The bot is choosing its move.
        case botThinking
        /// The moves are being reviewed.
        case reviewing
        /// The report is ready.
        case done
        case failed(String)
    }

    public let setup: StretchSetup
    public private(set) var stage: Stage = .starting
    /// The position on the board, and the move that led to it.
    public private(set) var fen: String
    public private(set) var lastMove: MoveSquares?
    public private(set) var selected: Square?
    public private(set) var legalMoves: [BoardMove] = []
    /// The moves to choose between when a pawn promotes (queen first).
    public private(set) var promotionChoices: [BoardMove]?
    /// The player's moves made, and how many the stretch asks for.
    public private(set) var playerMoves: Int = 0
    public let target: Int
    /// The side the player has.
    public private(set) var player: Side
    /// The bot's last move.
    public private(set) var lastBotMove: BotMove?
    public private(set) var report: StretchReport?
    /// The key move explained (by the explainer, else the templates).
    public private(set) var explanation: Explanation?
    /// The plain-words line for the move just played on the board.
    public private(set) var lastMoveWords: String?
    /// Called once with the report when the review is done.
    @ObservationIgnored public var onFinish: ((StretchReport) -> Void)?

    @ObservationIgnored private let service: CoachService
    @ObservationIgnored private let explainer: any Explainer
    @ObservationIgnored private let usesNotation: Bool
    @ObservationIgnored private let pacing: Duration
    @ObservationIgnored private var stretch: PracticeStretch?
    @ObservationIgnored private var task: Task<Void, Never>?
    @ObservationIgnored private var analysis: Task<Void, Never>?
    @ObservationIgnored private var cancelled = false

    /// `pacing` is the shortest time the bot "thinks" and the pause before
    /// a lead-in move, so moves don't snap past; zero for tests.
    public init(
        setup: StretchSetup,
        service: CoachService,
        explainer: any Explainer = Explainers.best(),
        usesNotation: Bool = false,
        pacing: Duration = .milliseconds(450),
        onFinish: ((StretchReport) -> Void)? = nil
    ) {
        self.setup = setup
        self.service = service
        self.explainer = explainer
        self.usesNotation = usesNotation
        self.pacing = pacing
        self.onFinish = onFinish
        self.target = Int(setup.moves)
        self.fen = setup.fen
        // The player moves after the lead-in.
        let first = Self.sideToMove(setup.fen)
        self.player = setup.leadIn.count % 2 == 0 ? first : (first == .white ? .black : .white)
    }

    /// A stretch on a practice position: its lead-in, length and the pick's
    /// bot, judged at the player's `level`.
    public convenience init(
        pick: PracticePick,
        level: UInt16?,
        teach: [SkillArea] = [],
        service: CoachService,
        options: ReviewOptions = StretchModel.defaultOptions,
        explainer: any Explainer = Explainers.best(),
        usesNotation: Bool = false,
        seed: UInt64 = UInt64.random(in: 1...UInt64.max),
        pacing: Duration = .milliseconds(450),
        onFinish: ((StretchReport) -> Void)? = nil
    ) {
        let p = pick.position
        var o = options
        o.level = level
        let setup = StretchSetup(
            fen: p.leadInFen ?? p.fen,
            leadIn: p.leadInFen == nil ? [] : p.leadIn,
            moves: p.length,
            botLevel: pick.botLevel,
            goal: nil,
            seed: seed,
            teach: teach,
            teachTopics: [],
            options: o
        )
        self.init(setup: setup, service: service, explainer: explainer, usesNotation: usesNotation,
                  pacing: pacing, onFinish: onFinish)
    }

    /// Depth 12, three lines: deep enough to trust a short stretch's
    /// verdicts, quick enough to run while the player thinks.
    public nonisolated static var defaultOptions: ReviewOptions {
        var o = ReviewOptions.standard
        o.limits = SearchLimits(depth: 12, nodes: nil, movetimeMs: nil)
        o.keyMoments = 2
        return o
    }

    static func sideToMove(_ fen: String) -> Side {
        fen.split(separator: " ").dropFirst().first == "b" ? .black : .white
    }

    /// The engine the stretch runs on, for trying a moment again.
    public var coachService: CoachService { service }

    /// The board to draw.
    public var board: BoardState? { try? boardState(fen: fen) }

    /// Black's player sees the board from Black's side.
    public var flipped: Bool { player == .black }

    /// "Move 2 of 5": the move the player is on (or just made, once done).
    public var moveNumber: Int { min(max(playerMoves + (stage == .yourMove ? 1 : 0), 1), target) }

    /// True while the player can move.
    public var isPlayersTurn: Bool { stage == .yourMove }

    /// Squares the selected piece can move to.
    public var targets: Set<Square> {
        guard let selected else { return [] }
        return Set(legalMoves.filter { Square($0.from) == selected }.compactMap { Square($0.to) })
    }

    /// Squares holding a piece that can move.
    public var movable: Set<Square> { Set(legalMoves.compactMap { Square($0.from) }) }

    /// The player's moves worth opening on their own, in order: mistakes
    /// (and slips) as misses, only-moves found as great finds.
    public var moments: [KeyMoment] {
        guard let report else { return [] }
        let great = Set(report.review.greatMoves)
        return report.moves.compactMap { m in
            let j = m.judgement
            if j.verdict.isError { return KeyMoment(kind: .miss, judgement: j) }
            if great.contains(j.ply) { return KeyMoment(kind: .great, judgement: j) }
            return nil
        }
    }

    /// The moment for one of the player's moves, if it is worth opening.
    public func moment(for move: StretchMove) -> KeyMoment? {
        moments.first { $0.ply == move.judgement.ply }
    }

    /// The key move of the review.
    public var keyMove: StretchMove? {
        guard let report, let k = report.key, Int(k) < report.moves.count else { return nil }
        return report.moves[Int(k)]
    }

    /// The whole stretch from the start position, to step through.
    public var replay: BoardPlayback {
        guard let report else { return BoardPlayback(startFen: fen, steps: []) }
        let moves = report.review.moves.map(\.played.uci)
        return (try? BoardPlayback.line(from: report.startFen, moves: moves)) ?? BoardPlayback(startFen: report.startFen, steps: [])
    }

    // MARK: - Running

    /// Sets the stretch up and, after any lead-in, hands the player the move.
    public func start() {
        guard stage == .starting, stretch == nil else { return }
        guard let players = service.humanPlayers else {
            stage = .failed("The bot needs its move files (the Maia networks), and they weren't found.")
            return
        }
        do {
            let stretch = try PracticeStretch(setup: setup, players: players)
            self.stretch = stretch
            player = stretch.player()
            let steps = stretch.leadInSteps()
            if steps.isEmpty {
                handOver(fen: stretch.startFen(), last: nil, words: nil)
            } else {
                stage = .leadIn
                task = Task { [weak self] in
                    try? await Task.sleep(for: self?.pacing ?? .zero)
                    guard let self, !self.cancelled else { return }
                    for step in steps {
                        self.fen = step.fenAfter
                        self.lastMove = MoveSquares(uci: step.uci)
                        self.lastMoveWords = step.words
                        try? await Task.sleep(for: self.pacing)
                        if self.cancelled { return }
                    }
                    self.handOver(fen: stretch.startFen(), last: steps.last.flatMap { MoveSquares(uci: $0.uci) },
                                  words: steps.last?.words)
                }
            }
        } catch {
            stage = .failed(userMessage(for: error))
        }
    }

    private func handOver(fen: String, last: MoveSquares?, words: String?) {
        self.fen = fen
        lastMove = last
        lastMoveWords = words
        legalMoves = (try? CoachCore.legalMoves(fen: fen)) ?? []
        selected = nil
        stage = .yourMove
        analyseWhileThinking()
    }

    /// Reviews positions in the background while the player thinks, one at a
    /// time, so their move waits for at most one search.
    private func analyseWhileThinking() {
        guard analysis == nil, let stretch else { return }
        analysis = Task { [weak self] in
            while let self, !self.cancelled, self.stage == .yourMove {
                guard let left = try? await self.service.perform({ try stretch.analyseNext(engine: $0) }), left > 0
                else { break }
            }
            self?.analysis = nil
        }
    }

    /// Tap to pick a piece, tap a target to play it.
    public func tap(_ square: Square) {
        guard stage == .yourMove, promotionChoices == nil else { return }
        if let from = selected {
            let matches = legalMoves.filter { Square($0.from) == from && Square($0.to) == square }
            if matches.count > 1 {
                // A promotion: queen first, then knight, rook, bishop.
                let order: [PieceKind] = [.queen, .knight, .rook, .bishop]
                promotionChoices = matches.sorted {
                    (order.firstIndex(of: $0.promotion ?? .queen) ?? 9) < (order.firstIndex(of: $1.promotion ?? .queen) ?? 9)
                }
                return
            }
            if let move = matches.first {
                selected = nil
                play(move)
                return
            }
        }
        if movable.contains(square) {
            selected = square == selected ? nil : square
        } else {
            selected = nil
        }
    }

    /// Promote to the piece picked.
    public func promote(to move: BoardMove) {
        guard promotionChoices?.contains(move) == true else { return }
        promotionChoices = nil
        selected = nil
        play(move)
    }

    /// Put the promoting pawn back.
    public func cancelPromotion() {
        promotionChoices = nil
    }

    /// Plays the player's move, then the bot's answer, until the stretch ends.
    public func play(_ move: BoardMove) {
        guard stage == .yourMove, let stretch, legalMoves.contains(move) else { return }
        // Show it at once; the core takes it once the engine is free.
        if let step = try? playLine(fen: fen, moves: [move.uci]).first {
            fen = step.fenAfter
            lastMoveWords = step.words
        }
        lastMove = MoveSquares(uci: move.uci)
        legalMoves = []
        selected = nil
        stage = .botThinking
        task = Task { [weak self] in
            await self?.afterPlayerMove(move, stretch: stretch)
        }
    }

    private func afterPlayerMove(_ move: BoardMove, stretch: PracticeStretch) async {
        do {
            let state = try await service.perform { _ in try stretch.play(played: move.uci) }
            if cancelled { return }
            playerMoves = Int(state.playerMoves)
            if state.end != nil {
                await review(stretch)
                return
            }
            let started = ContinuousClock.now
            let (bot, after) = try await service.perform { engine in
                let m = try stretch.botMove(engine: engine)
                return (m, stretch.state())
            }
            let waited = ContinuousClock.now - started
            if waited < pacing { try? await Task.sleep(for: pacing - waited) }
            if cancelled { return }
            lastBotMove = bot
            let words = try? playLine(fen: fen, moves: [bot.uci]).first?.words
            if after.end != nil {
                fen = after.fen
                lastMove = MoveSquares(uci: bot.uci)
                lastMoveWords = words
                await review(stretch)
            } else {
                handOver(fen: after.fen, last: MoveSquares(uci: bot.uci), words: words)
            }
        } catch is CancellationError {
            return
        } catch {
            if !cancelled { stage = .failed(userMessage(for: error)) }
        }
    }

    /// Stop before the moves are all played and review what there is.
    public func stopEarly() {
        guard let stretch, stage == .yourMove, playerMoves > 0 else { return }
        stage = .reviewing
        legalMoves = []
        task = Task { [weak self] in await self?.review(stretch) }
    }

    private func review(_ stretch: PracticeStretch) async {
        stage = .reviewing
        legalMoves = []
        do {
            let report = try await service.perform { try stretch.finish(engine: $0) }
            if cancelled { return }
            self.report = report
            explanation = report.explanation
            if let key = keyMove {
                var request = key.judgement.explainRequest(playerLevel: setup.options.level, player: player)
                request.notation = usesNotation
                if let better = try? await explainer.explain(request), !cancelled {
                    explanation = better
                }
            }
            if cancelled { return }
            stage = .done
            onFinish?(report)
        } catch is CancellationError {
            return
        } catch {
            if !cancelled { stage = .failed(userMessage(for: error)) }
        }
    }

    /// Stops any engine work for this stretch. Call when leaving the screen.
    public func cancel() {
        cancelled = true
        task?.cancel()
        analysis?.cancel()
        task = nil
        analysis = nil
    }
}
