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
/// the review analyses positions while the player thinks. Call `pause()`
/// when the screen goes out of sight and `resume()` when it is back (the
/// bot's move or the review that was on its way carries on); `cancel()`
/// drops the stretch for good.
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
    /// The player's moves made, and how many the stretch asks for. A
    /// practice stretch works its length out as it goes (`untilSettled`), so
    /// `target` can change after each of the bot's moves and isn't shown.
    public private(set) var playerMoves: Int = 0
    public private(set) var target: Int
    /// The side the player has.
    public private(set) var player: Side
    /// The bot's last move.
    public private(set) var lastBotMove: BotMove?
    public private(set) var report: StretchReport?
    /// Each of the player's moves, and the bot's slips the stretch turned on,
    /// explained by the explainer (Apple's on-device model where there is
    /// one), by ply. The key move is written before the results show; the
    /// others follow while the player reads.
    public private(set) var explanations: [UInt32: Explanation] = [:]
    /// The moves still being explained.
    public private(set) var explaining: Set<UInt32> = []
    /// The key move explained (by the explainer, else the templates).
    public var explanation: Explanation? {
        guard let key = keyMove else { return report?.explanation }
        return explanation(for: key)
    }
    /// The plain-words line for the move just played on the board.
    public var lastMoveWords: String? { lastStep?.words }
    /// The same move in chess notation, "Qxf7+".
    public var lastMoveSan: String? { lastStep?.san }
    private var lastStep: LineStep?
    /// Called once with the report when the review is done.
    @ObservationIgnored public var onFinish: ((StretchReport) -> Void)?

    @ObservationIgnored private let service: CoachService
    @ObservationIgnored private let explainer: any Explainer
    @ObservationIgnored private let usesNotation: Bool
    @ObservationIgnored private let pacing: Duration
    @ObservationIgnored private var stretch: PracticeStretch?
    @ObservationIgnored private var task: Task<Void, Never>?
    @ObservationIgnored private var analysis: Task<Void, Never>?
    /// Explaining the player's other moves after the results show.
    @ObservationIgnored private var explainingTask: Task<Void, Never>?
    @ObservationIgnored private var cancelled = false
    /// Set while the screen is away (`pause()`).
    @ObservationIgnored private var paused = false
    /// Bumped by `pause()`: work started before it stops at its next step,
    /// and `resume()` starts the step that is left from the core's state.
    @ObservationIgnored private var generation = 0
    /// The player's move on its way to the core, and their move count
    /// before it, so a resumed stretch can tell whether the core took it.
    @ObservationIgnored private var pendingMove: (move: BoardMove, before: Int)?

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

    /// A stretch on a practice position: its lead-in and the pick's bot,
    /// judged at the player's `level`. The position's length is only a
    /// first guess: the stretch ends once something consequential has
    /// happened and the position has calmed down (docs/PRACTICE.md).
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
            options: o,
            untilSettled: true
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

    /// False for practice, whose length is worked out as it goes: it changes
    /// too often to be worth showing.
    public var showsLength: Bool { !setup.untilSettled }

    /// The stretch in the core, for counting it toward the skill profile
    /// once it's reviewed (`SkillStore.recordPractice`).
    public var practiceStretch: PracticeStretch? { stretch }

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
        (report?.moves ?? []).compactMap { moment(for: $0) }
    }

    /// True for a move of the player's that's worth opening on its own.
    public func opens(_ move: StretchMove) -> Bool {
        move.judgement.verdict.isError || report?.review.greatMoves.contains(move.judgement.ply) == true
    }

    /// The moment for one of the player's moves, if it is worth opening.
    public func moment(for move: StretchMove) -> KeyMoment? {
        guard opens(move), let review = report?.review else { return nil }
        let j = move.judgement
        return KeyMoment(kind: j.verdict.isError ? .miss : .great, judgement: j, player: player, review: review)
    }

    // MARK: Where it turned

    /// The moves, from either side, that changed who was ahead, to list
    /// under "Where it turned". Empty when nothing turned, and when the only
    /// one is the key move: its own card says so (`keySwing`).
    public var turns: [StretchSwing] {
        guard let swings = report?.swings else { return [] }
        return swings.allSatisfy { isKey($0) } ? [] : swings
    }

    /// The key move's swing, when the stretch turned on it.
    public var keySwing: StretchSwing? { report?.swings.first { isKey($0) } }

    /// True for the swing of the move the results open with.
    public func isKey(_ swing: StretchSwing) -> Bool { swing.ply == keyMove?.judgement.ply }

    /// The player's own move a swing is about; nil for the bot's.
    public func move(for swing: StretchSwing) -> StretchMove? {
        report?.moves.first { $0.judgement.ply == swing.ply }
    }

    /// The judgement of the move a swing is about.
    public func judgement(for swing: StretchSwing) -> MoveJudgement? {
        report?.review.moves.first { $0.ply == swing.ply }
    }

    /// A swing opened on the board, told to the player ("they" for the bot).
    public func moment(for swing: StretchSwing) -> KeyMoment? {
        judgement(for: swing).map { KeyMoment(kind: .miss, judgement: $0, player: player, review: report?.review) }
    }

    /// The words about the move at `ply`: the explainer's once written, else
    /// the templates' once the explainer has given up (nil while it writes).
    public func explanation(at ply: UInt32) -> Explanation? {
        if let e = explanations[ply] { return e }
        if explaining.contains(ply) { return nil }
        return report?.moves.first { $0.judgement.ply == ply }?.explanation
            ?? report?.swings.first { $0.ply == ply }?.explanation
    }

    /// A move's explanation: the explainer's once written, else the
    /// templates' once the explainer has given up (nil while it writes).
    public func explanation(for move: StretchMove) -> Explanation? {
        explanation(at: move.judgement.ply)
    }

    /// True while the explainer is still writing about this move.
    public func isExplaining(_ move: StretchMove) -> Bool {
        explaining.contains(move.judgement.ply)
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
        return (try? BoardPlayback.line(from: report.startFen, moves: moves, player: player)) ?? BoardPlayback(startFen: report.startFen, steps: [])
    }

    // MARK: - Running

    /// Sets the stretch up and, after any lead-in, hands the player the move.
    public func start() {
        guard stage == .starting, stretch == nil, !cancelled else { return }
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
                handOver(fen: stretch.startFen(), last: nil, step: nil)
            } else {
                stage = .leadIn
                guard !paused else { return }
                let gen = generation
                task = Task { [weak self] in
                    try? await Task.sleep(for: self?.pacing ?? .zero)
                    guard let self, self.isCurrent(gen) else { return }
                    for step in steps {
                        self.fen = step.fenAfter
                        self.lastMove = MoveSquares(uci: step.uci)
                        self.lastStep = step
                        try? await Task.sleep(for: self.pacing)
                        if !self.isCurrent(gen) { return }
                    }
                    self.finishLeadIn(stretch)
                }
            }
        } catch {
            stage = .failed(userMessage(for: error))
        }
    }

    private func finishLeadIn(_ stretch: PracticeStretch) {
        let steps = stretch.leadInSteps()
        handOver(fen: stretch.startFen(), last: steps.last.flatMap { MoveSquares(uci: $0.uci) },
                 step: steps.last)
    }

    /// True while work started in generation `gen` should go on.
    private func isCurrent(_ gen: Int) -> Bool { !cancelled && generation == gen }

    private func handOver(fen: String, last: MoveSquares?, step: LineStep?) {
        self.fen = fen
        lastMove = last
        lastStep = step
        legalMoves = (try? CoachCore.legalMoves(fen: fen)) ?? []
        selected = nil
        stage = .yourMove
        analyseWhileThinking()
    }

    /// Reviews positions in the background while the player thinks, one at a
    /// time, so their move waits for at most one search.
    private func analyseWhileThinking() {
        guard analysis == nil, !paused, let stretch else { return }
        let gen = generation
        analysis = Task { [weak self] in
            while let self, self.isCurrent(gen), self.stage == .yourMove {
                guard let left = try? await self.service.perform({ try stretch.analyseNext(engine: $0) }), left > 0
                else { break }
            }
            if let self, self.generation == gen { self.analysis = nil }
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
        if let step = try? playLineFor(fen: fen, moves: [move.uci], player: player).first {
            fen = step.fenAfter
            lastStep = step
        }
        lastMove = MoveSquares(uci: move.uci)
        legalMoves = []
        selected = nil
        stage = .botThinking
        pendingMove = (move, playerMoves)
        guard !paused else { return }
        let gen = generation
        task = Task { [weak self] in
            await self?.takeMove(move, stretch: stretch, gen: gen)
        }
    }

    /// Gives the core the player's move, then plays the bot's answer.
    private func takeMove(_ move: BoardMove, stretch: PracticeStretch, gen: Int) async {
        do {
            let state = try await service.perform { _ in try stretch.play(played: move.uci) }
            pendingMove = nil
            guard isCurrent(gen) else { return }
            playerMoves = Int(state.playerMoves)
            if state.end != nil {
                await review(stretch)
                return
            }
            await botTurn(stretch, gen: gen)
        } catch {
            failed(error, gen: gen)
        }
    }

    /// The bot's move, then the player's turn (or the review at the end).
    private func botTurn(_ stretch: PracticeStretch, gen: Int) async {
        do {
            let started = ContinuousClock.now
            let (bot, after) = try await service.perform { engine in
                let m = try stretch.botMove(engine: engine)
                return (m, stretch.state())
            }
            let waited = ContinuousClock.now - started
            if waited < pacing { try? await Task.sleep(for: pacing - waited) }
            guard isCurrent(gen) else { return }
            target = Int(after.target)
            lastBotMove = bot
            let step = try? playLineFor(fen: fen, moves: [bot.uci], player: player).first
            if after.end != nil {
                fen = after.fen
                lastMove = MoveSquares(uci: bot.uci)
                lastStep = step
                await review(stretch)
            } else {
                handOver(fen: after.fen, last: MoveSquares(uci: bot.uci), step: step)
            }
        } catch {
            failed(error, gen: gen)
        }
    }

    /// After a pause during the bot's turn: picks up from where the core is.
    /// The step in hand when the screen went away finished in the core, but
    /// its result wasn't shown.
    private func carryOn(_ stretch: PracticeStretch, gen: Int) async {
        do {
            let state = try await service.perform { _ in stretch.state() }
            guard isCurrent(gen) else { return }
            if let pending = pendingMove, state.end == nil, state.playersTurn,
               Int(state.playerMoves) == pending.before {
                // The core never got the player's move: give it now.
                await takeMove(pending.move, stretch: stretch, gen: gen)
                return
            }
            pendingMove = nil
            playerMoves = Int(state.playerMoves)
            target = Int(state.target)
            let last = state.lastMove
            let step = last.flatMap { try? playLineFor(fen: fen, moves: [$0], player: self.player).first }
            if state.end != nil {
                if state.fen != fen {
                    fen = state.fen
                    lastMove = last.flatMap { MoveSquares(uci: $0) }
                    lastStep = step
                }
                await review(stretch)
            } else if state.playersTurn {
                // The bot answered while the screen was away.
                handOver(fen: state.fen, last: last.flatMap { MoveSquares(uci: $0) }, step: step)
            } else {
                await botTurn(stretch, gen: gen)
            }
        } catch {
            failed(error, gen: gen)
        }
    }

    private func failed(_ error: any Error, gen: Int) {
        if error is CancellationError { return }
        if isCurrent(gen) { stage = .failed(userMessage(for: error)) }
    }

    /// Stop before the moves are all played and review what there is.
    public func stopEarly() {
        guard let stretch, stage == .yourMove, playerMoves > 0 else { return }
        stage = .reviewing
        legalMoves = []
        task = Task { [weak self] in await self?.review(stretch) }
    }

    /// The review. Not stopped by `pause()`: it is the last step and short,
    /// so it lands even if the screen went away meanwhile.
    private func review(_ stretch: PracticeStretch) async {
        stage = .reviewing
        legalMoves = []
        guard report == nil else {
            stage = .done
            return
        }
        do {
            let report = try await service.perform { try stretch.finish(engine: $0) }
            if cancelled { return }
            // Every move gets explained, the key move first so the results
            // open with it; the rest are written while the player reads: the
            // bot's slips the stretch turned on, then the player's moves.
            let slips = report.swings.filter { !$0.mine }.compactMap { swing in
                report.review.moves.first { $0.ply == swing.ply }
            }
            let mine = report.moves.map(\.judgement)
            explaining = Set((slips + mine).map(\.ply))
            self.report = report
            if let key = keyMove {
                await explain(key.judgement)
            }
            if cancelled { return }
            stage = .done
            onFinish?(report)
            let rest = (slips + mine).filter { $0.ply != keyMove?.judgement.ply }
            explainingTask = Task { [weak self] in
                for move in rest {
                    guard let self, !self.cancelled, !Task.isCancelled else { return }
                    await self.explain(move)
                }
            }
        } catch is CancellationError {
            return
        } catch {
            if !cancelled { stage = .failed(userMessage(for: error)) }
        }
    }

    /// Has the explainer write about one move, the player's or the bot's; the
    /// templates' words stand if it fails.
    private func explain(_ judgement: MoveJudgement) async {
        let ply = judgement.ply
        var request = judgement.explainRequest(playerLevel: setup.options.level, player: player)
        request.notation = usesNotation
        let written = try? await explainer.explain(request)
        if cancelled { return }
        if let written { explanations[ply] = written }
        explaining.remove(ply)
    }

    // MARK: - Leaving the screen

    /// True once `cancel()` has dropped the stretch.
    public var isCancelled: Bool { cancelled }

    /// The screen went out of sight (another tab, the app in the
    /// background): no new engine work starts, and the step in hand stops
    /// once its engine call returns. `resume()` carries on from there.
    public func pause() {
        guard !cancelled, !paused else { return }
        paused = true
        generation += 1
        // The background analysis stops after the position in hand.
        analysis = nil
    }

    /// The screen is back: carries on with the step left when it went away
    /// (the lead-in, the bot's move or the review).
    public func resume() {
        guard paused, !cancelled else { return }
        paused = false
        guard let stretch else { return }
        let gen = generation
        let previous = task
        switch stage {
        case .starting, .done, .failed:
            return
        case .yourMove:
            analyseWhileThinking()
        case .leadIn:
            task = Task { [weak self] in
                await previous?.value
                guard let self, self.isCurrent(gen), self.stage == .leadIn else { return }
                self.finishLeadIn(stretch)
            }
        case .botThinking:
            task = Task { [weak self] in
                await previous?.value
                guard let self, self.isCurrent(gen), self.stage == .botThinking else { return }
                await self.carryOn(stretch, gen: gen)
            }
        case .reviewing:
            task = Task { [weak self] in
                await previous?.value
                guard let self, self.isCurrent(gen), self.stage == .reviewing else { return }
                await self.review(stretch)
            }
        }
    }

    /// Stops any engine work for this stretch for good. For a stretch that
    /// is being thrown away; a screen going out of sight calls `pause()`.
    public func cancel() {
        cancelled = true
        task?.cancel()
        analysis?.cancel()
        explainingTask?.cancel()
        task = nil
        analysis = nil
        explainingTask = nil
    }
}

// MARK: - Lesson play-outs

extension PlayOutGoal {
    /// The stretch goal for a lesson's play-out goal.
    public var stretchGoal: StretchGoal {
        switch self {
        case .checkmate: .checkmate
        case .winMaterial: .winMaterial
        case .convert: .convert
        case .keepAdvantage: .keepAdvantage
        case .draw: .draw
        }
    }
}

extension StretchSetup {
    /// The bot's level when neither the step nor the profile gives one.
    public static let defaultPlayOutBot: UInt16 = 800

    /// The stretch for a lesson's "play it out" step: its position, lead-in,
    /// move count and goal. The bot plays at the step's level if it sets
    /// one, else at the player's challenge level (just above them), and its
    /// slips leave chances in `teach` and the lesson's `topics`. Moves are
    /// judged at the player's `level`.
    public static func playOut(
        _ step: PlayOutStep,
        level: UInt16?,
        challenge: UInt16?,
        teach: [SkillArea] = [],
        topics: [LessonTopic] = [],
        options: ReviewOptions = StretchModel.defaultOptions,
        seed: UInt64 = UInt64.random(in: 1...UInt64.max)
    ) -> StretchSetup {
        var o = options
        o.level = level
        let bot = step.bot ?? challenge ?? level ?? defaultPlayOutBot
        return StretchSetup(
            fen: step.fen,
            leadIn: step.leadIn,
            moves: step.moves,
            botLevel: min(max(bot, 400), UInt16(LevelChoice.highest)),
            goal: step.goal.stretchGoal,
            seed: seed,
            teach: teach,
            teachTopics: topics.map { lessonTopicName(topic: $0) },
            options: o
        )
    }

    /// The same, with the level, the bot and the areas to teach from the
    /// player's skill profile (nil: no profile yet).
    @MainActor
    public static func playOut(
        _ step: PlayOutStep,
        skill: SkillStore?,
        topics: [LessonTopic] = [],
        options: ReviewOptions = StretchModel.defaultOptions,
        seed: UInt64 = UInt64.random(in: 1...UInt64.max)
    ) -> StretchSetup {
        playOut(
            step,
            level: skill?.level,
            challenge: skill?.challenge.level,
            teach: skill?.teachingAreas ?? [],
            topics: topics,
            options: options,
            seed: seed
        )
    }
}
