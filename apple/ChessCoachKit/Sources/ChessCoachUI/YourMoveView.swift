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
        VStack(spacing: 16) {
            prompt.card()
            VStack(spacing: 14) {
                BoardView(
                    board: model.board,
                    geometry: BoardGeometry(flipped: flipped),
                    lastMove: model.playback.lastMove,
                    selected: model.selected,
                    targets: model.targets,
                    arrow: model.judgement == nil ? nil : model.playback.nextStep.flatMap { MoveSquares(uci: $0.uci) },
                    arrowIsGood: isGoodLine,
                    animatesLastMove: model.judgement != nil,
                    onTap: { model.tap($0) }
                )
                if model.judgement != nil {
                    PlaybackControls(
                        playback: $model.playback,
                        startHint: "This is the position before your move.",
                        showsNotation: showsNotation
                    )
                }
            }
            .card(padding: 14)
            if let j = model.judgement {
                actions(j)
            }
        }
        .frame(maxWidth: 620)
        .frame(maxWidth: .infinity)
    }

    private var isGoodLine: Bool {
        guard let j = model.judgement else { return true }
        return model.showingBetterLine || !j.verdict.isError
    }

    @ViewBuilder
    private var prompt: some View {
        switch model.state {
        case .choosing:
            VStack(alignment: .leading, spacing: 8) {
                Text("Your turn as \(model.side.name)")
                    .font(theme.titleFont(.title2))
                Text(choosingHint)
                    .foregroundStyle(.secondary)
                    .fixedSize(horizontal: false, vertical: true)
            }
        case .judging:
            HStack(spacing: 10) {
                ProgressView().controlSize(.small)
                Text("Thinking about your move…").font(theme.titleFont(.title3, weight: .semibold))
            }
        case .judged(let j):
            VStack(alignment: .leading, spacing: 12) {
                MoveTag(j.verdict.plainName, verdict: j.verdict)
                Text(j.verdict.reaction)
                    .font(theme.titleFont(.title2))
                if let explanation = model.explanation {
                    Text(explanation.text).fixedSize(horizontal: false, vertical: true)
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
        VStack(spacing: 10) {
            if j.verdict.isError && !j.bestLine.isEmpty {
                if model.showingBetterLine {
                    Button("Back to my move") { model.showOwnLine() }
                        .buttonStyle(.bordered)
                        .controlSize(.large)
                        .frame(maxWidth: .infinity)
                } else {
                    Button {
                        model.showBetterLine()
                    } label: {
                        Label("Show me a better move", systemImage: "lightbulb")
                            .frame(maxWidth: .infinity)
                    }
                    .buttonStyle(.bordered)
                    .controlSize(.large)
                }
            }
            Button {
                model.reset()
            } label: {
                Label("Try another move", systemImage: "arrow.counterclockwise")
                    .font(.headline)
                    .frame(maxWidth: .infinity)
            }
            .buttonStyle(.borderedProminent)
            .buttonBorderShape(.roundedRectangle(radius: theme.cornerRadius))
            .controlSize(.large)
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
