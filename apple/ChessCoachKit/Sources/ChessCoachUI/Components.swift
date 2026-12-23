import SwiftUI
import ChessCoachKit

/// A panel in the look's card colour, with its outline and shadow.
struct CardModifier: ViewModifier {
    @Environment(\.chessTheme) private var theme
    var padding: CGFloat = 16

    func body(content: Content) -> some View {
        // `minWidth: 0` keeps the card exactly as wide as it's offered.
        // Wrapped text can measure a fraction of a point wider, and one
        // such card widened the whole screen and moved its board.
        content
            .padding(padding)
            .frame(minWidth: 0, maxWidth: .infinity, alignment: .leading)
            .panel(theme, radius: theme.cornerRadius)
    }
}

extension View {
    func card(padding: CGFloat = 16) -> some View { modifier(CardModifier(padding: padding)) }

    /// A filled shape behind the view in the look's style: outlined, with a
    /// solid shadow or a soft glow. Pressed, it sinks toward its shadow.
    func panel(_ theme: ChessTheme, radius: CGFloat, fill: Color? = nil, pressed: Bool = false) -> some View {
        let shape = RoundedRectangle(cornerRadius: radius, style: .continuous)
        let shift = pressed ? theme.hardShadow * 0.65 : 0
        return self
            .background {
                ZStack {
                    shape.fill(fill ?? theme.card)
                    if theme.border > 0 {
                        shape.strokeBorder(theme.edge, lineWidth: theme.border)
                    }
                }
            }
            .offset(x: shift, y: shift)
            .background {
                if theme.hardShadow > 0 {
                    shape.fill(theme.edge).offset(x: theme.hardShadow, y: theme.hardShadow)
                }
            }
            .padding(.trailing, theme.hardShadow)
            .padding(.bottom, theme.hardShadow)
            .shadow(color: theme.hardShadow > 0 ? .clear : theme.glow, radius: 14, y: 4)
    }

    /// The look's background behind a whole screen, and its type.
    func themedScreen(_ theme: ChessTheme) -> some View {
        self
            .fontDesign(theme.bodyDesign)
            .tint(theme.accent)
            .background(theme.canvas.ignoresSafeArea())
            .forcedScheme(theme.scheme)
            .modifier(BoardRoomReader())
    }

    /// Light or dark whatever the device says, for a look that is always one.
    @ViewBuilder
    func forcedScheme(_ scheme: ColorScheme?) -> some View {
        if let scheme { environment(\.colorScheme, scheme) } else { self }
    }
}

/// The app's buttons: filled with the accent colour (or the card colour for
/// a quieter one), in the look's outline and shadow, sinking when pressed.
struct ChunkyButtonStyle: ButtonStyle {
    var prominent = true
    @Environment(\.chessTheme) private var theme
    @Environment(\.isEnabled) private var isEnabled

    func makeBody(configuration: Configuration) -> some View {
        configuration.label
            .font(theme.titleFont(.headline, weight: .heavy))
            .labelStyle(.titleAndIcon)
            .lineLimit(1)
            .minimumScaleFactor(0.75)
            .foregroundStyle(prominent ? theme.onAccent : Color.primary)
            .padding(.horizontal, 18)
            .padding(.vertical, 14)
            .frame(maxWidth: .infinity)
            .panel(theme, radius: theme.cornerRadius * 0.75, fill: prominent ? theme.accent : theme.card,
                   pressed: configuration.isPressed)
            .opacity(isEnabled ? 1 : 0.5)
            .scaleEffect(configuration.isPressed && theme.hardShadow == 0 ? 0.97 : 1)
            .animation(.easeOut(duration: 0.12), value: configuration.isPressed)
    }
}

extension ButtonStyle where Self == ChunkyButtonStyle {
    static var chunky: ChunkyButtonStyle { ChunkyButtonStyle() }
    static var chunkyQuiet: ChunkyButtonStyle { ChunkyButtonStyle(prominent: false) }
}

/// The coach: the look's own white knight on a coloured badge.
struct CoachAvatar: View {
    var size: CGFloat
    @Environment(\.chessTheme) private var theme

    init(size: CGFloat = 44) {
        self.size = size
    }

    var body: some View {
        PieceImage(piece: .knight, side: .white, size: size * 0.86)
            .offset(y: size * 0.03)
            .frame(width: size, height: size)
            .background(theme.coach, in: Circle())
            .overlay {
                Circle().strokeBorder(theme.border > 0 ? theme.edge : .clear, lineWidth: max(theme.border, 1.5))
            }
            .accessibilityHidden(true)
    }
}

/// A speech bubble with its tail on the left, near the top.
struct BubbleShape: InsettableShape {
    var radius: CGFloat
    var tail: CGFloat = 9
    var inset: CGFloat = 0

    func path(in rect: CGRect) -> Path {
        let r = rect.insetBy(dx: inset, dy: inset)
        let body = CGRect(x: r.minX + tail, y: r.minY, width: r.width - tail, height: r.height)
        var p = Path(roundedRect: body, cornerRadius: min(radius, body.height / 2), style: .continuous)
        let y = r.minY + min(22, body.height / 2)
        var t = Path()
        t.move(to: CGPoint(x: body.minX + 1, y: y - tail))
        t.addLine(to: CGPoint(x: r.minX, y: y + 1))
        t.addLine(to: CGPoint(x: body.minX + 1, y: y + tail * 0.6))
        t.closeSubpath()
        p.addPath(t)
        return p
    }

    func inset(by amount: CGFloat) -> BubbleShape {
        var copy = self
        copy.inset += amount
        return copy
    }
}

/// The coach saying something: the knight, and the words in a bubble.
struct CoachSays<Content: View>: View {
    var avatar: CGFloat
    var content: Content
    @Environment(\.chessTheme) private var theme

    init(avatar: CGFloat = 40, @ViewBuilder content: () -> Content) {
        self.avatar = avatar
        self.content = content()
    }

    var body: some View {
        HStack(alignment: .top, spacing: 8) {
            CoachAvatar(size: avatar)
            content
                .fixedSize(horizontal: false, vertical: true)
                .frame(maxWidth: .infinity, alignment: .leading)
                .padding(.vertical, 12)
                .padding(.trailing, 14)
                .padding(.leading, 14 + 9)
                .background {
                    let shape = BubbleShape(radius: theme.cornerRadius * 0.7)
                    shape.fill(theme.bubble)
                        .overlay {
                            if theme.border > 0 {
                                shape.stroke(theme.edge, lineWidth: theme.border * 0.8)
                            }
                        }
                }
        }
    }
}

/// A small coloured tag for a move: "Big mistake", "Great find", ...
public struct MoveTag: View {
    public let text: String
    /// nil for a great find.
    public let verdict: Verdict?
    @Environment(\.chessTheme) private var theme

    public init(_ text: String, verdict: Verdict?) {
        self.text = text
        self.verdict = verdict
    }

    public var body: some View {
        Label(text, systemImage: TagColors.symbol(for: verdict))
            .font(.system(.caption, design: theme.titleDesign, weight: .heavy))
            .labelStyle(.titleAndIcon)
            .padding(.horizontal, 10)
            .padding(.vertical, 5)
            .foregroundStyle(.white)
            .background(TagColors.color(for: verdict), in: Capsule())
            .overlay {
                if theme.border > 0 {
                    Capsule().strokeBorder(theme.edge, lineWidth: theme.border * 0.8)
                }
            }
    }
}

/// Back, play and forward for a line on the board, and a few words on the
/// move just played.
struct PlaybackControls: View {
    @Binding var playback: BoardPlayback
    /// Shown before the first move is played.
    var startHint: String
    var showsNotation: Bool
    /// In place of "Move 2 of 7".
    var title: String?
    /// The move that the words under the board are about already (a verdict
    /// on the player's own move). There the buttons stand alone, which
    /// leaves those words more room; on other moves the caption is under them.
    var quietAt: Int?
    @State private var playing = false
    @Environment(\.boardIsCovered) private var isCovered
    @Environment(\.chessTheme) private var theme

    init(
        playback: Binding<BoardPlayback>, startHint: String, showsNotation: Bool,
        title: String? = nil, quietAt: Int? = nil
    ) {
        self.quietAt = quietAt
        self._playback = playback
        self.startHint = startHint
        self.showsNotation = showsNotation
        self.title = title
    }

    var body: some View {
        VStack(spacing: 12) {
            if quietAt == nil { caption }
            HStack(spacing: 0) {
                control("backward.end.fill", "Start of line", disabled: playback.isAtStart) { playback.goToStart() }
                control("chevron.backward", "Back one move", disabled: playback.isAtStart) { playback.stepBack() }
                Button {
                    if playback.isAtEnd { playback.goToStart() }
                    playing.toggle()
                } label: {
                    Image(systemName: playing ? "pause.fill" : "play.fill")
                        .font(.title2.weight(.heavy))
                        .frame(width: 56, height: 56)
                        .foregroundStyle(theme.onAccent)
                        .background(theme.accent, in: Circle())
                        .overlay {
                            if theme.border > 0 { Circle().strokeBorder(theme.edge, lineWidth: theme.border) }
                        }
                        .background {
                            if theme.hardShadow > 0 {
                                Circle().fill(theme.edge).offset(x: theme.hardShadow * 0.75, y: theme.hardShadow * 0.75)
                            }
                        }
                }
                .buttonStyle(.plain)
                .accessibilityLabel(playing ? "Pause" : "Play the moves")
                .disabled(playback.steps.isEmpty)
                .frame(maxWidth: .infinity)
                control("chevron.forward", "Forward one move", disabled: playback.isAtEnd) { playback.stepForward() }
                control("forward.end.fill", "End of line", disabled: playback.isAtEnd) { playback.goToEnd() }
            }
            if let quietAt, playback.index != quietAt { caption }
        }
        .onChange(of: isCovered) { if isCovered { playing = false } }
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
                Text(title ?? "Move \(playback.index) of \(playback.steps.count)")
                    .font(.system(.caption, design: theme.titleDesign, weight: .heavy))
                    .foregroundStyle(.secondary)
                    .textCase(.uppercase)
            }
            SteadyText(text: playback.currentStep?.words ?? startHint, among: [startHint] + playback.steps.map(\.words))
                .font(.body.weight(.semibold))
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

/// Words that change in place, with room for the longest of `among`, so
/// what's under them stays put.
struct SteadyText: View {
    let text: String
    let among: [String]

    var body: some View {
        ZStack(alignment: .topLeading) {
            ForEach(Array(Set(among)).sorted(), id: \.self) { other in
                Text(other).fixedSize(horizontal: false, vertical: true)
            }
            .hidden()
            .accessibilityHidden(true)
            Text(text)
                .fixedSize(horizontal: false, vertical: true)
                .contentTransition(.opacity)
        }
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
            Image(systemName: "arrow.right").font(.headline.weight(.heavy)).foregroundStyle(theme.accent)
            pill("After", after)
        }
        .accessibilityElement(children: .ignore)
        .accessibilityLabel("Before the move you were \(before); after it, \(after)")
    }

    private func pill(_ label: String, _ value: String) -> some View {
        VStack(alignment: .leading, spacing: 2) {
            Text(label).font(.system(.caption2, design: theme.titleDesign, weight: .heavy)).foregroundStyle(.secondary).textCase(.uppercase)
            Text(String(value.prefix(1)).uppercased() + String(value.dropFirst()))
                .font(theme.titleFont(.subheadline, weight: .bold))
        }
        .padding(.horizontal, 12)
        .padding(.vertical, 8)
        .frame(maxWidth: .infinity, alignment: .leading)
        .background(theme.inset, in: RoundedRectangle(cornerRadius: theme.cornerRadius * 0.6, style: .continuous))
    }
}

/// Who was ahead through the game: white's share fills up from the bottom.
/// No numbers, just the shape, with dots where the key moments were.
struct AdvantageChart: View {
    let review: GameReview
    /// The position on the board, as moves played (0 is the start): marked
    /// with a line, so a move can be matched to its place in the chart.
    var current: Int?
    /// Tapping or dragging along the chart picks the position there.
    var onPick: ((Int) -> Void)?
    @Environment(\.chessTheme) private var theme

    init(review: GameReview, current: Int? = nil, onPick: ((Int) -> Void)? = nil) {
        self.review = review
        self.current = current
        self.onPick = onPick
    }

    var body: some View {
        let chances = review.evalsWhite.map { $0.winChance }
        let marks = Set((review.keyMoments + review.greatMoves).map { Int($0) + 1 })
        GeometryReader { proxy in
            let w = proxy.size.width, h = proxy.size.height
            let step = chances.count > 1 ? w / CGFloat(chances.count - 1) : w
            ZStack {
                Rectangle().fill(theme.blackSide)
                Path { p in
                    p.move(to: CGPoint(x: 0, y: h))
                    for (i, c) in chances.enumerated() {
                        p.addLine(to: CGPoint(x: CGFloat(i) * step, y: h * (1 - CGFloat(c))))
                    }
                    p.addLine(to: CGPoint(x: CGFloat(max(chances.count - 1, 0)) * step, y: h))
                    p.closeSubpath()
                }
                .fill(theme.whiteSide)
                Path { p in
                    p.move(to: CGPoint(x: 0, y: h / 2))
                    p.addLine(to: CGPoint(x: w, y: h / 2))
                }
                .stroke(Color.gray.opacity(0.5), style: StrokeStyle(lineWidth: 1, dash: [3, 3]))
                ForEach(Array(marks).sorted(), id: \.self) { i in
                    if i < chances.count {
                        Circle()
                            .fill(theme.accent)
                            .overlay(Circle().stroke(theme.border > 0 ? theme.edge : theme.card, lineWidth: 2))
                            .frame(width: 11, height: 11)
                            .position(x: CGFloat(i) * step, y: h * (1 - CGFloat(chances[i])))
                    }
                }
                if let current, current < chances.count {
                    let x = CGFloat(current) * step
                    Path { p in
                        p.move(to: CGPoint(x: x, y: 0))
                        p.addLine(to: CGPoint(x: x, y: h))
                    }
                    .stroke(theme.accent, lineWidth: 2.5)
                    Circle()
                        .fill(theme.card)
                        .overlay(Circle().stroke(theme.accent, lineWidth: 3))
                        .frame(width: 13, height: 13)
                        .position(x: x, y: h * (1 - CGFloat(chances[current])))
                }
            }
            .contentShape(Rectangle())
            .onTapGesture { location in
                pick(location.x, step: step, count: chances.count)
            }
            // Dragging along it moves through the game, where the chart
            // follows the board; in a list it would fight the scrolling.
            .gesture(
                current == nil ? nil : DragGesture(minimumDistance: 4).onChanged { drag in
                    pick(drag.location.x, step: step, count: chances.count)
                }
            )
        }
        .frame(height: current == nil ? 64 : 56)
        .clipShape(RoundedRectangle(cornerRadius: theme.cornerRadius * 0.5, style: .continuous))
        .overlay {
            if theme.border > 0 {
                RoundedRectangle(cornerRadius: theme.cornerRadius * 0.5, style: .continuous)
                    .strokeBorder(theme.edge, lineWidth: theme.border * 0.8)
            }
        }
        .accessibilityElement(children: .ignore)
        .accessibilityLabel("Chart of who was ahead during the game")
        .accessibilityAdjustableAction { direction in
            guard let onPick, let current else { return }
            switch direction {
            case .increment: onPick(min(current + 1, review.evalsWhite.count - 1))
            case .decrement: onPick(max(current - 1, 0))
            @unknown default: break
            }
        }
    }
}

extension AdvantageChart {
    /// The position nearest to `x` along the chart.
    fileprivate func pick(_ x: CGFloat, step: CGFloat, count: Int) {
        guard let onPick, count > 1, step > 0 else { return }
        onPick(min(max(Int((x / step).rounded()), 0), count - 1))
    }
}

/// Which explainer wrote the words above it, and why the app's own words
/// were used when the model's weren't: shown only in debug builds, so
/// screenshots from a phone say which one it was.
struct ExplainerTag: View {
    let explainer: String

    var body: some View {
        #if DEBUG
        Text("Written by: \(explainer)")
            .font(.caption2)
            .foregroundStyle(.tertiary)
            .frame(maxWidth: .infinity, alignment: .leading)
        #else
        EmptyView()
        #endif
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
            .environment(\.boardFeedback, .silent)
            .allowsHitTesting(false)
            .accessibilityHidden(true)
    }
}

/// A habit to take away from a moment, under the coach's explanation.
struct TipLine: View {
    let text: String
    @Environment(\.chessTheme) private var theme

    var body: some View {
        Label {
            Text(text).fixedSize(horizontal: false, vertical: true)
        } icon: {
            Image(systemName: "lightbulb.fill").foregroundStyle(theme.accent)
        }
        .font(.subheadline)
        .padding(.leading, 48)
    }
}
