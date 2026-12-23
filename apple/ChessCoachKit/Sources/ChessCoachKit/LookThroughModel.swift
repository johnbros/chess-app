import Foundation
import Observation

/// Looks through saved games that haven't been reviewed yet, newest first,
/// so games brought in from chess.com count without opening each one. Each
/// finished game shows up in the report, the level and practice at once.
///
/// It works while the app is open, one position at a time, and steps aside
/// whenever the player is in the middle of something that needs the engine
/// (`isBusy`).
@MainActor
@Observable
public final class LookThroughModel {
    public enum Phase: Equatable, Sendable {
        case idle
        case startingEngine
        /// On game `number` of `count`.
        case looking(number: Int, count: Int, progress: Double)
        case failed(String)
    }

    public private(set) var phase: Phase = .idle
    public private(set) var isRunning = false
    /// Games in the list still to look through.
    public private(set) var waiting = 0

    @ObservationIgnored private let library: GameLibrary
    @ObservationIgnored private let own: OwnGamesStore
    @ObservationIgnored private let skill: SkillStore?
    @ObservationIgnored private let makeService: @Sendable () async throws -> CoachService
    @ObservationIgnored private var task: Task<Void, Never>?
    /// True while the player needs the engine: a game on the board, say.
    @ObservationIgnored public var isBusy: @MainActor () -> Bool = { false }
    @ObservationIgnored public var options: ReviewOptions = .standard
    /// How long to wait before asking `isBusy` again.
    @ObservationIgnored var busyPause: Duration = .seconds(1)

    /// Games looked through for one press.
    public static let batch = 10

    public init(
        library: GameLibrary,
        own: OwnGamesStore,
        skill: SkillStore?,
        makeService: @escaping @Sendable () async throws -> CoachService = { try await SharedCoach.service() }
    ) {
        self.library = library
        self.own = own
        self.skill = skill
        self.makeService = makeService
    }

    /// Games it would look through next.
    public var nextCount: Int { min(waiting, Self.batch) }

    /// The games still to look through, newest first: finished, the
    /// player's side known, long enough to say something, and with no
    /// review or one made by older judging.
    private func unreviewed() -> [SavedGameSummary] {
        library.list().filter { $0.isFinished && $0.player != nil && !$0.reviewIsCurrent && $0.plies >= 10 }
    }

    /// Counts the games again, and takes in any reviewed since.
    public func refresh() async {
        waiting = unreviewed().count
        await own.takeIn(from: library)
    }

    /// Looks through the next few games.
    public func start() {
        guard !isRunning else { return }
        isRunning = true
        task = Task { [weak self] in
            await self?.run()
            self?.isRunning = false
        }
    }

    /// Stops after the position in hand. Games done so far stay done.
    public func stop() {
        task?.cancel()
    }

    /// Waits for the run in hand, for tests.
    func finished() async { await task?.value }

    private func run() async {
        let games = Array(unreviewed().prefix(Self.batch))
        guard !games.isEmpty else {
            waiting = 0
            phase = .idle
            return
        }
        phase = .startingEngine
        do {
            let service = try await makeService()
            var work = SavedGameWork(library: library)
            work.options = options
            var done = 0
            var problem: (any Error)?
            for (i, game) in games.enumerated() {
                try Task.checkCancellation()
                phase = .looking(number: i + 1, count: games.count, progress: 0)
                do {
                    try await look(at: game, number: i + 1, of: games.count, work: work, service: service)
                    done += 1
                } catch let error where !(error is CancellationError) {
                    // One game that can't be read doesn't hold up the rest.
                    problem = error
                }
                await refresh()
            }
            if done == 0, let problem { throw problem }
            phase = .idle
        } catch is CancellationError {
            phase = .idle
        } catch {
            phase = .failed(gameMessage(for: error))
        }
        await refresh()
    }

    private func look(
        at game: SavedGameSummary, number: Int, of count: Int, work: SavedGameWork, service: CoachService
    ) async throws {
        // Opened, or deleted, by the player meanwhile.
        guard let current = library.list().first(where: { $0.id == game.id }), !current.reviewIsCurrent else { return }
        let review = try await work.review(
            current, level: skill?.level, service: service,
            progress: { progress in
                Task { @MainActor [weak self] in
                    guard let self, case .looking(number, _, let shown) = self.phase, progress.fraction > shown
                    else { return }
                    self.phase = .looking(number: number, count: count, progress: progress.fraction)
                }
            },
            ready: { [weak self] in try await self?.waitUntilFree() }
        )
        if let skill, let players = service.humanPlayers {
            _ = await work.record(review, of: current, skill: skill, players: players)
        }
    }

    private func waitUntilFree() async throws {
        while isBusy() {
            try await Task.sleep(for: busyPause)
        }
    }
}
