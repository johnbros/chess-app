import Foundation
import Observation

/// How one position in a unit's set went.
public struct UnitPracticeResult: Identifiable, Equatable, Sendable {
    public var id: String { position.id }
    public let position: UnitPracticePosition
    /// The player's first move (SAN).
    public let firstMove: String
    /// Nil when nothing could be judged (the stretch stopped before a move).
    public let outcome: UnitOutcome?

    public init(position: UnitPracticePosition, firstMove: String, outcome: UnitOutcome?) {
        self.position = position
        self.firstMove = firstMove
        self.outcome = outcome
    }

    /// A short headline: "You found it", "Strong move", "Tempting, but no",
    /// "Missed this one".
    public var headline: String {
        switch outcome {
        case .foundIdea: "You found it"
        case .otherStrong: "Strong move"
        case .fellForTrap: "Tempting, but it doesn't work here"
        case .missed: "Missed this one"
        case nil: "Not played"
        }
    }

    /// What to take from it, in a sentence or three. A strong move that
    /// isn't the lesson's idea counts as good chess; the idea is shown
    /// as well, never instead.
    public var words: String {
        let p = position
        switch outcome {
        case .foundIdea:
            return "\(p.idea) That's \(p.lessonTitle.lowercased()) at work."
        case .otherStrong:
            return "\(firstMove) is a good move too. The idea from \(p.lessonTitle) was here as well: \(p.idea)"
        case .fellForTrap:
            return p.note.isEmpty ? p.idea : p.note
        case .missed:
            return "The idea from \(p.lessonTitle): \(p.idea) This position comes back in a later set."
        case nil:
            return p.idea
        }
    }
}

/// The set of real positions at the end of a Learn unit: a handful of
/// positions where the unit's ideas come up, mixed across its lessons (and
/// one or two from the unit before), each played out against the bot and
/// judged like Practice. A position the player misses comes back in a
/// later set; a lesson counts as mastered once its idea is found in fresh
/// positions. See docs/UNIT_PRACTICE.md.
@MainActor
@Observable
public final class UnitPracticeModel {
    public enum Stage: Equatable {
        /// The start card: what the set is and how many positions.
        case intro
        /// A position on the board (`stretch`).
        case playing
        /// Every position played: how each lesson stands.
        case summary
        /// The unit has no positions (shouldn't happen with the bundled set).
        case empty
    }

    public let unit: LearnUnit
    public let store: UnitPracticeStore
    public let skill: SkillStore?
    public private(set) var stage: Stage = .intro
    public private(set) var positions: [UnitPracticePosition] = []
    /// The position on the board, 0-based.
    public private(set) var index = 0
    public private(set) var stretch: StretchModel?
    /// The positions finished in this set, in order.
    public private(set) var results: [UnitPracticeResult] = []
    /// True while the engine starts, after "Start" the first time.
    public private(set) var isStartingEngine = false
    /// Why the engine didn't start, for the start card.
    public private(set) var engineProblem: String?

    @ObservationIgnored private let service: @MainActor () async throws -> CoachService
    @ObservationIgnored private var started: CoachService?
    @ObservationIgnored private let explainer: any Explainer
    @ObservationIgnored private let options: ReviewOptions
    @ObservationIgnored private let usesNotation: Bool
    @ObservationIgnored private let isLessonDone: @MainActor (String) -> Bool
    @ObservationIgnored private let pacing: Duration
    @ObservationIgnored private let seeds: () -> UInt64
    @ObservationIgnored private let clock: () -> Date
    @ObservationIgnored private var paused = false
    @ObservationIgnored private var beginsOnResume = false

    /// `service` starts (or returns) the engine. `seeds` gives the seed for
    /// each set and bot, `clock` the time (both fixed for tests and
    /// screenshots). `isLessonDone` says whether the player has been through
    /// a lesson in Learn, which is separate from finding its idea here.
    public init(
        unit: LearnUnit,
        store: UnitPracticeStore,
        skill: SkillStore?,
        service: @escaping @MainActor () async throws -> CoachService,
        explainer: any Explainer = Explainers.best(),
        options: ReviewOptions = StretchModel.defaultOptions,
        usesNotation: Bool = false,
        isLessonDone: @escaping @MainActor (String) -> Bool = { _ in false },
        pacing: Duration = .milliseconds(450),
        seeds: @escaping () -> UInt64 = { UInt64.random(in: 1...UInt64.max) },
        clock: @escaping () -> Date = { Date() }
    ) {
        self.unit = unit
        self.store = store
        self.skill = skill
        self.service = service
        self.explainer = explainer
        self.options = options
        self.usesNotation = usesNotation
        self.isLessonDone = isLessonDone
        self.pacing = pacing
        self.seeds = seeds
        self.clock = clock
        newSet()
    }

    /// Positions in a set.
    public var count: Int { positions.count }

    /// The level positions are picked and judged at: the player's, or 800
    /// before there's anything to go on.
    public var level: UInt16 { skill?.level ?? 800 }

    /// The position on the board.
    public var current: UnitPracticePosition? { positions.indices.contains(index) ? positions[index] : nil }

    /// The result of the position on the board, once it's played.
    public var currentResult: UnitPracticeResult? {
        guard let current else { return nil }
        return results.last { $0.position.id == current.id }
    }

    /// "Position 3 of 8".
    public var progressWords: String { "Position \(min(index + 1, max(count, 1))) of \(count)" }

    /// The prompt over the board while a position is played.
    public var prompt: String {
        guard let p = current else { return "" }
        let goal: String? = switch p.goal {
        case .checkmate: "Finish the job: there's a mate here."
        case .draw: "You're worse here. Find the way to hold the draw."
        default: nil
        }
        let fits = p.lesson.hasPrefix(unit.id + "/")
            ? "An idea from this unit fits here, but play the best move you see."
            : "An idea from the unit before fits here, but play the best move you see."
        return [goal, fits]
            .compactMap { $0 }.joined(separator: " ")
    }

    /// Where each of the unit's lessons stands.
    public var summary: UnitPracticeSummary { store.summary(unit.id, at: clock()) }

    /// How one of the unit's lessons stands, in a few words. Being done in
    /// Learn and finding its idea in practice are two things, so a lesson
    /// not practiced yet still says it's done.
    public func words(for standing: UnitLessonStanding) -> String {
        if standing.mastered { return standing.due ? "Mastered · one to review" : "Mastered" }
        if standing.tries == 0 {
            return isLessonDone(standing.lesson) ? "Lesson done · not practiced yet" : "Not practiced yet"
        }
        let found = "Found \(standing.found) of \(standing.tries)"
        return standing.due ? "\(found) · one to review" : found
    }

    /// Picks a fresh set and goes back to the start card.
    public func newSet() {
        stretch?.cancel()
        stretch = nil
        results = []
        index = 0
        positions = store.pickSet(unit.id, level: level, seed: seeds(), at: clock())
        stage = positions.isEmpty ? .empty : .intro
    }

    /// Puts the first position on the board, starting the engine first if
    /// it isn't running yet.
    public func begin() {
        guard stage == .intro else { return }
        if let started {
            play(on: started)
            return
        }
        guard !isStartingEngine else { return }
        isStartingEngine = true
        engineProblem = nil
        let make = service
        Task { [weak self] in
            do {
                let service = try await make()
                guard let self else { return }
                self.started = service
                self.isStartingEngine = false
                if self.paused {
                    self.beginsOnResume = true
                } else {
                    self.play(on: service)
                }
            } catch {
                guard let self else { return }
                self.isStartingEngine = false
                if !(error is CancellationError) { self.engineProblem = userMessage(for: error) }
            }
        }
    }

    /// The setup for one position: its lead-in, the bot just above the
    /// player, and its goal. A mate is played for its length; anything
    /// else goes on until things settle, as in Practice.
    public func setup(for p: UnitPracticePosition) -> StretchSetup {
        var o = options
        o.level = skill?.level
        let bot = skill?.challenge.level ?? skill?.level ?? StretchSetup.defaultPlayOutBot
        let mates = p.goal == .checkmate
        return StretchSetup(
            fen: p.leadInFen ?? p.fen,
            leadIn: p.leadInFen == nil ? [] : p.leadIn,
            moves: mates ? min(p.length + 1, 10) : p.length,
            botLevel: min(max(bot, 400), UInt16(LevelChoice.highest)),
            goal: p.goal,
            seed: seeds(),
            teach: skill?.teachingAreas ?? [],
            teachTopics: p.topics,
            options: o,
            untilSettled: !mates
        )
    }

    private func play(on service: CoachService) {
        guard let p = current else {
            stage = .summary
            return
        }
        let stretch = StretchModel(
            setup: setup(for: p), service: service, explainer: explainer, usesNotation: usesNotation,
            pacing: pacing
        )
        stretch.onFinish = { [weak self] report in
            self?.finished(p, report: report)
        }
        self.stretch = stretch
        stage = .playing
        stretch.start()
    }

    /// Records how the player's first move went.
    func finished(_ p: UnitPracticePosition, report: StretchReport) {
        guard !results.contains(where: { $0.position.id == p.id }) else { return }
        guard let first = report.moves.first else {
            results.append(UnitPracticeResult(position: p, firstMove: "", outcome: nil))
            return
        }
        let strong = switch first.judgement.verdict {
        case .best, .excellent, .good: true
        default: false
        }
        let san = first.judgement.played.san
        let outcome = store.record(p, firstMove: san, strong: strong, at: clock())
        results.append(UnitPracticeResult(position: p, firstMove: san, outcome: outcome))
    }

    /// "Next position", or the summary after the last.
    public var continueTitle: String { index + 1 < count ? "Next position" : "See how you did" }

    /// After a position's results: the next one, or the summary.
    public func next() {
        stretch?.cancel()
        stretch = nil
        index += 1
        guard index < count, let started else {
            stage = .summary
            return
        }
        play(on: started)
    }

    /// Positions in this set where the player found the idea or played as
    /// well.
    public var goodCount: Int {
        results.filter { $0.outcome == .foundIdea || $0.outcome == .otherStrong }.count
    }

    /// One line for the summary: "6 of 8 played well".
    public var scoreWords: String { "\(goodCount) of \(results.count) played well" }

    /// The screen went out of sight: the position pauses where it is.
    public func pause() {
        paused = true
        stretch?.pause()
    }

    /// The screen is back.
    public func resume() {
        paused = false
        if beginsOnResume {
            beginsOnResume = false
            if let started { play(on: started) }
            return
        }
        stretch?.resume()
    }

    /// Stops engine work for good.
    public func leave() {
        stretch?.cancel()
    }
}
