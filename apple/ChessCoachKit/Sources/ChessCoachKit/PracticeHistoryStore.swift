import Foundation
import Observation

/// The practice stretches the player has finished, so the next position
/// isn't one they've just played and the phases mix. Saved as JSON in
/// Application Support next to the skill profile. See docs/PRACTICE.md.
@MainActor
@Observable
public final class PracticeHistoryStore {
    /// Stretches kept (the newest 300).
    public private(set) var count: Int

    @ObservationIgnored public let history: PracticeHistory
    @ObservationIgnored private let url: URL?

    /// Loads the history saved at `url` (or starts a new one). A nil `url`
    /// keeps it in memory only, for previews and tests.
    public init(url: URL? = PracticeHistoryStore.defaultURL) {
        self.url = url
        var loaded: PracticeHistory?
        if let url, let json = try? String(contentsOf: url, encoding: .utf8) {
            loaded = try? PracticeHistory(json: json)
            if loaded == nil {
                // Unreadable (from a newer app, or cut short): keep it aside
                // rather than overwrite it.
                let stamp = Int(Date().timeIntervalSince1970)
                let aside = url.deletingPathExtension().appendingPathExtension("unreadable-\(stamp).json")
                try? FileManager.default.moveItem(at: url, to: aside)
            }
        }
        let history = loaded ?? (try! PracticeHistory(json: nil))
        self.history = history
        self.count = Int(history.count())
    }

    /// Application Support/ChessCoach/practice-history.json.
    public nonisolated static var defaultURL: URL? {
        guard let base = FileManager.default.urls(for: .applicationSupportDirectory, in: .userDomainMask).first
        else { return nil }
        return base.appending(path: "ChessCoach/practice-history.json")
    }

    /// Adds a finished stretch and saves.
    public func record(_ record: PracticeRecord) {
        history.record(record: record)
        count = Int(history.count())
        save()
    }

    /// Every stretch kept, oldest first.
    public var records: [PracticeRecord] { history.records() }

    /// Stretches with no slip or worse among the last `n`.
    public func cleanRecent(_ n: Int) -> Int { Int(history.cleanRecent(n: UInt32(n))) }

    private func save() {
        guard let url else { return }
        let json = history.toJson()
        do {
            try FileManager.default.createDirectory(at: url.deletingLastPathComponent(), withIntermediateDirectories: true)
            // Written to a temporary file and moved into place.
            try json.write(to: url, atomically: true, encoding: .utf8)
        } catch {
            // Keep going in memory; the next save tries again.
        }
    }
}
