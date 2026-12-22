import Foundation
import Observation

/// What the player's own games teach: the positions they got wrong, coming
/// back as practice on a schedule, and the report on what keeps costing
/// them. Saved as JSON in Application Support next to the skill profile. See
/// docs/OWN_GAMES.md.
@MainActor
@Observable
public final class OwnGamesStore {
    /// What the newest games say. Worked out again as games come in.
    public private(set) var report: GamesReport
    /// Games taken in so far.
    public private(set) var gameCount: Int
    /// Bumped whenever a position changes, so counts read again.
    private var changes = 0

    @ObservationIgnored let own: OwnGames
    @ObservationIgnored private let url: URL?
    @ObservationIgnored private let clock: () -> Date
    @ObservationIgnored private var takingIn: Task<Void, Never>?

    /// Loads what's saved at `url` (or starts afresh). A nil `url` keeps it
    /// in memory only, for previews and tests, which can fix the time too.
    public init(url: URL? = OwnGamesStore.defaultURL, clock: @escaping () -> Date = { Date() }) {
        self.url = url
        self.clock = clock
        var loaded: OwnGames?
        if let url, let json = try? String(contentsOf: url, encoding: .utf8) {
            loaded = try? OwnGames(json: json)
            if loaded == nil {
                // Unreadable (from a newer app, or cut short): keep it aside
                // rather than overwrite it.
                let stamp = Int(Date().timeIntervalSince1970)
                let aside = url.deletingPathExtension().appendingPathExtension("unreadable-\(stamp).json")
                try? FileManager.default.moveItem(at: url, to: aside)
            }
        }
        let own = loaded ?? (try! OwnGames(json: nil))
        self.own = own
        self.report = own.report()
        self.gameCount = Int(own.gameCount())
    }

    /// Application Support/ChessCoach/own-games.json.
    public nonisolated static var defaultURL: URL? {
        guard let base = FileManager.default.urls(for: .applicationSupportDirectory, in: .userDomainMask).first
        else { return nil }
        return base.appending(path: "ChessCoach/own-games.json")
    }

    private var now: Int64 { Int64(clock().timeIntervalSince1970) }

    /// Takes in every reviewed game that isn't here yet. Reading reviews
    /// takes a moment, so it happens off the main thread, one run at a time.
    public func takeIn(from library: GameLibrary) async {
        let previous = takingIn
        let own = self.own
        let task = Task { [weak self] in
            await previous?.value
            let taken = await Task.detached(priority: .utility) { own.takeIn(library: library) }.value
            if taken > 0 { self?.changed() }
        }
        takingIn = task
        await task.value
    }

    /// The player deleted a game: its positions go too.
    public func forget(gameID: String) {
        own.forget(gameId: gameID)
        changed()
    }

    /// How many positions there are to practise, all or for one finding.
    public func counts(for finding: FindingKind? = nil) -> OwnCounts {
        _ = changes
        return own.counts(finding: finding, now: now)
    }

    /// The next position to practise, `seen` ones only after the rest.
    public func pick(for finding: FindingKind? = nil, seen: [String] = [], early: Bool = false) -> OwnMistake? {
        own.pick(finding: finding, seen: seen, early: early, now: now)
    }

    /// Records how the player's first move went, and says when the position
    /// comes back.
    @discardableResult
    public func record(_ mistake: OwnMistake, firstMove: String, strong: Bool) -> OwnResult? {
        let result = own.record(id: mistake.id, firstMove: firstMove, strong: strong, now: now)
        changed()
        return result
    }

    private func changed() {
        report = own.report()
        gameCount = Int(own.gameCount())
        changes += 1
        save()
    }

    private func save() {
        guard let url else { return }
        let json = own.toJson()
        do {
            try FileManager.default.createDirectory(at: url.deletingLastPathComponent(), withIntermediateDirectories: true)
            try json.write(to: url, atomically: true, encoding: .utf8)
        } catch {
            // Keep going in memory; the next save tries again.
        }
    }
}

/// Words for the player's own positions and how they're going.
public enum OwnWords {
    /// "your game against the bot today", "your game against rival_one on
    /// Dec 14".
    public static func game(_ m: OwnMistake, now: Date = Date(), calendar: Calendar = .current) -> String {
        let who = m.gameKind == .played ? "the bot" : (m.opponentName.flatMap { $0.isEmpty ? nil : $0 } ?? "an opponent")
        let date = PlayWords.date(m.played, now: now, calendar: calendar)
        let when = date == "Today" || date == "Yesterday" ? date.lowercased() : "on \(date)"
        return "your game against \(who) \(when)"
    }

    /// The start card's words for an own position: which game, whose move,
    /// and that it went wrong, but not how.
    public static func intro(_ m: OwnMistake, now: Date = Date(), calendar: Calendar = .current) -> String {
        let side = m.position.side == .white ? "White" : "Black"
        let again = switch (m.tries, m.times) {
        case (0, 1): "This is where it went wrong."
        case (0, let n): "This has gone wrong in \(n) of your games."
        default: "You've tried this one before."
        }
        return "From \(game(m, now: now, calendar: calendar)). \(again) You're \(side) and it's your move: find something better, then play on against the bot."
    }

    /// "5 ready", "More than 20 ready", or what's coming.
    public static func ready(_ c: OwnCounts, now: Date = Date(), calendar: Calendar = .current) -> String {
        if c.ready > 20 { return "More than 20 ready" }
        if c.ready > 0 { return "\(c.ready) ready" }
        if let next = c.next { return "Next one \(back(next, now: now, calendar: calendar))" }
        return c.learned > 0 ? "All learned" : "None yet"
    }

    /// "tomorrow", "in 3 days", "later today".
    public static func back(_ at: Int64, now: Date = Date(), calendar: Calendar = .current) -> String {
        let date = Date(timeIntervalSince1970: TimeInterval(at))
        let days = calendar.dateComponents(
            [.day], from: calendar.startOfDay(for: now), to: calendar.startOfDay(for: date)
        ).day ?? 0
        switch days {
        case ...0: return "later today"
        case 1: return "tomorrow"
        default: return "in \(days) days"
        }
    }
}

/// How a try at one of the player's own positions went, for the card over
/// the results.
public struct OwnMistakeResult: Equatable, Sendable {
    public let mistake: OwnMistake
    public let result: OwnResult
    public let words: String

    public var headline: String {
        if result.right { return result.learned ? "You've got this one now" : "You got it this time" }
        return result.sameMove ? "The same slip as in the game" : "Not this time either"
    }

    public init(mistake: OwnMistake, result: OwnResult, now: Date = Date(), calendar: Calendar = .current) {
        self.mistake = mistake
        self.result = result
        var parts: [String] = []
        // What they did in the game, told now that it can't give it away.
        if let played = mistake.position.pitfall, !result.sameMove,
           let step = try? playLineFor(fen: mistake.position.fen, moves: [played], player: mistake.position.side).first {
            parts.append("In the game: \(Self.lowercasedFirst(step.words))")
        }
        if result.learned {
            parts.append("You've found a good move three times in a row, days apart, so it won't come back unless it happens in a new game.")
        } else {
            parts.append("It comes back \(OwnWords.back(result.back, now: now, calendar: calendar)).")
        }
        self.words = parts.joined(separator: " ")
    }

    private static func lowercasedFirst(_ s: String) -> String { s.prefix(1).lowercased() + s.dropFirst() }
}
