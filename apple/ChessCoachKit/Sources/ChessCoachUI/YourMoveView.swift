import SwiftUI
import ChessCoachKit

/// "Your move": pick a move on the board, then see what the engine makes of
/// it and play out the line that follows.
public struct YourMoveView: View {
    @Bindable var model: YourMoveModel
    var flipped: Bool

    public init(model: YourMoveModel, flipped: Bool? = nil) {
        self.model = model
        self.flipped = flipped ?? (model.side == .black)
    }

    public var body: some View {
        VStack(alignment: .leading, spacing: 16) {
            prompt
            BoardView(
                board: model.board,
                geometry: BoardGeometry(flipped: flipped),
                lastMove: model.playback.lastMove,
                selected: model.selected,
                targets: model.targets,
                arrow: model.judgement == nil ? nil : model.playback.nextStep.flatMap { MoveSquares(uci: $0.uci) },
                onTap: { model.tap($0) }
            )
            .frame(maxWidth: 560)
            .frame(maxWidth: .infinity)
            if model.judgement != nil {
                HStack(spacing: 24) {
                    Button { model.stepBack() } label: { Image(systemName: "chevron.backward") }
                        .disabled(model.playback.isAtStart)
                        .accessibilityLabel("Back one move")
                    Text(model.playback.notation)
                        .font(.callout)
                        .foregroundStyle(.secondary)
                    Button { model.stepForward() } label: { Image(systemName: "chevron.forward") }
                        .disabled(model.playback.isAtEnd)
                        .accessibilityLabel("Forward one move")
                }
                .buttonStyle(.borderless)
                .frame(maxWidth: .infinity)
                Button("Try another move") { model.reset() }
                    .buttonStyle(.bordered)
                    .frame(maxWidth: .infinity)
            }
        }
    }

    @ViewBuilder
    private var prompt: some View {
        switch model.state {
        case .choosing:
            Text("Your move as \(model.side.name). What would you play?")
                .font(.title3.bold())
        case .judging(let move):
            HStack(spacing: 8) {
                ProgressView().controlSize(.small)
                Text("Checking \(move.san)…").font(.title3.bold())
            }
        case .judged(let j):
            VStack(alignment: .leading, spacing: 8) {
                HStack(spacing: 8) {
                    VerdictBadge(verdict: j.verdict)
                    Text("\(j.played.san)\(j.verdict.symbol)").font(.title3.bold())
                }
                if let best = j.best, j.verdict.isError {
                    Text("The engine prefers \(best.san).").foregroundStyle(.secondary)
                }
                if let explanation = model.explanation {
                    Text(explanation.text).fixedSize(horizontal: false, vertical: true)
                }
            }
        case .failed(let message):
            Text(message).foregroundStyle(.red)
        }
    }
}

/// `YourMoveView` in a sheet, owning its model.
struct YourMoveSheet: View {
    @State private var model: YourMoveModel
    @Environment(\.dismiss) private var dismiss
    let flipped: Bool

    init(fen: String, service: CoachService, flipped: Bool) {
        _model = State(initialValue: YourMoveModel(fen: fen, service: service))
        self.flipped = flipped
    }

    var body: some View {
        NavigationStack {
            ScrollView {
                YourMoveView(model: model, flipped: flipped).padding()
            }
            .navigationTitle("Your move")
            .onDisappear { model.reset() }
            .toolbar {
                ToolbarItem(placement: .confirmationAction) {
                    Button("Done") { dismiss() }
                }
            }
        }
        #if os(macOS)
        .frame(minWidth: 520, minHeight: 680)
        #endif
    }
}
