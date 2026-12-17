import SwiftUI
import ChessCoachKit

/// The whole game, move by move, with "Explain this move" on every move:
/// either side's, a key moment or not. A key moment shows its words at once;
/// any other move is explained when the player asks, so a long game costs
/// nothing until they are curious.
public struct GameMovesView: View {
    let model: ReviewModel
    let review: GameReview
    var flipped: Bool
    @State private var playback: BoardPlayback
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

    public var body: some View {
        ScrollView {
            BoardBeside {
                boardCard
            } top: {
                moveCard
            } bottom: {
                EmptyView()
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
        #if os(iOS)
        .navigationTitle("The whole game")
        .navigationBarTitleDisplayMode(.inline)
        #endif
    }

    private var boardCard: some View {
        VStack(spacing: 14) {
            LinePlayerView(
                playback: $playback,
                flipped: flipped,
                isGoodLine: true,
                startHint: "The game's starting position.",
                showsNotation: showsNotation
            )
            if review.moves.count > 1 {
                Slider(
                    value: Binding(
                        get: { Double(playback.index) },
                        set: { playback.go(to: Int($0.rounded())) }
                    ),
                    in: 0...Double(review.moves.count),
                    step: 1
                )
                .accessibilityLabel("Move in the game")
            }
        }
        .boardSection()
    }

    private var moveCard: some View {
        VStack(alignment: .leading, spacing: 14) {
            if let move = current {
                HStack {
                    MoveTag(move.verdict.plainName, verdict: move.verdict)
                    Spacer()
                    Text(move.whoAndWhen)
                        .font(.system(.subheadline, design: theme.titleDesign, weight: .bold))
                        .foregroundStyle(.secondary)
                }
                Text(Self.headline(move, player: model.player))
                    .font(theme.titleFont(.title3))
                    .fixedSize(horizontal: false, vertical: true)
                if showsNotation {
                    Text("\(move.moveNumber)\(move.mover == .white ? "." : "...") \(move.played.san)")
                        .font(.footnote.monospaced())
                        .foregroundStyle(.secondary)
                }
                words(for: move)
            } else {
                CoachSays {
                    Text("Step through the game. On any move, yours or theirs, you can ask me to explain it.")
                }
            }
        }
        .card()
    }

    @ViewBuilder
    private func words(for move: MoveJudgement) -> some View {
        if let explanation = model.explanation(for: move) {
            CoachSays { Text(explanation.text) }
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
                model.explainMove(move)
            } label: {
                Label("Explain this move", systemImage: "text.bubble")
            }
            .buttonStyle(.chunky)
        }
    }

    /// A few words on the move, from the reader's side: their own move gets
    /// the usual headline; the other side's says whose it was.
    static func headline(_ move: MoveJudgement, player: Side?) -> String {
        guard let player, move.mover != player else { return move.headline }
        switch move.verdict {
        case .best: return "They found the best move"
        case .excellent: return "An excellent move by them"
        case .good: return "A good move by them"
        case .inaccuracy: return "They had something better"
        case .mistake: return "A mistake by them"
        case .blunder: return "A big mistake by them"
        }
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
                Text("Go through the whole game")
                    .font(theme.titleFont(.headline, weight: .heavy))
                    .foregroundStyle(.primary)
                Text("Ask about any move, yours or theirs")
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
