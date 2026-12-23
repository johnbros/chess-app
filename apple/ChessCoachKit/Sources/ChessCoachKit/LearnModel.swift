import Foundation
import Observation

/// Where the player stands in one lesson.
public enum LessonStatus: Equatable, Sendable {
    case notStarted
    /// Started and left at `step` (0-based) of `of`.
    case inProgress(step: Int, of: Int)
    case finished
}

/// The suggested next lesson, with its unit and the one-line reason.
public struct SuggestedNext: Equatable, Sendable {
    public let lesson: LessonInfo
    public let unit: LearnUnit
    /// The step it opens at.
    public let step: Int
    /// Started before: "Continue" rather than "Start".
    public let resumes: Bool
    public let reason: String
}

/// A lesson another screen asked the Learn screen to open.
public struct LessonRequest: Equatable, Sendable {
    public let id: String
    /// The step to open it at; nil for where they left it.
    public let step: Int?

    public init(id: String, step: Int?) {
        self.id = id
        self.step = step
    }
}

/// The Learn path: every unit and lesson (built into the core), ordered for
/// the player by their skill profile, with their progress, and the lesson to
/// take next. The profile orders the path; it never hides any of it.
@MainActor
@Observable
public final class LearnModel {
    /// Every unit, in curriculum order.
    public let units: [LearnUnit]
    /// Optional lessons beside the path (reading notation). They open and
    /// keep progress like any other, and never count toward the path.
    public let extras: [LessonInfo]
    public let progress: LearnProgressStore
    /// The record of the sets of practice positions at the end of each
    /// unit (docs/UNIT_PRACTICE.md).
    public let unitPractice: UnitPracticeStore
    /// The player's skill profile, which orders the path. Nil: the
    /// curriculum's own order.
    public let skill: SkillStore?
    public var options: ReviewOptions
    /// Explanations of unlisted moves name moves in notation.
    public var usesNotation = false
    /// A lesson to open next time the Learn screen shows (Home's "Start
    /// lesson"). The screen opens it and clears this.
    public var requestedLesson: LessonRequest?
    public private(set) var service: CoachService?

    @ObservationIgnored private let explainer: any Explainer
    @ObservationIgnored private let makeService: @Sendable () async throws -> CoachService
    @ObservationIgnored private var engineStart: Task<CoachService, any Error>?
    @ObservationIgnored private let lessonsByID: [String: (LessonInfo, LearnUnit)]
    /// The summary of an empty profile, for when there is none.
    @ObservationIgnored private let noProfile: SkillSummary

    public init(
        skill: SkillStore? = nil,
        progress: LearnProgressStore = LearnProgressStore(url: nil),
        unitPractice: UnitPracticeStore = UnitPracticeStore(url: nil),
        options: ReviewOptions = .standard,
        explainer: any Explainer = Explainers.best(),
        service: CoachService? = nil,
        makeService: @escaping @Sendable () async throws -> CoachService = { try await SharedCoach.service() }
    ) {
        let units = learnUnits()
        self.units = units
        var byID: [String: (LessonInfo, LearnUnit)] = [:]
        for unit in units {
            for lesson in unit.lessons { byID[lesson.id] = (lesson, unit) }
        }
        self.lessonsByID = byID
        self.extras = learnExtras()
        self.noProfile = (try! SkillTracker(json: nil)).summary()
        self.skill = skill
        self.progress = progress
        self.unitPractice = unitPractice
        self.options = options
        self.explainer = explainer
        self.service = service
        self.makeService = makeService
    }

    /// The path for the player as they are now. Recomputed when the profile
    /// or the progress changes (it is quick: a few dozen lessons).
    public var path: LearnPath {
        _ = progress.revision
        return learnPath(summary: skill?.summary ?? noProfile, progress: progress.tracker)
    }

    /// The units in the order to take them.
    public var orderedUnits: [LearnUnit] {
        path.units.compactMap { unit($0.unitId) }
    }

    public func pathUnit(_ unitID: String) -> PathUnit? {
        path.units.first { $0.unitId == unitID }
    }

    public var suggested: SuggestedNext? {
        guard let s = path.suggested, let found = lessonsByID[s.lessonId] else { return nil }
        return SuggestedNext(lesson: found.0, unit: found.1, step: Int(s.step), resumes: s.resumes, reason: s.reason)
    }

    /// A lesson by its full id, on the path or beside it.
    public func lesson(_ id: String) -> LessonInfo? {
        lessonsByID[id]?.0 ?? extras.first { $0.id == id }
    }
    public func unit(_ id: String) -> LearnUnit? { units.first { $0.id == id } }
    public func unit(of lessonID: String) -> LearnUnit? { lessonsByID[lessonID]?.1 }

    public func status(of lesson: LessonInfo) -> LessonStatus {
        let p = progress.lesson(lesson.id)
        if p.finished { return .finished }
        if p.inProgress { return .inProgress(step: Int(p.atStep), of: lesson.steps.count) }
        return .notStarted
    }

    public func finishedCount(in unit: LearnUnit) -> Int {
        unit.lessons.filter { progress.isFinished($0.id) }.count
    }

    /// Lessons on the path.
    public var totalLessons: Int { lessonsByID.count }

    /// "about 750", once the profile has something to go on.
    public var levelWords: String? {
        guard let skill, skill.hasEvidence else { return nil }
        return skill.levelWords
    }

    /// The lesson to go on to after `id`: the next unfinished one on the
    /// path after it, else the first unfinished one anywhere.
    public func nextLesson(after id: String) -> LessonInfo? {
        let order = path.lessons
        // From an optional lesson, on to what the Learn screen suggests.
        if !order.contains(id), let suggested { return suggested.lesson }
        let start = (order.firstIndex(of: id) ?? -1) + 1
        let rest = order[start...] + order[..<min(start, order.count)]
        return rest.first { $0 != id && !progress.isFinished($0) }.flatMap { lesson($0) }
    }

    /// The model for one lesson's screen, opened where the player left it
    /// (or at `step`).
    public func lessonModel(for id: String, step: Int? = nil) -> LessonModel? {
        guard let lesson = lesson(id) else { return nil }
        return LessonModel(
            lesson: lesson,
            step: step,
            progress: progress,
            service: { [weak self] in
                guard let self else { throw CancellationError() }
                return try await self.engine()
            },
            options: options,
            explainer: explainer,
            level: skill?.level,
            usesNotation: usesNotation,
            skill: skill,
            next: { [weak self] in self?.nextLesson(after: $0) },
            endsUnit: { [weak self] in self?.endsUnit($0) ?? false }
        )
    }

    /// True when finishing `lessonID` finishes its unit: every other lesson
    /// in it is done. The unit's last lesson taken on its own doesn't.
    public func endsUnit(_ lessonID: String) -> Bool {
        guard let unit = unit(of: lessonID) else { return false }
        return unit.lessons.allSatisfy { $0.id == lessonID || progress.isFinished($0.id) }
    }

    /// The set of practice positions at the end of `unitID`, played against
    /// the bot on the shared engine.
    public func unitPracticeModel(for unitID: String) -> UnitPracticeModel? {
        guard let unit = unit(unitID) else { return nil }
        return UnitPracticeModel(
            unit: unit,
            store: unitPractice,
            skill: skill,
            service: { [weak self] in
                guard let self else { throw CancellationError() }
                return try await self.engine()
            },
            explainer: explainer,
            usesNotation: usesNotation,
            isLessonDone: { [weak self] in self?.progress.isFinished($0) ?? false }
        )
    }

    /// Where the unit's lessons stand in its practice set.
    public func unitPracticeSummary(_ unitID: String) -> UnitPracticeSummary {
        unitPractice.summary(unitID)
    }

    /// The engine, started the first time a lesson needs it: the app's
    /// shared one (`SharedCoach`) unless `makeService` says otherwise.
    public func engine() async throws -> CoachService {
        if let service { return service }
        let starting: Task<CoachService, any Error>
        if let engineStart {
            starting = engineStart
        } else {
            let make = makeService
            starting = Task { try await make() }
            engineStart = starting
        }
        do {
            let started = try await starting.value
            service = started
            return started
        } catch {
            engineStart = nil
            throw error
        }
    }
}
