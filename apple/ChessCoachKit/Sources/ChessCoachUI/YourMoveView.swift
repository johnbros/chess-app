import SwiftUI
import ChessCoachKit

/// "Your move": pick a move on the board, then see what the coach makes of
/// it and play out what follows.
public struct YourMoveView: View {
    @Bindable var model: YourMoveModel
    var flipped: Bool
    @AppStorage(ChessSettings.notationKey) private var showsNotation = false
    @Environment(\.chessTheme) private var theme

    public init(model: YourMoveModel, flipped: Bool? = nil) {
        self.model = model
        self.flipped = flipped ?? (model.side == .black)
    }

    public var body: some View {
        // The board first: the words change as the player tries moves, and
        // above the board they'd push it around.
        VStack(spacing: 16) {
            VStack(spacing: 14) {
                BoardView(
                    board: model.board,
                    geometry: BoardGeometry(flipped: flipped),
                    lastMove: model.playback.lastMove,
                    lastMoveTakes: model.playback.lastMoveTakes,
                    selected: model.selected,
                    targets: model.targets,
                    arrow: model.judgement == nil ? nil : model.playback.nextStep.flatMap { MoveSquares(uci: $0.uci) },
                    arrowIsGood: isGoodLine,
                    animatesLastMove: model.judgement != nil,
                    onTap: { model.tap($0) }
                )
                .boardFrame()
                if model.judgement != nil {
                    PlaybackControls(
                        playback: $model.playback,
                        startHint: "This is the position before your move.",
                        showsNotation: showsNotation,
                        quietAt: 1
                    )
                }
            }
            .boardSection()
            prompt.card()
            if let j = model.judgement {
                actions(j)
            }
        }
        .frame(maxWidth: 620)
        .frame(minWidth: 0, maxWidth: .infinity)
    }

    private var isGoodLine: Bool {
        guard let j = model.judgement else { return true }
        return model.showingBetterLine || !j.verdict.isError
    }

    @ViewBuilder
    private var prompt: some View {
        switch model.state {
        case .choosing:
            VStack(alignment: .leading, spacing: 12) {
                Text("Your turn as \(model.side.name)")
                    .font(theme.titleFont(.title2))
                CoachSays { Text(choosingHint) }
            }
        case .judging:
            HStack(spacing: 10) {
                ProgressView().controlSize(.small)
                Text("Thinking about your move…").font(theme.titleFont(.title3, weight: .bold))
            }
        case .judged(let j):
            VStack(alignment: .leading, spacing: 14) {
                MoveTag(j.verdict.plainName, verdict: j.verdict)
                Text(j.headline)
                    .font(theme.titleFont(.title2))
                    .fixedSize(horizontal: false, vertical: true)
                if let explanation = model.explanation {
                    CoachSays { Text(explanation.text) }
                    ExplainerTag(explainer: explanation.explainer)
                    if let tip = explanation.tip {
                        TipLine(text: tip)
                    }
                }
                if j.verdict.isError {
                    StandingChange(before: j.standingBefore, after: j.standingAfter)
                }
            }
        case .failed(let message):
            Label(message, systemImage: "exclamationmark.triangle").foregroundStyle(.red)
        }
    }

    private var choosingHint: String {
        if let selected = model.selected,
           let piece = model.board?.pieces.first(where: { $0.square == selected.name }) {
            return "Now tap where your \(piece.piece.name) should go."
        }
        return "What would you play? Tap a piece, then the square it should go to."
    }

    private func actions(_ j: MoveJudgement) -> some View {
        VStack(spacing: 12) {
            if j.verdict.isError && !j.bestLine.isEmpty {
                if model.showingBetterLine {
                    Button {
                        model.showOwnLine()
                    } label: {
                        Label("Back to my move", systemImage: "arrow.uturn.backward")
                    }
                    .buttonStyle(.chunkyQuiet)
                } else {
                    Button {
                        model.showBetterLine()
                    } label: {
                        Label("Show me a better move", systemImage: "lightbulb")
                    }
                    .buttonStyle(.chunkyQuiet)
                }
            }
            Button {
                model.reset()
            } label: {
                Label("Try another move", systemImage: "arrow.counterclockwise")
            }
            .buttonStyle(.chunky)
        }
    }
}

/// `YourMoveView` in a sheet, owning its model.
struct YourMoveSheet: View {
    @State private var model: YourMoveModel
    @Environment(\.dismiss) private var dismiss
    @Environment(\.chessTheme) private var theme
    let flipped: Bool

    init(fen: String, service: CoachService, flipped: Bool, known: [MoveJudgement] = []) {
        let notation = UserDefaults.standard.bool(forKey: ChessSettings.notationKey)
        _model = State(initialValue: YourMoveModel(fen: fen, service: service, known: known, usesNotation: notation))
        self.flipped = flipped
    }

    var body: some View {
        NavigationStack {
            ScrollView {
                YourMoveView(model: model, flipped: flipped).padding()
            }
            .boardScroll()
            .themedScreen(theme)
            .navigationTitle("Your move")
            #if os(iOS)
            .navigationBarTitleDisplayMode(.inline)
            #endif
            .onDisappear { model.reset() }
            .toolbar {
                ToolbarItem(placement: .confirmationAction) {
                    Button("Done") { dismiss() }
                }
            }
        }
        #if os(macOS)
        .frame(minWidth: 560, minHeight: 760)
        #endif
    }
}
