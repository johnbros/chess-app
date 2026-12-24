import Foundation
import Testing
@testable import ChessCoachKit

/// A service maker for tests that never need the engine.
let noEngine: @Sendable () async throws -> CoachService = { throw CancellationError() }

@MainActor
struct LearnTests {
    private func model(_ skill: SkillStore? = nil, progress: LearnProgressStore = LearnProgressStore(url: nil)) -> LearnModel {
        LearnModel(skill: skill, progress: progress, explainer: TemplateExplainer(), makeService: noEngine)
    }

    @Test func everyLessonIsBuiltIn() {
        let learn = model()
        #expect(learn.units.count == 6)
        #expect(learn.totalLessons == 38)
        #expect(learn.units.map(\.number) == [1, 2, 3, 4, 5, 6])
        #expect(learn.path.lessons.count == 38)
        let lesson = try! #require(learn.lesson("blunder-check/their-move"))
        #expect(lesson.title == "What does their move do?")
        #expect(learn.unit(of: lesson.id)?.title == "Blunder check")
        guard case .yourMove(let step)? = lesson.steps.first(where: { if case .yourMove = $0 { true } else { false } }) else {
            Issue.record("no your-move step")
            return
        }
        #expect(step.leadIn == ["a6"])
        #expect(step.playFen.sideToMove == .white)
    }

    @Test func aNewPlayerStartsWithTheBlunderCheck() {
        let learn = model(SkillStore(url: nil))
        #expect(learn.levelWords == nil)
        let next = try! #require(learn.suggested)
        #expect(next.lesson.id == "blunder-check/their-move")
        #expect(!next.resumes)
        #expect(next.reason.contains("hanging"))
        #expect(learn.orderedUnits.first?.id == "blunder-check")
    }

    @Test func theProfileOrdersThePathButKeepsEverything() {
        let skill = SkillStore(url: nil)
        skill.setSeed(1500, source: "test")
        let learn = model(skill)
        #expect(learn.levelWords != nil)
        #expect(learn.orderedUnits.count == 6)
        #expect(learn.orderedUnits.last?.id == "blunder-check")
        #expect(learn.pathUnit("blunder-check")?.fit == .review)
        #expect(learn.suggested?.unit.id == "openings")
    }

    @Test func progressIsSavedAndResumed() throws {
        let folder = FileManager.default.temporaryDirectory.appending(path: "learn-\(UUID().uuidString)")
        defer { try? FileManager.default.removeItem(at: folder) }
        let file = folder.appending(path: "learn-progress.json")
        let learn = model(progress: LearnProgressStore(url: file))
        let lesson = try #require(learn.lessonModel(for: "blunder-check/their-move"))
        #expect(lesson.index == 0)
        guard case .explain? = lesson.step else { Issue.record("starts with the idea"); return }
        lesson.advance()
        #expect(lesson.index == 1)
        guard case .example(let example)? = lesson.step else { Issue.record("then an example"); return }
        #expect(lesson.example?.steps.count == example.moves.count)
        #expect(lesson.exampleNote == nil)
        lesson.exampleForward()
        #expect(lesson.exampleNote == example.moves[0].note)
        lesson.advance()
        #expect(lesson.move != nil)
        #expect(lesson.move?.isPlayingLeadIn == false)

        // Saved, and opened again at the step they left.
        let again = model(progress: LearnProgressStore(url: file))
        let theirMove = try #require(again.lesson("blunder-check/their-move"))
        #expect(again.status(of: theirMove) == .inProgress(step: 2, of: theirMove.steps.count))
        #expect(again.suggested?.resumes == true)
        #expect(again.suggested?.step == 2)
        let resumed = try #require(again.lessonModel(for: theirMove.id))
        #expect(resumed.index == 2)

        // Through to the end: done, and the next lesson is the next one.
        while !resumed.isAtEnd { resumed.advance() }
        #expect(resumed.fraction == 1)
        #expect(again.status(of: theirMove) == .finished)
        #expect(again.finishedCount(in: try #require(again.unit("blunder-check"))) == 1)
        #expect(resumed.nextLesson?.id == "blunder-check/hanging-pieces")
        resumed.startNextLesson()
        #expect(resumed.lesson.id == "blunder-check/hanging-pieces")
        #expect(resumed.index == 0)
        #expect(again.suggested?.lesson.id == "blunder-check/hanging-pieces")
        // A finished lesson opens from the top.
        #expect(again.lessonModel(for: theirMove.id)?.index == 0)
        #expect(LearnProgressStore(url: file).finishedCount == 1)
    }

    @Test func openingALessonSavesNothing() throws {
        // The Learn screen makes lesson models while it draws; making one
        // must not change the progress it draws from.
        let learn = model()
        let lesson = try #require(learn.lessonModel(for: "blunder-check/their-move"))
        lesson.advance()
        lesson.advance()
        let revision = learn.progress.revision
        let reopened = try #require(learn.lessonModel(for: "blunder-check/their-move"))
        #expect(reopened.index == 2)
        let atStepZero = try #require(learn.lessonModel(for: "blunder-check/their-move", step: 0))
        #expect(atStepZero.index == 0)
        #expect(learn.progress.revision == revision)
        #expect(learn.progress.lesson("blunder-check/their-move").atStep == 2)
        let untouched = try #require(learn.lessonModel(for: "blunder-check/hanging-pieces"))
        #expect(untouched.index == 0)
        #expect(learn.status(of: untouched.lesson) == .notStarted)
        #expect(learn.progress.revision == revision)
    }

    @Test func anUnreadableProgressFileIsMovedAside() throws {
        let folder = FileManager.default.temporaryDirectory.appending(path: "learn-\(UUID().uuidString)")
        try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: folder) }
        let file = folder.appending(path: "learn-progress.json")
        try "{\"version\": 999}".write(to: file, atomically: true, encoding: .utf8)
        let store = LearnProgressStore(url: file)
        #expect(store.finishedCount == 0)
        let kept = try FileManager.default.contentsOfDirectory(atPath: folder.path)
        #expect(kept.contains { $0.contains("unreadable") })
    }

    @Test func goingBackAndPlayOutSteps() throws {
        let learn = model()
        // A lesson with a play-out step: skippable without the Practice screen.
        let withPlayOut = try #require(learn.units.flatMap(\.lessons).first { lesson in
            lesson.steps.contains { if case .playOut = $0 { true } else { false } }
        })
        let lesson = try #require(learn.lessonModel(for: withPlayOut.id))
        while !lesson.isAtEnd {
            if case .playOut(let s)? = lesson.step {
                #expect(!s.goal.words.isEmpty)
                lesson.completePlayOut()
            } else {
                lesson.advance()
            }
        }
        #expect(learn.progress.isFinished(withPlayOut.id))
        lesson.goBack()
        #expect(lesson.index == withPlayOut.steps.count - 1)
        lesson.restart()
        #expect(lesson.index == 0 && !lesson.canGoBack)
    }
}

/// The optional lesson on reading chess notation. None of it needs the
/// engine.
@MainActor
struct NotationLessonTests {
    let id = "extras/reading-moves"

    private func model(progress: LearnProgressStore = LearnProgressStore(url: nil)) -> LearnModel {
        LearnModel(progress: progress, explainer: TemplateExplainer(), makeService: noEngine)
    }

    @Test func itNeverCountsTowardThePath() throws {
        let learn = model()
        let lesson = try #require(learn.extras.first { $0.id == id })
        #expect(learn.totalLessons == 38)
        #expect(!learn.path.lessons.contains(id))
        #expect(learn.unit(of: id) == nil)
        #expect(learn.status(of: lesson) == .notStarted)
        let suggested = learn.suggested

        let open = try #require(learn.lessonModel(for: id))
        open.advance()
        open.advance()
        #expect(learn.status(of: lesson) == .inProgress(step: 2, of: lesson.steps.count))
        #expect(learn.suggested == suggested, "the path's suggestion stays")
        while !open.isAtEnd { open.advance() }
        #expect(learn.status(of: lesson) == .finished)
        #expect(learn.progress.finishedCount == 0)
        #expect(learn.units.allSatisfy { learn.finishedCount(in: $0) == 0 })
        open.practiceUnit = { _ in }
        #expect(!open.offersUnitPractice)
        #expect(open.offersNotation)
        // On from it to the path, with the switch as they left it.
        #expect(open.nextLesson?.id == "blunder-check/their-move")
        open.usesNotation = true
        open.startNextLesson()
        #expect(open.lesson.id == "blunder-check/their-move")
        #expect(!open.offersNotation)
    }

    @Test func itLeadsBackToTheLessonLeftHalfway() throws {
        let learn = model()
        try #require(learn.lessonModel(for: "tactics/pins")).advance()
        let open = try #require(learn.lessonModel(for: id))
        while !open.isAtEnd { open.advance() }
        #expect(open.nextLesson?.id == "tactics/pins")
        #expect(learn.suggested?.lesson.id == "tactics/pins")
    }

    @Test func everyMoveWrittenCanBePlayedByTapping() throws {
        let lesson = try #require(model().lessonModel(for: id))
        var read: [String] = []
        while !lesson.isAtEnd {
            if let reading = lesson.reading {
                let move = try #require(reading.legalMoves.first { $0.san == reading.step.san })
                #expect(reading.words == reading.step.prompt)
                reading.tap(try #require(Square(move.from)))
                #expect(reading.targets.contains(try #require(Square(move.to))))
                reading.tap(try #require(Square(move.to)))
                #expect(reading.isDone)
                #expect(reading.words == reading.step.feedback)
                read.append(reading.step.san)
            }
            lesson.advance()
        }
        #expect(read == ["e4", "Nf6", "Rxe8+", "exd5", "Rfd1", "Qxf7#"])
    }

    @Test func theSwitchCountsFromTheNextStep() throws {
        // Turned on at the end, the next lesson's explanations use it.
        let lesson = try #require(model().lessonModel(for: "blunder-check/their-move", step: 1))
        lesson.usesNotation = true
        lesson.advance()
        #expect(try #require(lesson.move).usesNotation)
    }

    @Test func aWrongMoveSaysWhatWasMisread() throws {
        let lesson = try #require(model().lessonModel(for: id, step: 1))
        let reading = try #require(lesson.reading)
        reading.tap(Square("g1")!)
        reading.tap(Square("f3")!)
        #expect(reading.result?.played == "Nf3")
        #expect(!reading.isDone)
        #expect(reading.words.contains("pawn"))
        // Nothing more moves until they try again.
        reading.tap(Square("e2")!)
        #expect(reading.selected == nil)
        reading.tryAgain()
        #expect(reading.playback.fen == reading.step.playFen)
        #expect(reading.words == reading.step.prompt)
        // Shown by the coach: done, without the praise.
        // The wrong pawn isn't "right".
        reading.tap(Square("d2")!)
        reading.tap(Square("d4")!)
        #expect(!reading.words.contains("Right"))
        reading.showMe()
        #expect(reading.isDone && reading.shown)
        #expect(!reading.words.hasPrefix("Right"))
        #expect(reading.playback.currentStep?.san == "e4")
    }
}

@MainActor
@Suite(.enabled(if: networkPath != nil, "needs Stockfish's network file"), .serialized)
struct LessonMoveTests {
    func step(_ lessonID: String, containing san: String) throws -> YourMoveStep {
        let lesson = try #require(learnLesson(id: lessonID))
        for case .yourMove(let s) in lesson.steps where s.answers.contains(where: { $0.san == san }) {
            return s
        }
        throw CancellationError()
    }

    func waitForJudgement(_ model: LessonMoveModel) async throws {
        for _ in 0..<600 {
            switch model.state {
            case .judged where model.feedback(notation: false) != nil, .failed: return
            default: try await Task.sleep(for: .milliseconds(50))
            }
        }
    }

    @Test func gradesMovesTheLessonListsAndOthers() async throws {
        let service = try await CoachService.start(networkPath: networkPath, threads: 1, hashMegabytes: 16)
        let s = try step("blunder-check/their-move", containing: "Ba4")
        let model = LessonMoveModel(step: s, service: { service }, options: quickOptions, explainer: TemplateExplainer())
        #expect(model.side == .white)
        #expect(model.playback.lastMove == MoveSquares(uci: "a7a6"))
        model.tap(Square("b5")!)
        #expect(model.targets.contains(Square("a4")!))
        model.tap(Square("a4")!)
        try await waitForJudgement(model)
        let good = try #require(model.grade)
        #expect(good.accepted)
        #expect(model.solvedFirstTry)
        #expect(model.headline != nil)
        #expect(model.feedback(notation: false)?.hasPrefix("Right.") == true)

        model.tryAgain()
        #expect(model.state == .choosing)
        // Castling ignores the attacked bishop.
        model.tap(Square("e1")!)
        model.tap(Square("g1")!)
        try await waitForJudgement(model)
        let bad = try #require(model.grade)
        #expect(!bad.accepted)
        // The same words, with the move written out only for players who
        // turned notation on.
        #expect(model.feedback(notation: true)?.contains("axb5") == true)
        #expect(model.feedback(notation: false)?.contains("axb5") == false)
        #expect(model.feedback(notation: false)?.contains("takes it on b5") == true)
        model.showAnswer()
        #expect(model.showingAnswer)
        #expect(model.playback.currentStep?.san.hasPrefix("Ba4") == true)
        model.showOwnLine()
        #expect(!model.showingAnswer)

        // A move the lesson doesn't list gets the coach's own words.
        model.tryAgain()
        model.tap(Square("h2")!)
        model.tap(Square("h3")!)
        try await waitForJudgement(model)
        #expect(model.grade?.accepted == false)
        #expect(model.grade?.feedback == .generated)
        #expect(model.feedback(notation: false)?.isEmpty == false)
        #expect(model.attempts == 3)
    }

    @Test func promotingAsksForThePiece() async throws {
        let service = try await CoachService.start(networkPath: networkPath, threads: 1, hashMegabytes: 16)
        let s = try step("endgames-ahead/dont-stalemate", containing: "f8=R")
        let model = LessonMoveModel(step: s, service: { service }, options: quickOptions, explainer: TemplateExplainer())
        model.tap(Square("f7")!)
        model.tap(Square("f8")!)
        #expect(model.promotionChoices.count == 4)
        #expect(model.state == .choosing)
        model.promote(to: .rook)
        try await waitForJudgement(model)
        #expect(model.grade?.accepted == true)
        #expect(model.judgement?.played.san == "f8=R")
    }
}
