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
    @State private var model = CoachAppModel.openDefault()

    init() {
        #if os(macOS)
        // Run from the command line, the app has no bundle to say it is one.
        NSApplication.shared.setActivationPolicy(.regular)
        NSApplication.shared.activate()
        #endif
    }

    var body: some Scene {
        WindowGroup("Chess Coach") {
            CoachAppView(model: model)
                #if os(macOS)
                .frame(minWidth: 900, minHeight: 640)
                #endif
        }
        #if os(macOS)
        // Home's "Review a game": a pasted game's review in its own window.
        Window("Review a game", id: CoachAppView.reviewWindowID) {
            ReviewScreen(model: model.review)
                .frame(minWidth: 900, minHeight: 640)
        }
        #endif
    }
}
