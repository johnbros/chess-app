#if canImport(FoundationModels)
import FoundationModels

/// Writes the first tap's hint with Apple's on-device model. The core writes
/// what it sends (`hintPrompt`): what the bot is threatening, in plain words,
/// and never the player's best move. The answer is checked by the core
/// (`checkHint`: no notation, no numbers, nothing that names the best move or
/// pieces that aren't involved). A failing answer gets the model asked again
/// with the problem named; the template's sentence is shown only if it keeps
/// failing, or if the model can't run. Counted in `ModelStats`. Nothing to report and being in
/// check always use the template.
///
/// Not yet run on a real device: it needs a Mac or iPhone with Apple
/// Intelligence switched on.
public struct AppleHintWriter: HintWriter {
    public init() {}
    public var name: String { "apple-on-device" }

    /// The first answer and up to two more when it gives the move away or
    /// says something wrong. The checks stay strict: a hint never names the
    /// move to play.
    static let tries = 3

    public func write(_ request: HintRequest) async throws -> Hint {
        let prompt = hintPrompt(request: request)
        guard prompt.useModel else { return prompt.draft }
        let stats = ModelStats.shared
        func fallback(_ why: ModelStats.Fallback, _ detail: String = "") -> Hint {
            stats.fellBack(.hint, why, detail: detail)
            var draft = prompt.draft
            draft.writer = "template (model: \(why.rawValue))"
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
                let response = try await session.respond(to: ask, generating: HintNote.self)
                text = response.content.text.trimmingCharacters(in: .whitespacesAndNewlines)
            } catch is CancellationError {
                throw CancellationError()
            } catch {
                let (why, retry) = ModelErrors.reason(error)
                lastError = (why, String(describing: error))
                guard retry, attempt < Self.tries else { return fallback(why, String(describing: error)) }
                if why == .busy { try await Task.sleep(for: .seconds(1)) }
                session = LanguageModelSession(instructions: prompt.instructions)
                ask = prompt.prompt
                continue
            }
            let found = checkHint(request: request, text: text)
            if found.isEmpty {
                stats.answered(.hint, tries: attempt)
                return Hint(text: text, deeper: prompt.draft.deeper, squares: prompt.draft.squares, writer: name)
            }
            problems = found
            lastError = nil
            ask = """
            That hint has a problem: \(found.joined(separator: "; ")). \
            Write it again following the rules, about what they are trying to do, never the player's move.
            """
        }
        if !problems.isEmpty { return fallback(.wrongClaims, problems.joined(separator: "; ")) }
        return fallback(lastError?.0 ?? .other, lastError?.1 ?? "")
    }
}

@Generable
struct HintNote {
    @Guide(description: "One or two short sentences for the player about what their opponent is trying to do, following the rules on wording. Never the player's own move.")
    var text: String
}
#endif
