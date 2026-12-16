/// Turns what the bot is up to into a hint for the player. Like the
/// explainers, every writer gets the same request from the shared core, and
/// none of them is told the player's best move as something to say: the core
/// keeps it only so `checkHint` can refuse a hint that gives it away.
public protocol HintWriter: Sendable {
    /// Short name stored with each hint ("template", "apple-on-device").
    var name: String { get }
    func write(_ request: HintRequest) async throws -> Hint
}

/// The core's fixed templates. Always available and fully offline.
public struct TemplateHintWriter: HintWriter {
    public init() {}
    public var name: String { "template" }

    public func write(_ request: HintRequest) async throws -> Hint {
        templateHint(request: request)
    }
}

/// Tries `primary`, and uses `fallback` if it throws.
public struct FallbackHintWriter: HintWriter {
    public let primary: any HintWriter
    public let fallback: any HintWriter

    public init(primary: any HintWriter, fallback: any HintWriter = TemplateHintWriter()) {
        self.primary = primary
        self.fallback = fallback
    }

    public var name: String { primary.name }

    public func write(_ request: HintRequest) async throws -> Hint {
        do {
            return try await primary.write(request)
        } catch is CancellationError {
            throw CancellationError()
        } catch {
            return try await fallback.write(request)
        }
    }
}

/// Where hint writers come from: Apple's on-device model where the device
/// has it, the templates otherwise. The model's sentence is shown only if
/// `checkHint` finds nothing wrong with it; the template's otherwise. The
/// second tap's sentence and squares always come from the templates.
public enum HintWriters {
    public static func best() -> any HintWriter {
        #if canImport(FoundationModels)
        if AppleExplainer.isAvailable {
            return FallbackHintWriter(primary: AppleHintWriter())
        }
        #endif
        return TemplateHintWriter()
    }
}
