#if canImport(FoundationModels)
import FoundationModels

/// Explains moves with Apple's on-device model (iOS 26 / macOS 26 with Apple
/// Intelligence), a pretrained model we don't train ourselves.
///
/// The shared core writes everything it sends (`modelPrompt`): instructions,
/// what kind of moment it is, both lines move by move in plain words with the
/// idea of each move, and the engine's facts in sentences. The model writes
/// the explanation itself from those; it never sees the template draft. Its
/// answer is checked by the core (`checkModelExplanation`: short, no notation, no
/// numbers or pieces the facts don't back) and the template draft is shown
/// instead if it fails, or if the model can't run. The tip always comes from
/// the templates.
///
/// Not yet run on a real device: it needs a Mac or iPhone with Apple
/// Intelligence switched on.
public struct AppleExplainer: Explainer {
    public init() {}
    public var name: String { "apple-on-device" }

    /// False on devices without Apple Intelligence, or while the model is
    /// still downloading.
    public static var isAvailable: Bool {
        SystemLanguageModel.default.isAvailable
    }

    public func explain(_ request: ExplainRequest) async throws -> Explanation {
        let prompt = modelPrompt(request: request)
        let session = LanguageModelSession(instructions: prompt.instructions)
        let response: LanguageModelSession.Response<CoachNote>
        do {
            response = try await session.respond(to: prompt.prompt, generating: CoachNote.self)
        } catch is CancellationError {
            throw CancellationError()
        } catch {
            return prompt.draft
        }
        let text = response.content.text.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !text.isEmpty, checkModelExplanation(request: request, text: text).isEmpty else {
            return prompt.draft
        }
        return Explanation(text: text, explainer: name, tip: prompt.draft.tip)
    }
}

@Generable
struct CoachNote {
    @Guide(description: "Two or three short sentences for the player, from the moves and facts given, following the instructions. When a better move is given: why the move played falls short, then the better move and what it comes to, in one sentence. Otherwise: only what the move played does.")
    var text: String
}
#endif
