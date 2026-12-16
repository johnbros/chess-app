import SwiftUI
import ChessCoachKit
import ChessCoachUI
#if os(macOS)
import AppKit
#endif

/// The Mac app: `swift run ChessCoachMac` from apple/ChessCoachKit, or open
/// the package in Xcode and run this scheme. Needs Stockfish's network:
/// scripts/fetch-net.sh puts it in nets/, or set CHESS_COACH_NET.
@main
struct ChessCoachApp: App {
    @State private var model = ReviewModel(skill: SkillStore())

    init() {
        #if os(macOS)
        // Run from the command line, the app has no bundle to say it is one.
        NSApplication.shared.setActivationPolicy(.regular)
        NSApplication.shared.activate()
        #endif
    }

    var body: some Scene {
        WindowGroup("Chess Coach") {
            ReviewScreen(model: model)
                #if os(macOS)
                .frame(minWidth: 900, minHeight: 640)
                #endif
        }
    }
}
