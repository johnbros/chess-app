import Foundation
import Testing
@testable import ChessCoachKit

/// The sets of real positions at the end of each Learn unit
/// (docs/UNIT_PRACTICE.md).
@MainActor
struct UnitPracticeTests {
    private let noon = Date(timeIntervalSince1970: 1_800_000_000)

    private func learn(_ store: UnitPracticeStore = UnitPracticeStore(url: nil)) -> LearnModel {
        // Progress in memory: the default is the app's own saved file.
        LearnModel(
            progress: LearnProgressStore(url: nil), unitPractice: store,
            explainer: TemplateExplainer(), makeService: noEngine
        )
    }

    private func model(_ unitID: String, store: UnitPracticeStore = UnitPracticeStore(url: nil)) throws
        -> UnitPracticeModel
    {
        let unit = try #require(learn(store).unit(unitID))
        return UnitPracticeModel(
            unit: unit, store: store, skill: nil, service: { throw CancellationError() },
            explainer: TemplateExplainer(), seeds: { 7 }, clock: { noon }
        )
    }

    @Test func everyUnitHasASet() throws {
        for unit in learn().units {
            let m = try model(unit.id)
            #expect(m.stage == .intro, "\(unit.id) has no positions")
            #expect(m.count == 8, "\(unit.id) set has \(m.count)")
            // Mixed: more than one of the unit's lessons in each set.
            let lessons = Set(m.positions.map(\.lesson).filter { $0.hasPrefix(unit.id + "/") })
            #expect(lessons.count >= 3, "\(unit.id) set covers \(lessons.count) lessons")
            #expect(m.summary.lessons.count == unit.lessons.count)
        }
    }

    @Test func positionsAreSetUpLikePractice() throws {
        let m = try model("tactics")
        for p in m.positions {
            let setup = m.setup(for: p)
            #expect(setup.teachTopics == p.topics)
            #expect(setup.goal == p.goal)
            if p.goal == .checkmate {
                #expect(!setup.untilSettled)
                #expect(setup.moves >= p.length)
            } else {
                #expect(setup.untilSettled)
            }
            #expect((400...2600).contains(setup.botLevel))
        }
        // The endings: a draw to hold is played until it settles.
        let behind = try model("endgames-behind")
        let draw = try #require(behind.positions.first { $0.goal == .draw })
        #expect(behind.setup(for: draw).untilSettled)
    }

    @Test func outcomesAreRecordedAndMissedOnesComeBack() throws {
        let file = FileManager.default.temporaryDirectory.appending(path: "unit-\(UUID().uuidString).json")
        defer { try? FileManager.default.removeItem(at: file) }
        let store = UnitPracticeStore(url: file)
        let m = try model("tactics", store: store)
        let p = try #require(m.positions.first { $0.lesson.hasPrefix("tactics/") })
        let idea = try #require(p.ideaMoves.first)
        #expect(store.record(p, firstMove: idea, strong: true, at: noon) == .foundIdea)

        let missed = try #require(m.positions.last { $0.id != p.id })
        #expect(store.record(missed, firstMove: "Kh1", strong: false, at: noon) == .missed)
        let lesson = try #require(store.summary("tactics", at: noon).lessons.first { $0.lesson == missed.lesson })
        #expect(lesson.tries >= 1)

        // Saved, and read back.
        let again = UnitPracticeStore(url: file)
        let tomorrow = noon.addingTimeInterval(24 * 3600)
        let later = again.summary("tactics", at: tomorrow).lessons.first { $0.lesson == missed.lesson }
        #expect(later?.due == true)
        // The missed position is back in the next day's set.
        let next = again.pickSet("tactics", level: 800, seed: 99, at: tomorrow)
        #expect(next.contains { $0.id == missed.id })
    }

    @Test func aStrongMoveThatIsNotTheIdeaStillCounts() throws {
        let m = try model("tactics")
        let p = try #require(m.positions.first)
        let found = UnitPracticeResult(position: p, firstMove: p.best, outcome: .foundIdea)
        #expect(found.headline == "You found it")
        let other = UnitPracticeResult(position: p, firstMove: "Qd2", outcome: .otherStrong)
        #expect(other.words.hasPrefix("Qd2 is a good move too."))
        #expect(other.words.contains(p.idea))
        let missed = UnitPracticeResult(position: p, firstMove: "Kh1", outcome: .missed)
        #expect(missed.words.contains("comes back"))
    }

    @Test func theLessonThatFinishesTheUnitOffersTheSet() throws {
        let l = learn()
        let unit = try #require(l.unit("tactics"))
        let last = try #require(unit.lessons.last)
        // The last lesson on its own doesn't finish the unit: the others
        // are still to do.
        #expect(!l.endsUnit(last.id))
        for other in unit.lessons.dropLast() { l.progress.finish(other.id) }
        #expect(l.endsUnit(last.id))
        #expect(!l.endsUnit(unit.lessons[0].id))
        let lesson = try #require(l.lessonModel(for: last.id))
        #expect(!lesson.offersUnitPractice)  // nothing to open it with yet
        var opened: String?
        lesson.practiceUnit = { opened = $0 }
        #expect(lesson.offersUnitPractice)
        lesson.startUnitPractice()
        #expect(opened == "tactics")
    }

    @Test func aLessonDoneInLearnSaysSoBeforeItsPracticed() throws {
        let l = learn()
        let unit = try #require(l.unit("tactics"))
        l.progress.finish("tactics/forks")
        let m = try #require(l.unitPracticeModel(for: unit.id))
        func words(_ id: String) -> String? {
            m.summary.lessons.first { $0.lesson == id }.map(m.words(for:))
        }
        #expect(words("tactics/forks") == "Lesson done · not practiced yet")
        #expect(words("tactics/pins") == "Not practiced yet")
        let fork = try #require(
            l.unitPractice.pickSet("tactics", level: 750, seed: 1).first { $0.lesson.hasPrefix("tactics/") }
        )
        l.unitPractice.record(fork, firstMove: fork.best, strong: true)
        #expect(words(fork.lesson) == "Found 1 of 1")
    }
}

/// A whole position played with the engine: the lesson's idea first.
@Suite(.enabled(if: networkPath != nil, "needs Stockfish's network file"), .serialized)
struct UnitPracticeEngineTests {
    @MainActor @Test func playingTheIdeaCountsAsFound() async throws {
        let service = try await CoachService.start(networkPath: networkPath, threads: 1, hashMegabytes: 16)
        let store = UnitPracticeStore(url: nil)
        let unit = try #require(LearnModel(explainer: TemplateExplainer(), makeService: noEngine).unit("tactics"))
        var options = StretchModel.defaultOptions
        options.limits = SearchLimits(depth: 8, nodes: nil, movetimeMs: nil)
        let m = UnitPracticeModel(
            unit: unit, store: store, skill: nil, service: { service }, explainer: TemplateExplainer(),
            options: options, pacing: .zero, seeds: { 3 }
        )
        m.begin()
        for _ in 0..<400 where m.stretch == nil { try await Task.sleep(for: .milliseconds(25)) }
        let stretch = try #require(m.stretch)
        let p = try #require(m.current)
        for _ in 0..<2400 where stretch.stage != .yourMove {
            if case .failed(let why) = stretch.stage { Issue.record("failed: \(why)"); return }
            try await Task.sleep(for: .milliseconds(25))
        }
        let idea = try #require(p.ideaMoves.first)
        let move = try #require(stretch.legalMoves.first { $0.san.trimmingCharacters(in: ["+", "#"]) == idea.trimmingCharacters(in: ["+", "#"]) })
        stretch.play(move)
        for _ in 0..<2400 where stretch.stage != .yourMove && stretch.stage != .done {
            try await Task.sleep(for: .milliseconds(25))
        }
        stretch.stopEarly()
        for _ in 0..<2400 where m.currentResult == nil {
            try await Task.sleep(for: .milliseconds(25))
        }
        let result = try #require(m.currentResult)
        #expect(result.outcome == .foundIdea)
        #expect(m.continueTitle == "Next position")
    }
}
