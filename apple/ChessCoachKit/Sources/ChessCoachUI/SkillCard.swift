import SwiftUI
import ChessCoachKit

/// "Your level": the rating the coach estimates from the games reviewed, and
/// the area to work on first.
struct SkillCard: View {
    let skill: SkillStore
    @Environment(\.chessTheme) private var theme

    var body: some View {
        let s = skill.summary
        VStack(alignment: .leading, spacing: 10) {
            Text("Your level")
                .font(.system(.caption, design: theme.titleDesign, weight: .heavy))
                .foregroundStyle(.secondary)
                .textCase(.uppercase)
            HStack(alignment: .firstTextBaseline, spacing: 8) {
                Text(s.overall.atLeast ? "\(s.overall.rating)+" : "\(s.overall.rating)")
                    .font(theme.titleFont(.largeTitle))
                    .foregroundStyle(theme.accent)
                    .accessibilityLabel(skill.levelWords)
                Text(rangeWords(s))
                    .font(.subheadline)
                    .foregroundStyle(.secondary)
            }
            if let weakest = s.areas.first(where: { $0.standing == .needsWork }) {
                Label("Work on: \(weakest.area.name.lowercased())", systemImage: "target")
                    .font(.subheadline.weight(.semibold))
            } else if let strong = s.areas.first(where: { $0.standing == .strength }) {
                Label("Strongest: \(strong.area.name.lowercased())", systemImage: "star.fill")
                    .font(.subheadline.weight(.semibold))
            }
            Text(basis(s))
                .font(.footnote)
                .foregroundStyle(.secondary)
        }
        .accessibilityElement(children: .combine)
    }

    private func rangeWords(_ s: SkillSummary) -> String {
        if s.overall.atLeast { return "Games against a strong bot will show how much more" }
        return "likely \(s.overall.low) to \(s.overall.high)"
    }

    private func basis(_ s: SkillSummary) -> String {
        var played: [String] = []
        if s.games > 0 { played.append(s.games == 1 ? "1 game reviewed" : "\(s.games) games reviewed") }
        if s.practice > 0 { played.append(s.practice == 1 ? "1 practice" : "\(s.practice) practices") }
        let what = played.joined(separator: " and ")
        let start: String? = s.seedRating.map { seed in
            s.seedSource == LevelChoice.source ? "the \(seed) you set" : "the \(seed) rating you gave"
        }
        switch (what.isEmpty, start) {
        case (true, let start?): return "From \(start). Games and practice will sharpen it."
        case (false, let start?): return "Starting from \(start), then \(what)."
        default: return "From \(what). Reviews are pitched at this level."
        }
    }
}
