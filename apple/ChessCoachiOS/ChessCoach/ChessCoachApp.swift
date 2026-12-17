import SwiftUI
import ChessCoachKit
import ChessCoachUI

/// The iPhone app: Home, Learn, Practice, Play and the game list as tabs.
@main
struct ChessCoachApp: App {
    @State private var model = CoachAppModel.openDefault()

    var body: some Scene {
        WindowGroup {
            CoachAppView(model: model)
        }
    }
}
