import Foundation
import SwiftUI
import Testing
import ChessCoachKit
@testable import ChessCoachUI
#if os(macOS)
import AppKit
#else
import UIKit
#endif

// Puts the screens that have a board in a real window, plays on them, and
// checks that the board never moves or changes size: not when a piece is
// picked up, while the bot thinks, when pieces are taken, or when a hint, a
// verdict or an explanation comes and goes.

@MainActor
@Suite(.enabled(if: netPath != nil && practiceMaiaFolder != nil, "fetch the networks"), .serialized)
struct SteadyBoardTests {
    private func startService() async throws -> CoachService {
        try await CoachService.start(
            networkPath: netPath, threads: 2, hashMegabytes: 32, humanPlayersFolder: practiceMaiaFolder
        )
    }

    private var quick: ReviewOptions {
        var o = StretchModel.defaultOptions
        o.limits = SearchLimits(depth: 8, nodes: nil, movetimeMs: nil)
        return o
    }

    private func seededSkill() -> SkillStore {
        let skill = SkillStore(url: nil)
        skill.setSeed(750, source: "test")
        return skill
    }

    /// Practice, a unit's practice set and a lesson's play-out all play on
    /// this view.
    @Test func practiceStretch() async throws {
        await ScreenshotTurn.begin()
        defer { ScreenshotTurn.end() }
        let model = PracticeModel(
            service: try await startService(), skill: seededSkill(), history: PracticeHistoryStore(url: nil),
            explainer: TemplateExplainer(), options: quick, difficulty: .rightForYou, pacing: .milliseconds(150)
        ) { 12 }
        model.begin()
        let stretch = try #require(model.stretch)
        let screen = LiveScreen(NavigationStack {
            ScrollView {
                StretchView(model: stretch, prompt: "Position 1 of 8. Play the best move you see.") {}.padding()
            }
            .boardScroll()
            .themedScreen(.lagoon)
        })
        defer { screen.close() }
        // Its results have boards of their own, elsewhere on the screen.
        try await screen.watch { stretch.stage != .done }
        for _ in 0..<4 {
            try await until("the player's turn") { stretch.stage == .yourMove || stretch.stage == .done }
            guard stretch.stage == .yourMove, let move = stretch.legalMoves.first else { break }
            stretch.tap(try #require(Square(move.from)))
            try await screen.settle(.milliseconds(250))
            stretch.play(move)
            try await screen.settle(.milliseconds(250))
        }
        screen.expectSteady("practice")
        stretch.cancel()
    }

    /// A lesson's "your move": the hint, picking a piece up, a wrong move
    /// and its verdict, the answer shown, trying again, and a right move.
    @Test func lessonMove() async throws {
        await ScreenshotTurn.begin()
        defer { ScreenshotTurn.end() }
        let service = try await startService()
        let learn = LearnModel(
            skill: seededSkill(), progress: LearnProgressStore(url: nil), options: quick,
            explainer: TemplateExplainer(), service: service
        )
        let lesson = try #require(learn.lessonModel(for: "blunder-check/their-move", step: 2))
        let move = try #require(lesson.move)
        let screen = LiveScreen(NavigationStack { LessonScreen(model: lesson) })
        defer { screen.close() }
        try await screen.settle(.seconds(1))
        try await screen.watch()
        move.toggleHint()
        try await screen.settle(.milliseconds(300))
        move.tap(Square("e1")!)
        try await screen.settle(.milliseconds(300))
        // Castling leaves the bishop to be taken.
        move.tap(Square("g1")!)
        try await until("the verdict on castling") { move.grade != nil }
        try await screen.settle()
        for _ in 0..<3 {
            move.stepForward()
            try await screen.settle(.milliseconds(200))
        }
        move.showAnswer()
        try await screen.settle(.milliseconds(300))
        move.showOwnLine()
        try await screen.settle(.milliseconds(300))
        move.tryAgain()
        try await screen.settle(.milliseconds(300))
        move.tap(Square("b5")!)
        move.tap(Square("a4")!)
        try await until("the verdict on the retreat") { move.grade != nil }
        #expect(move.grade?.accepted == true)
        try await screen.settle()
        screen.expectSteady("a lesson's your-move step")
    }

    /// The notation lesson's "play the move written here": a hint, a wrong
    /// move and what was misread, trying again, and being shown.
    @Test func readMove() async throws {
        await ScreenshotTurn.begin()
        defer { ScreenshotTurn.end() }
        let learn = LearnModel(progress: LearnProgressStore(url: nil), explainer: TemplateExplainer())
        let lesson = try #require(learn.lessonModel(for: "extras/reading-moves", step: 1))
        let reading = try #require(lesson.reading)
        let screen = LiveScreen(NavigationStack { LessonScreen(model: lesson) })
        defer { screen.close() }
        try await screen.settle(.seconds(1))
        try await screen.watch()
        reading.toggleHint()
        try await screen.settle(.milliseconds(300))
        reading.tap(Square("g1")!)
        try await screen.settle(.milliseconds(300))
        reading.tap(Square("f3")!)
        #expect(reading.result?.correct == false)
        try await screen.settle()
        reading.tryAgain()
        try await screen.settle(.milliseconds(300))
        reading.showMe()
        #expect(reading.isDone)
        try await screen.settle()
        screen.expectSteady("a lesson's read-the-move step")
    }

    /// "Try this position yourself", from a review.
    @Test func yourMove() async throws {
        await ScreenshotTurn.begin()
        defer { ScreenshotTurn.end() }
        let model = YourMoveModel(
            fen: "r1bqkbnr/pppp1ppp/2n5/4p2Q/2B1P3/8/PPPP1PPP/RNB1K1NR b KQkq - 3 3",
            service: try await startService(), options: quick, explainer: TemplateExplainer()
        )
        let screen = LiveScreen(NavigationStack {
            ScrollView { YourMoveView(model: model).padding() }.boardScroll().themedScreen(.lagoon)
        })
        defer { screen.close() }
        try await screen.watch()
        model.tap(Square("g8")!)
        try await screen.settle(.milliseconds(300))
        // Nf6 walks into mate.
        model.tap(Square("f6")!)
        try await until("the verdict") { model.judgement != nil && model.explanation != nil }
        try await screen.settle()
        model.showBetterLine()
        try await screen.settle(.milliseconds(300))
        model.playback.stepForward()
        try await screen.settle(.milliseconds(300))
        model.reset()
        try await screen.settle(.milliseconds(300))
        screen.expectSteady("your move")
    }

    /// Games against the bot, taking whatever's on offer, with a hint.
    /// Three, since each goes its own way: a crash as a piece was taken
    /// showed in about half of them.
    @Test(arguments: 1...3) func game(_ number: Int) async throws {
        await ScreenshotTurn.begin()
        defer { ScreenshotTurn.end() }
        let folder = FileManager.default.temporaryDirectory
            .appending(path: "steady-\(UUID().uuidString)", directoryHint: .isDirectory)
        try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: folder) }
        let model = PlayModel(
            library: try GameLibrary.open(folder: folder.path), skill: seededSkill(),
            service: try await startService(), explainer: TemplateExplainer(), hintWriter: TemplateHintWriter(),
            defaults: try #require(UserDefaults(suiteName: "steady-\(UUID().uuidString)"))
        )
        model.reviewOptions = quick
        model.minimumThinking = .milliseconds(300)
        model.sideChoice = .white
        model.startNewGame()
        try await until("the game starts") { model.phase == .playing }
        let screen = LiveScreen(NavigationStack { PlayScreen(model: model) })
        defer { screen.close() }
        // The review after the game has boards of its own.
        try await screen.watch { model.phase == .playing }
        // Beside the board (the Mac) nothing scrolls, so there's no height.
        let start = screen.contentHeight
        for turn in 0..<8 {
            try await until("the player's turn") { model.isPlayersTurn || model.isOver || model.botFailed }
            guard model.isPlayersTurn else { break }
            if turn == 2 {
                model.askHint()
                try await until("the hint") { !model.hintLoading }
                try await screen.settle(.milliseconds(400))
                if model.canAskHint { model.askHint() }
                try await screen.settle(.milliseconds(400))
            }
            let taken = Set((model.board?.pieces ?? []).filter { $0.side != model.player }.map(\.square))
            let opening = ["e2e4", "d2d4", "g1f3", "f1c4"]
            let move = model.legalMoves.first { taken.contains($0.to) && $0.promotion == nil }
                ?? model.legalMoves.first { opening.contains($0.uci) } ?? model.legalMoves.first
            guard let move, let from = Square(move.from) else { break }
            model.tap(from)
            try await screen.settle(.milliseconds(150))
            model.play(move)
            try await screen.settle(.milliseconds(150))
            // What's under the board keeps its height too, so a screen
            // that's scrolled a little stays put as well.
            if !model.showsHint, !model.isOver, let start, let now = screen.contentHeight {
                #expect(abs(now - start) < 0.5, "move \(turn): what's on the screen went from \(start) to \(now) tall")
            }
        }
        screen.expectSteady("game \(number)")
        model.disappeared()
    }

    private func until(_ what: String, seconds: Double = 180, _ done: () -> Bool) async throws {
        let deadline = Date().addingTimeInterval(seconds)
        while !done() {
            if Date() > deadline { throw ShotFailed(description: "timed out waiting for \(what)") }
            try await Task.sleep(for: .milliseconds(30))
        }
    }
}

/// A screen kept in a window while a test plays on it, noting everywhere
/// its board has been.
@MainActor
final class LiveScreen {
    /// Where the board is now, and everywhere it has been since `watch()`.
    @MainActor
    private final class Trail {
        var current: CGRect?
        var frames: [CGRect] = []
        var watching: (@MainActor () -> Bool)?

        func add(_ frame: CGRect) {
            current = frame
            if watching?() == true { frames.append(frame) }
        }
    }

    private let trail = Trail()
    #if os(macOS)
    let window: NSWindow
    #else
    let window: UIWindow
    #endif

    /// The Mac window, or an iPhone.
    static var standardSize: CGSize {
        #if os(macOS)
        CGSize(width: 1280, height: 860)
        #else
        CGSize(width: 393, height: 852)
        #endif
    }

    init(_ view: some View) {
        let size = Self.standardSize
        let trail = self.trail
        let root = view
            .environment(\.chessTheme, .lagoon)
            .environment(\.onBoardFrame, BoardFrameReport { trail.add($0) })
            // Quiet, unless the view brings its own to listen in.
            .environment(\.boardFeedback, .silent)
        #if os(macOS)
        _ = NSApplication.shared
        window = UnconstrainedWindow(
            contentRect: CGRect(origin: .zero, size: size),
            styleMask: [.titled, .closable, .resizable, .fullSizeContentView],
            backing: .buffered, defer: false
        )
        window.isReleasedWhenClosed = false
        window.contentView = NSHostingView(rootView: root)
        window.setContentSize(size)
        window.orderFrontRegardless()
        #else
        window = UIWindow(frame: CGRect(origin: .zero, size: size))
        let controller = UIHostingController(rootView: root)
        window.rootViewController = controller
        window.makeKeyAndVisible()
        controller.view.frame = window.bounds
        #endif
    }

    /// Waits until the board has been still for a while (a new window's bars
    /// can come in late on a busy machine), then notes every place it goes,
    /// for as long as `on` says so.
    func watch(while on: @escaping @MainActor () -> Bool = { true }) async throws {
        var still = 0
        var before = trail.current
        for _ in 0..<200 where still < 15 {
            try await settle(.milliseconds(100))
            still = before != nil && trail.current == before ? still + 1 : 0
            before = trail.current
        }
        let start = try #require(trail.current, "there's a board on screen")
        #expect(start.width > 200 && abs(start.width - start.height) < 1, "the board is \(start)")
        trail.frames = [start]
        trail.watching = on
    }

    func settle(_ time: Duration = .milliseconds(700)) async throws {
        try await Task.sleep(for: time)
    }

    /// Fails if the board has been anywhere but where it started.
    func expectSteady(_ what: String, sourceLocation: SourceLocation = #_sourceLocation) {
        guard let first = trail.frames.first else { return }
        let moved = trail.frames.filter {
            abs($0.minX - first.minX) > 0.5 || abs($0.minY - first.minY) > 0.5
                || abs($0.width - first.width) > 0.5 || abs($0.height - first.height) > 0.5
        }
        #expect(moved.isEmpty, "\(what): the board started at \(first) and went to \(moved)", sourceLocation: sourceLocation)
    }

    /// How tall the screen's scrolling content is.
    var contentHeight: CGFloat? {
        #if os(macOS)
        func find(_ view: NSView?) -> NSScrollView? {
            guard let view else { return nil }
            if let scroll = view as? NSScrollView { return scroll }
            for sub in view.subviews { if let found = find(sub) { return found } }
            return nil
        }
        return find(window.contentView)?.documentView?.frame.height
        #else
        func find(_ view: UIView?) -> UIScrollView? {
            guard let view else { return nil }
            if let scroll = view as? UIScrollView { return scroll }
            for sub in view.subviews { if let found = find(sub) { return found } }
            return nil
        }
        return find(window)?.contentSize.height
        #endif
    }

    func close() {
        #if os(macOS)
        window.orderOut(nil)
        window.contentView = nil
        #else
        window.isHidden = true
        window.rootViewController = nil
        #endif
    }
}
