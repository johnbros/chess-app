#if canImport(FoundationModels)
import FoundationModels

/// Writes the first tap's hint with Apple's on-device model. The core writes
/// what it sends (`hintPrompt`): what the bot is threatening, in plain words,
/// and never the player's best move. The answer is checked by the core
/// (`checkHint`: no notation, no numbers, nothing that names the best move or
/// pieces that aren't involved), and the template's sentence is shown instead
/// if it fails, or if the model can't run. Nothing to report and being in
/// check always use the template.
///
/// Not yet run on a real device: it needs a Mac or iPhone with Apple
/// Intelligence switched on.
public struct AppleHintWriter: HintWriter {
    public init() {}
    public var name: String { "apple-on-device" }

    public func write(_ request: HintRequest) async throws -> Hint {
        let prompt = hintPrompt(request: request)
        guard prompt.useModel else { return prompt.draft }
        let session = LanguageModelSession(instructions: prompt.instructions)
        let response: LanguageModelSession.Response<HintNote>
        do {
            response = try await session.respond(to: prompt.prompt, generating: HintNote.self)
        } catch is CancellationError {
            throw CancellationError()
        } catch {
            return prompt.draft
        }
        let text = response.content.text.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !text.isEmpty, checkHint(request: request, text: text).isEmpty else {
            return prompt.draft
        }
        return Hint(text: text, deeper: prompt.draft.deeper, squares: prompt.draft.squares, writer: name)
    }
}

@Generable
struct HintNote {
    @Guide(description: "One or two short sentences for the player about what their opponent is trying to do, following the rules on wording. Never the player's own move.")
    var text: String
}
#endif
