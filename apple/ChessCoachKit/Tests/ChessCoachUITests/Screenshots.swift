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
        let dir = try #require(screenshotDir)
        try FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)

        var options = ReviewOptions.standard
        options.limits = SearchLimits(depth: 12, nodes: nil, movetimeMs: nil)
        let service = try await CoachService.start(networkPath: netPath, threads: 2, hashMegabytes: 64)
        let pgn = try String(contentsOf: repoRoot.appending(path: "samples/club-game.pgn"), encoding: .utf8)

        let fresh = ReviewModel(options: options, explainer: TemplateExplainer(), service: service)
        fresh.pgnText = pgn

        let model = ReviewModel(options: options, explainer: TemplateExplainer(), service: service)
        model.pgnText = pgn
        await model.reviewNow()
        #expect(model.phase == .done)
        let moment = try #require(
            model.moments.first { $0.kind == .miss && $0.refutation.steps.count > 1 } ?? model.moments.first
        )
        model.selectedMomentID = moment.id

        // The your-move screen after trying the move that was played.
        let yourMove = YourMoveModel(fen: moment.fenBefore, service: service, options: options, explainer: TemplateExplainer())
        if let played = yourMove.legalMoves.first(where: { $0.uci == moment.judgement.played.uci }) {
            yourMove.play(played)
        }
        for _ in 0..<400 where yourMove.judgement == nil {
            try await Task.sleep(for: .milliseconds(50))
        }
        let flipped = moment.judgement.mover == .black

        for dark in [false, true] {
            let mode = dark ? "dark" : "light"
            #if os(macOS)
            // The real window uses NavigationSplitView, whose glass sidebar
            // a view snapshot can't draw, so lay out the same two columns.
            try await save(
                HStack(spacing: 0) {
                    NavigationStack { ReviewSidebar(model: model).navigationTitle("Review") }
                        .frame(width: 340)
                    Divider()
                    NavigationStack {
                        MomentDetailView(moment: moment, explanation: model.explanation(for: moment), service: service, flipped: flipped)
                            .navigationTitle(moment.judgement.label)
                    }
                },
                size: CGSize(width: 1280, height: 860), dark: dark, as: "mac-review-\(mode)", in: dir
            )
            try await save(
                NavigationStack { ScrollView { YourMoveView(model: yourMove).padding() }.navigationTitle("Your move") },
                size: CGSize(width: 560, height: 820), dark: dark, as: "mac-your-move-\(mode)", in: dir
            )
            #else
            let phone = CGSize(width: 393, height: 852)
            try await save(
                NavigationStack { ReviewSidebar(model: fresh).navigationTitle("Review") },
                size: phone, dark: dark, as: "iphone-1-paste-\(mode)", in: dir
            )
            try await save(
                NavigationStack { ReviewSidebar(model: model).navigationTitle("Review") },
                size: phone, dark: dark, as: "iphone-2-moments-\(mode)", in: dir
            )
            try await save(
                NavigationStack {
                    MomentDetailView(moment: moment, explanation: model.explanation(for: moment), service: service, flipped: flipped)
                        .navigationTitle(moment.judgement.label)
                        .navigationBarTitleDisplayMode(.inline)
                },
                size: phone, dark: dark, as: "iphone-3-moment-\(mode)", in: dir
            )
            try await save(
                NavigationStack {
                    ScrollView { YourMoveView(model: yourMove).padding() }
                        .navigationTitle("Your move")
                        .navigationBarTitleDisplayMode(.inline)
                },
                size: phone, dark: dark, as: "iphone-4-your-move-\(mode)", in: dir
            )
            #endif
        }
    }
}

enum ScreenshotError: Error {
    case noImage(String)
}

#if os(macOS)
/// A window that may be larger than the runner's small screen.
final class UnconstrainedWindow: NSWindow {
    override func constrainFrameRect(_ frameRect: NSRect, to screen: NSScreen?) -> NSRect { frameRect }
}

@MainActor
func save(_ view: some View, size: CGSize, dark: Bool, as name: String, in dir: URL) async throws {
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
    try await Task.sleep(for: .milliseconds(800))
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
func save(_ view: some View, size: CGSize, dark: Bool, as name: String, in dir: URL) async throws {
    let controller = UIHostingController(rootView: view)
    controller.overrideUserInterfaceStyle = dark ? .dark : .light
    let window = UIWindow(frame: CGRect(origin: .zero, size: size))
    window.overrideUserInterfaceStyle = dark ? .dark : .light
    window.rootViewController = controller
    window.makeKeyAndVisible()
    controller.view.frame = window.bounds
    try await Task.sleep(for: .milliseconds(800))
    controller.view.setNeedsLayout()
    controller.view.layoutIfNeeded()
    let format = UIGraphicsImageRendererFormat()
    format.scale = 3
    let image = UIGraphicsImageRenderer(bounds: window.bounds, format: format).image { context in
        if !window.drawHierarchy(in: window.bounds, afterScreenUpdates: true) {
            window.layer.render(in: context.cgContext)
        }
    }
    guard let png = image.pngData() else { throw ScreenshotError.noImage(name) }
    try png.write(to: dir.appending(path: "\(name).png"))
    window.isHidden = true
}
#endif
