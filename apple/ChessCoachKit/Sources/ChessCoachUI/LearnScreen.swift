import SwiftUI
import ChessCoachKit

/// The Learn path: the lesson to take next on top, with why, then every
/// unit in the order the player's skill profile puts them, with progress.
/// Picking a lesson opens it (`LessonScreen`) where they left off.
///
/// Put it in a NavigationStack (on a Mac, the detail column's own stack):
/// lessons are pushed onto it. `playOut` builds the screen for a lesson's
/// "play it out" step; `init(model:)` plays it against the bot
/// (`LessonPlayOutView`). See `LessonScreen`.
public struct LearnScreen<PlayOut: View>: View {
    @Bindable var model: LearnModel
    let playOut: PlayOutBuilder<PlayOut>?
    @State private var open: LessonRoute?
    @AppStorage(ChessSettings.notationKey) private var showsNotation = false
    @Environment(\.chessTheme) private var theme

    public init(
        model: LearnModel,
        @ViewBuilder playOut: @escaping @MainActor (_ step: PlayOutStep, _ done: @escaping () -> Void) -> PlayOut
    ) {
        self.model = model
        self.playOut = playOut
    }

    public var body: some View {
        ScrollView {
            LazyVStack(alignment: .leading, spacing: 16) {
                LearnHeader(model: model)
                if let next = model.suggested {
                    SuggestedLessonCard(next: next, total: next.lesson.steps.count) {
                        open = LessonRoute(id: next.lesson.id, step: next.step)
                    }
                } else {
                    AllDoneCard()
                }
                Text("The path")
                    .font(theme.titleFont(.title3))
                    .padding(.top, 6)
                ForEach(model.orderedUnits) { unit in
                    UnitCard(model: model, unit: unit, suggestedID: model.suggested?.lesson.id) { lesson in
                        open = LessonRoute(id: lesson.id, step: nil)
                    }
                }
            }
            .padding(.horizontal, 16)
            .padding(.vertical, 12)
            .frame(maxWidth: 720)
            .frame(maxWidth: .infinity)
        }
        .themedScreen(theme)
        .navigationTitle("Learn")
        .navigationDestination(item: $open) { route in
            LessonDestination(learn: model, route: route, playOut: playOut)
        }
        .onChange(of: showsNotation, initial: true) { model.usesNotation = showsNotation }
        .onChange(of: model.requestedLesson, initial: true) {
            guard let request = model.requestedLesson else { return }
            model.requestedLesson = nil
            open = LessonRoute(id: request.id, step: request.step)
        }
    }
}

extension LearnScreen where PlayOut == LessonPlayOutView {
    /// The path, with lessons' play-it-out steps played against the bot
    /// (`LessonPlayOutView`) on the app's shared engine. What the app uses.
    public init(model: LearnModel) {
        self.model = model
        self.playOut = nil
    }
}

/// A lesson to open, and the step to open it at (nil: where they left it).
struct LessonRoute: Hashable, Identifiable {
    let id: String
    let step: Int?
}

/// Owns the lesson's model for as long as its screen is up. The model is
/// made once, when the screen first appears: this view's init runs again
/// every time the Learn screen redraws (and it redraws whenever progress is
/// saved), so making it there would start the lesson over each time.
struct LessonDestination<PlayOut: View>: View {
    let learn: LearnModel
    let route: LessonRoute
    let playOut: PlayOutBuilder<PlayOut>?
    @State private var model: LessonModel?
    @State private var missing = false

    var body: some View {
        Group {
            if let model {
                if let playOut {
                    LessonScreen(model: model, playOut: playOut)
                } else {
                    LessonScreen(model: model)
                }
            } else if missing {
                ContentUnavailableView("Lesson not found", systemImage: "book.closed")
            } else {
                Color.clear
            }
        }
        .onAppear {
            guard model == nil, !missing else { return }
            model = learn.lessonModel(for: route.id, step: route.step)
            missing = model == nil
        }
    }
}

// MARK: - Header

/// The coach, how far along the path they are, and their level, small.
struct LearnHeader: View {
    let model: LearnModel
    @Environment(\.chessTheme) private var theme

    var body: some View {
        HStack(spacing: 12) {
            CoachAvatar(size: 44)
            VStack(alignment: .leading, spacing: 3) {
                Text("\(model.progress.finishedCount) of \(model.totalLessons) lessons done")
                    .font(theme.titleFont(.headline, weight: .bold))
                Group {
                    if let level = model.levelWords {
                        Label("Your level: \(level)", systemImage: "chart.line.uptrend.xyaxis")
                    } else {
                        Label("Review a game and the path adapts to you", systemImage: "chart.line.uptrend.xyaxis")
                    }
                }
                .font(.footnote)
                .foregroundStyle(.secondary)
            }
            Spacer(minLength: 0)
        }
        .padding(.top, 4)
        .accessibilityElement(children: .combine)
    }
}

// MARK: - Suggested lesson

/// The lesson to take next, the one-line reason, and a big button.
struct SuggestedLessonCard: View {
    let next: SuggestedNext
    let total: Int
    let open: () -> Void
    @Environment(\.chessTheme) private var theme

    var body: some View {
        VStack(alignment: .leading, spacing: 12) {
            CardLabel(next.resumes ? "Continue" : "Up next", symbol: "sparkles")
            VStack(alignment: .leading, spacing: 4) {
                Text(next.lesson.title)
                    .font(theme.titleFont(.title2))
                    .fixedSize(horizontal: false, vertical: true)
                Text("Unit \(next.unit.number) · \(next.unit.title)")
                    .font(.subheadline)
                    .foregroundStyle(.secondary)
            }
            CoachSays { Text(next.reason) }
            if next.resumes {
                ProgressView(value: Double(next.step), total: Double(max(total, 1)))
                    .tint(theme.accent)
            }
            Button(action: open) {
                Label(next.resumes ? "Continue" : "Start lesson", systemImage: "play.fill")
            }
            .buttonStyle(.chunky)
        }
        .card()
    }
}

struct AllDoneCard: View {
    @Environment(\.chessTheme) private var theme

    var body: some View {
        HStack(spacing: 12) {
            Image(systemName: "trophy.fill").font(.title).foregroundStyle(theme.accent)
            VStack(alignment: .leading, spacing: 4) {
                Text("Every lesson done!").font(theme.titleFont(.title3))
                Text("Open any of them again to brush up.").font(.subheadline).foregroundStyle(.secondary)
            }
        }
        .card()
    }
}

// MARK: - Units

/// One unit: what it's for, how far along it is, and its lessons.
struct UnitCard: View {
    let model: LearnModel
    let unit: LearnUnit
    let suggestedID: String?
    let open: (LessonInfo) -> Void
    @State private var showsSummary = false
    @Environment(\.chessTheme) private var theme

    var body: some View {
        let done = model.finishedCount(in: unit)
        VStack(alignment: .leading, spacing: 12) {
            HStack(alignment: .firstTextBaseline) {
                CardLabel("Unit \(unit.number)")
                Spacer()
                if let badge {
                    Text(badge.text)
                        .font(.system(.caption2, design: theme.titleDesign, weight: .heavy))
                        .padding(.horizontal, 8)
                        .padding(.vertical, 4)
                        .foregroundStyle(badge.strong ? theme.onAccent : Color.secondary)
                        .background(badge.strong ? theme.accent : theme.inset, in: Capsule())
                }
            }
            Text(unit.title)
                .font(theme.titleFont(.title3))
                .fixedSize(horizontal: false, vertical: true)
            Text(unit.summary)
                .font(.subheadline)
                .foregroundStyle(.secondary)
                .lineLimit(showsSummary ? nil : 2)
                .fixedSize(horizontal: false, vertical: true)
                .onTapGesture { withAnimation { showsSummary.toggle() } }
            HStack(spacing: 10) {
                ProgressView(value: Double(done), total: Double(max(unit.lessons.count, 1)))
                    .tint(theme.accent)
                Text("\(done) of \(unit.lessons.count)")
                    .font(.system(.caption, design: theme.titleDesign, weight: .heavy))
                    .foregroundStyle(.secondary)
                    .monospacedDigit()
            }
            VStack(spacing: 0) {
                ForEach(Array(unit.lessons.enumerated()), id: \.element.id) { i, lesson in
                    if i > 0 { Divider().padding(.leading, 44) }
                    LessonRow(
                        number: i + 1,
                        lesson: lesson,
                        status: model.status(of: lesson),
                        isSuggested: lesson.id == suggestedID
                    ) { open(lesson) }
                }
            }
        }
        .card()
    }

    private var badge: (text: String, strong: Bool)? {
        guard let p = model.pathUnit(unit.id) else { return nil }
        if p.needsWork { return ("Your focus", true) }
        switch p.fit {
        case .now: return nil
        case .review: return ("Refresher", false)
        case .later: return ("For later", false)
        }
    }
}

/// A lesson in a unit's list, with where the player stands in it.
struct LessonRow: View {
    let number: Int
    let lesson: LessonInfo
    let status: LessonStatus
    let isSuggested: Bool
    let open: () -> Void
    @Environment(\.chessTheme) private var theme

    var body: some View {
        Button(action: open) {
            HStack(spacing: 12) {
                badge.frame(width: 32, height: 32)
                VStack(alignment: .leading, spacing: 2) {
                    Text(lesson.title)
                        .font(theme.titleFont(.subheadline, weight: .bold))
                        .foregroundStyle(.primary)
                        .multilineTextAlignment(.leading)
                        .fixedSize(horizontal: false, vertical: true)
                    if let detail {
                        Text(detail)
                            .font(.caption)
                            .foregroundStyle(isSuggested ? theme.accent : .secondary)
                    }
                }
                Spacer(minLength: 0)
                Image(systemName: "chevron.right")
                    .font(.footnote.weight(.heavy))
                    .foregroundStyle(theme.accent)
            }
            .padding(.vertical, 9)
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .accessibilityLabel("\(lesson.title), \(accessibilityStatus)")
    }

    private var detail: String? {
        switch status {
        case .finished: return "Done"
        case .inProgress(let step, let of): return "Step \(step + 1) of \(of)"
        case .notStarted: return isSuggested ? "Up next" : nil
        }
    }

    private var accessibilityStatus: String {
        switch status {
        case .finished: "done"
        case .inProgress(let step, let of): "step \(step + 1) of \(of)"
        case .notStarted: isSuggested ? "up next" : "not started"
        }
    }

    @ViewBuilder
    private var badge: some View {
        switch status {
        case .finished:
            Image(systemName: "checkmark")
                .font(.system(size: 14, weight: .black))
                .foregroundStyle(theme.onAccent)
                .frame(width: 30, height: 30)
                .background(theme.accent, in: Circle())
        case .inProgress(let step, let of):
            ZStack {
                Circle().stroke(theme.inset, lineWidth: 4)
                Circle()
                    .trim(from: 0, to: CGFloat(step) / CGFloat(max(of, 1)))
                    .stroke(theme.accent, style: StrokeStyle(lineWidth: 4, lineCap: .round))
                    .rotationEffect(.degrees(-90))
                Text("\(number)").font(.system(.caption, design: theme.titleDesign, weight: .heavy))
            }
            .frame(width: 28, height: 28)
        case .notStarted:
            Text("\(number)")
                .font(.system(.caption, design: theme.titleDesign, weight: .heavy))
                .foregroundStyle(isSuggested ? theme.accent : .secondary)
                .frame(width: 30, height: 30)
                .background(theme.inset, in: Circle())
                .overlay {
                    if isSuggested { Circle().strokeBorder(theme.accent, lineWidth: 2) }
                }
        }
    }
}
