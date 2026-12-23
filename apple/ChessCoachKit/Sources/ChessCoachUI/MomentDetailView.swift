import SwiftUI
import ChessCoachKit

/// One key moment: what went wrong (or right) in plain words, the moves
/// played out on the board, the better move, and a way to try the position
/// yourself.
public struct MomentDetailView: View {
    public let moment: KeyMoment
    public let explanation: Explanation?
    public let service: CoachService?
    public var flipped: Bool
    /// Moves the review already judged in this position, so trying one of
    /// them gives the same answer as the review.
    public var known: [MoveJudgement]

    @State private var showing: Line = .whatHappened
    @State private var refutation: BoardPlayback
    /// The real game around the move, when the moment is from a game.
    @State private var game: GameStretch?
    @State private var bestLine: BoardPlayback
    @State private var tryingIt = false
    /// The moment the lines above are for. Another moment gets a new board,
    /// which opens on it quietly instead of moving there from the last one.
    @State private var boardMoment: KeyMoment.ID
    /// The coach's words weren't written yet when the moment opened: they
    /// go under the board this time, so they don't push it down when they
    /// arrive.
    @State private var wordsUnderBoard: Bool
    @AppStorage(ChessSettings.notationKey) private var showsNotation = false
    @Environment(\.chessTheme) private var theme

    enum Line: Hashable { case whatHappened, betterMove }

    public init(
        moment: KeyMoment,
        explanation: Explanation?,
        service: CoachService?,
        flipped: Bool = false,
        known: [MoveJudgement] = []
    ) {
        self.moment = moment
        self.explanation = explanation
        self.service = service
        self.flipped = flipped
        self.known = known
        _refutation = State(initialValue: Self.startOfRefutation(moment))
        _game = State(initialValue: moment.game)
        _bestLine = State(initialValue: moment.bestLine)
        _boardMoment = State(initialValue: moment.id)
        _wordsUnderBoard = State(initialValue: explanation == nil)
    }

    static func startOfRefutation(_ moment: KeyMoment) -> BoardPlayback {
        var played = moment.refutation
        played.go(to: 1)
        return played
    }

    /// Only a mistake has a better move: a good move's other strong
    /// options are not corrections.
    private var hasBetterMove: Bool {
        moment.kind == .miss && moment.judgement.verdict.isError && !moment.bestLine.steps.isEmpty
    }

    public var body: some View {
        ScrollView {
            content
                .environment(\.boardIsCovered, tryingIt)
                .padding()
                .frame(maxWidth: 1100)
                .frame(maxWidth: .infinity)
        }
        .boardScroll()
        .themedScreen(theme)
        .sheet(isPresented: $tryingIt) {
            if let service {
                YourMoveSheet(fen: moment.fenBefore, service: service, flipped: flipped, known: known)
                    .environment(\.chessTheme, theme)
            }
        }
        .onChange(of: moment.id) {
            refutation = Self.startOfRefutation(moment)
            game = moment.game
            bestLine = moment.bestLine
            boardMoment = moment.id
            showing = .whatHappened
            wordsUnderBoard = explanation == nil
        }
    }

    private var content: some View {
        BoardBeside {
            boardCard.id(boardMoment)
        } top: {
            header
        } bottom: {
            if wordsUnderBoard {
                VStack(alignment: .leading, spacing: 14) { words }.card()
            }
            tryButton
        }
    }

    private var header: some View {
        VStack(alignment: .leading, spacing: 14) {
            HStack {
                MoveTag(moment.tag, verdict: moment.kind == .great ? nil : moment.judgement.verdict)
                Spacer()
                Text(moment.judgement.whoAndWhen)
                    .font(.system(.subheadline, design: theme.titleDesign, weight: .bold))
                    .foregroundStyle(.secondary)
            }
            Text(moment.headline)
                .font(theme.titleFont(.title2))
                .fixedSize(horizontal: false, vertical: true)
            if showsNotation {
                Text(moment.title).font(.footnote.monospaced()).foregroundStyle(.secondary)
            }
            if !wordsUnderBoard { words }
            if hasBetterMove {
                // The better move's sequence is the lesson: one press away.
                // Pressed, it turns into the way back, in the same place.
                Button {
                    if showing == .betterMove { showing = .whatHappened } else { showBetterLine() }
                } label: {
                    if showing == .betterMove {
                        Label("Back to what happened", systemImage: "arrow.uturn.backward")
                    } else {
                        Label(betterLineButton, systemImage: "play.circle.fill")
                    }
                }
                .buttonStyle(.bordered)
                .lineLimit(1)
            }
            if moment.kind == .miss && moment.judgement.verdict.isError {
                StandingChange(before: moment.standingBefore, after: moment.standingAfter)
            }
        }
        .card()
    }

    /// Why, in the coach's words, and the tip that goes with it.
    @ViewBuilder
    private var words: some View {
        CoachSays {
            if let explanation {
                Text(explanation.text)
            } else {
                Text("Let me look at this one…").foregroundStyle(.secondary)
            }
        }
        if let explanation {
            ExplainerTag(explainer: explanation.explainer)
        }
        if let tip = explanation?.tip {
            TipLine(text: tip)
        }
    }

    private var betterLineButton: String {
        moment.bestLine.steps.count > 1 ? "See how a better move plays out" : "Show the better move"
    }

    private var betterLineHint: String {
        guard moment.bestLine.steps.count > 1 else { return "The arrow shows the better move." }
        return moment.bestLineIsLikely
            ? "The arrow shows the better move. Step through to see how a player at your level would most likely answer."
            : "The arrow shows the better move. Step through to see what follows."
    }

    private func showBetterLine() {
        bestLine = moment.bestLine
        bestLine.goToStart()
        showing = .betterMove
    }

    private var boardCard: some View {
        VStack(spacing: 14) {
            if hasBetterMove {
                Picker("Line", selection: $showing) {
                    Text("What happened").tag(Line.whatHappened)
                    Text("Better move").tag(Line.betterMove)
                }
                .pickerStyle(.segmented)
                .labelsHidden()
            }
            if (showing == .whatHappened || !hasBetterMove), let stretch = game {
                // The game as it was played: how it got here, the move, and
                // what really came after.
                LinePlayerView(
                    playback: Binding(get: { stretch.playback }, set: { game?.playback = $0 }),
                    flipped: flipped,
                    isGoodLine: !moment.judgement.verdict.isError,
                    startHint: stretch.startsAtMove
                        ? "This is the position before the move."
                        : "The position a little before the move. Step forward to see how the game got there.",
                    showsNotation: showsNotation,
                    title: stretch.title
                )
            } else if showing == .whatHappened || !hasBetterMove {
                LinePlayerView(
                    playback: $refutation,
                    flipped: flipped,
                    isGoodLine: !moment.judgement.verdict.isError,
                    startHint: "This is the position before the move.",
                    showsNotation: showsNotation
                )
            } else {
                LinePlayerView(
                    playback: $bestLine,
                    flipped: flipped,
                    isGoodLine: true,
                    startHint: betterLineHint,
                    showsNotation: showsNotation
                )
            }
        }
        .boardSection()
    }

    @ViewBuilder
    private var tryButton: some View {
        if service != nil {
            Button {
                tryingIt = true
            } label: {
                Label(
                    hasBetterMove && moment.isMine ? "Try to find a better move" : "Try this position yourself",
                    systemImage: "hand.tap"
                )
            }
            .buttonStyle(.chunky)
        }
    }
}
