import Foundation
import Testing
@testable import ChessCoachKit

/// The app's parts share one profile and one game library, and nothing
/// starts the engine until the player does something that needs it.
@MainActor
struct AppTests {
    @Test func thePartsShareTheProfileAndTheGames() throws {
        let folder = FileManager.default.temporaryDirectory
            .appending(path: "app-\(UUID().uuidString)", directoryHint: .isDirectory)
        try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: folder) }
        let defaults = try #require(UserDefaults(suiteName: "app-\(UUID().uuidString)"))

        let skill = SkillStore(url: nil)
        skill.setSeed(750, source: "chess.com rapid")
        let app = CoachAppModel(
            skill: skill,
            library: try GameLibrary.open(folder: folder.path),
            learnProgress: LearnProgressStore(url: nil),
            practiceHistory: PracticeHistoryStore(url: nil),
            explainer: TemplateExplainer(),
            defaults: defaults,
            makeService: { throw CancellationError() }
        )

        #expect(app.section == .home)
        #expect(app.play.skill === skill)
        #expect(app.review.skill === skill)
        #expect(app.play.resumable == nil)
        #expect(app.games.games.isEmpty)
        #expect(app.learn.suggested != nil, "a fresh profile still has a first lesson")
        #expect(app.botWords.hasPrefix("Play the bot at about "))
        #expect(app.play.service == nil && app.learn.service == nil, "no engine yet")
        #expect(CoachSection.allCases.first == .home)

        // Home's "Start lesson" opens that lesson on the Learn tab.
        let next = try #require(app.learn.suggested)
        app.openLesson(next)
        #expect(app.section == .learn)
        #expect(app.learn.requestedLesson == LessonRequest(id: next.lesson.id, step: next.step))

        // With no unfinished game, resuming just shows Play's setup.
        app.resumeGame()
        #expect(app.section == .play)
        #expect(app.play.phase == .setup)
    }
}
