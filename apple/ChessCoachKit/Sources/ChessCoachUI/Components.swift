import SwiftUI
import ChessCoachKit

/// A rounded panel in the board style's card colour.
struct CardModifier: ViewModifier {
    @Environment(\.chessTheme) private var theme
    var padding: CGFloat = 16

    func body(content: Content) -> some View {
        content
            .padding(padding)
            .frame(maxWidth: .infinity, alignment: .leading)
            .background(theme.card, in: RoundedRectangle(cornerRadius: theme.cornerRadius, style: .continuous))
            .shadow(color: .black.opacity(0.06), radius: 6, y: 2)
    }
}

extension View {
    func card(padding: CGFloat = 16) -> some View { modifier(CardModifier(padding: padding)) }

    /// The board style's background behind a whole screen, and its fonts.
    func themedScreen(_ theme: ChessTheme) -> some View {
        self
            .fontDesign(theme.bodyDesign)
            .tint(theme.accent)
            .background(theme.canvas.ignoresSafeArea())
    }
}

/// A small coloured tag for a move: "Big mistake", "Great find", ...
public struct MoveTag: View {
    public let text: String
    /// nil for a great find.
    public let verdict: Verdict?

    public init(_ text: String, verdict: Verdict?) {
        self.text = text
        self.verdict = verdict
    }

    public var body: some View {
        Label(text, systemImage: TagColors.symbol(for: verdict))
            .font(.caption.weight(.bold))
            .labelStyle(.titleAndIcon)
            .padding(.horizontal, 10)
            .padding(.vertical, 4)
            .foregroundStyle(.white)
            .background(TagColors.color(for: verdict), in: Capsule())
    }
}

/// Back, play and forward for a line on the board, and a few words on the
/// move just played.
struct PlaybackControls: View {
    @Binding var playback: BoardPlayback
    /// Shown before the first move is played.
    var startHint: String
    var showsNotation: Bool
    @State private var playing = false
    @Environment(\.chessTheme) private var theme

    init(playback: Binding<BoardPlayback>, startHint: String, showsNotation: Bool) {
        self._playback = playback
        self.startHint = startHint
        self.showsNotation = showsNotation
    }

    var body: some View {
        VStack(spacing: 12) {
            caption
            HStack(spacing: 0) {
                control("backward.end.fill", "Start of line", disabled: playback.isAtStart) { playback.goToStart() }
                control("chevron.backward", "Back one move", disabled: playback.isAtStart) { playback.stepBack() }
                Button {
                    if playback.isAtEnd { playback.goToStart() }
                    playing.toggle()
                } label: {
                    Image(systemName: playing ? "pause.fill" : "play.fill")
                        .font(.title2.weight(.semibold))
                        .frame(width: 56, height: 56)
                        .foregroundStyle(.white)
                        .background(theme.accent, in: Circle())
                }
                .buttonStyle(.plain)
                .accessibilityLabel(playing ? "Pause" : "Play the moves")
                .disabled(playback.steps.isEmpty)
                .frame(maxWidth: .infinity)
                control("chevron.forward", "Forward one move", disabled: playback.isAtEnd) { playback.stepForward() }
                control("forward.end.fill", "End of line", disabled: playback.isAtEnd) { playback.goToEnd() }
            }
        }
        .task(id: playing) {
            guard playing else { return }
            while playing, !playback.isAtEnd {
                try? await Task.sleep(for: .milliseconds(1100))
                guard playing, !Task.isCancelled else { return }
                playback.stepForward()
            }
            playing = false
        }
    }

    private var caption: some View {
        VStack(alignment: .leading, spacing: 4) {
            if !playback.steps.isEmpty {
                Text("Move \(playback.index) of \(playback.steps.count)")
                    .font(.caption.weight(.semibold))
                    .foregroundStyle(.secondary)
                    .textCase(.uppercase)
            }
            Text(playback.currentStep?.words ?? startHint)
                .font(.body.weight(.medium))
                .fixedSize(horizontal: false, vertical: true)
                .contentTransition(.opacity)
            if showsNotation, !playback.steps.isEmpty {
                Text(playback.notation)
                    .font(.footnote.monospaced())
                    .foregroundStyle(.secondary)
                    .fixedSize(horizontal: false, vertical: true)
            }
        }
        .frame(maxWidth: .infinity, minHeight: 64, alignment: .topLeading)
        .animation(.easeInOut(duration: 0.15), value: playback.index)
    }

    private func control(_ symbol: String, _ label: String, disabled: Bool, action: @escaping () -> Void) -> some View {
        Button {
            playing = false
            action()
        } label: {
            Image(systemName: symbol)
                .font(.title3.weight(.semibold))
                .frame(width: 48, height: 48)
                .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .foregroundStyle(disabled ? Color.secondary.opacity(0.4) : Color.primary)
        .disabled(disabled)
        .accessibilityLabel(label)
        .frame(maxWidth: .infinity)
    }
}

/// How the position stood before and after a move, in words.
struct StandingChange: View {
    let before: String
    let after: String
    @Environment(\.chessTheme) private var theme

    init(before: String, after: String) {
        self.before = before
        self.after = after
    }

    var body: some View {
        HStack(spacing: 10) {
            pill("Before", before)
            Image(systemName: "arrow.right").foregroundStyle(.secondary)
            pill("After", after)
        }
        .accessibilityElement(children: .ignore)
        .accessibilityLabel("Before the move you were \(before); after it, \(after)")
    }

    private func pill(_ label: String, _ value: String) -> some View {
        VStack(alignment: .leading, spacing: 2) {
            Text(label).font(.caption2.weight(.semibold)).foregroundStyle(.secondary).textCase(.uppercase)
            Text(String(value.prefix(1)).uppercased() + String(value.dropFirst())).font(.subheadline.weight(.semibold))
        }
        .padding(.horizontal, 12)
        .padding(.vertical, 8)
        .frame(maxWidth: .infinity, alignment: .leading)
        .background(theme.canvas, in: RoundedRectangle(cornerRadius: theme.cornerRadius * 0.6, style: .continuous))
    }
}

/// Who was ahead through the game: white's share fills up from the bottom.
/// No numbers, just the shape, with dots where the key moments were.
struct AdvantageChart: View {
    let review: GameReview
    @Environment(\.chessTheme) private var theme

    init(review: GameReview) {
        self.review = review
    }

    var body: some View {
        let chances = review.evalsWhite.map { $0.winChance }
        let marks = Set((review.keyMoments + review.greatMoves).map { Int($0) + 1 })
        GeometryReader { proxy in
            let w = proxy.size.width, h = proxy.size.height
            let step = chances.count > 1 ? w / CGFloat(chances.count - 1) : w
            ZStack {
                Rectangle().fill(Color(white: 0.22))
                Path { p in
                    p.move(to: CGPoint(x: 0, y: h))
                    for (i, c) in chances.enumerated() {
                        p.addLine(to: CGPoint(x: CGFloat(i) * step, y: h * (1 - CGFloat(c))))
                    }
                    p.addLine(to: CGPoint(x: CGFloat(max(chances.count - 1, 0)) * step, y: h))
                    p.closeSubpath()
                }
                .fill(Color(white: 0.96))
                Path { p in
                    p.move(to: CGPoint(x: 0, y: h / 2))
                    p.addLine(to: CGPoint(x: w, y: h / 2))
                }
                .stroke(Color.gray.opacity(0.5), style: StrokeStyle(lineWidth: 1, dash: [3, 3]))
                ForEach(Array(marks).sorted(), id: \.self) { i in
                    if i < chances.count {
                        Circle()
                            .fill(theme.accent)
                            .overlay(Circle().stroke(Color.white, lineWidth: 1.5))
                            .frame(width: 9, height: 9)
                            .position(x: CGFloat(i) * step, y: h * (1 - CGFloat(chances[i])))
                    }
                }
            }
        }
        .frame(height: 64)
        .clipShape(RoundedRectangle(cornerRadius: theme.cornerRadius * 0.5, style: .continuous))
        .accessibilityElement(children: .ignore)
        .accessibilityLabel("Chart of who was ahead during the game")
    }
}

/// A small board for a list row.
struct MiniBoard: View {
    let fen: String
    let flipped: Bool
    var lastMove: MoveSquares? = nil

    var body: some View {
        BoardView(
            board: try? boardState(fen: fen),
            geometry: BoardGeometry(flipped: flipped),
            lastMove: lastMove,
            showsCoordinates: false
        )
            .allowsHitTesting(false)
            .accessibilityHidden(true)
    }
}
