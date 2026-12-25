#if canImport(FoundationModels)
import FoundationModels
import os

/// Explains moves with Apple's on-device model (iOS 26 / macOS 26 with Apple
/// Intelligence), a pretrained model we don't train ourselves.
///
/// The shared core writes everything it sends (`modelPrompt`): short
/// instructions and the one to three things that explain the move, already
/// picked and in plain sentences. The model puts them in its own words; it
/// never sees the template draft.
///
/// The core reads the answer (`checkModelAnswer`). One that runs long, copies
/// the prompt or says something the moves don't back is asked for again, more
/// simply (`ModelAnswers`). If every try has a problem, the opening of an
/// answer is shown when that much is fine, and the template draft only when
/// nothing can be saved or the model can't run. Every answer, retry and
/// fallback is counted on the device (`ModelStats`) and shown in the settings
/// menu. The tip always comes from the templates.
public struct AppleExplainer: Explainer {
    public init() {}
    public var name: String { "apple-on-device" }

    static let log = Logger(subsystem: "ChessCoach", category: "model")

    /// False on devices without Apple Intelligence, or while the model is
    /// still downloading.
    public static var isAvailable: Bool {
        SystemLanguageModel.default.isAvailable
    }

    public func explain(_ request: ExplainRequest) async throws -> Explanation {
        let prompt = modelPrompt(request: request)
        let stats = ModelStats.shared
        func fallback(_ why: ModelStats.Fallback, _ detail: String = "") -> Explanation {
            stats.fellBack(.explanation, why, detail: detail)
            Self.log.notice("explanation fell back: \(why.rawValue, privacy: .public) \(detail, privacy: .public)")
            var draft = prompt.draft
            draft.explainer = "template (model: \(why.rawValue))"
            return draft
        }
        guard SystemLanguageModel.default.isAvailable else { return fallback(.unavailable) }

        let outcome = try await ModelAnswers.write(request, prompt: prompt.prompt) { question in
            let session = LanguageModelSession(instructions: prompt.instructions)
            do {
                return .text(try await session.respond(to: question, generating: CoachNote.self).content.text)
            } catch is CancellationError {
                throw CancellationError()
            } catch {
                let (why, retry) = ModelErrors.reason(error)
                if why == .busy { try await Task.sleep(for: .seconds(1)) }
                return .failed(why, detail: String(describing: error), retry: retry)
            }
        }
        switch outcome {
        case .answered(let text, let tries, let cut):
            stats.answered(.explanation, tries: tries, cut: cut)
            return Explanation(text: text, explainer: name, tip: prompt.draft.tip)
        case .fellBack(let why, let detail):
            return fallback(why, detail)
        }
    }
}

/// What a model error means for the app: why it fell back, and whether
/// asking again can help.
enum ModelErrors {
    static func reason(_ error: any Error) -> (ModelStats.Fallback, retry: Bool) {
        guard let e = error as? LanguageModelSession.GenerationError else { return (.other, false) }
        switch e {
        case .guardrailViolation: return (.guardrail, true)
        case .exceededContextWindowSize: return (.tooLong, false)
        case .rateLimited: return (.busy, true)
        case .assetsUnavailable: return (.unavailable, false)
        default: return (.other, true)
        }
    }
}

@Generable
struct CoachNote {
    @Guide(description: "What you say to the player, in two or three short sentences.")
    var text: String
}
#endif
