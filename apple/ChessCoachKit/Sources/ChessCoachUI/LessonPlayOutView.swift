import SwiftUI
import ChessCoachKit

/// A lesson's "play it out" step, played against the bot: Practice's
/// stretch (`StretchView`) from the step's position, lead-in and move count,
/// with its goal, then the review. The bot plays at the step's level, else
/// just above the player (their challenge level), and its slips leave
/// chances in the areas the player needs work on and the lesson's topics.
/// "Continue" under the review calls `done`.
///
/// It is what `LessonScreen(model:)` and `LearnScreen(model:)` show for the
/// step; pass it to their `playOut:` builder to set it up another way.
public struct LessonPlayOutView: View {
    let step: PlayOutStep
    let skill: SkillStore?
    let topics: [LessonTopic]
    let service: @MainActor () async throws -> CoachService
    let explainer: any Explainer
    let done: () -> Void
    @State private var stretch: StretchModel?
    @State private var problem: String?
    @AppStorage(ChessSettings.notationKey) private var showsNotation = false
    @Environment(\.chessTheme) private var theme

    /// `skill` gives the player's level, the bot's and what to teach (nil:
    /// no profile yet); `topics` are the lesson's. `service` is the engine:
    /// the app's shared one by default.
    public init(
        step: PlayOutStep,
        skill: SkillStore? = nil,
        topics: [LessonTopic] = [],
        service: @escaping @MainActor () async throws -> CoachService = { try await SharedCoach.service() },
        explainer: any Explainer = Explainers.best(),
        done: @escaping () -> Void
    ) {
        self.step = step
        self.skill = skill
        self.topics = topics
        self.service = service
        self.explainer = explainer
        self.done = done
    }

    /// For a step of the lesson on `lesson`: its topics, the player's
    /// profile and the lesson's engine.
    public init(step: PlayOutStep, lesson: LessonModel, done: @escaping () -> Void) {
        self.init(
            step: step,
            skill: lesson.skill,
            topics: lesson.lesson.topics,
            service: { try await lesson.engine() },
            done: done
        )
    }

    public var body: some View {
        ScrollView {
            Group {
                if let stretch {
                    StretchView(
                        model: stretch, prompt: step.prompt.shown(notation: showsNotation),
                        continueTitle: "Continue", onContinue: done
                    )
                } else if let problem {
                    VStack(alignment: .leading, spacing: 12) {
                        Label(problem, systemImage: "exclamationmark.triangle")
                            .foregroundStyle(.red)
                            .fixedSize(horizontal: false, vertical: true)
                        Button("Try again") {
                            self.problem = nil
                            Task { await load() }
                        }
                        .buttonStyle(.chunkyQuiet)
                    }
                    .card()
                    .frame(maxWidth: 620)
                } else {
                    VStack(spacing: 12) {
                        ProgressView()
                        Text("Getting the bot ready…")
                            .font(.subheadline)
                            .foregroundStyle(.secondary)
                    }
                    .frame(maxWidth: .infinity)
                    .padding(.top, 40)
                }
            }
            .padding()
        }
        .boardScroll()
        .themedScreen(theme)
        .navigationTitle("Play it out")
        #if os(iOS)
        .navigationBarTitleDisplayMode(.inline)
        #endif
        .task {
            if stretch == nil, problem == nil { await load() }
        }
        .onAppear { stretch?.resume() }
        .onDisappear { stretch?.pause() }
    }

    private func load() async {
        do {
            let service = try await service()
            guard stretch == nil else { return }
            let made = StretchModel(
                setup: .playOut(step, skill: skill, topics: topics),
                service: service,
                explainer: explainer,
                usesNotation: showsNotation
            )
            stretch = made
            made.start()
        } catch is CancellationError {
            return
        } catch {
            problem = userMessage(for: error)
        }
    }
}
