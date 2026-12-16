import SwiftUI
import ChessCoachKit

/// Play a game against the bot: choose a side and level, play, and the
/// finished game opens straight into its review.
///
/// Works pushed inside a `NavigationStack` on iPhone or as a Mac detail
/// pane. It needs a `NavigationStack` above it, because the review's moments
/// open with `navigationDestination`.
public struct PlayScreen: View {
    @Bindable var model: PlayModel
    @Environment(\.chessTheme) private var theme

    public init(model: PlayModel) {
        self.model = model
    }

    public var body: some View {
        content
            .navigationTitle("Play")
            #if os(iOS)
            .navigationBarTitleDisplayMode(.inline)
            #endif
            .themedScreen(theme)
            .onAppear { model.appeared() }
            .onDisappear { model.disappeared() }
    }

    @ViewBuilder
    private var content: some View {
        switch model.phase {
        case .setup, .starting, .failed:
            PlaySetupView(model: model)
        case .playing, .reviewing:
            PlayBoardView(model: model)
        case .reviewed:
            if let review = model.review {
                GameReviewView(model: review, player: model.player, service: model.service) {
                    PlayResultCard(model: model)
                }
            } else {
                PlaySetupView(model: model)
            }
        }
    }
}

// MARK: - Setup

/// Choosing a side and the bot's level, with the unfinished game on top.
struct PlaySetupView: View {
    @Bindable var model: PlayModel
    @State private var confirmingNew = false
    @Environment(\.chessTheme) private var theme

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 16) {
                ResumeGameCard(model: model)
                VStack(alignment: .leading, spacing: 18) {
                    CoachSays {
                        VStack(alignment: .leading, spacing: 4) {
                            Text("Play a game against the bot")
                                .font(theme.titleFont(.headline))
                            Text("It plays like a person at your level. When the game ends, I'll show you the moments that mattered.")
                                .font(.subheadline)
                                .foregroundStyle(.secondary)
                        }
                    }
                    if let words = model.playerLevelWords {
                        Label("Your level: \(words)", systemImage: "chart.line.uptrend.xyaxis")
                            .font(theme.titleFont(.subheadline, weight: .bold))
                    }
                    VStack(alignment: .leading, spacing: 8) {
                        Text("You play").font(.subheadline.weight(.semibold))
                        Picker("You play", selection: $model.sideChoice) {
                            ForEach(PlayModel.SideChoice.allCases) { choice in
                                Text(choice.name).tag(choice)
                            }
                        }
                        .pickerStyle(.segmented)
                        .labelsHidden()
                    }
                    VStack(alignment: .leading, spacing: 8) {
                        Text("The bot plays at").font(.subheadline.weight(.semibold))
                        Picker("The bot plays at", selection: $model.chosenLevel) {
                            Text("Matched to you (\(PlayWords.level(model.matchedLevel)))")
                                .tag(UInt16?.none)
                            ForEach(PlayModel.levels, id: \.self) { level in
                                Text(PlayWords.level(level).capitalizedFirst).tag(UInt16?.some(level))
                            }
                        }
                        .pickerStyle(.menu)
                        .labelsHidden()
                    }
                    if case .failed(let message) = model.phase {
                        Label(message, systemImage: "exclamationmark.triangle")
                            .foregroundStyle(.red)
                            .font(.subheadline)
                    }
                    Button {
                        if model.resumable != nil {
                            confirmingNew = true
                        } else {
                            model.startNewGame()
                        }
                    } label: {
                        if model.phase == .starting {
                            Label("Getting the bot ready…", systemImage: "hourglass")
                        } else {
                            Label("Start a game", systemImage: "play.fill")
                        }
                    }
                    .buttonStyle(.chunky)
                    .disabled(model.phase == .starting)
                }
                .card()
            }
            .padding()
            .frame(maxWidth: 560)
            .frame(maxWidth: .infinity)
        }
        .scrollContentBackground(.hidden)
        .confirmationDialog(
            "You have an unfinished game",
            isPresented: $confirmingNew,
            titleVisibility: .visible
        ) {
            Button("End it and start a new one", role: .destructive) { model.startNewGame() }
            Button("Carry on with it") { model.resume() }
            Button("Cancel", role: .cancel) {}
        } message: {
            Text("Starting a new game ends the unfinished one as a loss. You can still review it from your games.")
        }
    }
}

/// The unfinished game, if there is one, with a button to carry on.
///
/// Shows nothing when there's no unfinished game, so it can sit on any
/// screen. `onResume` is called after the game is back on the board, for a
/// screen elsewhere to show the play screen.
public struct ResumeGameCard: View {
    let model: PlayModel
    let onResume: (() -> Void)?
    @Environment(\.chessTheme) private var theme

    public init(model: PlayModel, onResume: (() -> Void)? = nil) {
        self.model = model
        self.onResume = onResume
    }

    public var body: some View {
        if let game = model.resumable {
            HStack(alignment: .center, spacing: 14) {
                if let fen = game.fen {
                    MiniBoard(fen: fen, flipped: game.player == .black)
                        .frame(width: 84, height: 84)
                        .clipShape(RoundedRectangle(cornerRadius: 6))
                }
                VStack(alignment: .leading, spacing: 6) {
                    Text("Your unfinished game")
                        .font(theme.titleFont(.headline))
                    Text(details(game))
                        .font(.subheadline)
                        .foregroundStyle(.secondary)
                        .fixedSize(horizontal: false, vertical: true)
                    Button {
                        model.resume()
                        onResume?()
                    } label: {
                        Label("Resume your game", systemImage: "arrow.uturn.forward")
                    }
                    .buttonStyle(.chunky)
                }
            }
            .card()
        }
    }

    private func details(_ game: SavedGameSummary) -> String {
        var parts = [PlayWords.opponent(game)]
        if let side = game.player { parts.append("you're \(side == .white ? "White" : "Black")") }
        parts.append(PlayWords.moves(plies: game.plies))
        return parts.joined(separator: " · ")
    }
}

// MARK: - The game

/// The board while playing, and while the finished game's review finishes.
struct PlayBoardView: View {
    @Bindable var model: PlayModel

    var body: some View {
        #if os(macOS)
        HStack(alignment: .top, spacing: 20) {
            PlayBoard(model: model)
                .frame(minWidth: 360, maxWidth: 720)
            PlayPanel(model: model)
                .frame(width: 300)
        }
        .padding(20)
        .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .top)
        #else
        ScrollView {
            VStack(spacing: 14) {
                PlayerStrip(name: model.opponentWords, side: model.player.other, thinking: model.botThinking)
                PlayBoard(model: model)
                PlayerStrip(name: "You", side: model.player, thinking: false)
                PlayPanel(model: model)
            }
            .padding()
        }
        .scrollContentBackground(.hidden)
        #endif
    }
}

/// The board itself, with the promotion picker over it.
struct PlayBoard: View {
    let model: PlayModel
    @Environment(\.animatesMoves) private var animatesMoves
    @Environment(\.chessTheme) private var theme

    var body: some View {
        BoardView(
            board: model.board,
            geometry: BoardGeometry(flipped: model.flipped),
            lastMove: model.lastMove,
            selected: model.selected,
            targets: model.targets,
            animatesLastMove: animatesMoves,
            onTap: { square in model.tap(square) }
        )
        .aspectRatio(1, contentMode: .fit)
        .overlay {
            if !model.promotionChoices.isEmpty {
                PromotionPicker(model: model)
            }
        }
    }
}

/// Queen, rook, bishop or knight, when a pawn reaches the last rank.
struct PromotionPicker: View {
    let model: PlayModel
    @Environment(\.chessTheme) private var theme

    var body: some View {
        ZStack {
            Color.black.opacity(0.35)
                .onTapGesture { model.cancelPromotion() }
            VStack(spacing: 10) {
                Text("Make your pawn a…")
                    .font(theme.titleFont(.headline))
                HStack(spacing: 10) {
                    ForEach(model.promotionChoices, id: \.uci) { move in
                        Button {
                            model.promote(move)
                        } label: {
                            PieceImage(piece: move.promotion ?? .queen, side: model.player, size: 52)
                                .frame(width: 60, height: 60)
                                .background(theme.inset, in: RoundedRectangle(cornerRadius: 10))
                        }
                        .buttonStyle(.plain)
                        .accessibilityLabel(PlayBoard.name(of: move.promotion ?? .queen))
                    }
                }
                Button("Cancel", role: .cancel) { model.cancelPromotion() }
                    .buttonStyle(.chunkyQuiet)
            }
            .card()
            .padding()
        }
        .accessibilityAddTraits(.isModal)
    }
}

extension PlayBoard {
    static func name(of piece: PieceKind) -> String {
        switch piece {
        case .queen: "Queen"
        case .rook: "Rook"
        case .bishop: "Bishop"
        case .knight: "Knight"
        case .pawn: "Pawn"
        case .king: "King"
        }
    }
}

/// A player's name beside the board, with a quiet note while the bot thinks.
struct PlayerStrip: View {
    let name: String
    let side: Side
    let thinking: Bool
    @Environment(\.chessTheme) private var theme

    var body: some View {
        HStack(spacing: 8) {
            Circle()
                .fill(side == .white ? theme.whiteSide : theme.blackSide)
                .overlay { Circle().strokeBorder(Color.secondary.opacity(0.5), lineWidth: 1) }
                .frame(width: 14, height: 14)
            Text(name).font(theme.titleFont(.subheadline, weight: .bold))
            Spacer()
            if thinking {
                HStack(spacing: 6) {
                    ProgressView().controlSize(.small)
                    Text("Bot is thinking…")
                }
                .font(.footnote)
                .foregroundStyle(.secondary)
                .transition(.opacity)
            }
        }
        .animation(.easeInOut(duration: 0.2), value: thinking)
    }
}

/// What's happening, and resigning; once the game is over, the review's
/// progress.
struct PlayPanel: View {
    let model: PlayModel
    @State private var confirmingResign = false
    @Environment(\.chessTheme) private var theme

    var body: some View {
        VStack(alignment: .leading, spacing: 14) {
            #if os(macOS)
            PlayerStrip(name: model.opponentWords, side: model.player.other, thinking: model.botThinking)
            Divider()
            #endif
            Text(model.status)
                .font(theme.titleFont(.title3))
                .contentTransition(.opacity)
            if let notice = model.notice {
                Label(notice, systemImage: "exclamationmark.triangle")
                    .font(.subheadline)
                    .foregroundStyle(.secondary)
            }
            if model.botFailed {
                Button {
                    model.retryBot()
                } label: {
                    Label("Try again", systemImage: "arrow.clockwise")
                }
                .buttonStyle(.chunky)
            }
            if case .reviewing(let progress) = model.phase {
                CoachSays {
                    VStack(alignment: .leading, spacing: 8) {
                        Text("Looking through your game…").font(theme.titleFont(.headline))
                        ProgressView(value: progress.fraction)
                    }
                }
            } else if !model.isOver {
                Button(role: .destructive) {
                    confirmingResign = true
                } label: {
                    Label("Resign", systemImage: "flag.fill")
                }
                .buttonStyle(.chunkyQuiet)
            }
        }
        .card()
        .confirmationDialog("Resign this game?", isPresented: $confirmingResign, titleVisibility: .visible) {
            Button("Resign", role: .destructive) { model.resign() }
            Button("Keep playing", role: .cancel) {}
        } message: {
            Text("The bot wins, and I'll go through the game with you.")
        }
    }
}

// MARK: - Over

/// On top of the finished game's review: how it ended, and another game.
struct PlayResultCard: View {
    let model: PlayModel
    @Environment(\.chessTheme) private var theme

    var body: some View {
        VStack(alignment: .leading, spacing: 12) {
            if let state = model.state, let over = state.over {
                Text(PlayWords.headline(over, player: state.player))
                    .font(theme.titleFont(.title2))
                Text("\(model.opponentWords) · \(PlayWords.moves(plies: state.plies))")
                    .font(.subheadline)
                    .foregroundStyle(.secondary)
            }
            if model.recorded {
                Label("Added to your level", systemImage: "checkmark.seal.fill")
                    .font(.subheadline)
                    .foregroundStyle(theme.accent)
            }
            Button {
                model.backToSetup()
            } label: {
                Label("Play again", systemImage: "arrow.counterclockwise")
            }
            .buttonStyle(.chunky)
        }
        .card()
    }
}

extension String {
    /// "about 900" → "About 900".
    var capitalizedFirst: String { prefix(1).uppercased() + dropFirst() }
}
