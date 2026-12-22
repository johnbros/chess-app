import SwiftUI
import ChessCoachKit

/// The set of real positions at the end of a Learn unit: a start card, each
/// position played out against the bot like Practice with the lesson's idea
/// shown once it's over, then how each lesson stands. See
/// docs/UNIT_PRACTICE.md.
public struct UnitPracticeScreen: View {
    @Bindable var model: UnitPracticeModel
    var onDone: (() -> Void)?
    @Environment(\.chessTheme) private var theme

    public init(model: UnitPracticeModel, onDone: (() -> Void)? = nil) {
        self.model = model
        self.onDone = onDone
    }

    public var body: some View {
        ScrollView {
            UnitPracticeContent(model: model, onDone: onDone)
                .padding()
        }
        .boardScroll()
        .themedScreen(theme)
        .navigationTitle("Practice: \(model.unit.title)")
        #if os(iOS)
        .navigationBarTitleDisplayMode(.inline)
        #endif
        .onAppear { model.resume() }
        .onDisappear { model.pause() }
    }
}

/// The screen's content for each stage, without its comings and goings
/// (screenshots use it as it is).
struct UnitPracticeContent: View {
    @Bindable var model: UnitPracticeModel
    var onDone: (() -> Void)?

    var body: some View {
        Group {
            switch model.stage {
            case .intro:
                UnitPracticeIntro(model: model)
            case .playing:
                playing
            case .summary:
                UnitPracticeSummaryView(model: model, onDone: onDone)
            case .empty:
                ContentUnavailableView(
                    "Nothing to practise yet",
                    systemImage: "square.grid.3x3",
                    description: Text("This unit has no practice positions yet.")
                )
            }
        }
    }

    @ViewBuilder
    private var playing: some View {
        if let stretch = model.stretch {
            VStack(spacing: 16) {
                if stretch.stage == .done, let result = model.currentResult {
                    UnitIdeaCard(result: result, progress: model.progressWords)
                        .frame(maxWidth: 1000)
                        .frame(maxWidth: .infinity)
                }
                StretchView(
                    model: stretch,
                    prompt: "\(model.progressWords). \(model.prompt)",
                    continueTitle: model.continueTitle
                ) {
                    model.next()
                }
            }
        }
    }
}

/// What the set is, and where the unit's lessons stand.
struct UnitPracticeIntro: View {
    @Bindable var model: UnitPracticeModel
    @Environment(\.chessTheme) private var theme

    var body: some View {
        VStack(spacing: 16) {
            VStack(alignment: .leading, spacing: 12) {
                Text("Put it into practice")
                    .font(theme.titleFont(.largeTitle))
                CoachSays {
                    Text(intro)
                }
            }
            .card()
            UnitLessonsCard(summary: model.summary, words: model.words(for:))
            VStack(alignment: .leading, spacing: 12) {
                Button {
                    model.begin()
                } label: {
                    if model.isStartingEngine {
                        Label("Getting the bot ready…", systemImage: "hourglass")
                    } else {
                        Label("Start the \(model.count) positions", systemImage: "play.fill")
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
            }
            .card()
        }
        .frame(maxWidth: 640)
        .frame(maxWidth: .infinity)
    }

    private var intro: String {
        let before = model.unit.number > 1 ? ", with one or two from the unit before" : ""
        return "\(model.count) positions where this unit's ideas come up, mixed together\(before). Play each one out against the bot, like Practice. Some have a tempting idea that doesn't work. A strong move that isn't the lesson's idea still counts."
    }
}

/// After a position: whether the player found the lesson's idea.
struct UnitIdeaCard: View {
    let result: UnitPracticeResult
    let progress: String
    @Environment(\.chessTheme) private var theme

    var body: some View {
        VStack(alignment: .leading, spacing: 10) {
            HStack(alignment: .firstTextBaseline) {
                Label(result.headline, systemImage: symbol)
                    .font(theme.titleFont(.title3))
                    .foregroundStyle(tint)
                Spacer()
                Text(progress)
                    .font(.footnote.weight(.semibold))
                    .foregroundStyle(.secondary)
            }
            CardLabel(result.position.lessonTitle, symbol: "book.closed")
            Text(result.words)
                .fixedSize(horizontal: false, vertical: true)
        }
        .frame(maxWidth: .infinity, alignment: .leading)
        .card()
    }

    private var symbol: String {
        switch result.outcome {
        case .foundIdea: "checkmark.seal.fill"
        case .otherStrong: "hand.thumbsup.fill"
        case .fellForTrap: "exclamationmark.triangle.fill"
        case .missed, nil: "arrow.uturn.backward.circle.fill"
        }
    }

    private var tint: Color {
        switch result.outcome {
        case .foundIdea, .otherStrong: .green
        case .fellForTrap: .orange
        case .missed, nil: theme.accent
        }
    }
}

/// How each lesson's idea is going in practice: mastered, how often it was
/// found, and whether a missed position is waiting. Which lessons are done
/// is Learn's to say, so the card's title says this is about practice.
struct UnitLessonsCard: View {
    let summary: UnitPracticeSummary
    let words: @MainActor (UnitLessonStanding) -> String
    @Environment(\.chessTheme) private var theme

    var body: some View {
        VStack(alignment: .leading, spacing: 10) {
            HStack {
                CardLabel("In practice", symbol: "checklist")
                Spacer()
                Text("\(summary.mastered) of \(summary.lessons.count) mastered")
                    .font(.footnote.weight(.semibold))
                    .foregroundStyle(.secondary)
            }
            ForEach(summary.lessons, id: \.lesson) { l in
                HStack(alignment: .firstTextBaseline, spacing: 10) {
                    Image(systemName: l.mastered ? "checkmark.seal.fill" : l.found > 0 ? "circle.lefthalf.filled" : "circle")
                        .foregroundStyle(l.mastered ? .green : theme.accent)
                        .frame(width: 22)
                    VStack(alignment: .leading, spacing: 2) {
                        Text(l.title)
                        Text(words(l))
                            .font(.footnote)
                            .foregroundStyle(.secondary)
                    }
                    Spacer(minLength: 0)
                }
            }
            Text("A lesson counts as mastered once you've found its idea in 3 different positions, the last two in a row.")
                .font(.footnote)
                .foregroundStyle(.secondary)
                .fixedSize(horizontal: false, vertical: true)
        }
        .card()
    }
}

/// The end of a set: how each position went and where the lessons stand.
struct UnitPracticeSummaryView: View {
    @Bindable var model: UnitPracticeModel
    var onDone: (() -> Void)?
    @Environment(\.chessTheme) private var theme

    var body: some View {
        VStack(spacing: 16) {
            VStack(alignment: .leading, spacing: 12) {
                Text(model.scoreWords)
                    .font(theme.titleFont(.title))
                CoachSays {
                    Text(coachWords)
                }
                ForEach(model.results) { r in
                    HStack(alignment: .firstTextBaseline, spacing: 10) {
                        Image(systemName: symbol(r))
                            .foregroundStyle(r.outcome == .foundIdea || r.outcome == .otherStrong ? .green : .orange)
                            .frame(width: 22)
                        VStack(alignment: .leading, spacing: 2) {
                            Text(r.position.lessonTitle).font(.body.weight(.semibold))
                            Text(r.firstMove.isEmpty ? r.headline : "\(r.headline): you played \(r.firstMove)")
                                .font(.footnote)
                                .foregroundStyle(.secondary)
                        }
                        Spacer()
                    }
                }
            }
            .card()
            UnitLessonsCard(summary: model.summary, words: model.words(for:))
            VStack(spacing: 10) {
                Button {
                    model.newSet()
                    model.begin()
                } label: {
                    Label("Another set", systemImage: "arrow.triangle.2.circlepath")
                }
                .buttonStyle(.chunky)
                if let onDone {
                    Button(action: onDone) {
                        Label("Back to Learn", systemImage: "book")
                    }
                    .buttonStyle(.chunkyQuiet)
                }
            }
            .card()
        }
        .frame(maxWidth: 640)
        .frame(maxWidth: .infinity)
    }

    private var coachWords: String {
        let missed = model.results.filter { $0.outcome == .missed || $0.outcome == .fellForTrap }.count
        if missed == 0 { return "Every idea found or matched. Nicely done." }
        let them = missed == 1 ? "The one you missed comes" : "The \(missed) you missed come"
        return "\(them) back in a later set, so the idea has time to stick."
    }

    private func symbol(_ r: UnitPracticeResult) -> String {
        switch r.outcome {
        case .foundIdea: "checkmark.seal.fill"
        case .otherStrong: "hand.thumbsup.fill"
        case .fellForTrap: "exclamationmark.triangle.fill"
        case .missed, nil: "arrow.uturn.backward.circle.fill"
        }
    }
}
