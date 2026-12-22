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

/// Where practice positions come from.
public enum PracticeSource: Hashable, Sendable {
    /// Positions the player got wrong in their own games, on a schedule.
    case ownMistakes
    /// The bundled positions from other people's games.
    case otherGames
}

/// Practice: short reps from real games. A position from the player's
/// practice window, "your move", a few moves against the bot, then what
/// went right and wrong. The start card lets the player pick the
/// difficulty; each finished stretch goes into the history so the next pick
/// is fresh.
///
/// The positions are the player's own mistakes when some are due
/// (docs/OWN_GAMES.md), or come from other people's games; the player can
/// switch. A finding from the report (`practise(_:)`) narrows either to
/// what works on it.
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
        /// None of the player's own positions is due now.
        case caughtUp
    }

    public private(set) var stage: Stage = .ready
    public private(set) var difficulty: PracticeDifficulty
    public private(set) var pick: PracticePick?
    public private(set) var stretch: StretchModel?
    public private(set) var source: PracticeSource
    /// The player's own position that `pick` is, from their games.
    public private(set) var mistake: OwnMistake?
    /// How the own position on the board went, once it's played.
    public private(set) var ownResult: OwnMistakeResult?
    /// What practice is narrowed to, from the report.
    public private(set) var finding: Finding?
    /// Stretches finished on this screen.
    public private(set) var finished = 0
    /// True while the engine starts, after "Play it" the first time.
    public private(set) var isStartingEngine = false
    /// Why the engine didn't start, for the start card.
    public private(set) var engineProblem: String?

    public let skill: SkillStore
    public let history: PracticeHistoryStore
    /// The player's own positions; nil leaves only other people's games.
    public let own: OwnGamesStore?
    /// Looks through the player's games when there's nothing from them yet.
    public let lookThrough: LookThroughModel?
    /// The player chose where positions come from, so it's left alone.
    /// The day's choice: tomorrow, what's due comes first again.
    @ObservationIgnored private var choseSource: Date?
    /// Own positions shown today, the latest last.
    @ObservationIgnored private var shownOwn: [String] = []
    @ObservationIgnored private var shownDay: Date?
    @ObservationIgnored private let clock: () -> Date
    /// Own positions played since practice was narrowed to a finding: once
    /// they've all come up, other people's games carry on.
    @ObservationIgnored private var playedForFinding: Set<String> = []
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
        own: OwnGamesStore? = nil,
        lookThrough: LookThroughModel? = nil,
        explainer: any Explainer = Explainers.best(),
        options: ReviewOptions = StretchModel.defaultOptions,
        difficulty: PracticeDifficulty? = nil,
        pacing: Duration = .milliseconds(450),
        seeds: @escaping () -> UInt64 = { UInt64.random(in: 1...UInt64.max) },
        clock: @escaping () -> Date = { Date() },
        makeService: @escaping @Sendable () async throws -> CoachService = { try await SharedCoach.service() }
    ) {
        self.service = service
        self.makeService = makeService
        self.skill = skill
        self.history = history
        self.own = own
        self.lookThrough = lookThrough
        self.source = (own?.counts().ready ?? 0) > 0 ? .ownMistakes : .otherGames
        self.explainer = explainer
        self.options = options
        self.pacing = pacing
        self.seeds = seeds
        self.clock = clock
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
        if stage != .playing { pickNext() }
    }

    /// Chooses where the positions come from.
    public func choose(_ source: PracticeSource) {
        choseSource = clock()
        guard source != self.source || finding != nil else { return }
        self.source = source
        finding = nil
        pickNext()
    }

    /// Narrows practice to one finding from the report: the player's own
    /// positions for it, due or not, or others that work on the same thing
    /// when they have none.
    public func practise(_ finding: Finding) {
        self.finding = finding
        playedForFinding = []
        let c = own?.counts(for: finding.kind)
        source = (c?.ready ?? 0) + (c?.waiting ?? 0) > 0 ? .ownMistakes : .otherGames
        pickNext()
    }

    /// Back to practising everything.
    public func clearFinding() {
        finding = nil
        choseSource = nil
        settleSource()
        pickNext()
    }

    /// Their own mistakes when some are due, else other games, unless the
    /// player chose.
    private func settleSource() {
        if let chosen = choseSource, !Calendar.current.isDate(chosen, inSameDayAs: clock()) { choseSource = nil }
        guard choseSource == nil, finding == nil, let own else { return }
        source = own.counts().ready > 0 ? .ownMistakes : .otherGames
    }

    /// Takes in games reviewed since, once the screen shows, and offers what
    /// they bring if the player hasn't started anything.
    private func refreshOwn() {
        guard let lookThrough else { return }
        Task { [weak self] in
            await lookThrough.refresh()
            self?.checkDue()
        }
    }

    /// Something may have come due, or games been looked through, while the
    /// start card or the caught-up screen shows: offer it. A position the
    /// player already pressed "Play it" on stays.
    public func checkDue() {
        guard stage != .playing, !isStartingEngine else { return }
        let before = source
        settleSource()
        if source != before || stage == .caughtUp { pickNext() }
    }

    /// Caught up: on to other people's games, until something is due again.
    public func playOtherGames() {
        source = .otherGames
        pickNext()
    }

    /// A new position for the start card. `early`: one of their own though
    /// none is due.
    public func pickNext(early: Bool = false) {
        stretch?.cancel()
        stretch = nil
        ownResult = nil
        if let day = shownDay, !Calendar.current.isDate(day, inSameDayAs: clock()) { shownOwn = [] }
        shownDay = clock()
        if source == .ownMistakes, let own {
            let next = own.pick(for: finding?.kind, seen: shownOwn, early: early || finding != nil)
            if finding != nil, next.map({ playedForFinding.contains($0.id) }) ?? true {
                source = .otherGames
            } else {
                mistake = next
                if let id = next?.id {
                    shownOwn.removeAll { $0 == id }
                    shownOwn.append(id)
                }
                pick = next.map(ownPick)
                stage = pick == nil ? .caughtUp : .ready
                return
            }
        }
        mistake = nil
        if let area = finding?.area {
            pick = pickPracticePositionFor(
                area: area, tracker: skill.skillTracker, history: history.history, difficulty: difficulty, seed: seeds()
            )
        } else {
            pick = pickPracticePosition(
                tracker: skill.skillTracker, history: history.history, difficulty: difficulty, seed: seeds()
            )
        }
        stage = pick == nil ? .empty : .ready
    }

    /// An own position against the bot that's right for the player: how hard
    /// it is was settled by the game.
    private func ownPick(_ m: OwnMistake) -> PracticePick {
        let level = skill.skillTracker.level()
        return PracticePick(
            position: m.position,
            botLevel: practiceBotLevel(level: level, challenge: skill.challenge.level, difficulty: .rightForYou),
            windowLow: m.position.rating, windowHigh: m.position.rating
        )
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
        let mistake = self.mistake
        stretch.onFinish = { [weak self, weak stretch] report in
            guard let self else { return }
            if let mistake {
                // They've seen this one, so it says nothing new about their
                // level, as with a move played after a hint.
                self.finishedOwn(mistake, report: report)
                return
            }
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

    /// Records how the first move in one of their own positions went, which
    /// decides when it comes back.
    func finishedOwn(_ mistake: OwnMistake, report: StretchReport) {
        guard let own, let first = report.moves.first?.judgement else { return }
        finished += 1
        playedForFinding.insert(mistake.id)
        guard let result = own.record(mistake, firstMove: first.played.san, strong: !first.verdict.isError) else { return }
        ownResult = OwnMistakeResult(mistake: mistake, result: result)
    }

    /// After the results: the next position, straight onto the board.
    public func next() {
        pickNext()
        begin()
    }

    /// Back to the start card with a new position.
    public func backToStart() {
        settleSource()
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
        refreshOwn()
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
