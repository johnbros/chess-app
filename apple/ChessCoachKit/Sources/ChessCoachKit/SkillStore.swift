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

    /// Loads the profile saved at `url` (or starts a new one). A nil `url`
    /// keeps it in memory only, for previews and tests.
    public init(url: URL? = SkillStore.defaultURL) {
        self.url = url
        var tracker: SkillTracker?
        if let url, let json = try? String(contentsOf: url, encoding: .utf8) {
            tracker = try? SkillTracker(json: json)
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

    /// True once there is something to go on: a reviewed game or a rating
    /// the player gave.
    public var hasEvidence: Bool { summary.games > 0 || summary.seedRating != nil }

    /// The level to pitch reviews and explanations at, once there is
    /// something to go on.
    public var level: UInt16? { hasEvidence ? summary.overall.rating : nil }

    /// "About 850", "850 to 1100", "1900 or more".
    public var levelWords: String {
        let o = summary.overall
        if o.atLeast { return "\(o.rating) or more" }
        return "about \(o.rating)"
    }

    /// A rating the player gives to start from (say their chess.com rapid
    /// rating), or nil to clear it.
    public func setSeed(_ rating: UInt16?, source: String) {
        tracker.setSeed(rating: rating, source: source)
        refresh()
    }

    /// Adds a reviewed game, played as `side`. `opponentRating` is the
    /// opponent's rating on the app's scale (or the bot's level), when known.
    public func record(
        pgn: String,
        review: GameReview,
        side: Side,
        players: HumanPlayers,
        opponentRating: UInt16? = nil,
        againstBot: Bool = false
    ) async throws {
        let tracker = self.tracker
        let moves = review.moves
        // Runs every Maia network on each of the player's moves: off the
        // main thread.
        try await Task.detached(priority: .utility) {
            try tracker.recordGame(
                pgn: pgn, judgements: moves, side: side, players: players,
                opponentRating: opponentRating, againstBot: againstBot
            )
        }.value
        refresh()
    }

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
