import Foundation
import Observation

/// One lesson, a step at a time: explain, example, your move, play it out,
/// then the key idea again and the next lesson. Progress is saved as the
/// player goes, so "Continue" brings them back to the step they left.
@MainActor
@Observable
public final class LessonModel {
    public private(set) var lesson: LessonInfo
    /// The step on screen (0-based). Equal to the step count on the end screen.
    public private(set) var index: Int
    /// The line of an example step.
    public var example: BoardPlayback?
    /// The your-move step's state.
    public private(set) var move: LessonMoveModel?
    /// The state of a "play the move written here" step.
    public private(set) var reading: ReadMoveModel?
    /// Explanations of unlisted moves name moves in notation. Can change
    /// while the lesson is open (the notation lesson ends by offering it);
    /// it counts from the next step.
    @ObservationIgnored public var usesNotation: Bool

    public let progress: LearnProgressStore
    /// The player's skill profile: the play-out steps' bot and what it
    /// teaches. Nil: no profile.
    @ObservationIgnored public let skill: SkillStore?
    @ObservationIgnored private let service: @MainActor () async throws -> CoachService
    @ObservationIgnored private let options: ReviewOptions
    @ObservationIgnored private let explainer: any Explainer
    @ObservationIgnored private let level: UInt16?
    @ObservationIgnored private let next: @MainActor (String) -> LessonInfo?
    @ObservationIgnored private let endsUnit: @MainActor (String) -> Bool
    /// Opens the set of practice positions for a unit (by id), offered on
    /// the end screen of the lesson that finishes a unit. Nil: not offered.
    @ObservationIgnored public var practiceUnit: (@MainActor (String) -> Void)?

    /// Opens `lesson` at `step`, or where the player left it (from the start
    /// once it is finished). Opening saves nothing: progress is written when
    /// the player moves on (`advance()`, `goBack()`, `restart()`), so a view
    /// can make this model while it draws.
    public init(
        lesson: LessonInfo,
        step: Int? = nil,
        progress: LearnProgressStore,
        service: @escaping @MainActor () async throws -> CoachService,
        options: ReviewOptions = .standard,
        explainer: any Explainer = Explainers.best(),
        level: UInt16? = nil,
        usesNotation: Bool = false,
        skill: SkillStore? = nil,
        next: @escaping @MainActor (String) -> LessonInfo? = { _ in nil },
        endsUnit: @escaping @MainActor (String) -> Bool = { _ in false }
    ) {
        self.lesson = lesson
        self.progress = progress
        self.skill = skill
        self.service = service
        self.options = options
        self.explainer = explainer
        self.level = level
        self.usesNotation = usesNotation
        self.next = next
        self.endsUnit = endsUnit
        self.index = 0
        show(clamped(step ?? Self.resumeStep(lesson, progress)))
    }

    static func resumeStep(_ lesson: LessonInfo, _ progress: LearnProgressStore) -> Int {
        let p = progress.lesson(lesson.id)
        return p.finished ? 0 : Int(p.atStep)
    }

    public var stepCount: Int { lesson.steps.count }
    /// True on the end screen: the key idea and the next lesson.
    public var isAtEnd: Bool { index >= stepCount }
    public var step: LessonStep? { isAtEnd ? nil : lesson.steps[index] }
    /// For the progress bar: steps done out of all of them.
    public var fraction: Double { stepCount == 0 ? 1 : Double(min(index, stepCount)) / Double(stepCount) }
    public var canGoBack: Bool { index > 0 }

    /// The lesson after this one on the player's path, if any is left.
    public var nextLesson: LessonInfo? { next(lesson.id) }

    /// True when this lesson finishes its unit (the others are all done),
    /// so the end screen says so and offers the unit's practice set.
    public var offersUnitPractice: Bool { practiceUnit != nil && endsUnit(lesson.id) }

    /// The lesson that teaches chess notation ends by offering to show it
    /// in the app.
    public var offersNotation: Bool { lesson.topics.contains(.notation) }

    /// Opens the practice set for this lesson's unit.
    public func startUnitPractice() { practiceUnit?(lesson.unitId) }

    /// Done with this step: save it and show the next (or the end screen).
    public func advance() {
        guard !isAtEnd else { return }
        progress.stepDone(index, of: lesson.id)
        if index + 1 >= stepCount {
            progress.finish(lesson.id)
            show(stepCount)
        } else {
            open(at: index + 1)
        }
    }

    /// Back one step, to look at it again.
    public func goBack() {
        guard index > 0 else { return }
        open(at: index - 1)
    }

    /// The engine the lesson runs on (the app's shared one), for a play-out
    /// step's stretch.
    public func engine() async throws -> CoachService {
        try await service()
    }

    /// The play-out step was played (by the Practice screen the app wires
    /// in): it counts as done.
    public func completePlayOut() {
        guard case .playOut? = step else { return }
        advance()
    }

    /// Starts this lesson again from the top.
    public func restart() { open(at: 0) }

    /// Moves on to `nextLesson`, in place.
    public func startNextLesson() {
        guard let following = nextLesson else { return }
        lesson = following
        open(at: Self.resumeStep(following, progress))
    }

    private func clamped(_ step: Int) -> Int { min(max(step, 0), stepCount) }

    /// Shows `step` and saves it as where the player is.
    private func open(at step: Int) {
        let target = clamped(step)
        show(target)
        if target < stepCount { progress.setStep(target, of: lesson.id) }
    }

    private func show(_ target: Int) {
        index = target
        example = nil
        move = nil
        reading = nil
        switch step {
        case .example(let s)?:
            example = try? BoardPlayback.line(from: s.fen, moves: s.moves.map(\.san))
        case .yourMove(let s)?:
            move = LessonMoveModel(
                step: s, service: service, options: options, explainer: explainer,
                level: level, usesNotation: usesNotation
            )
        case .readMove(let s)?:
            reading = ReadMoveModel(step: s)
        default:
            break
        }
    }

    // MARK: Examples

    /// The note for the example move just played, if the lesson has one.
    public var exampleNote: LessonText? {
        guard case .example(let s)? = step, let playback = example, playback.index > 0,
              playback.index <= s.moves.count
        else { return nil }
        return s.moves[playback.index - 1].note
    }

    public func exampleForward() { example?.stepForward() }
    public func exampleBack() { example?.stepBack() }
}

extension LessonText {
    /// The words to show for the app's "Show chess notation" switch.
    public func shown(notation: Bool) -> String { notation ? self.notation : plain }
}

extension LessonStep {
    /// The position a step's board starts from, if it has one.
    public var boardFen: String? {
        switch self {
        case .explain(let s): s.fen
        case .example(let s): s.fen
        case .yourMove(let s): s.playFen
        case .playOut(let s): s.playFen
        case .readMove(let s): s.playFen
        }
    }

    /// "Learn", "Watch", "Your move", "Play it out": for the step's label.
    public var label: String {
        switch self {
        case .explain: "The idea"
        case .example: "Watch"
        case .yourMove: "Your move"
        case .playOut: "Play it out"
        case .readMove: "Read the move"
        }
    }
}

extension String {
    /// The side to move in a FEN.
    public var sideToMove: Side {
        split(separator: " ").dropFirst().first == "b" ? .black : .white
    }
}

extension PlayOutGoal {
    /// What the play-out asks for, in a few plain words.
    public var words: String {
        switch self {
        case .checkmate: "Checkmate them"
        case .winMaterial: "Win material"
        case .convert: "Turn your advantage into a win"
        case .keepAdvantage: "Keep your advantage"
        case .draw: "Hold the draw"
        }
    }
}
