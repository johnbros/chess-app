import SwiftUI
import ChessCoachKit

/// The pieces a promoting pawn can become, over the board, for a lesson's
/// "your move" and a stretch against the bot. `choices` are the promotion
/// moves to pick from; tapping outside puts the pawn back.
struct PromotionChoice: View {
    let choices: [BoardMove]
    let side: Side
    let pick: (BoardMove) -> Void
    let cancel: () -> Void
    @Environment(\.chessTheme) private var theme

    init(
        choices: [BoardMove],
        side: Side,
        pick: @escaping (BoardMove) -> Void,
        cancel: @escaping () -> Void
    ) {
        self.choices = choices
        self.side = side
        self.pick = pick
        self.cancel = cancel
    }

    private static let order: [PieceKind] = [.queen, .rook, .bishop, .knight]

    private var ordered: [BoardMove] {
        choices
            .filter { $0.promotion != nil }
            .sorted {
                (Self.order.firstIndex(of: $0.promotion ?? .queen) ?? 9)
                    < (Self.order.firstIndex(of: $1.promotion ?? .queen) ?? 9)
            }
    }

    var body: some View {
        ZStack {
            Color.black.opacity(0.3)
                .onTapGesture(perform: cancel)
            VStack(spacing: 12) {
                Text("Make your pawn a…").font(theme.titleFont(.headline))
                HStack(spacing: 10) {
                    ForEach(ordered, id: \.uci) { move in
                        let piece = move.promotion ?? .queen
                        Button {
                            pick(move)
                        } label: {
                            PieceImage(piece: piece, side: side, size: 52)
                                .padding(6)
                                .background(
                                    theme.inset,
                                    in: RoundedRectangle(cornerRadius: theme.cornerRadius * 0.5, style: .continuous)
                                )
                        }
                        .buttonStyle(.plain)
                        .accessibilityLabel(piece.name.capitalized)
                    }
                }
                Button("Cancel", action: cancel)
                    .font(.subheadline.weight(.semibold))
                    .buttonStyle(.plain)
                    .foregroundStyle(.secondary)
            }
            .padding(16)
            .panel(theme, radius: theme.cornerRadius)
        }
        .accessibilityAddTraits(.isModal)
    }
}
