import Foundation
import Observation

/// The player's skill profile: a rating estimated from the games they review,
/// and how each area (openings, tactics, endgames...) compares with it.
/// Reviews and explanations are pitched at its level. Saved as JSON in
/// Application Support. See docs/SKILL.md.
@MainActor
@Observable
public final class SkillStore {
    public private(set) var summary: SkillSummary

    @ObservationIgnored private let tracker: SkillTracker
    @ObservationIgnored private let url: URL?
    /// The newest game this store added, so it can be taken back.
    @ObservationIgnored private var lastRecorded: UUID?

    /// Loads the profile saved at `url` (or starts a new one). A nil `url`
    /// keeps it in memory only, for previews and tests.
    public init(url: URL? = SkillStore.defaultURL) {
        self.url = url
        var tracker: SkillTracker?
        if let url, let json = try? String(contentsOf: url, encoding: .utf8) {
            tracker = try? SkillTracker(json: json)
            if tracker == nil {
                // Unreadable (from a newer app, or cut short): keep it aside
                // rather than overwrite it with a new profile.
                let stamp = Int(Date().timeIntervalSince1970)
                let aside = url.deletingPathExtension().appendingPathExtension("unreadable-\(stamp).json")
                try? FileManager.default.moveItem(at: url, to: aside)
            }
        }
        let loaded = tracker ?? (try! SkillTracker(json: nil))
        self.tracker = loaded
        self.summary = loaded.summary()
    }

    /// Application Support/ChessCoach/skill-profile.json.
    public nonisolated static var defaultURL: URL? {
        guard let base = FileManager.default.urls(for: .applicationSupportDirectory, in: .userDomainMask).first
        else { return nil }
        return base.appending(path: "ChessCoach/skill-profile.json")
    }

    /// The profile itself, for core calls that read it (practice picks).
    public var skillTracker: SkillTracker { tracker }

    /// True once there is something to go on: a reviewed game or a rating
    /// the player gave.
    public var hasEvidence: Bool { summary.games > 0 || summary.practice > 0 || summary.seedRating != nil }

    /// The level to pitch reviews and explanations at, once there is
    /// something to go on.
    public var level: UInt16? { hasEvidence ? summary.overall.rating : nil }

    /// "about 850", or "1900 or more" when Maia can't say how much more.
    public var levelWords: String {
        let o = summary.overall
        if o.atLeast { return "\(o.rating) or more" }
        return "about \(o.rating)"
    }

    /// Where the bot should play for this player: just above them, nudged
    /// by recent results against it, eased after a run of losses
    /// (docs/BOT.md).
    public var challenge: Challenge {
        _ = summary  // so views reading this update with the profile
        return tracker.challenge()
    }

    /// What the bot's slips should leave chances in: the areas that need work.
    public var teachingAreas: [SkillArea] {
        _ = summary
        return tracker.teachingAreas()
    }

    /// A rating the player gives to start from (say their chess.com rapid
    /// rating), or nil to clear it.
    public func setSeed(_ rating: UInt16?, source: String) {
        tracker.setSeed(rating: rating, source: source)
        refresh()
    }

    /// The player's level set by hand, at first start or later to bump it:
    /// the estimate starts again from it, reading the games and practice
    /// so far as if played there, and what comes after moves it on.
    public func setLevel(_ rating: UInt16) {
        setSeed(rating, source: LevelChoice.source)
    }

    /// True when the level the estimate starts from was set by hand.
    public var levelWasSet: Bool { summary.seedSource == LevelChoice.source }

    /// Adds a reviewed game, played as `side`. `opponentRating` is the
    /// opponent's rating on the app's scale (or the bot's level), when known.
    /// `hintedPlies` are the moves the player asked for a hint on.
    /// `played` is when, in seconds since 1970 (nil: just now): games count
    /// in the order they were played, whenever they're looked at.
    /// Returns a token that `takeBack` accepts while it is still the newest.
    @discardableResult
    public func record(
        pgn: String,
        review: GameReview,
        side: Side,
        players: HumanPlayers,
        opponentRating: UInt16? = nil,
        againstBot: Bool = false,
        hintedPlies: [UInt32] = [],
        played: UInt64? = nil
    ) async throws -> UUID {
        let tracker = self.tracker
        let moves = review.moves
        // Runs every Maia network on each of the player's moves: off the
        // main thread.
        try await Task.detached(priority: .utility) {
            try tracker.recordGame(
                pgn: pgn, judgements: moves, side: side, players: players,
                opponentRating: opponentRating, againstBot: againstBot,
                hintedPlies: hintedPlies, played: played
            )
        }.value
        let token = UUID()
        lastRecorded = token
        refresh()
        return token
    }

    /// Counts a finished practice stretch a little toward the rating: its
    /// moves weigh half a game move each and it has no result
    /// (docs/SKILL.md). Runs the Maia networks, so off the main thread.
    public func recordPractice(stretch: PracticeStretch, report: StretchReport, players: HumanPlayers) async {
        let tracker = self.tracker
        await Task.detached(priority: .utility) {
            tracker.recordPractice(stretch: stretch, report: report, players: players)
        }.value
        refresh()
    }

    /// Takes back the game `record` returned `token` for, if no game was
    /// added after it. Returns whether it did.
    @discardableResult
    public func takeBack(_ token: UUID) -> Bool {
        guard token == lastRecorded, tracker.removeLastGame() else { return false }
        lastRecorded = nil
        refresh()
        return true
    }

    /// The level after each day of games and practice, oldest first, by when
    /// they were played. The last point is today's level.
    public func levelHistory() -> [LevelPoint] {
        _ = summary  // so views reading this update with the profile
        return tracker.levelHistory()
    }

    /// How the level moved over about the last four weeks, in words. Small
    /// moves are within what the estimate can't tell, so they read as steady.
    public func levelChangeWords(now: Date = Date(), calendar: Calendar = .current) -> String {
        _ = summary
        guard let c = tracker.levelChange() else {
            return "A few more games and I can tell you which way you're going."
        }
        let since = PlayWords.date(c.since, now: now, calendar: calendar)
        let move = Int(c.to) - Int(c.from)
        if abs(move) < Self.smallestChange { return "About the same as on \(since)." }
        return "\(move > 0 ? "Up" : "Down") about \(abs(move)) since \(since)."
    }

    /// Changes under this are noise.
    public static let smallestChange = 30

    private func refresh() {
        summary = tracker.summary()
        save()
    }

    private func save() {
        guard let url else { return }
        let json = tracker.toJson()
        do {
            try FileManager.default.createDirectory(at: url.deletingLastPathComponent(), withIntermediateDirectories: true)
            try json.write(to: url, atomically: true, encoding: .utf8)
        } catch {
            // Keep going with the profile in memory; the next save tries again.
        }
    }
}

extension SkillArea {
    public var name: String { skillAreaName(area: self) }
}

extension Standing {
    public var words: String {
        switch self {
        case .strength: "a strength"
        case .aboutYourLevel: "about your level"
        case .needsWork: "needs work"
        case .notEnoughYet: "not enough games yet"
        }
    }
}

/// The levels the player can set by hand, and words for them.
public enum LevelChoice {
    public static let lowest = 400
    /// The human-like bot's top level (`BOT_HIGHEST` in coach-core's
    /// bot.rs; `PlayModel.levels` and practice stop here too), so a strong
    /// player can start where the bot can still stretch them.
    public static let highest = 2600
    public static let step = 50
    /// Where the picker starts for someone new.
    public static let defaultRating = 800
    /// The seed's source for a level set by hand.
    public static let source = "set by hand"

    public struct Preset: Sendable, Equatable {
        public let name: String
        public let rating: Int
    }

    public static let presets: [Preset] = [
        Preset(name: "New to chess", rating: 400),
        Preset(name: "Know the moves", rating: 700),
        Preset(name: "Play now and then", rating: 1000),
        Preset(name: "Club player", rating: 1400),
        Preset(name: "Strong player", rating: 1800),
        Preset(name: "Expert", rating: 2200),
    ]

    /// To the nearest step, within the range.
    public static func snapped(_ rating: Int) -> Int {
        let r = Int((Double(rating) / Double(step)).rounded()) * step
        return min(max(r, lowest), highest)
    }

    /// "Know the moves" and so on: the nearest preset at or below.
    public static func words(for rating: Int) -> String {
        (presets.last { $0.rating <= rating } ?? presets[0]).name
    }
}
