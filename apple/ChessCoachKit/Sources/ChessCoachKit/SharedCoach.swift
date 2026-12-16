import Foundation

/// One engine for the whole app, started the first time a screen needs it.
/// The engine and its network take memory and a moment to load, so screens
/// share it instead of each starting their own: pass `SharedCoach.service`
/// as a model's `makeService`.
@MainActor
public enum SharedCoach {
    private static var starting: Task<CoachService, any Error>?
    private static var started: CoachService?

    /// How the engine is started. Set it before the first screen asks, to
    /// use another network or settings.
    public static var make: @Sendable () async throws -> CoachService = {
        try await CoachService.startForThisDevice(networkPath: NetworkLocator.find())
    }

    /// The engine, started once even if several screens ask at once.
    public static func service() async throws -> CoachService {
        if let started { return started }
        let task: Task<CoachService, any Error>
        if let starting {
            task = starting
        } else {
            let make = self.make
            task = Task { try await make() }
            starting = task
        }
        do {
            let service = try await task.value
            started = service
            return service
        } catch {
            if starting == task { starting = nil }
            throw error
        }
    }

    /// The engine if it has started already; never waits.
    public static var current: CoachService? { started }

    /// Use an engine started elsewhere (the app's own, a test's).
    public static func use(_ service: CoachService) {
        started = service
        starting = nil
    }
}
