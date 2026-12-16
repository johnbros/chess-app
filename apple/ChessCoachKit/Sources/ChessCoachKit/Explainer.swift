/// Turns the engine's facts about a move into words for the player. Every
/// explainer gets the same structured request, so they can be swapped and
/// compared.
public protocol Explainer: Sendable {
    /// Short name stored with each explanation ("template", "apple-on-device").
    var name: String { get }
    func explain(_ request: ExplainRequest) async throws -> Explanation
}

/// The core's fixed templates. Always available, fully offline, and the
/// baseline the model explainers are compared against.
public struct TemplateExplainer: Explainer {
    public init() {}
    public var name: String { "template" }

    public func explain(_ request: ExplainRequest) async throws -> Explanation {
        try templateExplanation(request: request)
    }
}

/// Tries `primary`, and uses `fallback` if it throws (no model on this
/// device, the model refused, and so on).
public struct FallbackExplainer: Explainer {
    public let primary: any Explainer
    public let fallback: any Explainer

    public init(primary: any Explainer, fallback: any Explainer = TemplateExplainer()) {
        self.primary = primary
        self.fallback = fallback
    }

    public var name: String { primary.name }

    public func explain(_ request: ExplainRequest) async throws -> Explanation {
        do {
            return try await primary.explain(request)
        } catch is CancellationError {
            throw CancellationError()
        } catch {
            return try await fallback.explain(request)
        }
    }
}

/// Where explainers come from. Every one takes the same `ExplainRequest`
/// from the shared core, so the same choice exists on every platform:
///
/// - Apple's on-device model (Apple Intelligence devices), below.
/// - Later, a small open pretrained model downloaded to the device, for
///   phones and computers without one. It must tell the player that its
///   explanations are less proven than the others.
/// - The core's templates: always there, and the fallback for both.
///
/// Model explainers write their own explanation from the moves and facts in
/// `modelPrompt`; it is shown only if `checkExplanation` finds nothing wrong,
/// and the template draft is shown otherwise.
public enum Explainers {
    /// Apple's on-device model where this device has it, templates otherwise.
    public static func best() -> any Explainer {
        #if canImport(FoundationModels)
        if AppleExplainer.isAvailable {
            return FallbackExplainer(primary: AppleExplainer())
        }
        #endif
        return TemplateExplainer()
    }
}

extension MoveJudgement {
    /// The request an explainer gets for this move. `player` is the side the
    /// reader played: their opponent's moves are then told as "they". Nil
    /// talks to whoever made the move as "you".
    public func explainRequest(playerLevel: UInt16? = nil, player: Side? = nil) -> ExplainRequest {
        CoachCore.explainRequest(judgement: self, playerLevel: playerLevel, player: player)
    }
}
