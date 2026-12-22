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
            // Mid-game the title says nothing, so the board gets its room.
            .toolbar(inGame ? .hidden : .automatic, for: .navigationBar)
            #endif
            .themedScreen(theme)
            .onAppear { model.appeared() }
            .onDisappear { model.disappeared() }
    }

    private var inGame: Bool {
        switch model.phase {
        case .playing, .reviewing: true
        default: false
        }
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
///
/// Upright, the board is as wide as the screen less a margin, each
/// player's name and what they've taken sit above and below it, and the
/// moves fill the space under that. On a wide screen (the Mac window, a
/// phone or iPad turned sideways) the board is as tall as the screen
/// allows, with the names, the moves and Resign in a column beside it.
/// A hint the player asks for goes between the status row and the moves,
/// and the moves give it the room.
struct PlayBoardView: View {
    @Bindable var model: PlayModel
    @Environment(\.boardRoom) private var room
    /// The hint card's height, measured, for the moves to make room.
    @State private var hintHeight: CGFloat = 0

    var body: some View {
        if room?.isWide ?? BoardRoom.wideBeforeMeasuring {
            wide
        } else {
            upright
        }
    }

    private var wide: some View {
        HStack(alignment: .top, spacing: 20) {
            PlayBoard(model: model)
                .frame(width: wideBoardSide, height: wideBoardSide)
            VStack(alignment: .leading, spacing: 12) {
                PlayerStrip(model: model, side: model.player.other, roomForTaken: 90)
                PlayPanel(model: model, inline: true, stacked: true)
                if model.showsHint {
                    HintCard(model: model)
                }
                // On a phone held sideways the column is short, so an open
                // hint takes the moves' place until the next move.
                if !model.showsHint || wideBoardSide >= 420 {
                    MoveList(moves: model.moves, perRow: 1)
                        .frame(maxHeight: .infinity, alignment: .top)
                } else {
                    Spacer(minLength: 0)
                }
                PlayerStrip(model: model, side: model.player, roomForTaken: 90)
            }
            .frame(width: 300, height: wideBoardSide)
            .animation(.easeInOut(duration: 0.2), value: model.showsHint)
        }
        .padding(16)
        .frame(maxWidth: .infinity, maxHeight: .infinity)
    }

    /// Beside the column, the board is as tall as the screen less the
    /// margins.
    private var wideBoardSide: CGFloat {
        guard let room else { return 560 }
        return max(240, min(room.width - 300 - 20 - 32, room.height - 32))
    }

    private var upright: some View {
        ScrollView {
            VStack(spacing: 0) {
                PlayerStrip(model: model, side: model.player.other)
                    .padding(.horizontal)
                    .padding(.bottom, 10)
                PlayBoard(model: model)
                    .padding(.horizontal)
                PlayerStrip(model: model, side: model.player)
                    .padding(.horizontal)
                    .padding(.vertical, 10)
                VStack(spacing: 12) {
                    PlayPanel(model: model, inline: true)
                    if model.showsHint {
                        HintCard(model: model)
                            .onGeometryChange(for: CGFloat.self) { proxy in
                                proxy.size.height
                            } action: { hintHeight = $0 }
                    }
                    MoveList(moves: model.moves)
                        .frame(height: movesHeight)
                }
                .animation(.easeInOut(duration: 0.2), value: model.showsHint)
                .padding(.horizontal)
                .padding(.bottom)
            }
            .padding(.top, 6)
            .frame(maxWidth: 820)
            .frame(maxWidth: .infinity)
        }
        .scrollContentBackground(.hidden)
    }

    /// The moves take what's left of the screen under the board, so the
    /// whole game fits without scrolling where there's room.
    private var movesHeight: CGFloat {
        guard let room else { return 150 }
        let side = min(min(room.width, 820) - 32, room.maxSide)
        // Two name strips, the status row, the gaps and the margins.
        let rest = room.height - side - 2 * 40 - 56 - 12 - 22
        // The hint card and its gap, while it's up.
        let hint = model.showsHint ? hintHeight + 12 : 0
        return max(130, rest - hint)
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
        .overlay { HintMarks(squares: model.hintSquares, flipped: model.flipped) }
        .overlay {
            if !model.promotionChoices.isEmpty {
                PromotionPicker(model: model)
            }
        }
        .boardFrame()
    }
}

/// The squares a hint's second tap points at, marked the way lessons mark
/// theirs. Taps go through to the board.
struct HintMarks: View {
    let squares: Set<Square>
    let flipped: Bool
    @Environment(\.chessTheme) private var theme

    var body: some View {
        let geometry = BoardGeometry(flipped: flipped)
        GeometryReader { proxy in
            let cell = min(proxy.size.width, proxy.size.height) / 8
            ZStack(alignment: .topLeading) {
                ForEach(squares.sorted(), id: \.self) { square in
                    let shape = RoundedRectangle(cornerRadius: cell * 0.14, style: .continuous)
                    ZStack {
                        shape.fill(theme.selected.opacity(0.35))
                        shape.strokeBorder(theme.selected, lineWidth: cell * 0.07)
                    }
                    .frame(width: cell, height: cell)
                    .position(
                        x: (CGFloat(geometry.column(of: square)) + 0.5) * cell,
                        y: (CGFloat(geometry.row(of: square)) + 0.5) * cell
                    )
                }
            }
        }
        .allowsHitTesting(false)
        .accessibilityHidden(true)
    }
}

/// The hint the player asked for: what the bot is trying to do and, after
/// the second tap, where to look. Never the player's own move.
struct HintCard: View {
    let model: PlayModel

    var body: some View {
        CoachSays(avatar: 32) {
            if let hint = model.hint {
                VStack(alignment: .leading, spacing: 6) {
                    Text(hint.text)
                    if model.hintShowsWhere, let deeper = hint.deeper {
                        Text(deeper).foregroundStyle(.secondary)
                    }
                }
                .font(.subheadline)
            } else {
                HStack(spacing: 8) {
                    ProgressView()
                        .controlSize(.small)
                    Text("Looking at what the bot is up to…")
                        .font(.subheadline)
                        .foregroundStyle(.secondary)
                }
            }
        }
        .transition(.opacity)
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

/// A player's name beside the board, the pieces they've taken and how far
/// ahead that puts them, with a spinner while the bot thinks.
struct PlayerStrip: View {
    let model: PlayModel
    let side: Side
    /// About what the name, the lead and the spinner leave of the strip:
    /// less in the column beside a board.
    var roomForTaken: CGFloat = 150
    @Environment(\.chessTheme) private var theme

    var body: some View {
        let isBot = side != model.player
        let material = model.material
        let taken = material?.taken(by: side) ?? []
        let lead = material?.lead(of: side)
        HStack(spacing: 8) {
            Circle()
                .fill(side == .white ? theme.whiteSide : theme.blackSide)
                .overlay { Circle().strokeBorder(Color.secondary.opacity(0.5), lineWidth: 1) }
                .frame(width: 14, height: 14)
            Text(isBot ? model.opponentWords : "You")
                .font(theme.titleFont(.subheadline, weight: .bold))
                .lineLimit(1)
                .layoutPriority(1)
            // Smaller pieces late in a game, so the strip stays one line.
            // Not `ViewThatFits`: SwiftUI can measure what's in it off the
            // main thread while something animates, and the app crashed
            // there now and then when a piece was taken.
            TakenPieces(pieces: taken, side: side.other, size: TakenPieces.size(for: taken, in: roomForTaken))
            if let lead {
                Text("+\(lead)")
                    .font(.system(.footnote, design: theme.titleDesign, weight: .heavy))
                    .foregroundStyle(.secondary)
            }
            Spacer(minLength: 0)
            if isBot && model.botThinking {
                ProgressView()
                    .controlSize(.small)
                    .transition(.opacity)
            }
        }
        .frame(minHeight: 24)
        .animation(.easeInOut(duration: 0.2), value: model.botThinking)
        .accessibilityElement(children: .ignore)
        .accessibilityLabel(accessibilityText(isBot: isBot, taken: taken, lead: lead))
    }

    private func accessibilityText(isBot: Bool, taken: [PieceKind], lead: Int?) -> String {
        var parts = [isBot ? model.opponentWords : "You", side == .white ? "White" : "Black"]
        if !taken.isEmpty { parts.append("has taken " + TakenPieces.words(taken)) }
        if let lead { parts.append("ahead by \(lead)") }
        if isBot && model.botThinking { parts.append("thinking") }
        return parts.joined(separator: ", ")
    }
}

/// Taken pieces in a row, the same kinds overlapping, cheapest first.
struct TakenPieces: View {
    let pieces: [PieceKind]
    /// The colour of the pieces that were taken.
    let side: Side
    var size: CGFloat = 20

    var body: some View {
        HStack(spacing: 3) {
            ForEach(Self.groups(pieces), id: \.kind) { group in
                HStack(spacing: -size * 0.55) {
                    ForEach(0..<group.count, id: \.self) { _ in
                        PieceImage(piece: group.kind, side: side, size: size)
                    }
                }
            }
        }
        .accessibilityHidden(true)
    }

    /// The biggest size at which `pieces` fit in `room`.
    static func size(for pieces: [PieceKind], in room: CGFloat) -> CGFloat {
        [20, 15].first { width(of: pieces, size: $0) <= room } ?? 11
    }

    static func width(of pieces: [PieceKind], size: CGFloat) -> CGFloat {
        let grouped = Self.groups(pieces)
        // As drawn: the same kinds overlap, the kinds sit 3 points apart.
        var width = CGFloat(max(grouped.count - 1, 0)) * 3
        for group in grouped { width += size + CGFloat(group.count - 1) * size * 0.45 }
        return width
    }

    struct Group: Hashable {
        var kind: PieceKind
        var count: Int
    }

    static func groups(_ pieces: [PieceKind]) -> [Group] {
        var out: [Group] = []
        for piece in pieces {
            if let last = out.last, last.kind == piece {
                out[out.count - 1].count += 1
            } else {
                out.append(Group(kind: piece, count: 1))
            }
        }
        return out
    }

    /// "2 pawns and a knight".
    static func words(_ pieces: [PieceKind]) -> String {
        let parts = groups(pieces).map { g in g.count == 1 ? "a \(g.kind.name)" : "\(g.count) \(g.kind.name)s" }
        guard parts.count > 1 else { return parts.first ?? "nothing" }
        return parts.dropLast().joined(separator: ", ") + " and " + parts[parts.count - 1]
    }
}

/// What's happening, a hint and resigning; once the game is over, the
/// review's progress. As one row (`inline`) Resign is just its flag, to
/// leave room for Hint; otherwise it's a card.
struct PlayPanel: View {
    let model: PlayModel
    var inline = false
    /// Inline, the buttons go under the status: for a narrow column.
    var stacked = false
    @State private var confirmingResign = false
    @Environment(\.chessTheme) private var theme

    private var reviewing: Bool {
        if case .reviewing = model.phase { return true }
        return false
    }

    private var canResign: Bool { !reviewing && !model.isOver }

    var body: some View {
        panel
            .confirmationDialog("Resign this game?", isPresented: $confirmingResign, titleVisibility: .visible) {
                Button("Resign", role: .destructive) { model.resign() }
                Button("Keep playing", role: .cancel) {}
            } message: {
                Text("The bot wins, and I'll go through the game with you.")
            }
    }

    @ViewBuilder
    private var panel: some View {
        if inline {
            content
        } else {
            content.card()
        }
    }

    private var content: some View {
        VStack(alignment: .leading, spacing: 12) {
            if inline && canResign {
                // One shape whatever the status says, so nothing around it
                // moves when the turn changes. Resign is just its flag, to
                // leave room for Hint.
                if stacked {
                    VStack(alignment: .leading, spacing: 10) {
                        statusText
                        HStack(spacing: 12) {
                            hintButton.fixedSize()
                            resignFlag.fixedSize()
                        }
                    }
                } else {
                    HStack(alignment: .center, spacing: 12) {
                        statusText
                            .lineLimit(1)
                            .minimumScaleFactor(0.6)
                            .frame(maxWidth: .infinity, alignment: .leading)
                        hintButton.fixedSize()
                        resignFlag.fixedSize()
                    }
                }
            } else {
                statusText
            }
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
            } else if !inline && canResign {
                HStack(spacing: 12) {
                    hintButton
                    resignButton
                }
            }
        }
    }

    /// What the bot is up to, never the player's move: the first tap says
    /// it in a sentence, the second marks the squares.
    private var hintButton: some View {
        Button {
            model.askHint()
        } label: {
            Label(model.hintButtonTitle, systemImage: "lightbulb.fill")
        }
        .buttonStyle(.chunkyQuiet)
        .disabled(!model.canAskHint)
    }

    private var statusText: some View {
        Text(model.status)
            .font(theme.titleFont(.title3))
            .contentTransition(.opacity)
            .fixedSize(horizontal: false, vertical: true)
    }

    /// Resign as just its flag, for a tight row. The button style always
    /// shows a label's title, so the flag is its own label here.
    private var resignFlag: some View {
        Button(role: .destructive) {
            confirmingResign = true
        } label: {
            Image(systemName: "flag.fill")
                .accessibilityLabel("Resign")
        }
        .buttonStyle(.chunkyQuiet)
        .help("Resign")
    }

    private var resignButton: some View {
        Button(role: .destructive) {
            confirmingResign = true
        } label: {
            Label("Resign", systemImage: "flag.fill")
        }
        .buttonStyle(.chunkyQuiet)
    }
}

/// The game's moves, numbered, two pairs to a row (one in the narrow
/// column beside the board), with pieces drawn for the
/// piece letters and the latest move marked. Keeps the latest in view.
struct MoveList: View {
    let moves: [String]
    var perRow: Int = 2
    @Environment(\.chessTheme) private var theme

    var body: some View {
        VStack(alignment: .leading, spacing: 10) {
            CardLabel("Moves", symbol: "list.number")
            if moves.isEmpty {
                Text("Your moves and the bot's show up here.")
                    .font(.subheadline)
                    .foregroundStyle(.secondary)
                    .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .topLeading)
            } else {
                ScrollView {
                    LazyVGrid(
                        columns: Array(
                            repeating: GridItem(.flexible(), spacing: 10, alignment: .leading),
                            count: max(1, perRow)
                        ),
                        alignment: .leading,
                        spacing: 6
                    ) {
                        ForEach(0..<(moves.count + 1) / 2, id: \.self) { pair in
                            pairView(pair)
                        }
                    }
                }
                .defaultScrollAnchor(.top, for: .alignment)
                .defaultScrollAnchor(.bottom, for: .initialOffset)
                .defaultScrollAnchor(.bottom, for: .sizeChanges)
            }
        }
        .frame(maxWidth: .infinity, alignment: .leading)
        .card(padding: 14)
        .accessibilityElement(children: .ignore)
        .accessibilityLabel(moves.isEmpty ? "No moves yet" : "\(moves.count) moves, the last \(moves[moves.count - 1])")
    }

    private func pairView(_ pair: Int) -> some View {
        HStack(spacing: 4) {
            Text("\(pair + 1).")
                .font(.system(.footnote, design: theme.titleDesign, weight: .semibold).monospacedDigit())
                .foregroundStyle(.secondary)
                .frame(minWidth: 26, alignment: .trailing)
            ForEach([2 * pair, 2 * pair + 1], id: \.self) { i in
                if i < moves.count {
                    MoveText(san: moves[i], side: i % 2 == 0 ? .white : .black)
                        .padding(.horizontal, 5)
                        .padding(.vertical, 2)
                        .background {
                            if i == moves.count - 1 {
                                RoundedRectangle(cornerRadius: 6, style: .continuous).fill(theme.accent.opacity(0.22))
                            }
                        }
                        .frame(minWidth: 58, alignment: .leading)
                }
            }
        }
    }
}

/// A move in short notation with the piece drawn in place of its letter:
/// "Nf3" shows a knight, then "f3".
struct MoveText: View {
    let san: String
    let side: Side
    @Environment(\.chessTheme) private var theme

    var body: some View {
        HStack(spacing: 1) {
            if let piece = Self.piece(san) {
                PieceImage(piece: piece, side: side, size: 18)
                Text(san.dropFirst())
            } else {
                Text(san)
            }
        }
        .font(.system(.subheadline, design: theme.titleDesign, weight: .semibold))
        .lineLimit(1)
    }

    static func piece(_ san: String) -> PieceKind? {
        switch san.first {
        case "N": .knight
        case "B": .bishop
        case "R": .rook
        case "Q": .queen
        case "K": .king
        default: nil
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
                Text([model.opponentWords, PlayWords.moves(plies: state.plies), PlayWords.hints(model.hintsUsed)]
                        .compactMap { $0 }
                        .joined(separator: " · "))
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
