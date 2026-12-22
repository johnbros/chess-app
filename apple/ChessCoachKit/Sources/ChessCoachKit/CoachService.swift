import Foundation

/// How far a review has got.
public struct ReviewProgress: Hashable, Sendable {
    public let analysed: Int
    public let total: Int

    public init(analysed: Int, total: Int) {
        self.analysed = analysed
        self.total = total
    }

    public var fraction: Double { total == 0 ? 1 : Double(analysed) / Double(total) }
}

/// Owns the engine. Engine calls block, so they run one at a time on a
/// background queue, and cancelling the calling task stops the search.
public final class CoachService: Sendable {
    public let engine: CoachEngine
    /// Maia, for how players at the reader's rating would play each
    /// mistake. Nil when its networks weren't found.
    public let humanPlayers: HumanPlayers?
    private let queue: DispatchQueue

    private init(engine: CoachEngine, humanPlayers: HumanPlayers?, queue: DispatchQueue) {
        self.engine = engine
        self.humanPlayers = humanPlayers
        self.queue = queue
    }

    /// Starts the built-in Stockfish. `networkPath` is the network file (or
    /// a folder holding it); nil searches $CHESS_COACH_NET and nets/ folders.
    /// `humanPlayersFolder` holds the Maia networks; nil searches for them.
    /// Loading the network takes a moment, so this is async.
    public static func start(
        networkPath: String? = nil,
        threads: Int? = nil,
        hashMegabytes: Int? = nil,
        humanPlayersFolder: String? = nil
    ) async throws -> CoachService {
        let queue = DispatchQueue(label: "chess-coach.engine", qos: .userInitiated)
        let engine = try await run(on: queue) { () throws -> CoachEngine in
            let engine = try CoachEngine(networkPath: networkPath)
            if let threads { try engine.setOption(name: "Threads", value: String(threads)) }
            if let hashMegabytes { try engine.setOption(name: "Hash", value: String(hashMegabytes)) }
            return engine
        }
        let players = try await run(on: queue) { () -> HumanPlayers? in
            if let humanPlayersFolder { return try? HumanPlayers.load(folder: humanPlayersFolder) }
            return HumanPlayersLocator.load()
        }
        return CoachService(engine: engine, humanPlayers: players, queue: queue)
    }

    /// Uses an external UCI engine instead, e.g. a Stockfish binary.
    public static func uci(path: String) async throws -> CoachService {
        let queue = DispatchQueue(label: "chess-coach.engine", qos: .userInitiated)
        let engine = try await run(on: queue) { try CoachEngine.uci(path: path) }
        let players = try await run(on: queue) { HumanPlayersLocator.load() }
        return CoachService(engine: engine, humanPlayers: players, queue: queue)
    }

    /// A sensible engine setup for this device: a few threads, more on Macs.
    public static func startForThisDevice(networkPath: String? = nil) async throws -> CoachService {
        let cores = ProcessInfo.processInfo.activeProcessorCount
        #if os(macOS)
        return try await start(networkPath: networkPath, threads: max(1, min(cores - 1, 8)), hashMegabytes: 128)
        #else
        return try await start(networkPath: networkPath, threads: max(1, min(cores / 2, 2)), hashMegabytes: 32)
        #endif
    }

    public var engineName: String { engine.name() }

    /// Runs `work` with the engine on the engine queue.
    public func perform<T: Sendable>(_ work: @escaping @Sendable (CoachEngine) throws -> T) async throws -> T {
        let engine = self.engine
        let queue = self.queue
        let running = RunningFlag()
        return try await withTaskCancellationHandler {
            try Task.checkCancellation()
            let value: T = try await Self.run(on: queue) {
                running.set(true)
                defer { running.set(false) }
                return try work(engine)
            }
            try Task.checkCancellation()
            return value
        } onCancel: {
            // Only stop the search if it is this task's: while the work is
            // still queued, another caller may be the one searching.
            if running.get() { engine.stop() }
        }
    }

    /// The "how would you move here?" loop: judges `move` (SAN or UCI) in
    /// the position `fen`.
    public func judge(fen: String, move: String, options: ReviewOptions = .standard) async throws -> MoveJudgement {
        try await perform { try judgeMove(engine: $0, fen: fen, played: move, options: options) }
    }

    /// The engine's top lines in a position.
    public func analyse(fen: String, limits: SearchLimits, lines: UInt32 = 3) async throws -> [EngineLine] {
        try await perform { try analysePosition(engine: $0, fen: fen, limits: limits, multipv: lines) }
    }

    /// Reviews a whole game, one position at a time so `progress` can move
    /// and cancelling stops between positions. `ready` is awaited before
    /// each one, so a review in the background can let others go first.
    public func review(
        pgn: String,
        options: ReviewOptions = .standard,
        progress: @escaping @Sendable (ReviewProgress) -> Void = { _ in },
        ready: @escaping @Sendable () async throws -> Void = {}
    ) async throws -> GameReview {
        let live = try LiveReview.fromPgn(pgn: pgn, options: options)
        if let humanPlayers, options.level != nil {
            try live.setHumanPlayers(players: humanPlayers)
        }
        try await ready()
        try await perform { try $0.newGame() }
        let total = Int(try live.moveCount()) + 1
        var left = Int(try live.pending())
        progress(ReviewProgress(analysed: total - left, total: total))
        while left > 0 {
            try await ready()
            _ = try await perform { try live.analyseNext(engine: $0) }
            let now = Int(try live.pending())
            progress(ReviewProgress(analysed: total - now, total: total))
            // finish() analyses anything left, so never spin here.
            if now >= left { break }
            left = now
        }
        try await ready()
        return try await perform { try live.finish(engine: $0) }
    }

    /// Runs blocking work on `queue` without holding up a Swift thread.
    static func run<T: Sendable>(on queue: DispatchQueue, _ work: @escaping @Sendable () throws -> T) async throws -> T {
        try await withCheckedThrowingContinuation { continuation in
            queue.async {
                continuation.resume(with: Result { try work() })
            }
        }
    }
}

/// Whether a piece of queued work has started.
private final class RunningFlag: @unchecked Sendable {
    private let lock = NSLock()
    private var value = false
    func set(_ new: Bool) { lock.withLock { value = new } }
    func get() -> Bool { lock.withLock { value } }
}
