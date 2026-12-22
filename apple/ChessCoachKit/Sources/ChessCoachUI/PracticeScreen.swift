import SwiftUI
import ChessCoachKit

/// Practice: a position from a real game, "your move", a few moves against
/// the bot, then what went right and wrong. Works pushed in a
/// NavigationStack on iPhone and as a detail pane on the Mac.
public struct PracticeScreen: View {
    @Bindable var model: PracticeModel
    @Environment(\.chessTheme) private var theme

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
                        StretchView(model: stretch, continueTitle: "Next position") { model.next() }
                    }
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

    private var difficultyWords: String {
        switch model.difficulty {
        case .easier: "Simpler positions and a gentler bot."
        case .rightForYou: "Positions around your level, and a bot a little better than you."
        case .harder: "Trickier positions and a stronger bot."
        }
    }
}
