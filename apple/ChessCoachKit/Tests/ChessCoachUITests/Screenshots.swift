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

// Renders the main screens to PNGs from a real review of samples/club-game.pgn.
// Runs only when SCREENSHOT_DIR is set (CI sets it when the UI changed): on
// macOS for the Mac window, on the iOS simulator for iPhone-size screens.

let screenshotDir: URL? = {
    guard let path = ProcessInfo.processInfo.environment["SCREENSHOT_DIR"], !path.isEmpty else { return nil }
    return URL(fileURLWithPath: path)
}()

let repoRoot = URL(fileURLWithPath: #filePath)
    .deletingLastPathComponent()  // ChessCoachUITests
    .deletingLastPathComponent()  // Tests
    .deletingLastPathComponent()  // ChessCoachKit
    .deletingLastPathComponent()  // apple
    .deletingLastPathComponent()  // repository root

let netPath: String? = {
    if let path = NetworkLocator.find() { return path }
    let nets = repoRoot.appending(path: "nets/\(NetworkLocator.fileName)")
    return FileManager.default.fileExists(atPath: nets.path) ? nets.path : nil
}()

@MainActor
@Suite(.enabled(if: screenshotDir != nil && netPath != nil, "set SCREENSHOT_DIR and fetch the network"), .serialized)
struct Screenshots {
    @Test func mainScreens() async throws {
        await ScreenshotTurn.begin()
        defer { ScreenshotTurn.end() }
        let dir = try #require(screenshotDir, "SCREENSHOT_DIR is set")
        try FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)

        var options = ReviewOptions.standard
        options.limits = SearchLimits(depth: 12, nodes: nil, movetimeMs: nil)
        let service = try await CoachService.start(
            networkPath: netPath, threads: 2, hashMegabytes: 64,
            humanPlayersFolder: repoRoot.appending(path: "nets").path
        )
        #expect(service.humanPlayers != nil, "fetch the Maia networks with scripts/fetch-maia.sh")
        let pgn = try String(contentsOf: repoRoot.appending(path: "samples/club-game.pgn"), encoding: .utf8)

        let model = ReviewModel(options: options, explainer: TemplateExplainer(), service: service)
        model.pgnText = pgn
        await model.reviewNow()
        #expect(model.phase == .done)

        // The start screen with a skill profile: a rating given, and this
        // game reviewed as White.
        let skill = SkillStore(url: nil)
        skill.setSeed(750, source: "chess.com rapid")
        if let review = model.review, let players = service.humanPlayers {
            try await skill.record(pgn: pgn, review: review, side: .white, players: players)
        }
        let fresh = ReviewModel(options: options, explainer: TemplateExplainer(), service: service, skill: skill)
        let moment = try #require(
            model.moments.first { $0.kind == .miss && $0.refutation.steps.count > 1 } ?? model.moments.first
        )
        model.selectedMomentID = moment.id

        // The your-move screen after trying the move that was played, which
        // the review already judged, so the verdict must match.
        let known = model.judgements(at: moment.fenBefore)
        let yourMove = YourMoveModel(
            fen: moment.fenBefore, service: service, options: options, explainer: TemplateExplainer(), known: known
        )
        if let played = yourMove.legalMoves.first(where: { $0.uci == moment.judgement.played.uci }) {
            yourMove.play(played)
        }
        for _ in 0..<400 where yourMove.judgement == nil || yourMove.explanation == nil {
            try await Task.sleep(for: .milliseconds(50))
        }
        #expect(yourMove.judgement?.verdict == moment.judgement.verdict)
        // And while choosing, with the moved piece picked up.
        let choosing = YourMoveModel(fen: moment.fenBefore, service: service, options: options, explainer: TemplateExplainer())
        if let from = Square(moment.judgement.played.uci.prefix(2)) {
            choosing.tap(from)
        }
        let flipped = moment.judgement.mover == .black
        let known2 = known

        let detail = MomentDetailView(
            moment: moment, explanation: model.explanation(for: moment), service: service,
            flipped: flipped, known: known2
        )

        for theme in ChessTheme.all {
            let t = theme.id
            #if os(macOS)
            // The real window uses NavigationSplitView, whose glass sidebar
            // a view snapshot can't draw, so lay out the same two columns.
            try await save(
                HStack(spacing: 0) {
                    NavigationStack { ReviewSidebar(model: model).navigationTitle("Review") }
                        .frame(width: 360)
                    Divider()
                    NavigationStack { detail.navigationTitle("Key moment") }
                }
                .environment(\.chessTheme, theme).environment(\.animatesMoves, false),
                size: CGSize(width: 1280, height: 860), dark: theme.scheme == .dark, as: "\(t)-mac-review", in: dir
            )
            #else
            // Inline navigation titles don't draw in a view snapshot (they
            // come out blank), so the detail screens are shown without their
            // bar. A look that is always dark is drawn dark.
            let phone = CGSize(width: 393, height: 852)
            let forced = theme.scheme == .dark
            try await save(
                NavigationStack { ReviewSidebar(model: fresh).navigationTitle("Review") }
                    .environment(\.chessTheme, theme).environment(\.animatesMoves, false),
                size: phone, dark: forced, as: "\(t)-1-start", in: dir
            )
            try await save(
                NavigationStack { ReviewSidebar(model: model).navigationTitle("Review") }
                    .environment(\.chessTheme, theme).environment(\.animatesMoves, false),
                size: phone, dark: forced, as: "\(t)-2-moments", in: dir
            )
            for dark in forced ? [true] : [false, true] {
                try await save(
                    NavigationStack {
                        detail.toolbar(.hidden, for: .navigationBar)
                    }
                    .environment(\.chessTheme, theme).environment(\.animatesMoves, false),
                    size: phone, dark: dark, as: "\(t)-3-moment\(dark && !forced ? "-dark" : "")", in: dir
                )
            }
            try await save(
                NavigationStack {
                    ScrollView { YourMoveView(model: choosing).padding() }
                        .themedScreen(theme)
                        .toolbar(.hidden, for: .navigationBar)
                }
                .environment(\.chessTheme, theme).environment(\.animatesMoves, false),
                size: phone, dark: forced, as: "\(t)-4-try-choosing", in: dir
            )
            try await save(
                NavigationStack {
                    ScrollView { YourMoveView(model: yourMove).padding() }
                        .themedScreen(theme)
                        .toolbar(.hidden, for: .navigationBar)
                }
                .environment(\.chessTheme, theme).environment(\.animatesMoves, false),
                size: phone, dark: forced, as: "\(t)-5-try-judged", in: dir
            )
            #endif
        }

        // The whole game, read as Black: a good White move that is not a
        // key moment, before and after "Explain this move".
        model.setPlayer(.black)
        for _ in 0..<400 where model.moments.contains(where: { model.explanation(for: $0) == nil }) {
            try await Task.sleep(for: .milliseconds(50))
        }
        let review = try #require(model.review)
        let keyPlies = Set(model.moments.map(\.ply))
        let asked = try #require(
            review.moves.first { $0.mover == .white && $0.moveNumber == 11 && !keyPlies.contains($0.ply) }
                ?? review.moves.first { $0.mover == .white && !$0.verdict.isError && !keyPlies.contains($0.ply) && $0.moveNumber > 5 }
        )
        let index = Int(asked.ply) + 1
        let lagoon = ChessTheme.lagoon
        #if os(macOS)
        func wholeGame() -> some View {
            HStack(spacing: 0) {
                NavigationStack { ReviewSidebar(model: model).navigationTitle("Review") }
                    .frame(width: 360)
                Divider()
                NavigationStack {
                    GameMovesView(model: model, review: review, flipped: true, startAt: index)
                        .navigationTitle("Watch the game")
                }
            }
            .environment(\.chessTheme, lagoon).environment(\.animatesMoves, false)
        }
        model.showsWholeGame = true
        try await save(wholeGame(), size: CGSize(width: 1280, height: 860), dark: false, as: "lagoon-mac-whole-game-1-ask", in: dir)
        model.explainMove(asked)
        for _ in 0..<400 where model.explanation(for: asked) == nil {
            try await Task.sleep(for: .milliseconds(50))
        }
        try await save(wholeGame(), size: CGSize(width: 1280, height: 860), dark: false, as: "lagoon-mac-whole-game-2-explained", in: dir)
        #else
        let phone = CGSize(width: 393, height: 852)
        func wholeGame() -> some View {
            NavigationStack {
                GameMovesView(model: model, review: review, flipped: true, startAt: index)
                    .toolbar(.hidden, for: .navigationBar)
            }
            .environment(\.chessTheme, lagoon).environment(\.animatesMoves, false)
        }
        try await save(
            NavigationStack { ReviewSidebar(model: model).navigationTitle("Review") }
                .environment(\.chessTheme, lagoon).environment(\.animatesMoves, false),
            size: CGSize(width: 393, height: 1900), dark: false, as: "lagoon-whole-game-0-list", in: dir
        )
        try await save(wholeGame(), size: phone, dark: false, as: "lagoon-whole-game-1-ask", in: dir)
        model.explainMove(asked)
        for _ in 0..<400 where model.explanation(for: asked) == nil {
            try await Task.sleep(for: .milliseconds(50))
        }
        #expect(model.explanation(for: asked) != nil)
        try await save(wholeGame(), size: phone, dark: false, as: "lagoon-whole-game-2-explained", in: dir)
        try await save(wholeGame(), size: phone, dark: true, as: "lagoon-whole-game-2-explained-dark", in: dir)
        // Stopped at a key moment: its words are there at once, and a
        // mistake has a button to see the better move.
        let key = model.moments.first { $0.kind == .miss && $0.judgement.verdict.isError && $0.judgement.mover == .black }
            ?? model.moments.first { $0.kind == .miss && $0.judgement.verdict.isError }
        if let key {
            for _ in 0..<400 where model.explanation(for: key.judgement) == nil {
                try await Task.sleep(for: .milliseconds(50))
            }
            func atKey(better: Int?) -> some View {
                NavigationStack {
                    GameMovesView(model: model, review: review, flipped: true, startAt: Int(key.ply) + 1, betterLineAt: better)
                        .toolbar(.hidden, for: .navigationBar)
                }
                .environment(\.chessTheme, lagoon).environment(\.animatesMoves, false)
            }
            try await save(atKey(better: nil), size: phone, dark: false, as: "lagoon-whole-game-3-key-moment", in: dir)
            // "See how a better move plays out": the board turns to the
            // better move in place, a couple of moves in.
            try await save(atKey(better: 2), size: phone, dark: false, as: "lagoon-whole-game-4-better-move", in: dir)
            // The whole screen: the chart marks the move on the board, and
            // the move's card says how it changed things.
            try await save(atKey(better: nil), size: CGSize(width: 393, height: 1500), dark: false, as: "lagoon-whole-game-5-chart-and-swing", in: dir)
            // The key moment's own screen: "What happened" is the game as it
            // was played, opening just before the move.
            let page = NavigationStack {
                MomentDetailView(
                    moment: key, explanation: model.explanation(for: key), service: service,
                    flipped: true, known: model.judgements(at: key.fenBefore)
                )
                .toolbar(.hidden, for: .navigationBar)
            }
            .environment(\.chessTheme, lagoon).environment(\.animatesMoves, false)
            try await save(page, size: CGSize(width: 393, height: 1700), dark: false, as: "lagoon-whole-game-6-what-happened", in: dir)
        }
        #endif
    }
}

enum ScreenshotError: Error, CustomStringConvertible {
    case noImage(String)

    var description: String {
        switch self {
        case .noImage(let name): "couldn't draw \(name).png"
        }
    }
}

/// The screenshot suites take turns (Swift Testing runs suites side by
/// side): each starts its own engine and Maia networks, and two at once on
/// a CI simulator were slow enough to time out.
@MainActor
enum ScreenshotTurn {
    private static var busy = false
    private static var waiting: [CheckedContinuation<Void, Never>] = []

    static func begin() async {
        guard busy else {
            busy = true
            return
        }
        await withCheckedContinuation { waiting.append($0) }
    }

    static func end() {
        if waiting.isEmpty {
            busy = false
        } else {
            waiting.removeFirst().resume()
        }
    }
}

#if os(macOS)
/// A window that may be larger than the runner's small screen.
final class UnconstrainedWindow: NSWindow {
    override func constrainFrameRect(_ frameRect: NSRect, to screen: NSScreen?) -> NSRect { frameRect }
}

@MainActor
func save(
    _ view: some View, size: CGSize, dark: Bool, as name: String, in dir: URL,
    settle: Duration = .milliseconds(800)
) async throws {
    _ = NSApplication.shared
    let hosting = NSHostingView(rootView: view.environment(\.colorScheme, dark ? .dark : .light))
    let window = UnconstrainedWindow(
        contentRect: CGRect(origin: .zero, size: size),
        styleMask: [.titled, .closable, .resizable, .fullSizeContentView],
        backing: .buffered,
        defer: false
    )
    window.appearance = NSAppearance(named: dark ? .darkAqua : .aqua)
    window.contentView = hosting
    window.setContentSize(size)
    window.orderFrontRegardless()
    // Let SwiftUI lay out and draw.
    try await Task.sleep(for: settle)
    hosting.layoutSubtreeIfNeeded()
    let bounds = hosting.bounds
    guard let rep = hosting.bitmapImageRepForCachingDisplay(in: bounds) else { throw ScreenshotError.noImage(name) }
    hosting.cacheDisplay(in: bounds, to: rep)
    // The snapshot leaves the window background transparent, so lay it on
    // the window's own background colour.
    let flat = NSBitmapImageRep(
        bitmapDataPlanes: nil, pixelsWide: rep.pixelsWide, pixelsHigh: rep.pixelsHigh,
        bitsPerSample: 8, samplesPerPixel: 4, hasAlpha: true, isPlanar: false,
        colorSpaceName: .deviceRGB, bytesPerRow: 0, bitsPerPixel: 0
    )
    guard let flat, let context = NSGraphicsContext(bitmapImageRep: flat) else { throw ScreenshotError.noImage(name) }
    NSGraphicsContext.saveGraphicsState()
    NSGraphicsContext.current = context
    let pixels = NSRect(x: 0, y: 0, width: rep.pixelsWide, height: rep.pixelsHigh)
    (window.appearance ?? NSAppearance.currentDrawing()).performAsCurrentDrawingAppearance {
        NSColor.windowBackgroundColor.setFill()
        pixels.fill()
    }
    rep.draw(in: pixels, from: .zero, operation: .sourceOver, fraction: 1, respectFlipped: false, hints: nil)
    NSGraphicsContext.restoreGraphicsState()
    guard let png = flat.representation(using: .png, properties: [:]) else { throw ScreenshotError.noImage(name) }
    try png.write(to: dir.appending(path: "\(name).png"))
    window.orderOut(nil)
}
#else
@MainActor
func save(
    _ view: some View, size: CGSize, dark: Bool, as name: String, in dir: URL,
    settle: Duration = .milliseconds(800), safeArea: EdgeInsets? = nil
) async throws {
    let controller = UIHostingController(rootView: view)
    controller.overrideUserInterfaceStyle = dark ? .dark : .light
    let window = UIWindow(frame: CGRect(origin: .zero, size: size))
    window.overrideUserInterfaceStyle = dark ? .dark : .light
    window.rootViewController = controller
    window.makeKeyAndVisible()
    controller.view.frame = window.bounds
    if let safeArea {
        // The test's window keeps the simulator's upright safe area (status
        // bar on top), so a sideways shot swaps in its own.
        let current = window.safeAreaInsets
        controller.additionalSafeAreaInsets = UIEdgeInsets(
            top: safeArea.top - current.top,
            left: safeArea.leading - current.left,
            bottom: safeArea.bottom - current.bottom,
            right: safeArea.trailing - current.right
        )
    }
    try await Task.sleep(for: settle)
    controller.view.setNeedsLayout()
    controller.view.layoutIfNeeded()
    let format = UIGraphicsImageRendererFormat()
    format.scale = 2
    let image = UIGraphicsImageRenderer(bounds: window.bounds, format: format).image { context in
        if !window.drawHierarchy(in: window.bounds, afterScreenUpdates: true) {
            window.layer.render(in: context.cgContext)
        }
    }
    guard let png = image.pngData() else { throw ScreenshotError.noImage(name) }
    try png.write(to: dir.appending(path: "\(name).png"))
    window.isHidden = true
}

/// A phone's safe area held sideways: the notch on one side, the home
/// bar at the bottom, no status bar.
let sidewaysSafeArea = EdgeInsets(top: 0, leading: 59, bottom: 21, trailing: 59)
#endif
