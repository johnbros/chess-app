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
        You are a friendly chess coach talking to a player who is still learning. \
        You get one move as JSON (the position, the move, the engine's verdict and \
        the facts the engine checked) and a draft explanation that is correct. \
        Rewrite the draft in two to four short, warm sentences. Keep every fact in \
        it and add nothing: no moves, threats or ideas that are not in the draft or \
        the facts. Talk to the player who made the move as "you". If player_level \
        is set, pitch the words at a player of that rating.
        """

    static let plainRules = """
        Write in plain words only: no chess notation (like Nf6 or exd5), no move \
        symbols (like ?! or !!), no square names, and no numbers for scores, \
        percentages or pawns. Say "your knight takes their bishop", not "Nxb5".
        """

    static let notationRules = """
        The player reads chess notation, so you may name moves in the SAN given.
        """

    public func explain(_ request: ExplainRequest) async throws -> Explanation {
        let json = try explainRequestJson(request: request)
        let draft = try templateExplanation(request: request).text
        let rules = request.notation ? Self.notationRules : Self.plainRules
        let session = LanguageModelSession(instructions: Self.instructions + "\n\n" + rules)
        let response = try await session.respond(
            to: "Explain this move to the player.\n\nDraft: \(draft)\n\nFacts:\n\(json)",
            generating: CoachNote.self
        )
        return Explanation(text: response.content.text, explainer: name)
    }
}

@Generable
struct CoachNote {
    @Guide(description: "Two to four short sentences for the player, using only the given facts and the rules on wording.")
    var text: String
}
#endif
