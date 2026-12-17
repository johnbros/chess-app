import Foundation
import Observation

/// What the player has done in the sets at the end of each Learn unit:
/// which lessons' ideas they found, which positions they missed and when
/// those come back, and which lessons count as mastered. Saved as JSON in
/// Application Support next to the lesson progress. See
/// docs/UNIT_PRACTICE.md.
@MainActor
@Observable
public final class UnitPracticeStore {
    /// Bumped on every change, so views that read through the store
    /// redraw.
    public private(set) var revision = 0

    @ObservationIgnored public let progress: UnitPracticeProgress
    @ObservationIgnored private let url: URL?

    /// Loads the record saved at `url` (or starts a new one). A nil `url`
    /// keeps it in memory only, for previews and tests.
    public init(url: URL? = UnitPracticeStore.defaultURL) {
        self.url = url
        var loaded: UnitPracticeProgress?
        if let url, let json = try? String(contentsOf: url, encoding: .utf8) {
            loaded = try? UnitPracticeProgress(json: json)
            if loaded == nil {
                // Unreadable (from a newer app, or cut short): keep it aside
                // rather than overwrite it.
                let stamp = Int(Date().timeIntervalSince1970)
                let aside = url.deletingPathExtension().appendingPathExtension("unreadable-\(stamp).json")
                try? FileManager.default.moveItem(at: url, to: aside)
            }
        }
        self.progress = loaded ?? (try! UnitPracticeProgress(json: nil))
    }

    /// Application Support/ChessCoach/unit-practice.json.
    public nonisolated static var defaultURL: URL? {
        guard let base = FileManager.default.urls(for: .applicationSupportDirectory, in: .userDomainMask).first
        else { return nil }
        return base.appending(path: "ChessCoach/unit-practice.json")
    }

    /// Seconds since 1970, the clock the core keeps time in.
    public nonisolated static func now(_ date: Date = Date()) -> Int64 { Int64(date.timeIntervalSince1970) }

    /// Notes how the player's first move in `position` went and saves.
    /// `strong`: the move was judged good or better at their level.
    @discardableResult
    public func record(_ position: UnitPracticePosition, firstMove: String, strong: Bool, at date: Date = Date())
        -> UnitOutcome?
    {
        let outcome = progress.record(
            positionId: position.id, firstMove: firstMove, strong: strong, now: Self.now(date)
        )
        revision += 1
        save()
        return outcome
    }

    /// Where each of the unit's lessons stands: tries, finds, mastered, due.
    public func summary(_ unitID: String, at date: Date = Date()) -> UnitPracticeSummary {
        _ = revision
        return progress.summary(unit: unitID, now: Self.now(date))
    }

    /// A fresh set for `unitID` at the player's `level`.
    public func pickSet(_ unitID: String, level: UInt16, seed: UInt64, at date: Date = Date())
        -> [UnitPracticePosition]
    {
        progress.pickSet(unit: unitID, level: level, now: Self.now(date), seed: seed)
    }

    private func save() {
        guard let url else { return }
        let json = progress.toJson()
        do {
            try FileManager.default.createDirectory(at: url.deletingLastPathComponent(), withIntermediateDirectories: true)
            // Written to a temporary file and moved into place.
            try json.write(to: url, atomically: true, encoding: .utf8)
        } catch {
            // Keep going in memory; the next save tries again.
        }
    }
}
