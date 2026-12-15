import SwiftUI
import UniformTypeIdentifiers
import ChessCoachKit
#if os(macOS)
import AppKit
#else
import UIKit
#endif

/// The review screen: a game goes in, key moments come out. On a Mac the
/// moments sit beside the board; on iPhone the list opens each moment.
public struct ReviewScreen: View {
    @Bindable var model: ReviewModel
    @State private var visibility = NavigationSplitViewVisibility.all
    @AppStorage(ChessSettings.themeKey) private var themeID = ChessTheme.standard.id
    @AppStorage(ChessSettings.notationKey) private var showsNotation = false

    public init(model: ReviewModel) {
        self.model = model
    }

    private var theme: ChessTheme { ChessTheme.named(themeID) }

    public var body: some View {
        NavigationSplitView(columnVisibility: $visibility) {
            ReviewSidebar(model: model)
                .navigationTitle("Review")
                .toolbar {
                    ToolbarItem {
                        SettingsMenu(themeID: $themeID, showsNotation: $showsNotation)
                    }
                }
                #if os(macOS)
                .navigationSplitViewColumnWidth(min: 320, ideal: 360)
                #endif
        } detail: {
            if let moment = model.selectedMoment {
                MomentDetailView(
                    moment: moment,
                    explanation: model.explanation(for: moment),
                    service: model.service,
                    flipped: moment.judgement.mover == .black,
                    known: model.judgements(at: moment.fenBefore)
                )
                .navigationTitle("Key moment")
                #if os(iOS)
                .navigationBarTitleDisplayMode(.inline)
                #endif
            } else {
                ContentUnavailableView(
                    "Pick a moment",
                    systemImage: "checkerboard.rectangle",
                    description: Text("Review a game, then pick one of its key moments to see what happened.")
                )
                .themedScreen(theme)
            }
        }
        .environment(\.chessTheme, theme)
        .tint(theme.accent)
        .onChange(of: showsNotation, initial: true) {
            model.setUsesNotation(showsNotation)
        }
    }
}

/// Board style and notation, from the toolbar.
public struct SettingsMenu: View {
    @Binding var themeID: String
    @Binding var showsNotation: Bool

    public init(themeID: Binding<String>, showsNotation: Binding<Bool>) {
        self._themeID = themeID
        self._showsNotation = showsNotation
    }

    public var body: some View {
        Menu {
            Picker("Board style", selection: $themeID) {
                ForEach(ChessTheme.all) { theme in
                    Text(theme.name).tag(theme.id)
                }
            }
            Toggle("Show chess notation", isOn: $showsNotation)
            Section {
                Text(ChessTheme.named(themeID).pieceCredit)
            }
        } label: {
            Label("Settings", systemImage: "paintpalette")
        }
    }
}

/// The left column: the game, the review's progress, the summary and the
/// list of key moments.
public struct ReviewSidebar: View {
    @Bindable var model: ReviewModel
    @State private var importing = false
    @State private var loadError: String?
    @Environment(\.chessTheme) private var theme

    public init(model: ReviewModel) {
        self.model = model
    }

    public var body: some View {
        List(selection: $model.selectedMomentID) {
            if model.review == nil {
                Section {
                    GameInput(model: model, importing: $importing)
                    if let loadError {
                        Label(loadError, systemImage: "exclamationmark.triangle").foregroundStyle(.red)
                    }
                }
                .listRowBackground(theme.card)
            }
            status
            if let review = model.review {
                Section {
                    GameSummaryView(review: review) { model.clear() }
                }
                .listRowBackground(theme.card)
                Section {
                    if model.moments.isEmpty {
                        Text("No big mistakes in this game. Nice!").foregroundStyle(.secondary)
                    }
                    ForEach(model.moments) { moment in
                        MomentRow(moment: moment)
                            .tag(moment.id)
                    }
                } header: {
                    Text("Moments to look at").font(theme.titleFont(.headline, weight: .semibold)).textCase(nil)
                }
                .listRowBackground(theme.card)
            }
        }
        #if os(iOS)
        .listStyle(.insetGrouped)
        #else
        .listStyle(.inset)
        #endif
        .scrollContentBackground(.hidden)
        .themedScreen(theme)
        .fileImporter(isPresented: $importing, allowedContentTypes: GameInput.contentTypes) { result in
            switch result {
            case .success(let url):
                do {
                    try model.load(contentsOf: url)
                    loadError = nil
                    model.startReview()
                } catch {
                    loadError = "Couldn't read \(url.lastPathComponent): \(error.localizedDescription)"
                }
            case .failure(let error):
                loadError = error.localizedDescription
            }
        }
    }

    @ViewBuilder
    private var status: some View {
        switch model.phase {
        case .idle, .done:
            EmptyView()
        case .startingEngine:
            Section {
                Label("Getting the coach ready…", systemImage: "hourglass")
                Button("Cancel", role: .cancel) { model.cancel() }
            }
            .listRowBackground(theme.card)
        case .reviewing(let progress):
            Section {
                VStack(alignment: .leading, spacing: 8) {
                    Text("Looking through your game…").font(.headline)
                    ProgressView(value: progress.fraction)
                }
                .padding(.vertical, 4)
                Button("Cancel", role: .cancel) { model.cancel() }
            }
            .listRowBackground(theme.card)
        case .failed(let message):
            Section { Label(message, systemImage: "exclamationmark.triangle").foregroundStyle(.red) }
                .listRowBackground(theme.card)
        }
    }
}

/// Where a game comes in: pasted, opened from a file, or typed.
struct GameInput: View {
    @Bindable var model: ReviewModel
    @Binding var importing: Bool
    @State private var editing = false
    @Environment(\.chessTheme) private var theme

    static var contentTypes: [UTType] {
        [UTType(filenameExtension: "pgn"), .plainText].compactMap { $0 }
    }

    private var hasText: Bool {
        !model.pgnText.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 14) {
            if hasText, let game = try? importPgn(pgn: model.pgnText), !game.moves.isEmpty {
                ready(game)
            } else {
                empty
            }
            DisclosureGroup("Type or edit the game text", isExpanded: $editing) {
                TextEditor(text: $model.pgnText)
                    .font(.system(.footnote, design: .monospaced))
                    .frame(minHeight: 120, maxHeight: 200)
                    .scrollContentBackground(.hidden)
                    .background(theme.canvas, in: RoundedRectangle(cornerRadius: 8))
                    .accessibilityLabel("Game text in PGN")
            }
            .font(.subheadline)
            .foregroundStyle(.secondary)
        }
        .padding(.vertical, 8)
    }

    private var empty: some View {
        VStack(alignment: .leading, spacing: 12) {
            Image(systemName: "checkerboard.rectangle")
                .font(.system(size: 34, weight: .semibold))
                .foregroundStyle(theme.accent)
            Text("Review a game").font(theme.titleFont(.title2))
            Text("Copy a game from chess.com or Lichess, then paste it here. The coach finds the moments that mattered and explains them in plain words.")
                .foregroundStyle(.secondary)
                .fixedSize(horizontal: false, vertical: true)
            HStack(spacing: 10) {
                Button {
                    if let text = Clipboard.text, !text.isEmpty {
                        model.pgnText = text
                        model.startReview()
                    } else {
                        editing = true
                    }
                } label: {
                    Label("Paste game", systemImage: "doc.on.clipboard")
                }
                .buttonStyle(.borderedProminent)
                .buttonBorderShape(.capsule)
                Button {
                    importing = true
                } label: {
                    Label("Open a file", systemImage: "folder")
                }
                .buttonStyle(.bordered)
                .buttonBorderShape(.capsule)
            }
        }
    }

    private func ready(_ game: GameRecord) -> some View {
        VStack(alignment: .leading, spacing: 10) {
            Text("Game ready").font(.caption.weight(.semibold)).foregroundStyle(.secondary).textCase(.uppercase)
            PlayersLine(headers: game.headers)
            Text("\((game.moves.count + 1) / 2) moves").foregroundStyle(.secondary)
            Button {
                model.startReview()
            } label: {
                Label("Review this game", systemImage: "sparkle.magnifyingglass")
                    .font(.headline)
                    .frame(maxWidth: .infinity)
            }
            .buttonStyle(.borderedProminent)
            .buttonBorderShape(.roundedRectangle(radius: theme.cornerRadius))
            .controlSize(.large)
            .disabled(model.isBusy)
            .keyboardShortcut(.return, modifiers: .command)
        }
    }
}

/// The text on the clipboard, if any.
enum Clipboard {
    @MainActor static var text: String? {
        #if os(macOS)
        NSPasteboard.general.string(forType: .string)
        #else
        UIPasteboard.general.string
        #endif
    }
}

/// "● Alice  vs  ○ Bob" with ratings.
struct PlayersLine: View {
    let headers: GameHeaders
    @Environment(\.chessTheme) private var theme

    var body: some View {
        VStack(alignment: .leading, spacing: 4) {
            player(headers.white, headers.whiteElo, white: true)
            player(headers.black, headers.blackElo, white: false)
        }
    }

    private func player(_ name: String?, _ elo: UInt16?, white: Bool) -> some View {
        HStack(spacing: 8) {
            Circle()
                .fill(white ? Color.white : Color(white: 0.15))
                .overlay(Circle().stroke(Color.gray.opacity(0.6), lineWidth: 1))
                .frame(width: 12, height: 12)
            Text(name?.isEmpty == false ? name! : (white ? "White" : "Black"))
                .font(theme.titleFont(.headline, weight: .semibold))
            if let elo {
                Text("\(elo)").font(.subheadline).foregroundStyle(.secondary)
            }
        }
    }
}

/// Players, result, opening, who was ahead, and each side's mistakes.
public struct GameSummaryView: View {
    public let review: GameReview
    public var onNewGame: (() -> Void)?
    @Environment(\.chessTheme) private var theme

    public init(review: GameReview, onNewGame: (() -> Void)? = nil) {
        self.review = review
        self.onNewGame = onNewGame
    }

    public var body: some View {
        VStack(alignment: .leading, spacing: 12) {
            HStack(alignment: .top) {
                PlayersLine(headers: review.headers)
                Spacer()
                if let result = PlainWords.result(review.headers) {
                    Text(result)
                        .font(.subheadline.weight(.semibold))
                        .padding(.horizontal, 10)
                        .padding(.vertical, 4)
                        .background(theme.canvas, in: Capsule())
                }
            }
            if let opening = review.opening {
                Label(opening.name, systemImage: "book.closed")
                    .font(.subheadline)
                    .foregroundStyle(.secondary)
            }
            VStack(alignment: .leading, spacing: 6) {
                Text("Who was ahead").font(.caption.weight(.semibold)).foregroundStyle(.secondary).textCase(.uppercase)
                AdvantageChart(review: review)
                Text("White's share is the light part. Dots are the moments below.")
                    .font(.caption)
                    .foregroundStyle(.secondary)
            }
            HStack(alignment: .top, spacing: 16) {
                side("White", review.white)
                side("Black", review.black)
            }
            if let onNewGame {
                Button("Review another game", action: onNewGame)
                    .font(.subheadline.weight(.semibold))
                    .buttonStyle(.borderless)
            }
        }
        .padding(.vertical, 6)
    }

    private func side(_ name: String, _ s: SideSummary) -> some View {
        VStack(alignment: .leading, spacing: 2) {
            Text(name).font(.subheadline.weight(.semibold))
            Text(PlainWords.mistakes(s)).font(.caption).foregroundStyle(.secondary)
        }
        .frame(maxWidth: .infinity, alignment: .leading)
    }
}

struct MomentRow: View {
    let moment: KeyMoment
    @AppStorage(ChessSettings.notationKey) private var showsNotation = false
    @Environment(\.chessTheme) private var theme

    var body: some View {
        HStack(spacing: 12) {
            MiniBoard(
                fen: moment.refutation.steps.first?.fenAfter ?? moment.fenBefore,
                flipped: moment.judgement.mover == .black,
                lastMove: MoveSquares(uci: moment.judgement.played.uci)
            )
            .frame(width: 64, height: 64)
            VStack(alignment: .leading, spacing: 4) {
                MoveTag(moment.tag, verdict: moment.kind == .great ? nil : moment.judgement.verdict)
                    .scaleEffect(0.9, anchor: .leading)
                Text(moment.headline)
                    .font(theme.titleFont(.subheadline, weight: .semibold))
                    .foregroundStyle(.primary)
                    .fixedSize(horizontal: false, vertical: true)
                Text(showsNotation ? "\(moment.judgement.whoAndWhen) · \(moment.judgement.label)" : moment.judgement.whoAndWhen)
                    .font(.caption)
                    .foregroundStyle(.secondary)
            }
        }
        .padding(.vertical, 4)
    }
}
