import SwiftUI
import ChessCoachKit

/// Watching the whole game: the board stays put at the top, the moves play
/// one after another and stop at each key moment, and the buttons jump
/// between key moments. Under the board, the move on it: a key moment shows
/// its words at once; any other move, either side's, is explained when the
/// player asks, in a short summary of what the move does. For a mistake, a
/// button turns the board, in place, to the better move: its own moves to
/// step through, each with its words, and a button back to the same spot in
/// the game.
public struct GameMovesView: View {
    let model: ReviewModel
    let review: GameReview
    var flipped: Bool
    @State private var playback: BoardPlayback
    @State private var playing = false
    /// The better move and what follows, while the board shows it in place
    /// of the game.
    @State private var betterLine: BoardPlayback?
    @AppStorage(ChessSettings.notationKey) private var showsNotation = false
    @Environment(\.chessTheme) private var theme

    /// - Parameters:
    ///   - startAt: how many moves in to open the board, e.g. a move to look
    ///     at first. 0 opens on the starting position.
    ///   - betterLineAt: for a mistake at `startAt`, opens on its better
    ///     move this many moves in, as if asked to see it.
    public init(model: ReviewModel, review: GameReview, flipped: Bool = false, startAt: Int = 0, betterLineAt: Int? = nil) {
        self.model = model
        self.review = review
        self.flipped = flipped
        var line = Self.line(of: review, player: model.player ?? .white)
        line.go(to: startAt)
        _playback = State(initialValue: line)
        var better: BoardPlayback?
        if let at = betterLineAt, startAt > 0, startAt <= review.moves.count {
            let move = review.moves[startAt - 1]
            if move.verdict.isError && !move.shownBestLine.isEmpty {
                better = try? BoardPlayback.line(from: move.fenBefore, moves: move.shownBestLine, player: model.player ?? move.mover)
                better?.go(to: at)
            }
        }
        _betterLine = State(initialValue: better)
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

    /// What the board shows: the game, or the better move's line.
    private var shown: BoardPlayback { betterLine ?? playback }

    /// Changes whichever line the board shows.
    private func onShown(_ change: (inout BoardPlayback) -> Void) {
        if betterLine != nil { change(&betterLine!) } else { change(&playback) }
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
        .boardScroll()
        .themedScreen(theme)
        .onChange(of: review) {
            betterLine = nil
            playback = Self.line(of: review, player: model.player ?? .white)
        }
        .onChange(of: model.player) {
            betterLine = nil
            var line = Self.line(of: review, player: model.player ?? .white)
            line.go(to: playback.index)
            playback = line
        }
        .task(id: playing) {
            guard playing else { return }
            if betterLine != nil {
                // The better move's line, to its end.
                if shown.isAtEnd { onShown { $0.goToStart() } }
                while playing, betterLine != nil, !shown.isAtEnd {
                    try? await Task.sleep(for: .milliseconds(1300))
                    guard playing, !Task.isCancelled else { return }
                    onShown { $0.stepForward() }
                }
                playing = false
                return
            }
            // Plays on and stops at the next key moment, so it can be read.
            if playback.isAtEnd { playback.goToStart() }
            while playing, !playback.isAtEnd {
                try? await Task.sleep(for: .milliseconds(1100))
                guard playing, !Task.isCancelled else { return }
                playback.stepForward()
                if keyStops.contains(playback.index) { break }
            }
            playing = false
        }
        #if os(iOS)
        .navigationTitle("Watch the game")
        .navigationBarTitleDisplayMode(.inline)
        #endif
    }

    // MARK: - The board

    private var boardCard: some View {
        VStack(spacing: 12) {
            lineChoice
            BoardView(
                board: try? boardState(fen: shown.fen),
                geometry: BoardGeometry(flipped: flipped),
                lastMove: shown.lastMove,
                lastMoveTakes: shown.lastMoveTakes,
                arrow: betterLine.flatMap { $0.isAtStart ? $0.nextStep.flatMap { MoveSquares(uci: $0.uci) } : nil },
                arrowIsGood: true,
                animatesLastMove: true
            )
            .boardFrame()
            caption
            controls
            if betterLine != nil {
                Button {
                    playing = false
                    withAnimation { betterLine = nil }
                } label: {
                    Label("Back to your game", systemImage: "arrow.uturn.backward")
                }
                .buttonStyle(.chunky)
            } else if review.moves.count > 1 {
                // Who was ahead, with the move on the board marked: drag
                // along it to move through the game.
                AdvantageChart(review: review, current: playback.index) { index in
                    playing = false
                    playback.go(to: index)
                }
            }
            if !keyStops.isEmpty {
                keyMomentRow
            }
        }
        .boardSection()
    }

    /// Your game or the better move, on the same board, as in practice.
    /// Always there, so the board never moves; the better move only opens
    /// on a mistake that has one.
    private var lineChoice: some View {
        Picker("Line", selection: Binding(
            get: { betterLine != nil },
            set: { better in
                playing = false
                if better, let move = current { showBetterLine(for: move) } else { withAnimation { betterLine = nil } }
            }
        )) {
            Text("Your game").tag(false)
            Text("Better move").tag(true)
        }
        .pickerStyle(.segmented)
        .labelsHidden()
        .disabled(betterLine == nil && !(current.map(hasBetterMove) ?? false))
    }

    /// One line, always the same height: "Move 21 of 55", the move in words.
    private var caption: some View {
        VStack(alignment: .leading, spacing: 4) {
            Text(captionTitle)
                .font(.system(.caption, design: theme.titleDesign, weight: .heavy))
                .foregroundStyle(.secondary)
                .textCase(.uppercase)
            Text(captionWords)
                .font(.body.weight(.semibold))
                .lineLimit(3, reservesSpace: true)
            if showsNotation, let notation = captionNotation {
                Text(notation)
                    .font(.footnote.monospaced())
                    .foregroundStyle(.secondary)
            }
        }
        .frame(maxWidth: .infinity, alignment: .leading)
    }

    /// The move on the board in chess notation: "12... Nf6". Before a better
    /// move is played the row stays, empty, so what's under it stays put.
    private var captionNotation: String? {
        if let line = betterLine {
            return line.currentNotation ?? " "
        }
        guard let move = current else { return nil }
        return "\(move.moveNumber)\(move.mover == .white ? "." : "...") \(move.played.san)"
    }

    private var captionTitle: String {
        if let line = betterLine {
            return line.isAtStart ? "Before the move" : "Better move · \(line.index) of \(line.steps.count)"
        }
        return playback.index == 0 ? "Start" : "Move \(playback.index) of \(playback.steps.count)"
    }

    private var captionWords: String {
        if let line = betterLine {
            if let step = line.currentStep { return step.words }
            let likely = current?.likelyBestLine != nil
            return likely
                ? "The arrow shows the better move. Step through to see how a player at your level would most likely answer."
                : "The arrow shows the better move. Step through to see what follows."
        }
        return playback.currentStep?.words ?? "The game's starting position."
    }

    private var controls: some View {
        HStack(spacing: 0) {
            control("backward.end.fill", "Back to the start", disabled: shown.isAtStart) { onShown { $0.goToStart() } }
            control("chevron.backward", "Back one move", disabled: shown.isAtStart) { onShown { $0.stepBack() } }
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
            .accessibilityLabel(playing ? "Pause" : betterLine == nil ? "Play to the next key moment" : "Play the better move through")
            .disabled(shown.steps.isEmpty)
            .frame(maxWidth: .infinity)
            control("chevron.forward", "Forward one move", disabled: shown.isAtEnd) { onShown { $0.stepForward() } }
            control("forward.end.fill", "To the end", disabled: shown.isAtEnd) { onShown { $0.goToEnd() } }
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
                // What this move did to the chart: how things stood for the
                // player before it and after it.
                StandingChange(
                    before: move.standing(before: true, for: model.player),
                    after: move.standing(before: false, for: model.player)
                )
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
            ExplainerTag(explainer: explanation.explainer)
            if hasBetterMove(move) && betterLine == nil {
                Button {
                    showBetterLine(for: move)
                } label: {
                    Label("See how a better move plays out", systemImage: "play.circle.fill")
                }
                .buttonStyle(.bordered)
            }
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

    /// Only a mistake gets a better move: a good move's other strong options
    /// are not corrections.
    private func hasBetterMove(_ move: MoveJudgement) -> Bool {
        move.verdict.isError && !move.shownBestLine.isEmpty
    }

    /// Turns the board to the better move, from the position before the
    /// move; the game stays where it was for the way back.
    private func showBetterLine(for move: MoveJudgement) {
        playing = false
        guard let line = try? BoardPlayback.line(from: move.fenBefore, moves: move.shownBestLine, player: model.player ?? move.mover)
        else { return }
        withAnimation { betterLine = line }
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
