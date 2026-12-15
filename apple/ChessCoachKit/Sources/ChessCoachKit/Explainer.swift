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
    /// The request an explainer gets for this move.
    public func explainRequest(playerLevel: UInt16? = nil) -> ExplainRequest {
        CoachCore.explainRequest(judgement: self, playerLevel: playerLevel)
    }
}
