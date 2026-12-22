#if os(iOS)
import Foundation
import SwiftUI
import Testing
import UIKit
import ChessCoachKit
@testable import ChessCoachUI

// Opens and leaves lessons on the Learn screen in a real window.

@MainActor
@Suite(.serialized)
struct LearnVisitTests {
    @Test func lessonsOpenAfreshAndLeavingOneMarksNothing() async throws {
        await ScreenshotTurn.begin()
        defer { ScreenshotTurn.end() }
        let progress = LearnProgressStore(url: nil)
        let learn = LearnModel(
            skill: SkillStore(url: nil), progress: progress, explainer: TemplateExplainer(),
            makeService: { throw CancellationError() }
        )
        let window = UIWindow(frame: CGRect(x: 0, y: 0, width: 393, height: 852))
        window.rootViewController = UIHostingController(
            rootView: NavigationStack { LearnScreen(model: learn) }.environment(\.chessTheme, .lagoon)
        )
        window.makeKeyAndVisible()
        defer {
            window.isHidden = true
            window.rootViewController = nil
        }
        func navigation(_ controller: UIViewController?) -> UINavigationController? {
            if let found = controller as? UINavigationController { return found }
            for child in controller?.children ?? [] {
                if let found = navigation(child) { return found }
            }
            return nil
        }
        /// The title of what's on screen, once the push or pop is over.
        func title() async throws -> String? {
            try await Task.sleep(for: .milliseconds(1500))
            return navigation(window.rootViewController)?.topViewController?.navigationItem.title
        }
        func open(_ id: String) { learn.requestedLesson = LessonRequest(id: id, step: nil) }
        func back() { navigation(window.rootViewController)?.popViewController(animated: true) }

        #expect(try await title() == "Learn")
        open("blunder-check/their-move")
        #expect(try await title() == learn.lesson("blunder-check/their-move")?.title)
        back()
        #expect(try await title() == "Learn")
        // Left while it's still sliding in.
        open("blunder-check/hanging-pieces")
        try await Task.sleep(for: .milliseconds(120))
        back()
        #expect(try await title() == "Learn")
        #expect(progress.finishedCount == 0)
        #expect(learn.units.flatMap(\.lessons).allSatisfy { learn.status(of: $0) == .notStarted })

        // Home asks for a lesson while another is still open on Learn.
        open("blunder-check/their-move")
        #expect(try await title() == learn.lesson("blunder-check/their-move")?.title)
        open("tactics/forks")
        #expect(try await title() == learn.lesson("tactics/forks")?.title)
        #expect(progress.finishedCount == 0)
    }
}
#endif
