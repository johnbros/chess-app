import Foundation
import Observation

/// Drives the review screen: paste or open a PGN, review it, step through
/// the key moments.
@MainActor
@Observable
public final class ReviewModel {
    public enum Phase: Equatable, Sendable {
        case idle
        case startingEngine
        case reviewing(ReviewProgress)
        case done
        case failed(String)
    }

    public var pgnText: String = ""
    public var options: ReviewOptions
    public private(set) var phase: Phase = .idle
    public private(set) var game: GameRecord?
    public private(set) var review: GameReview?
    public private(set) var moments: [KeyMoment] = []
    public var selectedMomentID: KeyMoment.ID?
    /// Explanations by ply, filled in after the review.
    public private(set) var explanations: [UInt32: Explanation] = [:]
    public private(set) var service: CoachService?

    private let makeService: @Sendable () async throws -> CoachService
    private let explainer: any Explainer
    @ObservationIgnored private var task: Task<Void, Never>?

    public init(
        options: ReviewOptions = .standard,
        explainer: any Explainer = Explainers.best(),
        service: CoachService? = nil,
        makeService: @escaping @Sendable () async throws -> CoachService = {
            try await CoachService.startForThisDevice(networkPath: NetworkLocator.find())
        }
    ) {
        self.options = options
        self.explainer = explainer
        self.service = service
        self.makeService = makeService
    }

    public var isBusy: Bool {
        switch phase {
        case .startingEngine, .reviewing: true
        default: false
        }
    }

    public var selectedMoment: KeyMoment? {
        moments.first { $0.id == selectedMomentID }
    }

    public func explanation(for moment: KeyMoment) -> Explanation? {
        explanations[moment.ply]
    }

    /// Loads a PGN file's text into the editor.
    public func load(contentsOf url: URL) throws {
        let scoped = url.startAccessingSecurityScopedResource()
        defer { if scoped { url.stopAccessingSecurityScopedResource() } }
        pgnText = try String(contentsOf: url, encoding: .utf8)
    }

    /// Starts reviewing `pgnText`, replacing any review under way.
    public func startReview() {
        task?.cancel()
        task = Task { await self.reviewNow() }
    }

    public func cancel() {
        task?.cancel()
        task = nil
        if isBusy { phase = .idle }
    }

    /// Reviews `pgnText` and returns when done (or failed).
    public func reviewNow() async {
        let pgn = pgnText
        explanations = [:]
        moments = []
        review = nil
        selectedMomentID = nil
        do {
            let game = try importPgn(pgn: pgn)
            self.game = game
            guard !game.moves.isEmpty else {
                phase = .failed("No moves found. Paste a game in PGN, like the ones chess.com and Lichess export.")
                return
            }
            let service = try await engine()
            phase = .reviewing(ReviewProgress(analysed: 0, total: game.moves.count + 1))
            let review = try await service.review(pgn: pgn, options: options) { progress in
                Task { @MainActor [weak self] in
                    guard let self, case .reviewing = self.phase else { return }
                    self.phase = .reviewing(progress)
                }
            }
            show(review)
            await explainMoments()
        } catch is CancellationError {
            if isBusy { phase = .idle }
        } catch {
            phase = .failed(userMessage(for: error))
        }
    }

    /// Shows a finished review, e.g. one made elsewhere.
    public func show(_ review: GameReview) {
        self.review = review
        moments = KeyMoment.moments(in: review)
        selectedMomentID = moments.first?.id
        phase = .done
    }

    func engine() async throws -> CoachService {
        if let service { return service }
        phase = .startingEngine
        let started = try await makeService()
        service = started
        return started
    }

    func explainMoments() async {
        let explainer = self.explainer
        for moment in moments {
            if Task.isCancelled { return }
            let request = moment.judgement.explainRequest()
            if let text = try? await explainer.explain(request) {
                explanations[moment.ply] = text
            }
        }
    }
}
