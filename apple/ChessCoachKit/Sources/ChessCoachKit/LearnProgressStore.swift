import Foundation
import Observation

/// Which lessons and steps the player has done, so a finished lesson shows
/// done and "Continue" opens a lesson at the step they left. Kept by the
/// core (`LearnProgress`) and saved as JSON in Application Support, like
/// the skill profile. See docs/LESSONS.md.
@MainActor
@Observable
public final class LearnProgressStore {
    /// Bumped on every change, so views reading progress update.
    public private(set) var revision = 0

    @ObservationIgnored public let tracker: LearnProgress
    @ObservationIgnored private let url: URL?

    /// Loads the progress saved at `url` (or starts afresh). A nil `url`
    /// keeps it in memory only, for previews and tests.
    public init(url: URL? = LearnProgressStore.defaultURL) {
        self.url = url
        var tracker: LearnProgress?
        if let url, let json = try? String(contentsOf: url, encoding: .utf8) {
            tracker = try? LearnProgress(json: json)
            if tracker == nil {
                // Unreadable (from a newer app, or cut short): keep it aside
                // rather than overwrite it.
                let stamp = Int(Date().timeIntervalSince1970)
                let aside = url.deletingPathExtension().appendingPathExtension("unreadable-\(stamp).json")
                try? FileManager.default.moveItem(at: url, to: aside)
            }
        }
        self.tracker = tracker ?? (try! LearnProgress(json: nil))
    }

    /// Application Support/ChessCoach/learn-progress.json.
    public nonisolated static var defaultURL: URL? {
        guard let base = FileManager.default.urls(for: .applicationSupportDirectory, in: .userDomainMask).first
        else { return nil }
        return base.appending(path: "ChessCoach/learn-progress.json")
    }

    /// One lesson's progress.
    public func lesson(_ id: String) -> LessonProgress {
        _ = revision
        return tracker.lesson(lessonId: id)
    }

    public func isFinished(_ id: String) -> Bool { lesson(id).finished }

    /// Lessons finished, of the built-in ones.
    public var finishedCount: Int {
        _ = revision
        return Int(tracker.finishedCount())
    }

    /// The player is on `step` of the lesson.
    public func setStep(_ step: Int, of id: String) {
        tracker.setStep(lessonId: id, step: UInt32(max(step, 0)))
        changed()
    }

    /// The player went through `step`; "Continue" opens the one after.
    public func stepDone(_ step: Int, of id: String) {
        tracker.stepDone(lessonId: id, step: UInt32(max(step, 0)))
        changed()
    }

    /// The player reached the end of the lesson.
    public func finish(_ id: String) {
        tracker.finish(lessonId: id)
        changed()
    }

    /// Forget one lesson's progress.
    public func restart(_ id: String) {
        tracker.restart(lessonId: id)
        changed()
    }

    private func changed() {
        revision += 1
        save()
    }

    private func save() {
        guard let url else { return }
        let json = tracker.toJson()
        do {
            try FileManager.default.createDirectory(at: url.deletingLastPathComponent(), withIntermediateDirectories: true)
            // Written to a temporary file and moved into place.
            try json.write(to: url, atomically: true, encoding: .utf8)
        } catch {
            // Keep going in memory; the next change tries again.
        }
    }
}
