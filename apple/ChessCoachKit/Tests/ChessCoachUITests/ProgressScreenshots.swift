import Foundation
import SwiftUI
import Testing
import ChessCoachKit
@testable import ChessCoachUI

// Renders the progress report and practice from the player's own mistakes,
// from samples/progress (24 games between two bots, one of them improving).
// Runs only when SCREENSHOT_DIR is set, like Screenshots.swift.

@MainActor
@Suite(.enabled(if: screenshotDir != nil && netPath != nil && practiceMaiaFolder != nil,
                "set SCREENSHOT_DIR and fetch the networks"), .serialized)
struct ProgressScreenshots {
    #if os(macOS)
    private let size = CGSize(width: 1280, height: 860)
    private let prefix = "lagoon-progress-mac"
    #else
    private let size = CGSize(width: 393, height: 852)
    private let prefix = "lagoon-progress"
    #endif
    private let theme = ChessTheme.lagoon

    /// A copy of a sample file, so the store can write to it.
    private func sample(_ name: String) throws -> URL {
        let copy = FileManager.default.temporaryDirectory.appending(path: "\(UUID().uuidString)-\(name)")
        try FileManager.default.copyItem(at: repoRoot.appending(path: "samples/progress/\(name)"), to: copy)
        return copy
    }

    @Test func progressScreens() async throws {
        await ScreenshotTurn.begin()
        defer { ScreenshotTurn.end() }
        let dir = try #require(screenshotDir)
        try FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)

        let service = try await CoachService.start(
            networkPath: netPath, threads: 2, hashMegabytes: 64, humanPlayersFolder: practiceMaiaFolder
        )
        // Two days after the sample's last game.
        let now = Date(timeIntervalSince1970: 1_797_940_800)
        let own = OwnGamesStore(url: try sample("own-games.json"), clock: { now })
        let skill = SkillStore(url: try sample("skill-profile.json"))
        let folder = FileManager.default.temporaryDirectory.appending(path: "progress-shots-\(UUID().uuidString)")
        defer { try? FileManager.default.removeItem(at: folder) }
        let library = try GameLibrary.open(folder: folder.path)
        let look = LookThroughModel(library: library, own: own, skill: skill) { service }

        // 1. The report, as it opens and the whole of it.
        func progress() -> some View {
            ScrollView {
                ProgressContent(skill: skill, own: own, lookThrough: look) { _ in }.padding()
            }
            .themedScreen(theme)
        }
        try await shoot(progress(), as: "1-report", in: dir)
        try await save(
            framed(progress()), size: CGSize(width: size.width, height: 1750), dark: false,
            as: "\(prefix)-1-report-full", in: dir
        )

        // 2. Practice from their own games: the start card, and narrowed to
        // the first thing in the report.
        var options = StretchModel.defaultOptions
        options.limits = SearchLimits(depth: 10, nodes: nil, movetimeMs: nil)
        func practice() -> PracticeModel {
            PracticeModel(
                service: service, skill: skill, history: PracticeHistoryStore(url: nil), own: own,
                explainer: TemplateExplainer(), options: options, difficulty: .rightForYou, pacing: .zero, seeds: { 7 }
            )
        }
        try await shoot(PracticeScreen(model: practice()), as: "2-practice", in: dir)
        let narrowed = practice()
        narrowed.practise(try #require(own.report.findings.first))
        try await shoot(PracticeScreen(model: narrowed), as: "3-working-on", in: dir)

        // 4. One played: the better move this time, then the results.
        let model = practice()
        let mistake = try #require(model.mistake)
        model.begin()
        let stretch = try #require(model.stretch)
        try await until("the player's turn") { stretch.stage == .yourMove }
        stretch.play(try #require(stretch.legalMoves.first { $0.san == mistake.position.best }))
        try await until("the bot's answer") { stretch.stage == .yourMove || stretch.stage == .done }
        stretch.stopEarly()
        try await until("the results") { stretch.stage == .done && model.ownResult != nil }
        try await shoot(
            ScrollView { PracticeStretchContent(model: model, stretch: stretch).padding() }.themedScreen(theme),
            as: "4-results", in: dir
        )

        // 5. Before any of their games have been looked at.
        let caughtUp = PracticeModel(
            service: service, skill: skill, history: PracticeHistoryStore(url: nil), own: OwnGamesStore(url: nil),
            explainer: TemplateExplainer(), difficulty: .rightForYou
        )
        caughtUp.choose(.ownMistakes)
        #expect(caughtUp.stage == .caughtUp)
        try await shoot(PracticeScreen(model: caughtUp), as: "5-nothing-yet", in: dir)

        // 6. Home, with the way in.
        let defaults = try #require(UserDefaults(suiteName: "progress-shots-\(UUID().uuidString)"))
        let app = CoachAppModel(
            skill: skill, library: library, learnProgress: LearnProgressStore(url: nil),
            practiceHistory: PracticeHistoryStore(url: nil), own: own, explainer: TemplateExplainer(),
            defaults: defaults, makeService: { service }
        )
        try await shoot(HomeScreen(model: app), as: "6-home", in: dir)
    }

    private func framed(_ view: some View) -> some View {
        NavigationStack {
            view
            #if os(iOS)
                .toolbar(.hidden, for: .navigationBar)
            #endif
        }
        .environment(\.chessTheme, theme).environment(\.animatesMoves, false).tint(theme.accent)
    }

    private func shoot(_ view: some View, as name: String, in dir: URL) async throws {
        for dark in [false, true] {
            try await save(framed(view), size: size, dark: dark, as: "\(prefix)-\(name)\(dark ? "-dark" : "")", in: dir)
        }
    }

    private func until(_ what: String, _ done: () -> Bool) async throws {
        for _ in 0..<6000 {
            if done() { return }
            try await Task.sleep(for: .milliseconds(50))
        }
        Issue.record("gave up waiting for \(what)")
        throw CancellationError()
    }
}
