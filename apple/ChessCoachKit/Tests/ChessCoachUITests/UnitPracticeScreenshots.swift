import Foundation
import SwiftUI
import Testing
import ChessCoachKit
@testable import ChessCoachUI

// Renders the set of practice positions at the end of a Learn unit, Lagoon
// light and dark: the offer at the end of the unit's last lesson, the start
// card, a position on the board, the idea shown after it, and the summary.
// Runs only when SCREENSHOT_DIR is set, like Screenshots.swift.

@MainActor
@Suite(.enabled(if: screenshotDir != nil && netPath != nil && practiceMaiaFolder != nil,
                "set SCREENSHOT_DIR and fetch the networks"), .serialized)
struct UnitPracticeScreenshots {
    @Test func unitPracticeScreens() async throws {
        await ScreenshotTurn.begin()
        defer { ScreenshotTurn.end() }

        let dir = try #require(screenshotDir)
        try FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
        let service = try await CoachService.start(
            networkPath: netPath, threads: 2, hashMegabytes: 64, humanPlayersFolder: practiceMaiaFolder
        )
        var options = StretchModel.defaultOptions
        options.limits = SearchLimits(depth: 10, nodes: nil, movetimeMs: nil)
        let skill = SkillStore(url: nil)
        skill.setSeed(750, source: "chess.com rapid")
        let theme = ChessTheme.lagoon

        // A player who has been through the tactics unit and tried a set
        // before: a few ideas found, one position missed two days ago.
        let store = UnitPracticeStore(url: nil)
        let twoDaysAgo = Date().addingTimeInterval(-2 * 24 * 3600)
        let earlier = store.pickSet("tactics", level: 750, seed: 5, at: twoDaysAgo)
        for (i, p) in earlier.prefix(5).enumerated() {
            if i == 2 {
                store.record(p, firstMove: "Kh1", strong: false, at: twoDaysAgo)
            } else {
                store.record(p, firstMove: p.ideaMoves.first ?? p.best, strong: true, at: twoDaysAgo)
            }
        }
        let progress = LearnProgressStore(url: nil)
        let learn = LearnModel(
            skill: skill, progress: progress, unitPractice: store, options: options,
            explainer: TemplateExplainer(), service: service
        )
        let unit = try #require(learn.unit("tactics"))
        for lesson in unit.lessons { progress.finish(lesson.id) }

        #if os(macOS)
        let size = CGSize(width: 1280, height: 860)
        let prefix = "lagoon-unit-practice-mac"
        #else
        let size = CGSize(width: 393, height: 852)
        let prefix = "lagoon-unit-practice"
        #endif

        // 1. The end of the unit's last lesson offers the set.
        let last = try #require(unit.lessons.last)
        let lessonEnd = try #require(learn.lessonModel(for: last.id, step: last.steps.count))
        lessonEnd.practiceUnit = { _ in }
        try await shoot(LessonScreen(model: lessonEnd), theme: theme, size: size, as: "\(prefix)-1-lesson-end", in: dir)

        // 2. The start card.
        var seed: UInt64 = 21
        let model = UnitPracticeModel(
            unit: unit, store: store, skill: skill, service: { service }, explainer: TemplateExplainer(),
            options: options, isLessonDone: { progress.isFinished($0) }, pacing: .zero, seeds: {
                seed += 1
                return seed
            }
        )
        try await shoot(content(model), theme: theme, size: size, as: "\(prefix)-2-start", in: dir)

        // 3. The first position on the board.
        model.begin()
        for _ in 0..<400 where model.stretch == nil { try await Task.sleep(for: .milliseconds(25)) }
        let stretch = try #require(model.stretch)
        try await waitForTurn(stretch)
        try await shoot(content(model), theme: theme, size: size, as: "\(prefix)-3-position", in: dir)

        // 4. Played with the lesson's idea, then on with the engine's
        // choices until it settles: the idea card over the results.
        let p = try #require(model.current)
        func play(_ san: String) {
            let bare = san.trimmingCharacters(in: ["+", "#"])
            if let m = stretch.legalMoves.first(where: { $0.san.trimmingCharacters(in: ["+", "#"]) == bare }) {
                stretch.play(m)
            } else if let m = stretch.legalMoves.first {
                stretch.play(m)
            }
        }
        play(p.ideaMoves.first ?? p.best)
        for _ in 0..<2400 where stretch.stage != .done {
            if case .failed(let message) = stretch.stage { Issue.record("failed: \(message)"); return }
            if stretch.stage == .yourMove {
                if stretch.playerMoves >= 3 { stretch.stopEarly() } else if let m = stretch.legalMoves.first { stretch.play(m) }
            }
            try await Task.sleep(for: .milliseconds(50))
        }
        for _ in 0..<1200 where !stretch.explaining.isEmpty { try await Task.sleep(for: .milliseconds(50)) }
        #expect(model.currentResult != nil)
        try await shoot(content(model), theme: theme, size: size, as: "\(prefix)-4-idea", in: dir)

        // 5. The rest of the set, each position's first move a plain one,
        // then the summary.
        while model.stage == .playing {
            model.next()
            guard model.stage == .playing, let s = model.stretch else { break }
            try await waitForTurn(s)
            if let m = s.legalMoves.first { s.play(m) }
            for _ in 0..<2400 where s.stage != .done {
                if case .failed = s.stage { break }
                if s.stage == .yourMove { s.stopEarly() }
                try await Task.sleep(for: .milliseconds(50))
            }
        }
        #expect(model.stage == .summary)
        try await shoot(content(model), theme: theme, size: size, as: "\(prefix)-5-summary", in: dir)

        // 6. The unit's card on the Learn path, with its practice row.
        let card = ScrollView {
            UnitCard(model: learn, unit: unit, suggestedID: nil, open: { _ in }, practise: {}).padding()
        }
        .themedScreen(theme)
        try await shoot(card, theme: theme, size: size, as: "\(prefix)-6-path", in: dir, nav: false)
    }

    private func content(_ model: UnitPracticeModel) -> some View {
        ScrollView {
            UnitPracticeContent(model: model, onDone: {}).padding()
        }
    }

    private func shoot(
        _ view: some View, theme: ChessTheme, size: CGSize, as name: String, in dir: URL, nav: Bool = true
    ) async throws {
        for dark in [false, true] {
            try await save(
                NavigationStack {
                    view
                    #if os(iOS)
                        .toolbar(nav ? .hidden : .automatic, for: .navigationBar)
                    #endif
                }
                .environment(\.chessTheme, theme).environment(\.animatesMoves, false),
                size: size, dark: dark, as: dark ? "\(name)-dark" : name, in: dir
            )
        }
    }

    private func waitForTurn(_ stretch: StretchModel) async throws {
        for _ in 0..<6000 {
            if stretch.stage == .yourMove || stretch.stage == .done { return }
            if case .failed(let message) = stretch.stage {
                Issue.record("the stretch failed: \(message)")
                return
            }
            try await Task.sleep(for: .milliseconds(50))
        }
        Issue.record("still waiting for the player's turn: \(stretch.stage)")
    }
}
