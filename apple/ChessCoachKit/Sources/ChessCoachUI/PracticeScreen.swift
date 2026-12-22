import SwiftUI
import ChessCoachKit

/// Practice: a position from a real game, "your move", a few moves against
/// the bot, then what went right and wrong. Works pushed in a
/// NavigationStack on iPhone and as a detail pane on the Mac.
public struct PracticeScreen: View {
    @Bindable var model: PracticeModel
    @Environment(\.chessTheme) private var theme
    @Environment(\.scenePhase) private var scenePhase

    public init(model: PracticeModel) {
        self.model = model
    }

    public var body: some View {
        ScrollView {
            Group {
                switch model.stage {
                case .ready:
                    PracticeStartCard(model: model)
                case .playing:
                    if let stretch = model.stretch {
                        PracticeStretchContent(model: model, stretch: stretch)
                    }
                case .caughtUp:
                    PracticeCaughtUp(model: model)
                case .empty:
                    ContentUnavailableView(
                        "Nothing to practise",
                        systemImage: "square.grid.3x3",
                        description: Text("No practice position fits right now.")
                    )
                }
            }
            .padding()
        }
        .boardScroll()
        .themedScreen(theme)
        .navigationTitle("Practice")
        #if os(iOS)
        .navigationBarTitleDisplayMode(.inline)
        #endif
        .toolbar {
            if model.stage == .playing {
                ToolbarItem(placement: .primaryAction) {
                    Button {
                        model.backToStart()
                    } label: {
                        Label("New position", systemImage: "arrow.triangle.2.circlepath")
                    }
                    .help("Leave this one and pick another position")
                }
            }
        }
        // Another tab, or the app in the background: the stretch waits on
        // the board and carries on when the screen is back.
        .onAppear { model.resume() }
        .onDisappear { model.pause() }
        // Games looked through while this shows, or a new day: what's due
        // now is offered.
        .onChange(of: model.own?.counts().ready) { model.checkDue() }
        .onChange(of: scenePhase) { _, phase in
            if phase == .active { model.checkDue() }
        }
    }
}

/// The stretch on the board and, for one of the player's own positions, how
/// it went this time over the results.
struct PracticeStretchContent: View {
    let model: PracticeModel
    let stretch: StretchModel

    var body: some View {
        VStack(spacing: 16) {
            if stretch.stage == .done, let result = model.ownResult {
                OwnMistakeCard(result: result)
                    .frame(maxWidth: 1000)
                    .frame(maxWidth: .infinity)
            }
            StretchView(model: stretch, continueTitle: "Next position") { model.next() }
        }
    }
}

/// After one of the player's own positions: whether they got it this time,
/// what they did in the game, and when it comes back.
struct OwnMistakeCard: View {
    let result: OwnMistakeResult
    @Environment(\.chessTheme) private var theme

    var body: some View {
        VStack(alignment: .leading, spacing: 8) {
            Label(result.headline, systemImage: symbol)
                .font(theme.titleFont(.title3))
                .foregroundStyle(result.result.right ? .green : theme.accent)
            Text(result.words)
                .fixedSize(horizontal: false, vertical: true)
        }
        .frame(maxWidth: .infinity, alignment: .leading)
        .card()
    }

    private var symbol: String {
        if result.result.learned { return "checkmark.seal.fill" }
        return result.result.right ? "checkmark.circle.fill" : "arrow.uturn.backward.circle.fill"
    }
}

/// Where the positions come from: the player's own mistakes, or other
/// people's games. Shows what practice is narrowed to instead, when it is.
struct PracticeSourcePicker: View {
    let model: PracticeModel
    @Environment(\.chessTheme) private var theme

    var body: some View {
        if let finding = model.finding {
            VStack(alignment: .leading, spacing: 8) {
                CardLabel("Working on", symbol: "target")
                Text(finding.title)
                    .font(theme.titleFont(.headline))
                    .fixedSize(horizontal: false, vertical: true)
                Button("Practice everything") { model.clearFinding() }
                    .font(.subheadline.weight(.semibold))
                    .buttonStyle(.plain)
                    .foregroundStyle(theme.accent)
            }
        } else if let own = model.own {
            VStack(alignment: .leading, spacing: 8) {
                Picker("Positions from", selection: Binding(get: { model.source }, set: { model.choose($0) })) {
                    Text("Your mistakes").tag(PracticeSource.ownMistakes)
                    Text("Other games").tag(PracticeSource.otherGames)
                }
                .pickerStyle(.segmented)
                .labelsHidden()
                Text(words(own.counts()))
                    .font(.footnote)
                    .foregroundStyle(.secondary)
                    .fixedSize(horizontal: false, vertical: true)
            }
        }
    }

    private func words(_ c: OwnCounts) -> String {
        guard c.ready + c.waiting + c.learned > 0 else {
            return "Positions you get wrong in your own games come back here a few days later."
        }
        var parts = ["From your games: \(OwnWords.ready(c).lowercased())"]
        if c.ready > 0, c.waiting > 0 { parts.append("\(c.waiting) coming back later") }
        if c.learned > 0 { parts.append("\(c.learned) learned") }
        return parts.joined(separator: ", ") + "."
    }
}

/// None of the player's own positions is due: when the next one is, or how
/// to get some.
struct PracticeCaughtUp: View {
    @Bindable var model: PracticeModel
    @Environment(\.chessTheme) private var theme

    var body: some View {
        let counts = model.own?.counts()
        VStack(alignment: .leading, spacing: 16) {
            VStack(alignment: .leading, spacing: 12) {
                Text(title(counts))
                    .font(theme.titleFont(.title))
                    .fixedSize(horizontal: false, vertical: true)
                CoachSays { Text(words(counts)) }
                PracticeSourcePicker(model: model)
                Button {
                    model.playOtherGames()
                } label: {
                    Label("Practice from other games", systemImage: "play.fill")
                }
                .buttonStyle(.chunky)
                if let counts, counts.waiting > 0 {
                    Button {
                        model.pickNext(early: true)
                    } label: {
                        Label("Try one of yours early", systemImage: "arrow.uturn.backward")
                    }
                    .buttonStyle(.chunkyQuiet)
                }
            }
            .card()
            if let lookThrough = model.lookThrough {
                LookThroughCard(model: lookThrough)
            }
        }
        .frame(maxWidth: 640)
        .frame(minWidth: 0, maxWidth: .infinity)
    }

    private func title(_ c: OwnCounts?) -> String {
        guard let c, c.ready + c.waiting + c.learned > 0 else { return "Nothing from your games yet" }
        return "You're caught up"
    }

    private func words(_ c: OwnCounts?) -> String {
        guard let c, c.ready + c.waiting + c.learned > 0 else {
            return "When a move costs you a piece or more in a game, I keep the position and bring it back a couple of days later, until you get it right."
        }
        if c.ready > 0 { return "More positions from your games are ready." }
        guard let next = c.next else { return "You've learned every position from your games so far." }
        return "The next position from your games comes back \(OwnWords.back(next)). Leaving a few days is what makes it stick."
    }
}

/// "Your move": the position to play, who you are, how long, and how hard.
struct PracticeStartCard: View {
    @Bindable var model: PracticeModel
    @Environment(\.chessTheme) private var theme

    var body: some View {
        VStack(spacing: 16) {
            #if os(macOS)
            HStack(alignment: .top, spacing: 20) {
                preview.frame(minWidth: 360, idealWidth: 480, maxWidth: 520)
                VStack(spacing: 16) {
                    words
                    controls
                }
                .frame(minWidth: 280, maxWidth: 400)
            }
            #else
            words
            preview
            controls
            #endif
        }
        .frame(maxWidth: 1000)
        .frame(maxWidth: .infinity)
    }

    private var words: some View {
        VStack(alignment: .leading, spacing: 12) {
            PracticeSourcePicker(model: model)
            HStack(alignment: .firstTextBaseline) {
                Text("Your move")
                    .font(theme.titleFont(.largeTitle))
                Spacer()
                if let level = model.levelWords {
                    Label("Your level: \(level)", systemImage: "chart.line.uptrend.xyaxis")
                        .font(.footnote.weight(.semibold))
                        .foregroundStyle(.secondary)
                        .labelStyle(.titleOnly)
                }
            }
            if let p = model.pick?.position {
                CoachSays {
                    Text(intro(p))
                }
                if let words = model.positionWords {
                    Label(words, systemImage: "tag")
                        .font(.subheadline.weight(.semibold))
                        .foregroundStyle(.secondary)
                }
            }
        }
        .card()
    }

    private func intro(_ p: PracticePosition) -> String {
        if let mistake = model.mistake { return OwnWords.intro(mistake) }
        let side = p.side == .white ? "White" : "Black"
        return "From a real game. You're \(side) and it's your move. Play on against the bot. Once something happens and the position settles, we'll look at your moves together."
    }

    @ViewBuilder
    private var preview: some View {
        if let p = model.pick?.position {
            VStack(spacing: 10) {
                MiniBoard(
                    fen: p.fen,
                    flipped: p.side == .black,
                    lastMove: lastMove(p)
                )
                .aspectRatio(1, contentMode: .fit)
            }
            .card(padding: 14)
            .accessibilityLabel("The position you'll play")
        }
    }

    private func lastMove(_ p: PracticePosition) -> MoveSquares? {
        guard let before = p.leadInFen, let m = p.leadIn.first,
              let step = try? playLine(fen: before, moves: [m]).first
        else { return nil }
        return MoveSquares(uci: step.uci)
    }

    private var controls: some View {
        VStack(alignment: .leading, spacing: 14) {
            if model.mistake == nil { howHard }
            Button {
                model.begin()
            } label: {
                if model.isStartingEngine {
                    Label("Getting the bot ready…", systemImage: "hourglass")
                } else {
                    Label("Play it", systemImage: "play.fill")
                }
            }
            .buttonStyle(.chunky)
            .disabled(model.isStartingEngine)
            if let problem = model.engineProblem {
                Label(problem, systemImage: "exclamationmark.triangle")
                    .font(.footnote)
                    .foregroundStyle(.red)
                    .fixedSize(horizontal: false, vertical: true)
            }
            Button {
                model.pickNext()
            } label: {
                Label("Another position", systemImage: "arrow.triangle.2.circlepath")
            }
            .buttonStyle(.chunkyQuiet)
        }
        .card()
    }

    /// How hard other people's positions are. One of the player's own is as
    /// hard as their game made it.
    private var howHard: some View {
        VStack(alignment: .leading, spacing: 14) {
            Text("How hard?")
                .font(.system(.caption, design: theme.titleDesign, weight: .heavy))
                .foregroundStyle(.secondary)
                .textCase(.uppercase)
            Picker("How hard", selection: Binding(get: { model.difficulty }, set: { model.choose($0) })) {
                ForEach(PracticeDifficulty.allCases, id: \.self) { d in
                    Text(d.name).tag(d)
                }
            }
            .pickerStyle(.segmented)
            .labelsHidden()
            Text(difficultyWords)
                .font(.footnote)
                .foregroundStyle(.secondary)
                .fixedSize(horizontal: false, vertical: true)
        }
    }

    private var difficultyWords: String {
        switch model.difficulty {
        case .easier: "Simpler positions and a gentler bot."
        case .rightForYou: "Positions around your level, and a bot a little better than you."
        case .harder: "Trickier positions and a stronger bot."
        }
    }
}
