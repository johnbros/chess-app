import SwiftUI
import ChessCoachKit

/// A board that steps through a line, with an arrow for the next move, the
/// move just played in words, and playback buttons.
public struct LinePlayerView: View {
    @Binding var playback: BoardPlayback
    var flipped: Bool
    /// Colours the arrow as a good line (true) or one that goes wrong.
    var isGoodLine: Bool
    var startHint: String
    var showsNotation: Bool
    /// The caption's title in place of "Move 2 of 7", e.g. which move of
    /// the game is on the board.
    var title: String?

    public init(
        playback: Binding<BoardPlayback>,
        flipped: Bool = false,
        isGoodLine: Bool = true,
        startHint: String = "Press play to see the moves.",
        showsNotation: Bool = false,
        title: String? = nil
    ) {
        self._playback = playback
        self.flipped = flipped
        self.isGoodLine = isGoodLine
        self.startHint = startHint
        self.showsNotation = showsNotation
        self.title = title
    }

    public var body: some View {
        VStack(spacing: 14) {
            BoardView(
                board: try? boardState(fen: playback.fen),
                geometry: BoardGeometry(flipped: flipped),
                lastMove: playback.lastMove,
                lastMoveTakes: playback.lastMoveTakes,
                arrow: playback.nextStep.flatMap { MoveSquares(uci: $0.uci) },
                arrowIsGood: isGoodLine,
                animatesLastMove: true
            )
            .boardFrame()
            PlaybackControls(playback: $playback, startHint: startHint, showsNotation: showsNotation, title: title)
        }
    }
}
