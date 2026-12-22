#if os(iOS)
import Foundation
import SwiftUI
import Testing
import UIKit
import ChessCoachKit
@testable import ChessCoachUI

// Temporary: what Learn shows after a lesson is opened and left.
@MainActor
@Suite(.enabled(if: screenshotDir != nil), .serialized)
struct LearnVisitDiagnosis {
    @Test func visits() async throws {
        await ScreenshotTurn.begin()
        defer { ScreenshotTurn.end() }
        let dir = try #require(screenshotDir)
        try FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
        var log: [String] = []
        let progress = LearnProgressStore(url: nil)
        let skill = SkillStore(url: nil)
        skill.setSeed(750, source: "test")
        let learn = LearnModel(skill: skill, progress: progress, explainer: TemplateExplainer(), makeService: { throw CancellationError() })
        let window = UIWindow(frame: CGRect(x: 0, y: 0, width: 393, height: 852))
        window.rootViewController = UIHostingController(rootView: NavigationStack { LearnScreen(model: learn) }.environment(\.chessTheme, .lagoon))
        window.makeKeyAndVisible()
        func nav(_ c: UIViewController?) -> UINavigationController? {
            if let n = c as? UINavigationController { return n }
            for child in c?.children ?? [] { if let n = nav(child) { return n } }
            return nil
        }
        func note(_ what: String) {
            let n = nav(window.rootViewController)
            let titles = (n?.viewControllers ?? []).map { $0.navigationItem.title ?? "-" }
            log.append("\(what): stack \(titles), finished \(progress.finishedCount), suggested \(learn.suggested?.lesson.id ?? "none") resumes \(learn.suggested?.resumes ?? false)")
        }
        func wait(_ ms: Int) async throws { try await Task.sleep(for: .milliseconds(ms)) }
        func shot(_ name: String) throws {
            let image = UIGraphicsImageRenderer(bounds: window.bounds).image { _ in
                window.drawHierarchy(in: window.bounds, afterScreenUpdates: true)
            }
            try image.pngData()?.write(to: dir.appending(path: "diag-\(name).png"))
        }
        func open(_ id: String) { learn.requestedLesson = LessonRequest(id: id, step: nil) }
        func back() { nav(window.rootViewController)?.popViewController(animated: true) }

        try await wait(1000); note("start")
        open("blunder-check/their-move"); try await wait(1200); note("opened their-move"); try shot("1-lesson")
        back(); try await wait(1200); note("left it"); try shot("2-left")
        open("blunder-check/hanging-pieces"); try await wait(120); back(); try await wait(1200); note("left hanging-pieces mid-push"); try shot("3-left-early")
        open("blunder-check/their-move"); try await wait(1200); note("opened their-move again")
        open("tactics/forks"); try await wait(1500); note("asked for forks with their-move open"); try shot("4-replaced")
        back(); try await wait(1200); note("left")
        // Finish the last lesson of a unit in place, then ask for another.
        progress.stepDone(0, of: "blunder-check/safety-check")
        progress.setStep(3, of: "blunder-check/safety-check")
        open("blunder-check/safety-check"); try await wait(1200); note("opened safety-check at its last step"); try shot("5-last-step")
        back(); try await wait(150); open("tactics/pins"); try await wait(1500); note("asked for pins while leaving"); try shot("6-while-leaving")
        back(); try await wait(1200); note("left"); try shot("7-end")
        try log.joined(separator: "\n").write(to: dir.appending(path: "diag-log.png"), atomically: true, encoding: .utf8)
        window.isHidden = true
    }
}
#endif
