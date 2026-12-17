import Foundation
import Observation

/// A game against the bot: pick a side and the bot's level, play on the
/// board, and the finished game opens straight into its review. The game is
/// saved after every move, so it can be carried on after the app is closed.
/// The bot plays at the level the skill profile picks (docs/BOT.md); the
/// review runs underneath while the player thinks (docs/PLAY.md).
@MainActor
@Observable
public final class PlayModel {
    public enum SideChoice: String, CaseIterable, Identifiable, Sendable {
        case white, black, random
        public var id: String { rawValue }
        public var name: String {
            switch self {
            case .white: "White"
            case .black: "Black"
            case .random: "Random"
            }
        }
    }

    public enum Phase: Equatable, Sendable {
        /// Choosing a side and the bot's level.
        case setup
        /// Getting the engine and the bot ready.
        case starting
        case playing
        /// The game is over and the review is being finished.
        case reviewing(ReviewProgress)
        /// The review is ready (`review`).
        case reviewed
        case failed(String)
    }

    /// The side the player wants.
    public var sideChoice: SideChoice {
        didSet { defaults.set(sideChoice.rawValue, forKey: Self.sideKey) }
    }
    /// The bot's level when the player picks one; nil plays the level the
    /// skill profile picks.
    public var chosenLevel: UInt16?

    public private(set) var phase: Phase = .setup
    /// The game on the board.
    public private(set) var state: PlayState?
    public private(set) var board: BoardState?
    /// The player's legal moves (none while the bot is to move).
    public private(set) var legalMoves: [BoardMove] = []
    public private(set) var selected: Square?
    /// The moves to choose between when a pawn reaches the last rank.
    public private(set) var promotionChoices: [BoardMove] = []
    public private(set) var botThinking = false
    /// The bot's move failed twice running; `retryBot()` tries again.
    public private(set) var botFailed = false
    /// The unfinished game in the library, to offer to carry on.
    public private(set) var resumable: SavedGameSummary?
    /// The finished game's review.
    public private(set) var review: ReviewModel?
    /// True once the finished game has counted toward the skill profile.
    public private(set) var recorded = false
    /// A problem worth a line on screen that doesn't stop the game (a save
    /// that failed, a move that wasn't taken).
    public private(set) var notice: String?
    public private(set) var service: CoachService?
    /// The hint on screen for this move, once the player asked for one.
    public private(set) var hint: Hint?
    /// True after the second tap: the hint also points at the pieces.
    public private(set) var hintShowsWhere = false
    public private(set) var hintLoading = false

    public let library: GameLibrary
    public let skill: SkillStore?
    /// The review under the game. Shallower in tests.
    @ObservationIgnored public var reviewOptions: ReviewOptions = playReviewOptions()
    /// The shortest time the bot takes to answer, so a reply never feels
    /// instant. Zero in tests.
    @ObservationIgnored public var minimumThinking: Duration = .milliseconds(600)
    /// Tests: awaited as a finished game's recording begins, to hold it there.
    @ObservationIgnored var beforeRecord: (@MainActor () async -> Void)?

    @ObservationIgnored private var game: PlayGame?
    /// The engine's work and the game it is for. A game left behind ("Play
    /// again" while it is still being recorded) finishes on its own, without
    /// holding up the next game's.
    @ObservationIgnored private var engineLoop: (game: PlayGame, task: Task<Void, Never>)?
    @ObservationIgnored private var startTask: Task<Void, Never>?
    @ObservationIgnored private var active = true
    @ObservationIgnored private let explainer: any Explainer
    @ObservationIgnored private let hintWriter: any HintWriter
    /// The move (ply) the hint on screen, or being found, is for.
    @ObservationIgnored private var hintPly: UInt32?
    @ObservationIgnored private let defaults: UserDefaults
    @ObservationIgnored private let makeService: @Sendable () async throws -> CoachService

    public static let sideKey = "playSide"
    /// The levels the player can pick: the human-like bot's range, 400 to
    /// 2600 (`LevelChoice.highest`, `BOT_HIGHEST` in coach-core's bot.rs).
    public static let levels: [UInt16] = Array(stride(from: 400, through: UInt16(LevelChoice.highest), by: 100))

    public init(
        library: GameLibrary,
        skill: SkillStore? = nil,
        service: CoachService? = nil,
        explainer: any Explainer = Explainers.best(),
        hintWriter: any HintWriter = HintWriters.best(),
        defaults: UserDefaults = .standard,
        makeService: @escaping @Sendable () async throws -> CoachService = { try await SharedCoach.service() }
    ) {
        self.library = library
        self.skill = skill
        self.service = service
        self.explainer = explainer
        self.hintWriter = hintWriter
        self.defaults = defaults
        self.makeService = makeService
        self.sideChoice = defaults.string(forKey: Self.sideKey).flatMap(SideChoice.init(rawValue:)) ?? .white
        refresh()
    }

    // MARK: - Setup

    /// Looks again for an unfinished game to carry on.
    public func refresh() {
        resumable = library.unfinished()
    }

    /// The level the skill profile picks for the bot, within the bot's range.
    public var matchedLevel: UInt16 {
        let level = skill?.challenge.level ?? 1000
        return min(max(level, Self.levels.first!), Self.levels.last!)
    }

    /// The level the next game is played at.
    public var botLevel: UInt16 { chosenLevel ?? matchedLevel }

    /// "about 750", or nil before the profile has anything to go on.
    public var playerLevelWords: String? {
        guard let skill, skill.hasEvidence else { return nil }
        return skill.levelWords
    }

    /// Starts a new game. An unfinished game is ended as resigned (and kept
    /// for review), so ask the player first when `resumable` is set.
    public func startNewGame() {
        guard startTask == nil else { return }
        let side: Side = switch sideChoice {
        case .white: .white
        case .black: .black
        case .random: Bool.random() ? .white : .black
        }
        var options = reviewOptions
        options.level = skill?.level
        let settings = PlaySettings(
            player: side,
            level: botLevel,
            teach: skill?.teachingAreas ?? [],
            seed: UInt64.random(in: 1...UInt64.max),
            review: options
        )
        let library = self.library
        begin { players in
            try await Task.detached { try PlayGame(library: library, players: players, settings: settings) }.value
        }
    }

    /// Carries on the unfinished game.
    public func resume() {
        guard startTask == nil else { return }
        let library = self.library
        begin { players in
            guard let game = try await Task.detached(operation: { try resumePlayGame(library: library, players: players) }).value
            else { throw PlayModelError.nothingToResume }
            return game
        }
    }

    private func begin(_ make: @escaping @Sendable (HumanPlayers) async throws -> PlayGame) {
        clearGame()
        phase = .starting
        startTask = Task {
            defer { startTask = nil }
            do {
                let service = try await engine()
                guard let players = service.humanPlayers else { throw PlayModelError.noBot }
                let game = try await make(players)
                self.game = game
                resumable = nil
                apply(game.state())
                phase = .playing
                checkSave()
                runEngine()
            } catch {
                phase = .failed(gameMessage(for: error))
                refresh()
            }
        }
    }

    /// Back to choosing a side and level, after a game or a failure.
    public func backToSetup() {
        clearGame()
        phase = .setup
        refresh()
    }

    private func clearGame() {
        game = nil
        state = nil
        board = nil
        legalMoves = []
        selected = nil
        promotionChoices = []
        botThinking = false
        botFailed = false
        review = nil
        recorded = false
        notice = nil
        clearHint()
    }

    private func engine() async throws -> CoachService {
        if let service { return service }
        let started = try await makeService()
        service = started
        return started
    }

    // MARK: - The board

    public var player: Side { state?.player ?? .white }
    public var flipped: Bool { player == .black }
    public var isOver: Bool { state?.over != nil }
    public var lastMove: MoveSquares? { state?.lastMove.flatMap(MoveSquares.init(uci:)) }

    /// True when the board takes the player's taps.
    public var isPlayersTurn: Bool {
        guard phase == .playing, let state, state.over == nil, !botThinking else { return false }
        return state.sideToMove == state.player
    }

    /// Squares the selected piece can move to.
    public var targets: Set<Square> {
        guard let selected else { return [] }
        return Set(legalMoves.filter { Square($0.from) == selected }.compactMap { Square($0.to) })
    }

    /// Squares holding a piece that can move.
    public var movable: Set<Square> { Set(legalMoves.compactMap { Square($0.from) }) }

    /// Tap a piece, then where it should go. A pawn reaching the last rank
    /// asks which piece it becomes (`promotionChoices`).
    public func tap(_ square: Square) {
        guard isPlayersTurn, promotionChoices.isEmpty else { return }
        if let from = selected {
            let moves = legalMoves.filter { Square($0.from) == from && Square($0.to) == square }
            if moves.count > 1 {
                promotionChoices = moves.sorted { rank($0.promotion) < rank($1.promotion) }
                return
            }
            if let move = moves.first {
                selected = nil
                play(move)
                return
            }
        }
        selected = movable.contains(square) && square != selected ? square : nil
    }

    private func rank(_ piece: PieceKind?) -> Int {
        switch piece {
        case .queen?: 0
        case .knight?: 1
        case .rook?: 2
        case .bishop?: 3
        default: 4
        }
    }

    /// The piece a promoting pawn becomes.
    public func promote(_ move: BoardMove) {
        guard promotionChoices.contains(move) else { return }
        promotionChoices = []
        selected = nil
        play(move)
    }

    public func cancelPromotion() {
        promotionChoices = []
    }

    /// Plays the player's move. It is saved before this returns.
    public func play(_ move: BoardMove) {
        guard isPlayersTurn, let game else { return }
        do {
            apply(try game.playMove(played: move.uci))
            notice = nil
            checkSave()
            runEngine()
        } catch {
            notice = gameMessage(for: error)
        }
    }

    public func resign() {
        guard let game, phase == .playing, !isOver else { return }
        do {
            apply(try game.resign())
            checkSave()
            runEngine()
        } catch {
            notice = gameMessage(for: error)
        }
    }

    private func apply(_ state: PlayState) {
        self.state = state
        board = try? boardState(fen: state.fen)
        legalMoves = game?.legalMoves() ?? []
        selected = nil
        promotionChoices = []
        // A hint is for one position: it goes once a move is made.
        if state.over != nil || hintPly != state.plies { clearHint() }
    }

    private func checkSave() {
        // A game deleted from the list isn't saved any more, on purpose.
        guard let game, !game.wasDeleted() else { return }
        if game.saveError() != nil {
            notice = "Couldn't save the game just now. It's still here; the next move tries again."
        }
    }

    // MARK: - Hints

    /// What the Hint button says: "Show where" once the hint is up and can
    /// point at the pieces, "Hint" otherwise.
    public var hintButtonTitle: String {
        guard let hint, hint.deeper != nil, !hintShowsWhere else { return "Hint" }
        return "Show where"
    }

    /// Whether tapping Hint does anything now: on the player's turn, until
    /// the hint has said all it has.
    public var canAskHint: Bool {
        guard isPlayersTurn, !hintLoading else { return false }
        guard let hint else { return true }
        return hint.deeper != nil && !hintShowsWhere
    }

    /// The hint card is up: the hint, or the search for it.
    public var showsHint: Bool { hint != nil || hintLoading }

    /// The first tap says in a sentence what the bot is trying to do; the
    /// second points at the pieces and squares involved. Neither ever gives
    /// the player's move. Each move the player asks on counts once
    /// (`hintsUsed`), however many taps.
    public func askHint() {
        guard isPlayersTurn, !hintLoading, let game, let service, let state else { return }
        if let hint {
            guard hint.deeper != nil, !hintShowsWhere else { return }
            hintShowsWhere = true
            self.state = game.noteDeeperHint()
            checkSave()
            return
        }
        let ply = state.plies
        let writer = hintWriter
        hintPly = ply
        hintLoading = true
        Task {
            defer { if self.game === game, self.hintPly == ply { self.hintLoading = false } }
            do {
                // The threat search runs on the engine queue, between the
                // review's searches.
                guard let request = try await service.perform({ try game.hint(engine: $0, plies: ply) }),
                      self.game === game, self.state?.plies == ply
                else { return }
                self.state = game.state()
                checkSave()
                let written = try await writer.write(request)
                guard self.game === game, self.hintPly == ply else { return }
                hint = written
            } catch is CancellationError {
                return
            } catch {
                guard self.game === game, self.hintPly == ply else { return }
                notice = "Couldn't find a hint just now."
            }
        }
    }

    /// The squares the second tap marks on the board.
    public var hintSquares: Set<Square> {
        guard hintShowsWhere, let hint else { return [] }
        return Set(hint.squares.compactMap { Square($0) })
    }

    /// Moves of this game the player asked for a hint on.
    public var hintsUsed: Int { Int(state?.hintsUsed ?? 0) }

    private func clearHint() {
        hint = nil
        hintShowsWhere = false
        hintLoading = false
        hintPly = nil
    }

    // MARK: - The engine: the bot's moves and the review underneath

    /// The screen is showing: carry on the bot's move and the review.
    public func appeared() {
        active = true
        refresh()
        // Deleted from the game list, or ended by a game started elsewhere.
        // A game that ended here while the screen was away (the bot's last
        // move, say) is finished on disk too, but keeps its result and goes
        // on to its review.
        if phase == .playing, let game, let state {
            let saved = library.list().first { $0.id == state.id }
            let endedElsewhere = saved?.isFinished == true && state.over == nil
            if saved == nil || game.wasDeleted() || endedElsewhere {
                backToSetup()
                return
            }
        }
        runEngine()
    }

    /// After the bot's move failed twice: try it again.
    public func retryBot() {
        guard botFailed else { return }
        botFailed = false
        notice = nil
        runEngine()
    }

    /// The screen went away: no more engine work after the current search,
    /// which is short and saved when it ends.
    public func disappeared() {
        active = false
    }

    /// Runs the engine for this game until there's nothing to do: the bot's
    /// move when it's its turn, else the next position for the review while
    /// the player thinks, and when the game is over, the rest of the review.
    private func runEngine() {
        guard active, !botFailed, let game, let service else { return }
        if let loop = engineLoop, loop.game === game { return }
        let task = Task {
            await self.engineWork(game, service)
            if self.engineLoop?.game === game { self.engineLoop = nil }
            // A new game began while this one's work was finishing ("Play
            // again" during its recording, say): make sure its work runs.
            if self.game !== game { self.runEngine() }
        }
        engineLoop = (game, task)
    }

    /// Every write here checks `self.game === game` after each wait: the
    /// player may have moved on to another game meanwhile.
    private func engineWork(_ game: PlayGame, _ service: CoachService) async {
        var failures = 0
        while active, self.game === game, !botFailed, !game.wasDeleted() {
            guard let state else { return }
            if state.over != nil {
                if phase == .playing || isReviewing {
                    await finishReview(game, service)
                }
                return
            }
            if game.botToMove() {
                botThinking = true
                let clock = ContinuousClock()
                let start = clock.now
                do {
                    _ = try await service.perform { try game.botMove(engine: $0) }
                    let waited = clock.now - start
                    if waited < minimumThinking { try? await Task.sleep(for: minimumThinking - waited) }
                } catch {
                    guard self.game === game else { return }
                    botThinking = false
                    failures += 1
                    // Once more by itself; after that the player says when.
                    if failures < 2 { continue }
                    botFailed = true
                    notice = "The bot couldn't move: \(gameMessage(for: error))"
                    return
                }
                guard self.game === game else { return }
                botThinking = false
                failures = 0
                apply(game.state())
                checkSave()
                continue
            }
            if game.reviewPending() > 0 {
                // A failed search here only means the end of the game does it.
                guard (try? await service.perform({ try game.analyseNext(engine: $0) })) != nil else { return }
                continue
            }
            return
        }
    }

    private var isReviewing: Bool {
        if case .reviewing = phase { return true }
        return false
    }

    private func finishReview(_ game: PlayGame, _ service: CoachService) async {
        let total = Int(game.state().plies) + 1
        func progress() -> ReviewProgress {
            ReviewProgress(analysed: total - Int(game.reviewPending()), total: total)
        }
        phase = .reviewing(progress())
        do {
            while active, self.game === game, game.reviewPending() > 0 {
                _ = try await service.perform { try game.analyseNext(engine: $0) }
                guard self.game === game else { return }
                phase = .reviewing(progress())
            }
            guard active, self.game === game else { return }
            let review = try await service.perform { try game.finishReview(engine: $0) }
            guard self.game === game else { return }
            let model = ReviewModel(options: review.options, explainer: explainer, service: service)
            model.show(review)
            model.setPlayer(player)
            self.review = model
            phase = .reviewed
            await record(review, game: game, service: service)
        } catch is CancellationError {
            return
        } catch {
            guard self.game === game else { return }
            phase = .failed("The review couldn't be finished: \(gameMessage(for: error)). It's saved; open it from your games to try again.")
        }
    }

    /// Adds the finished game to the skill profile as a game against the
    /// bot at its level, so the bot's level adapts. The library's claim
    /// makes sure it counts once, however many screens have it open. The
    /// player may have started another game meanwhile, so the game's own
    /// state is used, and `recorded` is only set while it's still on screen.
    private func record(_ review: GameReview, game: PlayGame, service: CoachService) async {
        guard let skill, let players = service.humanPlayers else { return }
        let state = game.state()
        if let beforeRecord { await beforeRecord() }
        guard let claimed = try? library.claimRecording(id: state.id) else { return }
        guard claimed else {
            // Counted already, or being counted on another screen.
            if self.game === game { recorded = true }
            return
        }
        do {
            try await skill.record(
                pgn: game.pgn(), review: review, side: state.player, players: players,
                opponentRating: state.botLevel, againstBot: true,
                hintedPlies: game.hintedPlies()
            )
            try? library.finishRecording(id: state.id, counted: true)
            if self.game === game { recorded = true }
        } catch {
            // It is recorded when the game is next opened from the list.
            try? library.finishRecording(id: state.id, counted: false)
        }
    }

    // MARK: - Words

    /// "Your move", "Bot is thinking…", "Check! Your move".
    public var status: String {
        guard let state else { return "" }
        if let over = state.over { return PlayWords.headline(over, player: state.player) }
        if botFailed { return "The bot couldn't move" }
        if botThinking || state.sideToMove != state.player { return "Bot is thinking…" }
        return board?.inCheck == true ? "Check! Your move" : "Your move"
    }

    /// The moves so far in short notation, White's first.
    public var moves: [String] { state?.moves ?? [] }

    /// Who has taken what, for the strips beside the board.
    public var material: Material? { board.map(Material.init) }

    /// "Bot, about 900".
    public var opponentWords: String {
        "Bot, \(PlayWords.level(state?.botLevel ?? botLevel))"
    }
}

public enum PlayModelError: Error, Equatable {
    case noBot
    case nothingToResume

    public var message: String {
        switch self {
        case .noBot: "The bot's files aren't installed, so there's no one to play yet."
        case .nothingToResume: "That game isn't there any more."
        }
    }
}
