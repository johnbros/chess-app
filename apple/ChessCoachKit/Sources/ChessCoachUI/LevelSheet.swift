import SwiftUI
import ChessCoachKit

/// "Set your level": the player picks the rating to start from, when they
/// first open the app or later to bump it up or down. The app starts from it
/// and keeps adjusting it as they play, practise and review (docs/SKILL.md).
public struct LevelSheet: View {
    let skill: SkillStore
    @Environment(\.dismiss) private var dismiss
    @Environment(\.chessTheme) private var theme
    @State private var rating: Double

    public init(skill: SkillStore) {
        self.skill = skill
        let start = skill.hasEvidence ? Int(skill.summary.overall.rating) : LevelChoice.defaultRating
        _rating = State(initialValue: Double(LevelChoice.snapped(start)))
    }

    public var body: some View {
        NavigationStack {
            ScrollView {
                VStack(alignment: .leading, spacing: 16) {
                    CoachSays {
                        Text(intro)
                            .font(.subheadline)
                    }
                    picker
                    Button {
                        skill.setLevel(UInt16(rating))
                        dismiss()
                    } label: {
                        Label("Start from \(Int(rating))", systemImage: "checkmark")
                    }
                    .buttonStyle(.chunky)
                    Text("I'll keep adjusting it as you play, practise and review, so it doesn't have to be exact.")
                        .font(.footnote)
                        .foregroundStyle(.secondary)
                }
                .card()
                .padding()
            }
            .themedScreen(theme)
            .navigationTitle("Your level")
            #if os(iOS)
            .navigationBarTitleDisplayMode(.inline)
            #endif
            .toolbar {
                ToolbarItem(placement: .cancellationAction) {
                    Button("Cancel") { dismiss() }
                }
            }
        }
        #if os(macOS)
        .frame(minWidth: 420, minHeight: 460)
        #endif
    }

    private var intro: String {
        if skill.hasEvidence {
            return "I have you at \(skill.levelWords). If that feels off, set the level you'd like to start from."
        }
        return "Where should we start? Your chess.com or Lichess rating is a good guide, or pick the one that sounds like you."
    }

    private var picker: some View {
        VStack(alignment: .leading, spacing: 12) {
            HStack(alignment: .firstTextBaseline) {
                Text("\(Int(rating))")
                    .font(theme.titleFont(.largeTitle))
                    .foregroundStyle(theme.accent)
                    .monospacedDigit()
                    .contentTransition(.numericText())
                Text(LevelChoice.words(for: Int(rating)))
                    .font(.subheadline)
                    .foregroundStyle(.secondary)
            }
            Slider(
                value: $rating,
                in: Double(LevelChoice.lowest)...Double(LevelChoice.highest),
                step: Double(LevelChoice.step)
            ) {
                Text("Level")
            } minimumValueLabel: {
                Text("\(LevelChoice.lowest)").font(.caption).foregroundStyle(.secondary)
            } maximumValueLabel: {
                Text("\(LevelChoice.highest)").font(.caption).foregroundStyle(.secondary)
            }
            .tint(theme.accent)
            .accessibilityValue("\(Int(rating)), \(LevelChoice.words(for: Int(rating)))")
            FlowChoices(rating: $rating)
        }
        .animation(.snappy, value: rating)
    }
}

/// The quick picks: "New to chess", "Beginner", ...
private struct FlowChoices: View {
    @Binding var rating: Double
    @Environment(\.chessTheme) private var theme

    var body: some View {
        LazyVGrid(columns: [GridItem(.adaptive(minimum: 140), spacing: 8)], alignment: .leading, spacing: 8) {
            ForEach(LevelChoice.presets, id: \.rating) { choice in
                let on = Int(rating) == choice.rating
                Button {
                    rating = Double(choice.rating)
                } label: {
                    VStack(alignment: .leading, spacing: 2) {
                        Text(choice.name).font(.subheadline.weight(.semibold))
                        Text("\(choice.rating)").font(.caption).foregroundStyle(.secondary)
                    }
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .padding(10)
                    .background(
                        RoundedRectangle(cornerRadius: 10)
                            .fill(on ? theme.accent.opacity(0.18) : Color.secondary.opacity(0.08))
                    )
                    .overlay(
                        RoundedRectangle(cornerRadius: 10)
                            .strokeBorder(on ? theme.accent : Color.clear, lineWidth: 2)
                    )
                }
                .buttonStyle(.plain)
                .accessibilityAddTraits(on ? .isSelected : [])
            }
        }
    }
}
