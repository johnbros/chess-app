import SwiftUI
import ChessCoachKit

/// Your games: played against the bot and brought in from chess.com, newest
/// first. Tap one to see its review; swipe (or right-click) to delete.
///
/// Push it inside a `NavigationStack`: a game opens with
/// `navigationDestination`. `onResume` is called when the unfinished game is
/// tapped, for the app to show the play screen; without it that row only
/// says where to carry on.
public struct GamesScreen: View {
    @Bindable var model: GamesModel
    /// Offers to look through the games not reviewed yet, over the list.
    let lookThrough: LookThroughModel?
    let onResume: (() -> Void)?
    @State private var opened: SavedGameSummary?
    @State private var importing = false
    @State private var deleting: SavedGameSummary?
    @Environment(\.chessTheme) private var theme

    public init(model: GamesModel, lookThrough: LookThroughModel? = nil, onResume: (() -> Void)? = nil) {
        self.model = model
        self.lookThrough = lookThrough
        self.onResume = onResume
    }

    public var body: some View {
        List {
            if let failure = model.failure {
                Label(failure, systemImage: "exclamationmark.triangle")
                    .foregroundStyle(.red)
                    .row()
            }
            if model.games.isEmpty {
                empty.row()
            }
            if let lookThrough, lookThrough.isRunning || lookThrough.waiting > 0 {
                LookThroughCard(model: lookThrough).row()
            }
            ForEach(model.games) { game in
                Button {
                    if game.isFinished {
                        opened = game
                    } else {
                        onResume?()
                    }
                } label: {
                    GameRow(game: game, canResume: onResume != nil)
                }
                .buttonStyle(.plain)
                .disabled(!game.isFinished && onResume == nil)
                .swipeActions(edge: .trailing) {
                    Button(role: .destructive) { deleting = game } label: {
                        Label("Delete", systemImage: "trash")
                    }
                }
                .contextMenu {
                    Button(role: .destructive) { deleting = game } label: {
                        Label("Delete", systemImage: "trash")
                    }
                }
                .row()
            }
        }
        .listStyle(.plain)
        .scrollContentBackground(.hidden)
        .environment(\.defaultMinListRowHeight, 0)
        .themedScreen(theme)
        .navigationTitle("Your games")
        .toolbar {
            ToolbarItem(placement: .primaryAction) {
                Button {
                    model.resetImport()
                    importing = true
                } label: {
                    Label("Import from chess.com", systemImage: "square.and.arrow.down")
                }
            }
        }
        .navigationDestination(item: $opened) { game in
            SavedGameDestination(game: game, games: model)
        }
        .sheet(isPresented: $importing, onDismiss: { refresh() }) {
            ChessComImportSheet(model: model)
                .environment(\.chessTheme, theme)
        }
        .confirmationDialog(
            "Delete this game?",
            isPresented: Binding(get: { deleting != nil }, set: { if !$0 { deleting = nil } }),
            titleVisibility: .visible,
            presenting: deleting
        ) { game in
            Button("Delete", role: .destructive) {
                model.delete(game)
                refresh()
            }
            Button("Cancel", role: .cancel) {}
        } message: { game in
            Text(game.isFinished
                 ? "The game and its review are removed from this device."
                 : "This is the game you're playing. Deleting it ends it for good.")
        }
        .onAppear { refresh() }
        // A game just looked through shows its tick.
        .onChange(of: lookThrough?.waiting) { model.refresh() }
    }

    private func refresh() {
        model.refresh()
        if let lookThrough { Task { await lookThrough.refresh() } }
    }

    private var empty: some View {
        CoachSays {
            VStack(alignment: .leading, spacing: 6) {
                Text("No games yet").font(theme.titleFont(.headline))
                Text("Games you play against the bot show up here. You can also bring in your games from chess.com.")
                    .font(.subheadline)
                    .foregroundStyle(.secondary)
                Button {
                    model.resetImport()
                    importing = true
                } label: {
                    Label("Import from chess.com", systemImage: "square.and.arrow.down")
                }
                .buttonStyle(.chunkyQuiet)
                .padding(.top, 4)
            }
        }
        .padding(.vertical, 8)
    }
}

/// One game in the list: the result, who it was against, when.
struct GameRow: View {
    let game: SavedGameSummary
    let canResume: Bool
    @Environment(\.chessTheme) private var theme

    var body: some View {
        HStack(alignment: .center, spacing: 12) {
            ResultBadge(result: game.result)
            VStack(alignment: .leading, spacing: 3) {
                Text(PlayWords.opponent(game))
                    .font(theme.titleFont(.headline))
                    .lineLimit(1)
                Text(details)
                    .font(.subheadline)
                    .foregroundStyle(.secondary)
                    .lineLimit(2)
            }
            Spacer(minLength: 8)
            VStack(alignment: .trailing, spacing: 4) {
                Text(PlayWords.date(game.date))
                    .font(.footnote)
                    .foregroundStyle(.secondary)
                if !game.isFinished {
                    Text(canResume ? "Resume" : "In Play")
                        .font(.footnote.weight(.semibold))
                        .foregroundStyle(theme.accent)
                } else if game.hasReview {
                    Image(systemName: "checkmark.circle.fill")
                        .foregroundStyle(theme.accent)
                        .accessibilityLabel("Reviewed")
                }
            }
        }
        .padding(.vertical, 4)
        .contentShape(Rectangle())
        .card(padding: 12)
        .accessibilityElement(children: .combine)
    }

    private var details: String {
        var parts: [String] = []
        if let side = game.player { parts.append("You played \(side == .white ? "White" : "Black")") }
        parts.append(PlayWords.moves(plies: game.plies))
        if game.kind == .chessCom {
            parts.append(PlayWords.timeClass(game.timeClass).map { "\($0) on chess.com" } ?? "chess.com")
        }
        if let ending = PlayWords.ending(game.end, result: game.result) { parts.append(ending) }
        return parts.joined(separator: " · ")
    }
}

/// "Won", "Lost", "Draw" or "Unfinished" as a small coloured tag.
struct ResultBadge: View {
    let result: PlayerResult?
    @Environment(\.chessTheme) private var theme

    var body: some View {
        Text(PlayWords.result(result))
            .font(.system(.caption, design: theme.titleDesign, weight: .heavy))
            .lineLimit(1)
            .frame(width: 84)
            .padding(.vertical, 5)
            .foregroundStyle(result == nil ? theme.accent : .white)
            .background(color, in: Capsule())
            .overlay {
                if result == nil {
                    Capsule().strokeBorder(theme.accent, lineWidth: 1.5)
                } else if theme.border > 0 {
                    Capsule().strokeBorder(theme.edge, lineWidth: theme.border * 0.8)
                }
            }
    }

    private var color: Color {
        switch result {
        case .won?: TagColors.color(for: .best)
        case .lost?: TagColors.color(for: .blunder)
        case .drew?: .gray
        case nil: .clear
        }
    }
}

/// Holds one game's review model for as long as its screen is pushed, so
/// the list redrawing doesn't start the review over.
struct SavedGameDestination: View {
    let game: SavedGameSummary
    let games: GamesModel
    @State private var model: SavedGameModel?

    var body: some View {
        Group {
            if let model {
                SavedGameScreen(model: model)
            } else {
                Color.clear
            }
        }
        .onAppear {
            if model == nil { model = games.open(game) }
        }
        .onDisappear { games.refresh() }
    }
}

/// A saved game's review, made on the spot when it hasn't been reviewed yet.
public struct SavedGameScreen: View {
    let model: SavedGameModel
    @Environment(\.chessTheme) private var theme

    public init(model: SavedGameModel) {
        self.model = model
    }

    public var body: some View {
        content
            .navigationTitle(PlayWords.opponent(model.game))
            #if os(iOS)
            .navigationBarTitleDisplayMode(.inline)
            #endif
            .onAppear { model.load() }
            .onDisappear { model.cancel() }
    }

    @ViewBuilder
    private var content: some View {
        if case .ready = model.phase, let review = model.review {
            GameReviewView(model: review, player: model.player, service: model.service) {
                SavedGameHeader(game: model.game)
            }
        } else {
            ScrollView {
                VStack(alignment: .leading, spacing: 16) {
                    SavedGameHeader(game: model.game)
                    status.card()
                }
                .padding()
                .frame(maxWidth: 560)
                .frame(maxWidth: .infinity)
            }
            .themedScreen(theme)
        }
    }

    @ViewBuilder
    private var status: some View {
        switch model.phase {
        case .loading, .startingEngine, .ready:
            Label("Getting the coach ready…", systemImage: "hourglass")
                .font(theme.titleFont(.headline))
        case .reviewing(let progress):
            CoachSays {
                VStack(alignment: .leading, spacing: 8) {
                    Text("Looking through your game…").font(theme.titleFont(.headline))
                    ProgressView(value: progress.fraction)
                }
            }
        case .failed(let message):
            Label(message, systemImage: "exclamationmark.triangle").foregroundStyle(.red)
        }
    }
}

/// The game a review is about: the result and who it was against.
struct SavedGameHeader: View {
    let game: SavedGameSummary
    @Environment(\.chessTheme) private var theme

    var body: some View {
        HStack(spacing: 12) {
            ResultBadge(result: game.result)
            VStack(alignment: .leading, spacing: 3) {
                Text(PlayWords.opponent(game)).font(theme.titleFont(.headline))
                Text([PlayWords.date(game.date), PlayWords.moves(plies: game.plies), PlayWords.ending(game.end, result: game.result),
                      PlayWords.hints(Int(game.hintsUsed))]
                        .compactMap { $0 }
                        .joined(separator: " · "))
                    .font(.subheadline)
                    .foregroundStyle(.secondary)
            }
            Spacer(minLength: 0)
        }
        .card()
    }
}

/// Bring in games from chess.com by username.
public struct ChessComImportSheet: View {
    @Bindable var model: GamesModel
    @Environment(\.dismiss) private var dismiss
    @Environment(\.chessTheme) private var theme
    @FocusState private var focused: Bool

    public init(model: GamesModel) {
        self.model = model
    }

    public var body: some View {
        NavigationStack {
            ScrollView {
                VStack(alignment: .leading, spacing: 16) {
                    CoachSays {
                        Text("Bring in your games from the last two months on chess.com, and I'll review them with you.")
                            .font(.subheadline)
                    }
                    VStack(alignment: .leading, spacing: 8) {
                        Text("Your chess.com username").font(.subheadline.weight(.semibold))
                        TextField("Username", text: $model.username)
                            .textFieldStyle(.roundedBorder)
                            .autocorrectionDisabled()
                            #if os(iOS)
                            .textInputAutocapitalization(.never)
                            .keyboardType(.asciiCapable)
                            #endif
                            .focused($focused)
                            .submitLabel(.go)
                            .onSubmit(start)
                            .disabled(model.importPhase == .importing)
                    }
                    Button(action: start) {
                        if model.importPhase == .importing {
                            Label("Bringing in your games…", systemImage: "hourglass")
                        } else {
                            Label("Import games", systemImage: "square.and.arrow.down")
                        }
                    }
                    .buttonStyle(.chunky)
                    .disabled(!model.canImport)
                    outcome
                    Text("This asks chess.com for your public games, and nothing else. They're kept on this device.")
                        .font(.footnote)
                        .foregroundStyle(.secondary)
                }
                .card()
                .padding()
            }
            .themedScreen(theme)
            .navigationTitle("Import from chess.com")
            #if os(iOS)
            .navigationBarTitleDisplayMode(.inline)
            #endif
            .toolbar {
                ToolbarItem(placement: .confirmationAction) {
                    Button("Done") { dismiss() }
                }
            }
        }
        #if os(macOS)
        .frame(minWidth: 420, minHeight: 380)
        #endif
        .onAppear { focused = model.username.isEmpty }
    }

    @ViewBuilder
    private var outcome: some View {
        switch model.importPhase {
        case .idle, .importing:
            EmptyView()
        case .done(let report):
            Label(GamesModel.importWords(report), systemImage: "checkmark.circle.fill")
                .foregroundStyle(theme.accent)
                .font(.subheadline)
        case .failed(let message):
            Label(message, systemImage: "exclamationmark.triangle")
                .foregroundStyle(.red)
                .font(.subheadline)
        }
    }

    private func start() {
        guard model.canImport else { return }
        focused = false
        Task { await model.importFromChessCom() }
    }
}
