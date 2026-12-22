import AVFoundation
import ChessCoachKit
import SwiftUI
#if os(iOS)
import UIKit
#endif

/// Makes a board's moves heard and felt. Every `BoardView` plays through the
/// one in its environment (`boardFeedback`).
struct BoardFeedback: Sendable {
    let sound: @MainActor (MoveFeedback) -> Void
    let vibrate: @MainActor (MoveFeedback) -> Void

    /// The phone's speaker and its vibration.
    static let device = BoardFeedback(
        sound: { move in Task.detached(priority: .userInitiated) { await BoardSounds.shared.play(move) } },
        vibrate: { move in BoardVibration.play(move) }
    )
    /// For pictures of a position, like the boards in lists.
    static let silent = BoardFeedback(sound: { _ in }, vibrate: { _ in })

    /// Whether this device can vibrate, so the switch only shows where it
    /// does something.
    @MainActor static var canVibrate: Bool {
        #if os(iOS)
        UIDevice.current.userInterfaceIdiom == .phone
        #else
        false
        #endif
    }
}

extension EnvironmentValues {
    @Entry var boardFeedback: BoardFeedback = .device
    /// A sheet is over the board, so a line playing on it stops.
    @Entry var boardIsCovered = false
}

/// Plays the feedback for each change of `board` while the board is on
/// screen, as far as the player's settings allow.
struct PlaysBoardFeedback: ViewModifier {
    let board: BoardState?
    /// What the board slides into place when it changes, if anything.
    let sliding: MoveFeedback?
    @State private var onScreen = false
    @State private var lastChange: ContinuousClock.Instant?
    @AppStorage(ChessSettings.soundKey) private var sound = true
    @AppStorage(ChessSettings.vibrationKey) private var vibration = true
    @Environment(\.boardFeedback) private var feedback

    func body(content: Content) -> some View {
        content
            .onAppear { onScreen = true }
            // Another tab's board can still change: the bot's move comes in.
            .onDisappear { onScreen = false }
            .onChange(of: board) { old, new in
                guard onScreen, let move = MoveFeedback(from: old, to: new, sliding: sliding) else { return }
                // Dragging quickly through a game would rattle and buzz, so
                // moves on the heels of another are quiet.
                let now = ContinuousClock.now
                let rushed = lastChange.map { now - $0 < .milliseconds(120) } ?? false
                lastChange = now
                guard !rushed else { return }
                if sound { feedback.sound(move) }
                if vibration { feedback.vibrate(move) }
            }
    }
}

/// The sounds in Sounds/, loaded once and played off the main thread, so a
/// slow start of the speaker never holds up a move.
actor BoardSounds {
    static let shared = BoardSounds()

    private var players: [MoveFeedback: AVAudioPlayer] = [:]

    init() {
        #if os(iOS)
        // Ambient: quiet when the phone is on silent, and music or a podcast
        // plays on underneath.
        try? AVAudioSession.sharedInstance().setCategory(.ambient)
        #endif
    }

    static func url(for move: MoveFeedback) -> URL? {
        Bundle.module.url(forResource: move.rawValue, withExtension: "wav", subdirectory: "Sounds")
    }

    func play(_ move: MoveFeedback) {
        guard let player = player(for: move) else { return }
        player.currentTime = 0
        player.play()
    }

    private func player(for move: MoveFeedback) -> AVAudioPlayer? {
        if let player = players[move] { return player }
        guard let url = Self.url(for: move), let player = try? AVAudioPlayer(contentsOf: url) else { return nil }
        players[move] = player
        return player
    }
}

/// Taps from the phone's vibration motor. iOS leaves them out when System
/// Haptics is off in its own settings.
@MainActor
enum BoardVibration {
    #if os(iOS)
    private static let light = UIImpactFeedbackGenerator(style: .light)
    private static let medium = UIImpactFeedbackGenerator(style: .medium)
    private static let rigid = UIImpactFeedbackGenerator(style: .rigid)
    #endif

    static func play(_ move: MoveFeedback) {
        #if os(iOS)
        switch move {
        case .move: light.impactOccurred(intensity: 0.7)
        case .capture: medium.impactOccurred()
        case .check: rigid.impactOccurred()
        }
        #endif
    }
}
