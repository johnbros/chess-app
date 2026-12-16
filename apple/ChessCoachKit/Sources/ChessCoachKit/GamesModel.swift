import Foundation
import Observation

extension GameLibrary {
    /// Application Support/ChessCoach/games.
    public nonisolated static var defaultFolder: URL? {
        guard let base = FileManager.default.urls(for: .applicationSupportDirectory, in: .userDomainMask).first
        else { return nil }
        return base.appending(path: "ChessCoach/games")
    }

    /// The player's games in the default folder. Nil only if the folder
    /// can't be made.
    public static func openDefault() -> GameLibrary? {
        guard let folder = defaultFolder else { return nil }
        return try? GameLibrary.open(folder: folder.path)
    }
}

/// The game list: games played against the bot and imported from
/// chess.com, newest first, and the chess.com import.
@MainActor
@Observable
public final class GamesModel {
    public enum ImportPhase: Equatable, Sendable {
        case idle
        case importing
        case done(ChessComImport)
        case failed(String)
    }

    public private(set) var games: [SavedGameSummary] = []
    public private(set) var importPhase: ImportPhase = .idle
    /// The chess.com username last imported, remembered for next time.
    public var username: String {
        didSet { defaults.set(username, forKey: Self.usernameKey) }
    }
    public private(set) var failure: String?

    public let library: GameLibrary
    public let skill: SkillStore?
    @ObservationIgnored let makeService: @Sendable () async throws -> CoachService
    @ObservationIgnored let explainer: any Explainer
    @ObservationIgnored private let importer: ChessComImporter
    @ObservationIgnored private let defaults: UserDefaults

    public static let usernameKey = "chesscomUsername"

    public init(
        library: GameLibrary,
        skill: SkillStore? = nil,
        importer: ChessComImporter = ChessComImporter(),
        explainer: any Explainer = Explainers.best(),
        defaults: UserDefaults = .standard,
        makeService: @escaping @Sendable () async throws -> CoachService = { try await SharedCoach.service() }
    ) {
        self.library = library
        self.skill = skill
        self.importer = importer
        self.explainer = explainer
        self.defaults = defaults
        self.makeService = makeService
        self.username = defaults.string(forKey: Self.usernameKey) ?? ""
        refresh()
    }

    /// Reads the list again (after a game was played, say).
    public func refresh() {
        games = library.list()
    }

    /// The game still being played, if any.
    public var unfinished: SavedGameSummary? { games.first { !$0.isFinished } }

    public func delete(_ game: SavedGameSummary) {
        do {
            try library.delete(id: game.id)
            failure = nil
        } catch {
            failure = gameMessage(for: error)
        }
        refresh()
    }

    public var canImport: Bool {
        importPhase != .importing && chesscomUsernameValid(username: username.trimmingCharacters(in: .whitespaces))
    }

    /// Brings in the newest two months of `username`'s games from chess.com.
    public func importFromChessCom() async {
        guard importPhase != .importing else { return }
        let name = username.trimmingCharacters(in: .whitespacesAndNewlines)
        username = name
        importPhase = .importing
        let library = self.library
        let importer = self.importer
        do {
            let report = try await importer.run(username: name, into: library)
            importPhase = .done(report)
        } catch {
            importPhase = .failed(gameMessage(for: error))
        }
        refresh()
    }

    /// Back to the import form, as before an import.
    public func resetImport() {
        if importPhase != .importing { importPhase = .idle }
    }

    /// What an import did, in words: "Added 12 games from chess.com."
    public static func importWords(_ r: ChessComImport) -> String {
        var parts: [String] = []
        if r.added == 0 {
            parts.append(r.alreadyHad > 0 || r.tooOld > 0 ? "No new games: you have these already." : "No games found in the last two months.")
        } else {
            parts.append("Added \(r.added) \(r.added == 1 ? "game" : "games") from chess.com.")
        }
        if r.notStandard > 0 {
            parts.append("Left out \(r.notStandard) \(r.notStandard == 1 ? "game" : "games") of other kinds of chess.")
        }
        if r.tooOld > 0 {
            parts.append("Left out \(r.tooOld) older \(r.tooOld == 1 ? "game" : "games"): only your newest \(gamesKept()) chess.com games are kept.")
        }
        return parts.joined(separator: " ")
    }

    /// The model behind one game's review screen.
    public func open(_ game: SavedGameSummary) -> SavedGameModel {
        SavedGameModel(game: game, library: library, skill: skill, explainer: explainer, makeService: makeService)
    }
}

/// One saved game's review: opened at once when the review is saved with
/// the game, made (and saved) otherwise. The game counts toward the skill
/// profile the first time it is reviewed.
@MainActor
@Observable
public final class SavedGameModel {
    public enum Phase: Equatable, Sendable {
        case loading
        case startingEngine
        case reviewing(ReviewProgress)
        case ready
        case failed(String)
    }

    public let game: SavedGameSummary
    public private(set) var phase: Phase = .loading
    /// The review on screen, once ready.
    public private(set) var review: ReviewModel?
    /// The engine, for trying positions again; may come after the review.
    public private(set) var service: CoachService?
    /// The side the player had (White when unknown).
    public var player: Side { game.player ?? .white }

    @ObservationIgnored private let library: GameLibrary
    @ObservationIgnored private let skill: SkillStore?
    @ObservationIgnored private let explainer: any Explainer
    @ObservationIgnored private let makeService: @Sendable () async throws -> CoachService
    @ObservationIgnored private var task: Task<Void, Never>?
    @ObservationIgnored private var recorded: Bool
    /// Review options for a game with no saved review: the usual depth.
    @ObservationIgnored public var options: ReviewOptions = .standard

    public init(
        game: SavedGameSummary,
        library: GameLibrary,
        skill: SkillStore?,
        explainer: any Explainer = Explainers.best(),
        makeService: @escaping @Sendable () async throws -> CoachService = { try await SharedCoach.service() }
    ) {
        self.game = game
        self.library = library
        self.skill = skill
        self.explainer = explainer
        self.makeService = makeService
        self.recorded = game.recorded
        self.service = SharedCoach.current
    }

    /// Opens the review: at once if saved, else reviews the game now.
    public func load() {
        guard task == nil, review == nil else { return }
        task = Task { await self.loadNow() }
    }

    public func cancel() {
        task?.cancel()
        task = nil
        if review == nil { phase = .loading }
    }

    func loadNow() async {
        defer { task = nil }
        do {
            if let saved = try library.review(id: game.id) {
                show(saved)
                if service == nil { service = try? await makeService() }
                await record(saved)
                return
            }
            let pgn = try library.pgn(id: game.id)
            if service == nil {
                phase = .startingEngine
                service = try await makeService()
            }
            guard let service else { return }
            var options = self.options
            options.side = game.player
            if options.level == nil {
                options.level = skill?.level ?? ownRating(pgn)
            }
            // Against the bot its level says how hard it punishes; a
            // chess.com rating is on another scale, so it isn't used.
            options.opponentLevel = game.botLevel
            phase = .reviewing(ReviewProgress(analysed: 0, total: Int(game.plies) + 1))
            let review = try await service.review(pgn: pgn, options: options) { progress in
                Task { @MainActor [weak self] in
                    guard let self, case .reviewing(let shown) = self.phase, progress.analysed > shown.analysed
                    else { return }
                    self.phase = .reviewing(progress)
                }
            }
            try? library.saveReview(id: game.id, review: review)
            show(review)
            await record(review)
        } catch is CancellationError {
            return
        } catch {
            phase = .failed(gameMessage(for: error))
        }
    }

    /// The player's own rating from the game's headers, for pitching the
    /// review before the profile knows their level.
    private func ownRating(_ pgn: String) -> UInt16? {
        guard let headers = try? importPgn(pgn: pgn).headers, let side = game.player else { return nil }
        return side == .white ? headers.whiteElo : headers.blackElo
    }

    private func show(_ review: GameReview) {
        let model = ReviewModel(options: review.options, explainer: explainer, service: service)
        model.show(review)
        // Explanations talk about the other side as "they".
        model.setPlayer(player)
        self.review = model
        phase = .ready
    }

    /// Adds the game to the skill profile, once. The library's claim makes
    /// it once across screens too: the game played on the Play screen, or
    /// the same game open twice, counts a single time.
    private func record(_ review: GameReview) async {
        guard !recorded, let skill, let side = game.player,
              let players = service?.humanPlayers,
              let pgn = try? library.pgn(id: game.id)
        else { return }
        recorded = true
        guard (try? library.claimRecording(id: game.id)) == true else { return }
        do {
            try await skill.record(
                pgn: pgn, review: review, side: side, players: players,
                opponentRating: game.botLevel, againstBot: game.botLevel != nil,
                hintedPlies: game.hintedPlies
            )
            try? library.finishRecording(id: game.id, counted: true)
        } catch {
            try? library.finishRecording(id: game.id, counted: false)
            recorded = false
        }
    }
}
