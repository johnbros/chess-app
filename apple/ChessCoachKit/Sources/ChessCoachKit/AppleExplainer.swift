#if canImport(FoundationModels)
import FoundationModels

/// Explains moves with Apple's on-device model (iOS 26 / macOS 26 with Apple
/// Intelligence). The model only gets the engine's facts as JSON and is told
/// to explain those and nothing else, so it can't invent chess.
public struct AppleExplainer: Explainer {
    public init() {}
    public var name: String { "apple-on-device" }

    /// False on devices without Apple Intelligence, or while the model is
    /// still downloading.
    public static var isAvailable: Bool {
        SystemLanguageModel.default.isAvailable
    }

    static let instructions = """
        You are a friendly chess coach talking to a club player. You get one move \
        as JSON: the position, the move played, the engine's verdict, and a list of \
        facts the engine checked. Explain the move in two to four short sentences of \
        plain English. Use only the facts given; never add moves, threats or ideas \
        that are not in them. Name moves in the SAN given. If player_level is set, \
        pitch the words at a player of that rating.
        """

    public func explain(_ request: ExplainRequest) async throws -> Explanation {
        let json = try explainRequestJson(request: request)
        let session = LanguageModelSession(instructions: Self.instructions)
        let response = try await session.respond(
            to: "Explain this move to the player.\n\n\(json)",
            generating: CoachNote.self
        )
        return Explanation(text: response.content.text, explainer: name)
    }
}

@Generable
struct CoachNote {
    @Guide(description: "Two to four short sentences for the player, using only the given facts.")
    var text: String
}
#endif
