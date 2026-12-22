import SwiftUI
import ChessCoachKit

/// How the player is doing: their level over time, big mistakes a game, and
/// what keeps costing them, each with practice for it. Push it inside a
/// `NavigationStack`. See docs/OWN_GAMES.md.
public struct ProgressScreen: View {
    let skill: SkillStore
    let own: OwnGamesStore
    let lookThrough: LookThroughModel
    let onPractise: (Finding) -> Void
    @Environment(\.chessTheme) private var theme

    /// Patterns shown: more than a few is nothing to work on.
    static let findingsShown = 3

    public init(
        skill: SkillStore, own: OwnGamesStore, lookThrough: LookThroughModel, onPractise: @escaping (Finding) -> Void
    ) {
        self.skill = skill
        self.own = own
        self.lookThrough = lookThrough
        self.onPractise = onPractise
    }

    public var body: some View {
        ScrollView {
            ProgressContent(skill: skill, own: own, lookThrough: lookThrough, onPractise: onPractise)
                .padding()
        }
        .themedScreen(theme)
        .navigationTitle("How you're doing")
        #if os(iOS)
        .navigationBarTitleDisplayMode(.inline)
        #endif
        .task { await lookThrough.refresh() }
    }
}

/// The screen's cards, without its comings and goings (screenshots use it
/// as it is).
struct ProgressContent: View {
    let skill: SkillStore
    let own: OwnGamesStore
    let lookThrough: LookThroughModel
    let onPractise: (Finding) -> Void
    @Environment(\.chessTheme) private var theme

    var body: some View {
        let report = own.report
        VStack(alignment: .leading, spacing: 16) {
            LookThroughCard(model: lookThrough)
            LevelOverTimeCard(skill: skill)
            if report.games > 0 {
                RecentGamesCard(report: report)
            }
            Text("What keeps costing you")
                .font(theme.titleFont(.title2))
                .padding(.top, 4)
            findings(report)
        }
        .frame(maxWidth: 680)
        .frame(minWidth: 0, maxWidth: .infinity)
    }

    @ViewBuilder
    private func findings(_ report: GamesReport) -> some View {
        if report.findings.isEmpty {
            CoachSays {
                Text(report.games < 3
                     ? "Once we've looked at a few of your games together, I'll tell you what keeps coming up."
                     : "Nothing keeps going wrong in your last \(report.games) games. Nice!")
                    .font(.subheadline)
            }
        } else {
            ForEach(Array(report.findings.prefix(ProgressScreen.findingsShown)), id: \.kind) { finding in
                FindingCard(finding: finding, counts: own.counts(for: finding.kind)) { onPractise(finding) }
            }
        }
    }
}

/// One thing that keeps costing the player, and practice for it.
struct FindingCard: View {
    let finding: Finding
    let counts: OwnCounts
    let practise: () -> Void
    @Environment(\.chessTheme) private var theme

    var body: some View {
        VStack(alignment: .leading, spacing: 10) {
            Text(finding.title)
                .font(theme.titleFont(.headline))
                .fixedSize(horizontal: false, vertical: true)
            Text(finding.detail)
                .font(.subheadline)
                .fixedSize(horizontal: false, vertical: true)
            Label(finding.tip, systemImage: "lightbulb.fill")
                .font(.subheadline)
                .foregroundStyle(.secondary)
                .fixedSize(horizontal: false, vertical: true)
            Button(action: practise) {
                Label(practiceWords, systemImage: CoachSection.practice.systemImage)
            }
            .buttonStyle(.chunkyQuiet)
        }
        .card()
    }

    private var practiceWords: String {
        switch counts.ready + counts.waiting {
        case 0: "Practice this"
        case 1: "Try the one from your games"
        case let n: "Try the \(n) from your games"
        }
    }
}

/// The last games' results and big mistakes a game, lately and before.
struct RecentGamesCard: View {
    let report: GamesReport
    @Environment(\.chessTheme) private var theme

    var body: some View {
        VStack(alignment: .leading, spacing: 12) {
            CardLabel(report.games == 1 ? "Your last game" : "Your last \(report.games) games", symbol: "list.bullet")
            Text(results)
                .font(theme.titleFont(.headline))
            if report.games >= 3 {
                HStack(alignment: .top, spacing: 12) {
                    if let before = report.blundersBefore {
                        rate("The \(before.games) before", before.perGame)
                    }
                    rate(report.blundersBefore == nil ? "Big mistakes a game" : "Last \(report.blunders.games) games", report.blunders.perGame)
                }
                Text(words)
                    .font(.subheadline)
                    .foregroundStyle(.secondary)
                    .fixedSize(horizontal: false, vertical: true)
            }
        }
        .card()
    }

    private var results: String {
        var parts = ["\(report.wins) won", "\(report.losses) lost"]
        if report.draws > 0 { parts.append("\(report.draws) drawn") }
        return parts.joined(separator: ", ")
    }

    private var words: String {
        guard let before = report.blundersBefore else {
            return "A big mistake gives away a piece or more, or a checkmate."
        }
        let change = report.blunders.perGame - before.perGame
        let how = abs(change) < 0.3 ? "about the same as before" : change < 0 ? "fewer than before" : "more than before"
        return "Big mistakes a game: \(how). A big mistake gives away a piece or more, or a checkmate."
    }

    private func rate(_ label: String, _ value: Float) -> some View {
        VStack(alignment: .leading, spacing: 2) {
            Text(label)
                .font(.system(.caption2, design: theme.titleDesign, weight: .heavy))
                .foregroundStyle(.secondary)
                .textCase(.uppercase)
            Text(value.formatted(.number.precision(.fractionLength(1))))
                .font(theme.titleFont(.title2))
        }
        .padding(.horizontal, 12)
        .padding(.vertical, 8)
        .frame(maxWidth: .infinity, alignment: .leading)
        .background(theme.inset, in: RoundedRectangle(cornerRadius: theme.cornerRadius * 0.6, style: .continuous))
        .accessibilityElement(children: .combine)
    }
}

/// The level now, how it moved, and the line it took.
struct LevelOverTimeCard: View {
    let skill: SkillStore
    /// The point under the finger or the mouse.
    @State private var picked: Int?
    @Environment(\.chessTheme) private var theme

    var body: some View {
        let points = skill.levelHistory()
        VStack(alignment: .leading, spacing: 10) {
            CardLabel("Your level over time", symbol: "chart.line.uptrend.xyaxis")
            if skill.hasEvidence {
                let shown = picked.flatMap { points.indices.contains($0) ? points[$0] : nil }
                let estimate = shown?.estimate ?? skill.summary.overall
                HStack(alignment: .firstTextBaseline, spacing: 8) {
                    Text(estimate.atLeast ? "\(estimate.rating)+" : "\(estimate.rating)")
                        .font(theme.titleFont(.largeTitle))
                        .foregroundStyle(theme.accent)
                        .monospacedDigit()
                    Text(shown.map { PlayWords.date($0.at) } ?? "now")
                        .font(.subheadline)
                        .foregroundStyle(.secondary)
                }
                Text(skill.levelChangeWords())
                    .font(.subheadline.weight(.semibold))
                    .fixedSize(horizontal: false, vertical: true)
                if points.count >= 3 {
                    LevelChart(points: points, picked: $picked)
                    Text("By the day you played. The shaded band is how sure I am: the more games, the narrower it gets.")
                        .font(.footnote)
                        .foregroundStyle(.secondary)
                        .fixedSize(horizontal: false, vertical: true)
                }
            } else {
                Text("Play or import some games and your level shows up here, with how it moves.")
                    .font(.subheadline)
                    .foregroundStyle(.secondary)
                    .fixedSize(horizontal: false, vertical: true)
            }
        }
        .card()
    }
}

/// The level as a line over days, with its likely range shaded behind it.
/// Drag along it (or move the mouse) to read a day.
struct LevelChart: View {
    let points: [LevelPoint]
    @Binding var picked: Int?
    /// Lets go of the day by itself when the drag ends or is taken over by
    /// the scrolling.
    @GestureState private var dragging = false
    @Environment(\.chessTheme) private var theme

    private static let height: CGFloat = 150
    /// Room for the ratings beside the lines.
    private static let gutter: CGFloat = 40

    var body: some View {
        let scale = LevelScale(points: points)
        VStack(spacing: 4) {
            GeometryReader { proxy in
                let size = CGSize(width: max(proxy.size.width - Self.gutter, 1), height: proxy.size.height)
                let line = points.map { scale.place($0.at, Double($0.estimate.rating), in: size) }
                ZStack(alignment: .topLeading) {
                    ForEach(scale.marks, id: \.self) { mark in
                        let y = scale.y(Double(mark), in: size)
                        Path { p in
                            p.move(to: CGPoint(x: 0, y: y))
                            p.addLine(to: CGPoint(x: size.width, y: y))
                        }
                        .stroke(Color.gray.opacity(0.25), lineWidth: 1)
                        Text("\(mark)")
                            .font(.caption2)
                            .monospacedDigit()
                            .foregroundStyle(.secondary)
                            .frame(width: Self.gutter - 6, alignment: .trailing)
                            .position(x: size.width + Self.gutter / 2 + 3, y: y)
                    }
                    band(scale, size)
                        .fill(theme.accent.opacity(0.14))
                    Path { p in p.addLines(line) }
                        .stroke(theme.accent, style: StrokeStyle(lineWidth: 2.5, lineCap: .round, lineJoin: .round))
                    if let at = picked ?? line.indices.last, line.indices.contains(at) {
                        if picked != nil {
                            Path { p in
                                p.move(to: CGPoint(x: line[at].x, y: 0))
                                p.addLine(to: CGPoint(x: line[at].x, y: size.height))
                            }
                            .stroke(theme.accent.opacity(0.5), lineWidth: 1.5)
                        }
                        Circle()
                            .fill(theme.accent)
                            .overlay(Circle().stroke(theme.card, lineWidth: 2))
                            .frame(width: 12, height: 12)
                            .position(line[at])
                    }
                }
                .contentShape(Rectangle())
                .gesture(
                    DragGesture(minimumDistance: 8)
                        .updating($dragging) { _, state, _ in state = true }
                        .onChanged { drag in picked = nearest(drag.location.x, line) }
                )
                .onChange(of: dragging) { _, on in
                    if !on { picked = nil }
                }
                .onContinuousHover { phase in
                    if case .active(let location) = phase { picked = nearest(location.x, line) } else { picked = nil }
                }
            }
            .frame(height: Self.height)
            HStack {
                Text(points.first.map { PlayWords.date($0.at) } ?? "")
                Spacer()
                Text(points.last.map { PlayWords.date($0.at) } ?? "")
            }
            .font(.caption2)
            .foregroundStyle(.secondary)
            .padding(.trailing, Self.gutter)
        }
        .accessibilityElement(children: .ignore)
        .accessibilityLabel("Chart of your level over time")
        .accessibilityValue(spoken)
        .accessibilityAdjustableAction { direction in
            let now = picked ?? points.count - 1
            switch direction {
            case .increment: picked = min(now + 1, points.count - 1)
            case .decrement: picked = max(now - 1, 0)
            @unknown default: break
            }
        }
    }

    private var spoken: String {
        guard let p = picked.flatMap({ points.indices.contains($0) ? points[$0] : nil }) ?? points.last else { return "" }
        return "\(PlayWords.date(p.at)): about \(p.estimate.rating)"
    }

    private func band(_ scale: LevelScale, _ size: CGSize) -> Path {
        Path { p in
            p.addLines(
                points.map { scale.place($0.at, Double($0.estimate.high), in: size) }
                    + points.reversed().map { scale.place($0.at, Double($0.estimate.low), in: size) }
            )
            p.closeSubpath()
        }
    }

    private func nearest(_ x: CGFloat, _ line: [CGPoint]) -> Int? {
        line.indices.min { abs(line[$0].x - x) < abs(line[$1].x - x) }
    }
}

/// Where days and ratings go on the level chart: the ratings shown run to
/// round numbers around the band, with a few lines across.
struct LevelScale {
    let from: Double
    let to: Double
    let low: Double
    let high: Double
    let marks: [Int]

    init(points: [LevelPoint]) {
        from = Double(points.first?.at ?? 0)
        to = max(Double(points.last?.at ?? 1), from + 1)
        let lowest = Double(points.map(\.estimate.low).min() ?? 400)
        let highest = Double(points.map(\.estimate.high).max() ?? 1000)
        let step = highest - lowest > 900 ? 400.0 : highest - lowest > 400 ? 200.0 : 100.0
        low = (lowest / step).rounded(.down) * step
        high = max((highest / step).rounded(.up) * step, low + step)
        marks = Array(stride(from: Int(low), through: Int(high), by: Int(step)))
    }

    func y(_ rating: Double, in size: CGSize) -> CGFloat {
        size.height * CGFloat(1 - (rating - low) / (high - low))
    }

    func place(_ at: UInt64, _ rating: Double, in size: CGSize) -> CGPoint {
        CGPoint(x: size.width * CGFloat((Double(at) - from) / (to - from)), y: y(rating, in: size))
    }
}

/// Offers to look through games that haven't been reviewed, and shows how
/// far that is. Nothing when every game has been looked at.
struct LookThroughCard: View {
    let model: LookThroughModel
    @Environment(\.chessTheme) private var theme

    var body: some View {
        if model.isRunning || model.waiting > 0 || failure != nil {
            VStack(alignment: .leading, spacing: 12) {
                CoachSays {
                    VStack(alignment: .leading, spacing: 6) {
                        Text(title).font(theme.titleFont(.headline))
                        Text(words)
                            .font(.subheadline)
                            .foregroundStyle(.secondary)
                    }
                }
                if model.isRunning {
                    ProgressView(value: fraction)
                    Button("Stop") { model.stop() }
                        .buttonStyle(.chunkyQuiet)
                } else {
                    if let failure {
                        Label(failure, systemImage: "exclamationmark.triangle")
                            .font(.footnote)
                            .foregroundStyle(.red)
                            .fixedSize(horizontal: false, vertical: true)
                    }
                    Button {
                        model.start()
                    } label: {
                        Label(
                            model.nextCount == 1 ? "Look through it" : "Look through \(model.nextCount) games",
                            systemImage: "sparkle.magnifyingglass"
                        )
                    }
                    .buttonStyle(.chunky)
                }
            }
            .card()
        }
    }

    private var failure: String? {
        if case .failed(let message) = model.phase { return message }
        return nil
    }

    private var title: String {
        switch model.phase {
        case .looking(let number, let count, _): "Looking at game \(number) of \(count)"
        case .startingEngine: "Getting the coach ready…"
        default: model.waiting == 1 ? "1 game to look through" : "\(model.waiting) games to look through"
        }
    }

    private var words: String {
        if model.isRunning {
            return "Keep the app open. I'll wait while you're playing, and what I find shows up as I go."
        }
        return "I'll find what went wrong, newest games first. The positions come back in Practice, and the games count toward your level."
    }

    private var fraction: Double {
        guard case .looking(let number, let count, let progress) = model.phase, count > 0 else { return 0 }
        return (Double(number - 1) + progress) / Double(count)
    }
}
