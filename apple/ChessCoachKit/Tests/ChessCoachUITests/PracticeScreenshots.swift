import Foundation
import SwiftUI
import Testing
import ChessCoachKit
@testable import ChessCoachUI

// Renders the practice screens to PNGs with real data: the start card, a
// stretch in progress and the results, in Lagoon, light and dark. Runs only
// when SCREENSHOT_DIR is set, like Screenshots.swift (whose `save` it uses).

/// The Maia networks for the bot: nets/ at the repository root (or
/// nets/nets/ where nets/ holds a link to them).
let practiceMaiaFolder: String? = {
    for path in ["nets", "nets/nets"] {
        let dir = repoRoot.appending(path: path)
        if FileManager.default.fileExists(atPath: dir.appending(path: "maia-1100.pb.gz").path) { return dir.path }
    }
    return nil
}()

@MainActor
@Suite(.enabled(if: screenshotDir != nil && netPath != nil && practiceMaiaFolder != nil,
                "set SCREENSHOT_DIR and fetch the networks"), .serialized)
struct PracticeScreenshots {
    @Test func practiceScreens() async throws {
        // One screenshot suite at a time: each runs its own engine, and two
        // at once on a CI runner are slow enough to run out the clock.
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
        var seed: UInt64 = 11
        let model = PracticeModel(
            service: service, skill: skill, history: PracticeHistoryStore(url: nil),
            explainer: TemplateExplainer(), options: options, difficulty: .rightForYou, pacing: .zero
        ) {
            seed += 1
            return seed
        }
        let pick = try #require(model.pick)
        let theme = ChessTheme.lagoon

        // 1. The start card, from a model of its own: the screen pauses its
        // model when the shot's window goes away, which can land after the
        // stretch below has started and would hold the bot's moves.
        let startCard = PracticeModel(
            service: service, skill: skill, history: PracticeHistoryStore(url: nil),
            explainer: TemplateExplainer(), options: options, difficulty: .rightForYou, pacing: .zero
        ) { 11 }
        try await shoot(PracticeScreen(model: startCard), theme: theme, as: "lagoon-practice-1-start", in: dir)

        // 2. A stretch in progress: the best move first, then the second
        // move with a piece picked up to show where it can go.
        model.begin()
        let stretch = try #require(model.stretch)
        try await waitForTurn(stretch)
        let best = stretch.legalMoves.first { $0.san == pick.position.best } ?? stretch.legalMoves.first
        stretch.play(try #require(best))
        try await waitForTurn(stretch)
        if stretch.stage == .yourMove,
           let from = stretch.legalMoves.first(where: { m in
               stretch.legalMoves.filter { $0.from == m.from }.count > 1
           })?.from {
            stretch.tap(try #require(Square(from)))
        }
        try await shoot(stretchScreen(stretch, theme), theme: theme, as: "lagoon-practice-2-stretch", in: dir, sideways: true)

        // 3. The results: play on with the first legal move each turn
        // (which goes wrong often enough to have something to show).
        for _ in 0..<2400 where stretch.stage != .done {
            if case .failed(let message) = stretch.stage { Issue.record("failed: \(message)"); return }
            if stretch.stage == .yourMove, let m = stretch.legalMoves.first {
                stretch.play(m)
            }
            try await Task.sleep(for: .milliseconds(50))
        }
        #expect(stretch.stage == .done)
        // Every move gets its own words: wait for the last of them.
        for _ in 0..<1200 where !stretch.explaining.isEmpty {
            try await Task.sleep(for: .milliseconds(50))
        }
        #expect(stretch.explaining.isEmpty)
        try await shoot(stretchScreen(stretch, theme), theme: theme, as: "lagoon-practice-3-results", in: dir)
        #if os(iOS)
        // The whole results screen, scrolled down to each move's words.
        try await save(
            NavigationStack { stretchScreen(stretch, theme).toolbar(.hidden, for: .navigationBar) }
                .environment(\.chessTheme, theme).environment(\.animatesMoves, false),
            size: CGSize(width: 393, height: 2200), dark: false, as: "lagoon-practice-4-results-full", in: dir
        )
        #endif

        // 5. Setting your level by hand: at first start, and later to bump
        // it (the practice above counted a little toward it).
        #if os(macOS)
        let sheetSize = CGSize(width: 520, height: 640)
        let platform = "-mac"
        #else
        let sheetSize = CGSize(width: 393, height: 852)
        let platform = ""
        #endif
        for (name, store) in [("5-set-level", SkillStore(url: nil)), ("6-change-level", skill)] {
            for dark in [false, true] {
                try await save(
                    LevelSheet(skill: store).environment(\.chessTheme, theme).tint(theme.accent),
                    size: sheetSize, dark: dark,
                    as: "lagoon-practice\(platform)-\(name)\(dark ? "-dark" : "")", in: dir
                )
            }
        }
    }

    /// "Where it turned": a round that turned on the bot's slip too, and one
    /// that turned only on the player's move (its key card says so). The
    /// bot's moves depend on the seed, so rounds are played until both turn
    /// up; one that never does is left out.
    @Test func whereItTurned() async throws {
        await ScreenshotTurn.begin()
        defer { ScreenshotTurn.end() }

        let dir = try #require(screenshotDir)
        try FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
        let service = try await CoachService.start(
            networkPath: netPath, threads: 2, hashMegabytes: 64, humanPlayersFolder: practiceMaiaFolder
        )
        var options = StretchModel.defaultOptions
        options.limits = SearchLimits(depth: 10, nodes: nil, movetimeMs: nil)
        options.level = 750
        var both: StretchModel?
        var keyOnly: StretchModel?
        for seed in UInt64(1)...24 where both == nil || keyOnly == nil {
            let model = StretchModel(
                setup: StretchSetup(
                    fen: "3k3r/N1p2pp1/2p1pn1p/8/3P4/P7/1PP4P/R5K1 w - - 1 24",
                    leadIn: [], moves: 4, botLevel: 600, goal: nil, seed: seed,
                    teach: [], teachTopics: [], options: options
                ),
                service: service, explainer: TemplateExplainer(), pacing: .zero
            )
            model.start()
            var plan = ["b4", "a4", "Nxc6+", "Nxb8"]
            while model.stage != .done {
                try await waitForTurn(model)
                if case .failed = model.stage { return }
                guard model.stage == .yourMove else { break }
                let next = plan.isEmpty ? nil : plan.removeFirst()
                model.play(try #require(model.legalMoves.first { $0.san == next } ?? model.legalMoves.first))
            }
            for _ in 0..<1200 where !model.explaining.isEmpty {
                try await Task.sleep(for: .milliseconds(50))
            }
            if both == nil, model.turns.contains(where: { !$0.mine }) { both = model }
            if keyOnly == nil, model.turns.isEmpty, model.keySwing != nil, model.keyMove?.letOff != nil { keyOnly = model }
        }
        let shots = [("7-turned", both), ("8-turned-on-key", keyOnly)]
        #expect(both != nil, "no round turned on the bot's slip")
        #if os(iOS)
        let size = CGSize(width: 393, height: 1900)
        let platform = ""
        #else
        let size = CGSize(width: 1280, height: 1250)
        let platform = "-mac"
        #endif
        for (name, model) in shots {
            guard let model else { continue }
            for dark in [false, true] {
                try await save(
                    NavigationStack {
                        stretchScreen(model, .lagoon)
                        #if os(iOS)
                            .toolbar(.hidden, for: .navigationBar)
                        #endif
                    }
                    .environment(\.chessTheme, .lagoon).environment(\.animatesMoves, false),
                    size: size, dark: dark, as: "lagoon-practice\(platform)-\(name)\(dark ? "-dark" : "")", in: dir
                )
            }
        }
        // The bot's slip opened on the board, as a tap on its row shows it.
        if let both, let slip = both.turns.first(where: { !$0.mine }), let moment = both.moment(for: slip) {
            try await save(
                MomentDetailView(moment: moment, explanation: both.explanation(at: slip.ply), service: service,
                                 flipped: both.flipped)
                    .environment(\.chessTheme, .lagoon).environment(\.animatesMoves, false),
                size: CGSize(width: size.width, height: 1150), dark: false,
                as: "lagoon-practice\(platform)-9-turned-opened", in: dir
            )
        }
    }

    /// Waits up to five minutes for the player's turn, and says what the
    /// stretch was doing if it never comes.
    private func waitForTurn(_ stretch: StretchModel) async throws {
        for _ in 0..<6000 {
            if stretch.stage == .yourMove || stretch.stage == .done { return }
            if case .failed(let message) = stretch.stage {
                Issue.record("the stretch failed: \(message)")
                return
            }
            try await Task.sleep(for: .milliseconds(50))
        }
        Issue.record("still waiting for the player's turn after five minutes: \(stretch.stage)")
    }

    /// The stretch as PracticeScreen shows it, without the screen's
    /// onDisappear (which would stop the stretch between shots).
    private func stretchScreen(_ stretch: StretchModel, _ theme: ChessTheme) -> some View {
        ScrollView {
            StretchView(model: stretch, continueTitle: "Next position") {}
                .padding()
        }
        .themedScreen(theme)
        .navigationTitle("Practice")
    }

    private func shoot(
        _ view: some View, theme: ChessTheme, as name: String, in dir: URL, sideways: Bool = false
    ) async throws {
        #if os(macOS)
        let size = CGSize(width: 1280, height: 860)
        let file = name.replacingOccurrences(of: "lagoon-practice", with: "lagoon-practice-mac")
        #else
        let size = CGSize(width: 393, height: 852)
        let file = name
        #endif
        for dark in [false, true] {
            try await save(
                NavigationStack {
                    view
                    #if os(iOS)
                        .toolbar(.hidden, for: .navigationBar)
                    #endif
                }
                .environment(\.chessTheme, theme).environment(\.animatesMoves, false),
                size: size, dark: dark, as: dark ? "\(file)-dark" : file, in: dir
            )
            #if os(iOS)
            if sideways {
                try await save(
                    NavigationStack { view.toolbar(.hidden, for: .navigationBar) }
                        .environment(\.chessTheme, theme).environment(\.animatesMoves, false),
                    size: CGSize(width: size.height, height: size.width), dark: dark,
                    as: "\(file)-sideways\(dark ? "-dark" : "")", in: dir, safeArea: sidewaysSafeArea
                )
            }
            #endif
        }
    }
}
