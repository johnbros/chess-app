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
                #if os(macOS)
                .toolbar {
                    ToolbarItem {
                        SettingsMenu(themeID: $themeID, showsNotation: $showsNotation)
                    }
                }
                .navigationSplitViewColumnWidth(min: 320, ideal: 360)
                #endif
        } detail: {
            if let moment = model.selectedMoment {
                MomentDetailView(
                    moment: moment,
                    explanation: model.explanation(for: moment),
                    service: model.service,
                    flipped: (moment.player ?? moment.judgement.mover) == .black,
                    known: model.judgements(at: moment.fenBefore)
                )
                .navigationTitle("Key moment")
                #if os(iOS)
                .navigationBarTitleDisplayMode(.inline)
                #endif
            } else if model.showsWholeGame, let review = model.review {
                GameMovesView(model: model, review: review, flipped: model.player == .black)
                    .navigationTitle("Watch the game")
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
        .preferredColorScheme(theme.scheme)
        .onChange(of: showsNotation, initial: true) {
            model.setUsesNotation(showsNotation)
        }
    }
}

/// Board style and notation, from the toolbar.
public struct SettingsMenu: View {
    @Binding var themeID: String
    @Binding var showsNotation: Bool
    /// Draws the button as the look's own round badge instead of a toolbar icon.
    var round: Bool
    @AppStorage(ChessSettings.soundKey) private var sound = true
    @AppStorage(ChessSettings.vibrationKey) private var vibration = true
    @Environment(\.chessTheme) private var theme

    public init(themeID: Binding<String>, showsNotation: Binding<Bool>, round: Bool = false) {
        self._themeID = themeID
        self._showsNotation = showsNotation
        self.round = round
    }

    public var body: some View {
        Menu {
            Picker("Look", selection: $themeID) {
                ForEach(ChessTheme.all) { theme in
                    Text(theme.name).tag(theme.id)
                }
            }
            Toggle("Show chess notation", isOn: $showsNotation)
            Section {
                Toggle("Move sounds", isOn: $sound)
                if BoardFeedback.canVibrate {
                    Toggle("Move vibration", isOn: $vibration)
                }
            }
            // How the on-device model is doing, counted on this device only.
            Section("On-device model") {
                ForEach(ModelStats.shared.summary, id: \.self) { line in
                    Text(line)
                }
                if let latest = ModelStats.shared.recent.first {
                    Text("Last fallback: \(latest)")
                }
                Button("Reset these counts", role: .destructive) {
                    ModelStats.shared.reset()
                }
            }
            Section {
                Text(ChessTheme.named(themeID).pieceCredit)
            }
        } label: {
            if round {
                Image(systemName: "paintpalette.fill")
                    .font(.title3.weight(.bold))
                    .foregroundStyle(theme.accent)
                    .frame(width: 44, height: 44)
                    .background(theme.card, in: Circle())
                    .overlay {
                        Circle().strokeBorder(theme.border > 0 ? theme.edge : theme.inset, lineWidth: max(theme.border, 1.5))
                    }
                    .accessibilityLabel("Settings")
            } else {
                Label("Settings", systemImage: "paintpalette.fill")
            }
        }
        .menuIndicator(.hidden)
    }
}

/// The left column: the game, the review's progress, the summary and the
/// list of key moments.
public struct ReviewSidebar: View {
    @Bindable var model: ReviewModel
    @State private var importing = false
    @State private var loadError: String?
    @AppStorage(ChessSettings.themeKey) private var themeID = ChessTheme.standard.id
    @AppStorage(ChessSettings.notationKey) private var showsNotation = false
    @Environment(\.chessTheme) private var theme

    public init(model: ReviewModel) {
        self.model = model
    }

    public var body: some View {
        List(selection: $model.selectedMomentID) {
            #if os(iOS)
            header.row()
            #endif
            if model.review == nil {
                VStack(alignment: .leading, spacing: 10) {
                    GameInput(model: model, importing: $importing)
                    if let loadError {
                        Label(loadError, systemImage: "exclamationmark.triangle").foregroundStyle(.red)
                    }
                }
                .card()
                .row()
                if let skill = model.skill, skill.hasEvidence {
                    SkillCard(skill: skill).card().row()
                }
            }
            status
            if let review = model.review {
                GameSummaryView(review: review, onNewGame: { model.clear() })
                    .card()
                    .row()
                WhoWereYou(player: Binding(get: { model.player }, set: { model.setPlayer($0) }))
                    .row()
                if model.recordedSide != nil {
                    Label("Added to your level", systemImage: "chart.line.uptrend.xyaxis")
                        .font(.footnote)
                        .foregroundStyle(.secondary)
                        .row()
                }
                Text(model.moments.isEmpty ? "No big mistakes in this game. Nice!" : "Moments to look at")
                    .font(theme.titleFont(.title3))
                    .padding(.top, 8)
                    .row()
                ForEach(model.moments) { moment in
                    MomentRow(moment: moment, isSelected: model.selectedMomentID == moment.id)
                        .row()
                        .tag(moment.id)
                }
                if !review.moves.isEmpty {
                    Button {
                        model.selectedMomentID = nil
                        model.showsWholeGame = true
                    } label: {
                        WholeGameRow(isSelected: model.showsWholeGame && model.selectedMomentID == nil)
                    }
                    .buttonStyle(.plain)
                    .row()
                }
            }
        }
        .listStyle(.plain)
        .scrollContentBackground(.hidden)
        .environment(\.defaultMinListRowHeight, 0)
        .themedScreen(theme)
        #if os(iOS)
        .toolbar(.hidden, for: .navigationBar)
        #endif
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

    /// The screen's own title row on iPhone, with the settings button.
    private var header: some View {
        HStack(spacing: 12) {
            CoachAvatar(size: 44)
            Text("Review")
                .font(theme.titleFont(.largeTitle))
            Spacer()
            SettingsMenu(themeID: $themeID, showsNotation: $showsNotation, round: true)
        }
        .padding(.top, 8)
    }

    @ViewBuilder
    private var status: some View {
        switch model.phase {
        case .idle, .done:
            EmptyView()
        case .startingEngine:
            VStack(alignment: .leading, spacing: 12) {
                Label("Getting the coach ready…", systemImage: "hourglass")
                    .font(theme.titleFont(.headline))
                Button("Cancel", role: .cancel) { model.cancel() }.buttonStyle(.chunkyQuiet)
            }
            .card()
            .row()
        case .reviewing(let progress):
            VStack(alignment: .leading, spacing: 12) {
                CoachSays { Text("Looking through your game…").font(theme.titleFont(.headline)) }
                ProgressView(value: progress.fraction)
                Button("Cancel", role: .cancel) { model.cancel() }.buttonStyle(.chunkyQuiet)
            }
            .card()
            .row()
        case .failed(let message):
            Label(message, systemImage: "exclamationmark.triangle").foregroundStyle(.red)
                .card()
                .row()
        }
    }
}

extension View {
    /// A list row with no background or separator, so the view's own card
    /// shows.
    func row() -> some View {
        self
            .listRowBackground(Color.clear)
            .listRowSeparator(.hidden)
            .listRowInsets(EdgeInsets(top: 7, leading: 16, bottom: 7, trailing: 16))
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
                    .background(theme.inset, in: RoundedRectangle(cornerRadius: 8))
                    .accessibilityLabel("Game text in PGN")
            }
            .font(.subheadline)
            .foregroundStyle(.secondary)
        }
    }

    private var empty: some View {
        VStack(alignment: .leading, spacing: 16) {
            Text("Review a game").font(theme.titleFont(.title2))
            CoachSays(avatar: 48) {
                Text("Hi! Copy a game from chess.com or Lichess and paste it here. I'll find the moments that mattered and explain them in plain words.")
            }
            VStack(spacing: 10) {
                Button {
                    if let text = Clipboard.text, !text.isEmpty {
                        model.pgnText = text
                        model.startReview()
                    } else {
                        editing = true
                    }
                } label: {
                    Label("Paste a game", systemImage: "doc.on.clipboard")
                }
                .buttonStyle(.chunky)
                Button {
                    importing = true
                } label: {
                    Label("Open a file", systemImage: "folder")
                }
                .buttonStyle(.chunkyQuiet)
            }
        }
    }

    private func ready(_ game: GameRecord) -> some View {
        VStack(alignment: .leading, spacing: 10) {
            Text("Game ready").font(.system(.caption, design: theme.titleDesign, weight: .heavy)).foregroundStyle(.secondary).textCase(.uppercase)
            PlayersLine(headers: game.headers)
            Text("\((game.moves.count + 1) / 2) moves").foregroundStyle(.secondary)
            Button {
                model.startReview()
            } label: {
                Label("Review this game", systemImage: "sparkle.magnifyingglass")
            }
            .buttonStyle(.chunky)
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
                .fill(white ? theme.whiteSide : theme.blackSide)
                .overlay(Circle().stroke(theme.border > 0 ? theme.edge : Color.gray.opacity(0.6), lineWidth: max(theme.border * 0.8, 1)))
                .frame(width: 14, height: 14)
            Text(name?.isEmpty == false ? name! : (white ? "White" : "Black"))
                .font(theme.titleFont(.headline, weight: .bold))
            if let elo {
                Text("\(elo)").font(.subheadline).foregroundStyle(.secondary)
            }
        }
    }
}

/// Which side the player was, so the coach can talk about the other side's
/// moves as "they".
struct WhoWereYou: View {
    @Binding var player: Side?
    @Environment(\.chessTheme) private var theme

    var body: some View {
        VStack(alignment: .leading, spacing: 6) {
            Text("You played")
                .font(.system(.caption, design: theme.titleDesign, weight: .heavy))
                .foregroundStyle(.secondary)
                .textCase(.uppercase)
            Picker("You played", selection: $player) {
                Text("White").tag(Side?.some(.white))
                Text("Black").tag(Side?.some(.black))
                Text("Both").tag(Side?.none)
            }
            .pickerStyle(.segmented)
            .labelsHidden()
        }
        .padding(.horizontal, 4)
    }
}

/// Players, result, opening, who was ahead, and each side's mistakes.
public struct GameSummaryView: View {
    public let review: GameReview
    /// Opens the game at a move picked on the chart (moves played, 0 the
    /// start). Nil leaves the chart to look at.
    public var onPickMove: ((Int) -> Void)?
    public var onNewGame: (() -> Void)?
    @Environment(\.chessTheme) private var theme

    public init(review: GameReview, onPickMove: ((Int) -> Void)? = nil, onNewGame: (() -> Void)? = nil) {
        self.review = review
        self.onPickMove = onPickMove
        self.onNewGame = onNewGame
    }

    public var body: some View {
        VStack(alignment: .leading, spacing: 12) {
            HStack(alignment: .top) {
                PlayersLine(headers: review.headers)
                Spacer()
                if let result = PlainWords.result(review.headers) {
                    Text(result)
                        .font(.system(.subheadline, design: theme.titleDesign, weight: .heavy))
                        .padding(.horizontal, 12)
                        .padding(.vertical, 6)
                        .background(theme.inset, in: Capsule())
                }
            }
            if let opening = review.opening {
                Label(opening.name, systemImage: "book.closed")
                    .font(.subheadline)
                    .foregroundStyle(.secondary)
            }
            VStack(alignment: .leading, spacing: 6) {
                Text("Who was ahead").font(.system(.caption, design: theme.titleDesign, weight: .heavy)).foregroundStyle(.secondary).textCase(.uppercase)
                AdvantageChart(review: review, onPick: onPickMove)
                Text(onPickMove == nil
                     ? "White's share is the light part. Dots are the moments below."
                     : "White's share is the light part. Dots are the moments below. Tap the chart to see that move.")
                    .font(.caption)
                    .foregroundStyle(.secondary)
            }
            HStack(alignment: .top, spacing: 16) {
                side("White", review.white)
                side("Black", review.black)
            }
            if let onNewGame {
                Button(action: onNewGame) {
                    Label("Review another game", systemImage: "plus")
                }
                .buttonStyle(.chunkyQuiet)
            }
        }
    }

    private func side(_ name: String, _ s: SideSummary) -> some View {
        VStack(alignment: .leading, spacing: 2) {
            Text(name).font(theme.titleFont(.subheadline, weight: .heavy))
            Text(PlainWords.mistakes(s)).font(.caption).foregroundStyle(.secondary)
        }
        .frame(maxWidth: .infinity, alignment: .leading)
    }
}

struct MomentRow: View {
    let moment: KeyMoment
    var isSelected = false
    @AppStorage(ChessSettings.notationKey) private var showsNotation = false
    @Environment(\.chessTheme) private var theme

    var body: some View {
        HStack(spacing: 14) {
            MiniBoard(
                fen: moment.refutation.steps.first?.fenAfter ?? moment.fenBefore,
                flipped: (moment.player ?? moment.judgement.mover) == .black,
                lastMove: MoveSquares(uci: moment.judgement.played.uci)
            )
            .frame(width: 72, height: 72)
            VStack(alignment: .leading, spacing: 6) {
                MoveTag(moment.tag, verdict: moment.kind == .great ? nil : moment.judgement.verdict)
                Text(moment.headline)
                    .font(theme.titleFont(.headline, weight: .heavy))
                    .foregroundStyle(.primary)
                    .fixedSize(horizontal: false, vertical: true)
                Text(showsNotation ? "\(moment.judgement.whoAndWhen) · \(moment.judgement.label)" : moment.judgement.whoAndWhen)
                    .font(.system(.caption, design: theme.titleDesign, weight: .semibold))
                    .foregroundStyle(.secondary)
            }
            Spacer(minLength: 0)
            Image(systemName: "chevron.right")
                .font(.subheadline.weight(.heavy))
                .foregroundStyle(theme.accent)
        }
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
