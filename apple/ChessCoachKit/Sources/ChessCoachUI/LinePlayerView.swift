import SwiftUI
import ChessCoachKit

/// A board that steps through a line, with buttons and the moves written out.
public struct LinePlayerView: View {
    @Binding var playback: BoardPlayback
    var flipped: Bool

    public init(playback: Binding<BoardPlayback>, flipped: Bool = false) {
        self._playback = playback
        self.flipped = flipped
    }

    public var body: some View {
        VStack(spacing: 12) {
            BoardView(
                board: try? boardState(fen: playback.fen),
                geometry: BoardGeometry(flipped: flipped),
                lastMove: playback.lastMove,
                arrow: playback.nextStep.flatMap { MoveSquares(uci: $0.uci) }
            )
            HStack(spacing: 20) {
                Button { playback.goToStart() } label: { Image(systemName: "backward.end.fill") }
                    .disabled(playback.isAtStart)
                    .accessibilityLabel("Start of line")
                Button { playback.stepBack() } label: { Image(systemName: "chevron.backward") }
                    .disabled(playback.isAtStart)
                    .keyboardShortcut(.leftArrow, modifiers: [])
                    .accessibilityLabel("Back one move")
                Text(position)
                    .font(.callout.monospacedDigit())
                    .foregroundStyle(.secondary)
                    .frame(minWidth: 60)
                Button { playback.stepForward() } label: { Image(systemName: "chevron.forward") }
                    .disabled(playback.isAtEnd)
                    .keyboardShortcut(.rightArrow, modifiers: [])
                    .accessibilityLabel("Forward one move")
                Button { playback.goToEnd() } label: { Image(systemName: "forward.end.fill") }
                    .disabled(playback.isAtEnd)
                    .accessibilityLabel("End of line")
            }
            .buttonStyle(.borderless)
            .font(.title3)
            if !playback.steps.isEmpty {
                Text(playback.notation)
                    .font(.callout)
                    .foregroundStyle(.secondary)
                    .multilineTextAlignment(.center)
                    .fixedSize(horizontal: false, vertical: true)
            }
        }
    }

    private var position: String {
        "\(playback.index) / \(playback.steps.count)"
    }
}
