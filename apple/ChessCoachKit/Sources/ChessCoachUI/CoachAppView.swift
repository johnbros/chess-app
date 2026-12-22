import SwiftUI
import ChessCoachKit

/// The whole app: Home, Learn, Practice, Play and the game list as tabs on
/// iPhone and as a sidebar on the Mac. Each part keeps its own navigation,
/// so switching away and back leaves it where it was.
public struct CoachAppView: View {
    /// The Mac app's window for reviewing a pasted game: give the app a
    /// `Window` scene with this id showing `ReviewScreen(model: model.review)`.
    /// On iPhone it opens as a sheet from Home instead.
    public static let reviewWindowID = "review"

    @Bindable var model: CoachAppModel
    @AppStorage(ChessSettings.themeKey) private var themeID = ChessTheme.standard.id

    public init(model: CoachAppModel) {
        self.model = model
    }

    private var theme: ChessTheme { ChessTheme.named(themeID) }

    public var body: some View {
        TabView(selection: $model.section) {
            Tab(CoachSection.home.title, systemImage: CoachSection.home.systemImage, value: CoachSection.home) {
                NavigationStack { HomeScreen(model: model) }
            }
            Tab(CoachSection.learn.title, systemImage: CoachSection.learn.systemImage, value: CoachSection.learn) {
                NavigationStack { LearnScreen(model: model.learn) }
            }
            Tab(CoachSection.practice.title, systemImage: CoachSection.practice.systemImage, value: CoachSection.practice) {
                NavigationStack { PracticeScreen(model: model.practice) }
            }
            Tab(CoachSection.play.title, systemImage: CoachSection.play.systemImage, value: CoachSection.play) {
                NavigationStack { PlayScreen(model: model.play) }
            }
            Tab(CoachSection.games.title, systemImage: CoachSection.games.systemImage, value: CoachSection.games) {
                NavigationStack {
                    GamesScreen(model: model.games, lookThrough: model.lookThrough) { model.resumeGame() }
                }
            }
        }
        .tabViewStyle(.sidebarAdaptable)
        .environment(\.chessTheme, theme)
        .tint(theme.accent)
        .preferredColorScheme(theme.scheme)
        .onChange(of: model.section) { _, section in
            // A game finished or imported elsewhere shows up straight away.
            switch section {
            case .home:
                model.play.refresh()
                model.games.refresh()
            case .play: model.play.refresh()
            case .games: model.games.refresh()
            default: break
            }
        }
    }
}

/// Where the app opens: the player's level, their unfinished game, the
/// lesson to do next, and a way into everything else.
struct HomeScreen: View {
    let model: CoachAppModel
    @State private var reviewing = false
    @State private var settingLevel = false
    @State private var showingProgress = false
    #if os(macOS)
    @Environment(\.openWindow) private var openWindow
    #endif
    @AppStorage(ChessSettings.themeKey) private var themeID = ChessTheme.standard.id
    @AppStorage(ChessSettings.notationKey) private var showsNotation = false
    @Environment(\.chessTheme) private var theme

    init(model: CoachAppModel) {
        self.model = model
    }

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 16) {
                level
                gameCard
                if let next = model.learn.suggested {
                    NextLessonCard(next: next) { model.openLesson(next) }
                }
                tiles
            }
            .padding()
            .frame(maxWidth: 680)
            .frame(maxWidth: .infinity)
        }
        .themedScreen(theme)
        .navigationTitle("Chess Coach")
        .toolbar {
            ToolbarItem(placement: .primaryAction) {
                SettingsMenu(themeID: $themeID, showsNotation: $showsNotation)
            }
        }
        .onAppear {
            model.play.refresh()
            model.games.refresh()
        }
        .task { await model.lookThrough.refresh() }
        .navigationDestination(isPresented: $showingProgress) {
            ProgressScreen(skill: model.skill, own: model.own, lookThrough: model.lookThrough) { finding in
                model.practise(finding)
            }
        }
        .sheet(isPresented: $settingLevel) {
            LevelSheet(skill: model.skill)
                #if os(iOS)
                .presentationDetents([.large])
                .presentationDragIndicator(.visible)
                #endif
        }
        #if os(iOS)
        .sheet(isPresented: $reviewing) {
            ReviewScreen(model: model.review)
                .presentationDragIndicator(.visible)
        }
        #endif
    }

    @ViewBuilder
    private var level: some View {
        if model.skill.hasEvidence {
            VStack(alignment: .leading, spacing: 12) {
                SkillCard(skill: model.skill)
                Button {
                    showingProgress = true
                } label: {
                    Label("See how you're doing", systemImage: "chart.line.uptrend.xyaxis")
                }
                .buttonStyle(.chunky)
                Button {
                    settingLevel = true
                } label: {
                    Label("Change my level", systemImage: "slider.horizontal.3")
                }
                .buttonStyle(.chunkyQuiet)
            }
            .card()
        } else {
            VStack(alignment: .leading, spacing: 12) {
                CoachSays {
                    VStack(alignment: .leading, spacing: 4) {
                        Text("Let's find your level")
                            .font(theme.titleFont(.headline))
                        Text("Tell me roughly where you are, or just play: a game, some practice, or your games from chess.com. I'll keep working your level out and pitch everything at it.")
                            .font(.subheadline)
                            .foregroundStyle(.secondary)
                    }
                }
                Button {
                    settingLevel = true
                } label: {
                    Label("Set my level", systemImage: "slider.horizontal.3")
                }
                .buttonStyle(.chunky)
            }
            .card()
        }
    }

    /// The game on the board, or the unfinished one to pick up.
    @ViewBuilder
    private var gameCard: some View {
        switch model.play.phase {
        case .reviewing, .reviewed:
            HomeTile(
                title: "Your last game",
                detail: "See its review: the moments that mattered",
                systemImage: CoachSection.play.systemImage
            ) { model.section = .play }
        case .playing, .starting:
            HStack(spacing: 14) {
                if let fen = model.play.board?.fen {
                    MiniBoard(fen: fen, flipped: model.play.player == .black)
                        .frame(width: 84, height: 84)
                        .clipShape(RoundedRectangle(cornerRadius: 6))
                }
                VStack(alignment: .leading, spacing: 6) {
                    Text("Your game is on the board")
                        .font(theme.titleFont(.headline))
                    Button {
                        model.section = .play
                    } label: {
                        Label("Back to your game", systemImage: "arrow.uturn.forward")
                    }
                    .buttonStyle(.chunky)
                }
            }
            .card()
        default:
            ResumeGameCard(model: model.play) { model.section = .play }
        }
    }

    private var tiles: some View {
        LazyVGrid(columns: [GridItem(.flexible(), spacing: 12), GridItem(.flexible(), spacing: 12)], spacing: 12) {
            HomeTile(
                title: "Practice",
                detail: model.practiceWords,
                systemImage: CoachSection.practice.systemImage
            ) { model.section = .practice }
            HomeTile(
                title: "Play",
                detail: model.botWords,
                systemImage: CoachSection.play.systemImage
            ) { model.section = .play }
            HomeTile(
                title: "Your games",
                detail: gamesWords,
                systemImage: CoachSection.games.systemImage
            ) { model.section = .games }
            HomeTile(
                title: "Review a game",
                detail: "Paste a game from anywhere and see its key moments",
                systemImage: "magnifyingglass"
            ) {
                #if os(macOS)
                openWindow(id: CoachAppView.reviewWindowID)
                #else
                reviewing = true
                #endif
            }
        }
    }

    private var gamesWords: String {
        let count = model.games.games.count
        switch count {
        case 0: return "Import from chess.com, or play one"
        case 1: return "1 game kept to look back on"
        default: return "\(count) games kept to look back on"
        }
    }
}

/// The lesson the path suggests next.
struct NextLessonCard: View {
    let next: SuggestedNext
    let open: () -> Void
    @Environment(\.chessTheme) private var theme

    var body: some View {
        VStack(alignment: .leading, spacing: 8) {
            Text(next.resumes ? "Carry on learning" : "Your next lesson")
                .font(.system(.caption, design: theme.titleDesign, weight: .heavy))
                .foregroundStyle(.secondary)
                .textCase(.uppercase)
            Text(next.lesson.title)
                .font(theme.titleFont(.title3))
            Text(next.unit.title)
                .font(.subheadline.weight(.semibold))
                .foregroundStyle(theme.accent)
            Text(next.reason)
                .font(.footnote)
                .foregroundStyle(.secondary)
                .fixedSize(horizontal: false, vertical: true)
            Button(action: open) {
                Label(next.resumes ? "Continue lesson" : "Start lesson", systemImage: "book.fill")
            }
            .buttonStyle(.chunky)
            .padding(.top, 4)
        }
        .frame(maxWidth: .infinity, alignment: .leading)
        .card()
    }
}

/// One of Home's ways into the app.
struct HomeTile: View {
    let title: String
    let detail: String
    let systemImage: String
    let open: () -> Void
    @Environment(\.chessTheme) private var theme

    var body: some View {
        Button(action: open) {
            VStack(alignment: .leading, spacing: 6) {
                Image(systemName: systemImage)
                    .font(.title2.weight(.bold))
                    .foregroundStyle(theme.accent)
                Text(title)
                    .font(theme.titleFont(.headline))
                    .foregroundStyle(.primary)
                Text(detail)
                    .font(.footnote)
                    .foregroundStyle(.secondary)
                    .multilineTextAlignment(.leading)
                    .fixedSize(horizontal: false, vertical: true)
                Spacer(minLength: 0)
            }
            .frame(maxWidth: .infinity, minHeight: 110, alignment: .topLeading)
            .card(padding: 14)
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .accessibilityElement(children: .combine)
        .accessibilityAddTraits(.isButton)
    }
}
