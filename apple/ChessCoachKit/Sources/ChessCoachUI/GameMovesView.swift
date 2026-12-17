import SwiftUI
import ChessCoachKit

/// Watching the whole game: the board stays put at the top, the moves play
/// one after another and stop at each key moment, and the buttons jump
/// between key moments. Under the board, the move on it: a key moment shows
/// its words at once; any other move, either side's, is explained when the
/// player asks, in a short summary with a button that steps through the
/// move and what follows (and the better move, for a mistake).
public struct GameMovesView: View {
    let model: ReviewModel
    let review: GameReview
    var flipped: Bool
    @State private var playback: BoardPlayback
    @State private var playing = false
    /// The move opened to step through, in a sheet.
    @State private var steppingThrough: KeyMoment?
    @AppStorage(ChessSettings.notationKey) private var showsNotation = false
    @Environment(\.chessTheme) private var theme

    /// - Parameter startAt: how many moves in to open the board, e.g. a
    ///   move to look at first. 0 opens on the starting position.
    public init(model: ReviewModel, review: GameReview, flipped: Bool = false, startAt: Int = 0) {
        self.model = model
        self.review = review
        self.flipped = flipped
        var line = Self.line(of: review, player: model.player ?? .white)
        line.go(to: startAt)
        _playback = State(initialValue: line)
    }

    /// The game's moves, worded from the player's side.
    static func line(of review: GameReview, player: Side) -> BoardPlayback {
        let start = review.moves.first?.fenBefore ?? "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1"
        return (try? BoardPlayback.line(from: start, moves: review.moves.map(\.played.uci), player: player))
            ?? BoardPlayback(startFen: start, steps: [])
    }

    /// The move just played on the board.
    private var current: MoveJudgement? {
        playback.index > 0 && playback.index <= review.moves.count ? review.moves[playback.index - 1] : nil
    }

    /// Where each key moment sits in the line: the board just after its move.
    private var keyStops: [Int] {
        model.moments.map { Int($0.ply) + 1 }.filter { $0 <= playback.steps.count }.sorted()
    }

    private var keyMoment: KeyMoment? {
        guard let move = current else { return nil }
        return model.moments.first { $0.ply == move.ply }
    }

    public var body: some View {
        ScrollView {
            // The board first and the words under it, so words that come
            // and go never move the board.
            BoardBeside {
                boardCard
            } top: {
                EmptyView()
            } bottom: {
                moveCard
            }
            .padding()
            .frame(maxWidth: 1100)
            .frame(maxWidth: .infinity)
        }
        .themedScreen(theme)
        .onChange(of: review) {
            playback = Self.line(of: review, player: model.player ?? .white)
        }
        .onChange(of: model.player) {
            var line = Self.line(of: review, player: model.player ?? .white)
            line.go(to: playback.index)
            playback = line
        }
        .task(id: playing) {
            // Plays on and stops at the next key moment, so it can be read.
            guard playing else { return }
            if playback.isAtEnd { playback.goToStart() }
            while playing, !playback.isAtEnd {
                try? await Task.sleep(for: .milliseconds(1100))
                guard playing, !Task.isCancelled else { return }
                playback.stepForward()
                if keyStops.contains(playback.index) { break }
            }
            playing = false
        }
        .sheet(item: $steppingThrough) { moment in
            stepThrough(moment)
        }
        #if os(iOS)
        .navigationTitle("Watch the game")
        .navigationBarTitleDisplayMode(.inline)
        #endif
    }

    // MARK: - The board

    private var boardCard: some View {
        VStack(spacing: 12) {
            BoardView(
                board: try? boardState(fen: playback.fen),
                geometry: BoardGeometry(flipped: flipped),
                lastMove: playback.lastMove,
                arrow: nil,
                arrowIsGood: true,
                animatesLastMove: true
            )
            .boardFrame()
            caption
            controls
            if review.moves.count > 1 {
                Slider(
                    value: Binding(
                        get: { Double(playback.index) },
                        set: { playing = false; playback.go(to: Int($0.rounded())) }
                    ),
                    in: 0...Double(review.moves.count),
                    step: 1
                )
                .accessibilityLabel("Move in the game")
            }
            if !keyStops.isEmpty {
                keyMomentRow
            }
        }
        .boardSection()
    }

    /// One line, always the same height: "Move 21 of 55", the move in words.
    private var caption: some View {
        VStack(alignment: .leading, spacing: 4) {
            Text(playback.index == 0 ? "Start" : "Move \(playback.index) of \(playback.steps.count)")
                .font(.system(.caption, design: theme.titleDesign, weight: .heavy))
                .foregroundStyle(.secondary)
                .textCase(.uppercase)
            Text(playback.currentStep?.words ?? "The game's starting position.")
                .font(.body.weight(.semibold))
                .lineLimit(2, reservesSpace: true)
            if showsNotation, let move = current {
                Text("\(move.moveNumber)\(move.mover == .white ? "." : "...") \(move.played.san)")
                    .font(.footnote.monospaced())
                    .foregroundStyle(.secondary)
            }
        }
        .frame(maxWidth: .infinity, alignment: .leading)
    }

    private var controls: some View {
        HStack(spacing: 0) {
            control("backward.end.fill", "Start of the game", disabled: playback.isAtStart) { playback.goToStart() }
            control("chevron.backward", "Back one move", disabled: playback.isAtStart) { playback.stepBack() }
            Button {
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
            .accessibilityLabel(playing ? "Pause" : "Play to the next key moment")
            .disabled(playback.steps.isEmpty)
            .frame(maxWidth: .infinity)
            control("chevron.forward", "Forward one move", disabled: playback.isAtEnd) { playback.stepForward() }
            control("forward.end.fill", "End of the game", disabled: playback.isAtEnd) { playback.goToEnd() }
        }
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

    /// Jumps between the key moments: "Key moment 2 of 5".
    private var keyMomentRow: some View {
        let stops = keyStops
        let previous = stops.last { $0 < playback.index }
        let next = stops.first { $0 > playback.index }
        let at = stops.firstIndex(of: playback.index)
        return HStack(spacing: 8) {
            Button {
                playing = false
                if let previous { playback.go(to: previous) }
            } label: {
                Image(systemName: "chevron.backward.2")
                    .frame(width: 36, height: 30)
            }
            .buttonStyle(.bordered)
            .disabled(previous == nil)
            .accessibilityLabel("Previous key moment")
            Spacer(minLength: 0)
            Label(
                at.map { "Key moment \($0 + 1) of \(stops.count)" } ?? "\(stops.count) key moment\(stops.count == 1 ? "" : "s")",
                systemImage: "flag.fill"
            )
            .font(.system(.subheadline, design: theme.titleDesign, weight: .bold))
            .foregroundStyle(at == nil ? Color.secondary : theme.accent)
            Spacer(minLength: 0)
            Button {
                playing = false
                if let next { playback.go(to: next) }
            } label: {
                Image(systemName: "chevron.forward.2")
                    .frame(width: 36, height: 30)
            }
            .buttonStyle(.bordered)
            .disabled(next == nil)
            .accessibilityLabel("Next key moment")
        }
    }

    // MARK: - The move on the board

    private var moveCard: some View {
        VStack(alignment: .leading, spacing: 14) {
            if let move = current {
                HStack {
                    MoveTag(keyMoment?.tag ?? move.verdict.plainName, verdict: keyMoment?.kind == .great ? nil : move.verdict)
                    Spacer()
                    Text(move.whoAndWhen)
                        .font(.system(.subheadline, design: theme.titleDesign, weight: .bold))
                        .foregroundStyle(.secondary)
                }
                Text(move.headline(for: model.player))
                    .font(theme.titleFont(.title3))
                    .fixedSize(horizontal: false, vertical: true)
                words(for: move)
            } else {
                CoachSays {
                    Text("Press play to watch the game. It stops at each key moment, and you can ask me about any move, yours or theirs.")
                }
            }
        }
        .frame(maxWidth: .infinity, minHeight: 180, alignment: .topLeading)
        .card()
    }

    @ViewBuilder
    private func words(for move: MoveJudgement) -> some View {
        if let explanation = model.explanation(for: move) {
            CoachSays { Text(explanation.text) }
            Button {
                playing = false
                steppingThrough = moment(for: move)
            } label: {
                Label(stepLabel(move), systemImage: "play.circle.fill")
            }
            .buttonStyle(.bordered)
            if let tip = explanation.tip {
                TipLine(text: tip)
            }
        } else if model.isExplaining(move) {
            CoachSays {
                HStack(spacing: 8) {
                    ProgressView().controlSize(.small)
                    Text("Let me look at this one…").foregroundStyle(.secondary)
                }
            }
        } else {
            Button {
                playing = false
                model.explainMove(move)
            } label: {
                Label("Explain this move", systemImage: "text.bubble")
            }
            .buttonStyle(.chunky)
        }
    }

    private func stepLabel(_ move: MoveJudgement) -> String {
        move.verdict.isError && !move.shownBestLine.isEmpty ? "Step through this and the better move" : "Step through what follows"
    }

    /// The move as a moment to step through: its key moment when it is one,
    /// told from the player's side.
    private func moment(for move: MoveJudgement) -> KeyMoment {
        let kind = model.moments.first { $0.ply == move.ply }?.kind ?? .miss
        return KeyMoment(kind: kind, judgement: move, player: model.player)
    }

    private func stepThrough(_ moment: KeyMoment) -> some View {
        NavigationStack {
            MomentDetailView(
                moment: moment,
                explanation: model.explanation(for: moment.judgement),
                service: model.service,
                flipped: flipped,
                known: model.judgements(at: moment.fenBefore)
            )
            .navigationTitle(moment.judgement.whoAndWhen)
            #if os(iOS)
            .navigationBarTitleDisplayMode(.inline)
            #endif
            .toolbar {
                ToolbarItem(placement: .confirmationAction) {
                    Button("Done") { steppingThrough = nil }
                }
            }
        }
        .environment(\.chessTheme, theme)
        #if os(macOS)
        .frame(minWidth: 900, minHeight: 760)
        #endif
    }
}

/// The row that opens the whole game, under a review's summary.
struct WholeGameRow: View {
    var isSelected = false
    @Environment(\.chessTheme) private var theme

    var body: some View {
        HStack(spacing: 14) {
            Image(systemName: "list.number")
                .font(.title2.weight(.heavy))
                .foregroundStyle(theme.accent)
                .frame(width: 72, height: 48)
            VStack(alignment: .leading, spacing: 4) {
                Text("Watch the whole game")
                    .font(theme.titleFont(.headline, weight: .heavy))
                    .foregroundStyle(.primary)
                Text("Stops at each key moment; ask about any move")
                    .font(.system(.caption, design: theme.titleDesign, weight: .semibold))
                    .foregroundStyle(.secondary)
            }
            Spacer(minLength: 0)
            Image(systemName: "chevron.right")
                .font(.subheadline.weight(.heavy))
                .foregroundStyle(theme.accent)
        }
        .contentShape(Rectangle())
        .card(padding: 12)
        .overlay {
            if isSelected {
                RoundedRectangle(cornerRadius: theme.cornerRadius, style: .continuous)
                    .strokeBorder(theme.accent, lineWidth: 3)
                    .padding(.trailing, theme.hardShadow)
                    .padding(.bottom, theme.hardShadow)
            }
        }
    }
}
