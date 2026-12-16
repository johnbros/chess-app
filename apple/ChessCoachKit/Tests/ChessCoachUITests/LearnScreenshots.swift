import Foundation
import SwiftUI
import Testing
import ChessCoachKit
@testable import ChessCoachUI

// Renders the Learn screens to PNGs, Lagoon light and dark: the path with a
// suggested lesson, an explanation, an example, and a your-move position
// before and after a move. Runs only when SCREENSHOT_DIR is set, like
// Screenshots.swift, whose helpers it uses.

@MainActor
@Suite(.enabled(if: screenshotDir != nil && netPath != nil, "set SCREENSHOT_DIR and fetch the network"), .serialized)
struct LearnScreenshots {
    @Test func learnScreens() async throws {
        let dir = try #require(screenshotDir)
        try FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)

        var options = ReviewOptions.standard
        options.limits = SearchLimits(depth: 10, nodes: nil, movetimeMs: nil)
        let service = try await CoachService.start(networkPath: netPath, threads: 2, hashMegabytes: 32)

        // A player who gave a 750 rating, a couple of opening lessons done.
        let skill = SkillStore(url: nil)
        skill.setSeed(750, source: "chess.com rapid")
        let progress = LearnProgressStore(url: nil)
        progress.finish("openings/three-jobs")
        progress.finish("openings/pawn-moves")
        let learn = LearnModel(skill: skill, progress: progress, options: options, explainer: TemplateExplainer(), service: service)
        #expect(learn.suggested?.lesson.id == "blunder-check/their-move")

        // Lessons opened at a step count as started, so they get progress of
        // their own and leave the path above as it is.
        let lessonsLearn = LearnModel(
            skill: skill, progress: LearnProgressStore(url: nil), options: options,
            explainer: TemplateExplainer(), service: service
        )
        // The idea, with a board: a knight fork.
        let explain = try #require(lessonsLearn.lessonModel(for: "tactics/forks", step: 0))
        // An example, three moves in.
        let example = try #require(lessonsLearn.lessonModel(for: "blunder-check/their-move", step: 1))
        for _ in 0..<3 { example.exampleForward() }
        // Your move: the bishop on b5 is attacked; the bishop is picked up.
        let choosing = try #require(lessonsLearn.lessonModel(for: "blunder-check/their-move", step: 2))
        choosing.move?.tap(Square("b5")!)
        // And after castling, which leaves the bishop to be taken.
        let judged = try #require(lessonsLearn.lessonModel(for: "blunder-check/their-move", step: 2))
        let move = try #require(judged.move)
        move.tap(Square("e1")!)
        move.tap(Square("g1")!)
        for _ in 0..<400 where move.grade == nil {
            try await Task.sleep(for: .milliseconds(50))
        }
        #expect(move.grade?.accepted == false)

        let theme = ChessTheme.lagoon
        #if os(macOS)
        let size = CGSize(width: 820, height: 980)
        let prefix = "lagoon-learn-mac"
        #else
        let size = CGSize(width: 393, height: 852)
        let prefix = "lagoon-learn"
        #endif
        let lessons: [(String, LessonModel)] = [
            ("2-explain", explain), ("3-example", example), ("4-your-move", choosing), ("5-judged", judged),
        ]
        for dark in [false, true] {
            let suffix = dark ? "-dark" : ""
            try await save(
                NavigationStack { LearnScreen(model: learn) }
                    .environment(\.chessTheme, theme).environment(\.animatesMoves, false),
                size: size, dark: dark, as: "\(prefix)-1-path\(suffix)", in: dir
            )
            for (name, lesson) in lessons {
                try await save(
                    NavigationStack {
                        LessonScreen(model: lesson)
                            #if os(iOS)
                            // Inline titles come out blank in a view snapshot.
                            .toolbar(.hidden, for: .navigationBar)
                            #endif
                    }
                    .environment(\.chessTheme, theme).environment(\.animatesMoves, false),
                    size: size, dark: dark, as: "\(prefix)-\(name)\(suffix)", in: dir
                )
            }
            #if os(iOS)
            // Turned sideways: the board beside the lesson's words.
            try await save(
                NavigationStack { LessonScreen(model: choosing).toolbar(.hidden, for: .navigationBar) }
                    .environment(\.chessTheme, theme).environment(\.animatesMoves, false),
                size: CGSize(width: size.height, height: size.width), dark: dark,
                as: "\(prefix)-4-your-move-sideways\(suffix)", in: dir, safeArea: sidewaysSafeArea
            )
            #endif
        }
    }
}
