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
    @State private var bestLine: BoardPlayback
    @State private var tryingIt = false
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
        _bestLine = State(initialValue: moment.bestLine)
    }

    static func startOfRefutation(_ moment: KeyMoment) -> BoardPlayback {
        var played = moment.refutation
        played.go(to: 1)
        return played
    }

    private var hasBetterMove: Bool { moment.kind == .miss && !moment.bestLine.steps.isEmpty }

    public var body: some View {
        ScrollView {
            content
                .padding()
                .frame(maxWidth: 1100)
                .frame(maxWidth: .infinity)
        }
        .themedScreen(theme)
        .sheet(isPresented: $tryingIt) {
            if let service {
                YourMoveSheet(fen: moment.fenBefore, service: service, flipped: flipped, known: known)
                    .environment(\.chessTheme, theme)
            }
        }
        .onChange(of: moment.id) {
            refutation = Self.startOfRefutation(moment)
            bestLine = moment.bestLine
            showing = .whatHappened
        }
    }

    @ViewBuilder
    private var content: some View {
        #if os(macOS)
        HStack(alignment: .top, spacing: 20) {
            boardCard.frame(minWidth: 420, idealWidth: 560, maxWidth: 600)
            VStack(spacing: 16) {
                header
                tryButton
            }
            .frame(minWidth: 280, maxWidth: 420)
        }
        #else
        VStack(spacing: 16) {
            header
            boardCard
            tryButton
        }
        .frame(maxWidth: 620)
        #endif
    }

    private var header: some View {
        VStack(alignment: .leading, spacing: 12) {
            HStack {
                MoveTag(moment.tag, verdict: moment.kind == .great ? nil : moment.judgement.verdict)
                Spacer()
                Text(moment.judgement.whoAndWhen)
                    .font(.subheadline.weight(.medium))
                    .foregroundStyle(.secondary)
            }
            Text(moment.headline)
                .font(theme.titleFont(.title2))
                .fixedSize(horizontal: false, vertical: true)
            if showsNotation {
                Text(moment.title).font(.footnote.monospaced()).foregroundStyle(.secondary)
            }
            Group {
                if let explanation {
                    Text(explanation.text)
                } else {
                    Text("Writing this up…").foregroundStyle(.secondary)
                }
            }
            .font(.body)
            .fixedSize(horizontal: false, vertical: true)
            if moment.kind == .miss {
                StandingChange(before: moment.judgement.standingBefore, after: moment.judgement.standingAfter)
            }
        }
        .card()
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
            if showing == .whatHappened || !hasBetterMove {
                LinePlayerView(
                    playback: $refutation,
                    flipped: flipped,
                    isGoodLine: moment.kind == .great,
                    startHint: "This is the position before the move.",
                    showsNotation: showsNotation
                )
            } else {
                LinePlayerView(
                    playback: $bestLine,
                    flipped: flipped,
                    isGoodLine: true,
                    startHint: "The arrow shows the better move. Press play to see what follows.",
                    showsNotation: showsNotation
                )
            }
        }
        .card(padding: 14)
    }

    @ViewBuilder
    private var tryButton: some View {
        if service != nil {
            Button {
                tryingIt = true
            } label: {
                Label(
                    moment.kind == .miss ? "Try to find a better move" : "Try this position yourself",
                    systemImage: "hand.tap"
                )
                .font(.headline)
                .frame(maxWidth: .infinity)
                .padding(.vertical, 6)
            }
            .buttonStyle(.borderedProminent)
            .buttonBorderShape(.roundedRectangle(radius: theme.cornerRadius))
            .controlSize(.large)
        }
    }
}
