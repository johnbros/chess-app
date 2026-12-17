import Foundation
import Observation

extension PracticeDifficulty {
    /// "Easier", "Right for you", "Harder".
    public var name: String {
        switch self {
        case .easier: "Easier"
        case .rightForYou: "Right for you"
        case .harder: "Harder"
        }
    }

    public static var allCases: [PracticeDifficulty] { [.easier, .rightForYou, .harder] }
}

/// Practice: short reps from real games. A position from the player's
/// practice window, "your move", a few moves against the bot, then what
/// went right and wrong. The start card lets the player pick the
/// difficulty; each finished stretch goes into the history so the next pick
/// is fresh.
@MainActor
@Observable
public final class PracticeModel {
    public enum Stage: Equatable {
        /// The "Your move" card for `pick`.
        case ready
        /// The stretch is on the board (`stretch`).
        case playing
        /// No position fits (shouldn't happen with the bundled set).
        case empty
    }

    public private(set) var stage: Stage = .ready
    public private(set) var difficulty: PracticeDifficulty
    public private(set) var pick: PracticePick?
    public private(set) var stretch: StretchModel?
    /// Stretches finished on this screen.
    public private(set) var finished = 0
    /// True while the engine starts, after "Play it" the first time.
    public private(set) var isStartingEngine = false
    /// Why the engine didn't start, for the start card.
    public private(set) var engineProblem: String?

    public let skill: SkillStore
    public let history: PracticeHistoryStore
    @ObservationIgnored private var service: CoachService?
    @ObservationIgnored private let makeService: @Sendable () async throws -> CoachService
    /// The screen is out of sight (`pause()`).
    @ObservationIgnored private var paused = false
    /// "Play it" was pressed while the screen was away and the engine
    /// starting: begin once it is back.
    @ObservationIgnored private var beginsOnResume = false
    @ObservationIgnored private let explainer: any Explainer
    @ObservationIgnored private let options: ReviewOptions
    @ObservationIgnored private let pacing: Duration
    @ObservationIgnored private let seeds: () -> UInt64

    public static let difficultyKey = "practiceDifficulty"

    /// `service` is the engine if one is running; otherwise `makeService`
    /// starts it (the app's shared engine by default) when the player first
    /// presses "Play it". `seeds` gives the seed for each pick and bot
    /// (random by default; fixed for tests and screenshots).
    public init(
        service: CoachService? = nil,
        skill: SkillStore,
        history: PracticeHistoryStore,
        explainer: any Explainer = Explainers.best(),
        options: ReviewOptions = StretchModel.defaultOptions,
        difficulty: PracticeDifficulty? = nil,
        pacing: Duration = .milliseconds(450),
        seeds: @escaping () -> UInt64 = { UInt64.random(in: 1...UInt64.max) },
        makeService: @escaping @Sendable () async throws -> CoachService = { try await SharedCoach.service() }
    ) {
        self.service = service
        self.makeService = makeService
        self.skill = skill
        self.history = history
        self.explainer = explainer
        self.options = options
        self.pacing = pacing
        self.seeds = seeds
        self.difficulty = difficulty ?? Self.savedDifficulty
        pickNext()
    }

    private static var savedDifficulty: PracticeDifficulty {
        switch UserDefaults.standard.string(forKey: difficultyKey) {
        case "easier": .easier
        case "harder": .harder
        default: .rightForYou
        }
    }

    /// The player's level as the start card shows it: "about 750", or nil
    /// before there's anything to go on.
    public var levelWords: String? { skill.hasEvidence ? skill.levelWords : nil }

    /// A few words on the position for the start card: "Middlegame ·
    /// tactics". No length: practice works it out as it goes.
    public var positionWords: String? {
        guard let p = pick?.position else { return nil }
        return "\(Self.phaseName(p.phase).capitalized) · \(p.area.name.lowercased())"
    }

    /// "opening", "middlegame", "endgame".
    public nonisolated static func phaseName(_ phase: Phase) -> String {
        switch phase {
        case .opening: "opening"
        case .middlegame: "middlegame"
        case .endgame: "endgame"
        }
    }

    /// Who the player is in the picked position.
    public var side: Side? { pick?.position.side }

    /// Chooses how hard; picks a new position to match.
    public func choose(_ difficulty: PracticeDifficulty) {
        guard difficulty != self.difficulty || pick == nil else { return }
        self.difficulty = difficulty
        UserDefaults.standard.set(
            difficulty == .easier ? "easier" : difficulty == .harder ? "harder" : "right", forKey: Self.difficultyKey
        )
        if stage == .ready || stage == .empty { pickNext() }
    }

    /// A new position for the start card.
    public func pickNext() {
        stretch?.cancel()
        stretch = nil
        pick = pickPracticePosition(
            tracker: skill.skillTracker, history: history.history, difficulty: difficulty, seed: seeds()
        )
        stage = pick == nil ? .empty : .ready
    }

    /// Puts the picked position on the board and starts the stretch,
    /// starting the engine first if it isn't running yet.
    public func begin() {
        guard stage == .ready, pick != nil else { return }
        if let service {
            begin(on: service)
            return
        }
        guard !isStartingEngine else { return }
        isStartingEngine = true
        engineProblem = nil
        let make = makeService
        Task { [weak self] in
            do {
                let started = try await make()
                guard let self else { return }
                self.service = started
                self.isStartingEngine = false
                if self.paused {
                    self.beginsOnResume = true
                } else {
                    self.begin(on: started)
                }
            } catch {
                guard let self else { return }
                self.isStartingEngine = false
                if !(error is CancellationError) { self.engineProblem = userMessage(for: error) }
            }
        }
    }

    private func begin(on service: CoachService) {
        guard stage == .ready, let pick else { return }
        let stretch = StretchModel(
            pick: pick,
            level: skill.level,
            teach: skill.skillTracker.teachingAreas(),
            service: service,
            options: options,
            explainer: explainer,
            usesNotation: UserDefaults.standard.bool(forKey: "showNotation"),
            seed: seeds(),
            pacing: pacing
        )
        let difficulty = self.difficulty
        stretch.onFinish = { [weak self, weak stretch] report in
            guard let self else { return }
            self.history.record(practiceRecord(position: pick.position, report: report, difficulty: difficulty))
            self.finished += 1
            // Practice counts a little toward the rating (docs/SKILL.md).
            if let core = stretch?.practiceStretch, let players = service.humanPlayers {
                let skill = self.skill
                Task { await skill.recordPractice(stretch: core, report: report, players: players) }
            }
        }
        self.stretch = stretch
        stage = .playing
        stretch.start()
    }

    /// After the results: the next position, straight onto the board.
    public func next() {
        pickNext()
        begin()
    }

    /// Back to the start card with a new position.
    public func backToStart() {
        pickNext()
    }

    /// The screen went out of sight: the stretch pauses where it is.
    public func pause() {
        paused = true
        stretch?.pause()
    }

    /// The screen is back: the stretch carries on (the bot's move or the
    /// review it was waiting on). A stretch that was dropped meanwhile
    /// goes back to the start card.
    public func resume() {
        paused = false
        if beginsOnResume {
            beginsOnResume = false
            begin()
            return
        }
        guard let stretch else { return }
        if stretch.isCancelled {
            if stage == .playing { pickNext() }
            return
        }
        stretch.resume()
    }

    /// Stops engine work for good, dropping the stretch on the board; the
    /// start card comes back on `resume()`.
    public func leave() {
        stretch?.cancel()
    }
}
