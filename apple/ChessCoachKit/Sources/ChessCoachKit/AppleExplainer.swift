#if canImport(FoundationModels)
import FoundationModels
import os

/// Explains moves with Apple's on-device model (iOS 26 / macOS 26 with Apple
/// Intelligence), a pretrained model we don't train ourselves.
///
/// The shared core writes everything it sends (`modelPrompt`): instructions,
/// what kind of moment it is, what decides it, both lines move by move in
/// plain words with the idea of each move, and the engine's facts in
/// sentences. The model writes the explanation itself from those; it never
/// sees the template draft.
///
/// The core reads the answer (`checkModelAnswer`). How it reads (too long, a
/// move in notation) never throws a right answer away. Something the moves
/// don't back (a checkmate that isn't there, a piece that isn't involved)
/// gets the model asked again, in the same conversation, with the problem
/// named; the template draft is shown only if it keeps happening, or if the
/// model can't run. Errors from the model are retried where that can help.
/// Every answer, retry and fallback is counted on the device (`ModelStats`)
/// and shown in the settings menu. The tip always comes from the templates.
public struct AppleExplainer: Explainer {
    public init() {}
    public var name: String { "apple-on-device" }

    /// The first answer and up to two more when it says something wrong.
    static let tries = 3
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

        var session = LanguageModelSession(instructions: prompt.instructions)
        var ask = prompt.prompt
        var problems: [String] = []
        var lastError: (ModelStats.Fallback, String)?
        for attempt in 1...Self.tries {
            let text: String
            do {
                let response = try await session.respond(to: ask, generating: CoachNote.self)
                text = response.content.text.trimmingCharacters(in: .whitespacesAndNewlines)
            } catch is CancellationError {
                throw CancellationError()
            } catch {
                let (why, retry) = ModelErrors.reason(error)
                lastError = (why, String(describing: error))
                guard retry, attempt < Self.tries else { return fallback(why, String(describing: error)) }
                if why == .busy { try await Task.sleep(for: .seconds(1)) }
                // A fresh conversation, so a refused turn isn't carried on.
                session = LanguageModelSession(instructions: prompt.instructions)
                ask = prompt.prompt
                continue
            }
            guard !text.isEmpty else {
                lastError = (.empty, "")
                continue
            }
            let check = checkModelAnswer(request: request, text: text)
            if check.wrong.isEmpty {
                stats.answered(.explanation, tries: attempt, styleSlips: check.style.count)
                return Explanation(text: text, explainer: name, tip: prompt.draft.tip)
            }
            problems = check.wrong
            lastError = nil
            Self.log.info("explanation retry: \(problems.joined(separator: "; "), privacy: .public)")
            ask = """
            That answer has a problem: \(problems.joined(separator: "; ")). \
            Write it again from the moves and facts above, saying only what they say.
            """
        }
        if !problems.isEmpty { return fallback(.wrongClaims, problems.joined(separator: "; ")) }
        return fallback(lastError?.0 ?? .other, lastError?.1 ?? "")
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
    @Guide(description: "Two or three short sentences for the player, from the moves and facts given, following the instructions. Lead with what decides it. When a better move is given: why the move played falls short, then the better move and what it comes to. Otherwise: only what the move played does.")
    var text: String
}
#endif
