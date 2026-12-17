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
    /// The review screen shows the whole game, move by move, instead of a
    /// key moment.
    public var showsWholeGame = false
    /// Select the first key moment when a review finishes. On by default on
    /// the Mac, where it sits beside the list; off on iPhone, where selecting
    /// opens the moment and would skip the summary.
    public var selectsFirstMoment: Bool
    /// Explanations by ply, filled in after the review.
    public private(set) var explanations: [UInt32: Explanation] = [:]
    /// Moves the player asked about with "Explain this move" whose words are
    /// still being written.
    public private(set) var explainingMoves: Set<UInt32> = []
    /// Moves the player asked about, by ply, so a change of side or notation
    /// rewrites them too.
    @ObservationIgnored private var askedMoves: Set<UInt32> = []
    /// Explanations name moves in chess notation ("Nf6") instead of words
    /// ("your knight"). Off by default: most players learning don't read it.
    public private(set) var usesNotation = false
    /// The side the player was in this game. The coach then talks about the
    /// other side's moves as "they" ("their knight") instead of "you". Nil:
    /// whoever moved is "you".
    public private(set) var player: Side?
    /// Names the player goes by (their chess.com username), so a pasted game
    /// of theirs is told from their side without asking.
    @ObservationIgnored public var knownNames: @MainActor () -> [String] = { [] }
    public private(set) var service: CoachService?
    /// The player's skill profile. Reviews are pitched at its level, and a
    /// game is added to it once the player says which side they played.
    public let skill: SkillStore?
    /// The side this game was added to the profile as, once it has been.
    public private(set) var recordedSide: Side?
    @ObservationIgnored private var recordedToken: UUID?
    /// Bumped on every side change, so a recording that finishes after the
    /// player changed their mind is taken back.
    @ObservationIgnored private var sideChanges = 0
    /// Bumped for every new game on screen.
    @ObservationIgnored private var gameRun = 0
    /// The last change to the profile, so changes land in order.
    @ObservationIgnored private var recording: Task<Void, Never>?

    private let makeService: @Sendable () async throws -> CoachService
    private let explainer: any Explainer
    @ObservationIgnored private var task: Task<Void, Never>?
    @ObservationIgnored private var engineStart: Task<CoachService, any Error>?
    /// Bumped by each review, so a replaced one can tell it is stale.
    @ObservationIgnored private var generation = 0
    /// The PGN of the review on screen, to add to the profile.
    @ObservationIgnored private var reviewedPgn = ""

    public init(
        options: ReviewOptions = .standard,
        explainer: any Explainer = Explainers.best(),
        service: CoachService? = nil,
        skill: SkillStore? = nil,
        makeService: @escaping @Sendable () async throws -> CoachService = {
            try await CoachService.startForThisDevice(networkPath: NetworkLocator.find())
        }
    ) {
        self.options = options
        self.explainer = explainer
        #if os(macOS)
        self.selectsFirstMoment = true
        #else
        self.selectsFirstMoment = false
        #endif
        self.service = service
        self.skill = skill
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

    /// The words on any move of the game, once written: a key moment's, or
    /// one the player asked about.
    public func explanation(for move: MoveJudgement) -> Explanation? {
        explanations[move.ply]
    }

    public func isExplaining(_ move: MoveJudgement) -> Bool {
        explainingMoves.contains(move.ply)
    }

    /// "Explain this move": any move of the game, either side's, a key
    /// moment or not. Written on request, not ahead of time, so a long game
    /// costs nothing until the player is curious.
    public func explainMove(_ move: MoveJudgement) {
        guard phase == .done, explanations[move.ply] == nil, !explainingMoves.contains(move.ply) else { return }
        askedMoves.insert(move.ply)
        let mine = generation
        Task { await self.explain(move) { mine == self.generation } }
    }

    private func explain(_ move: MoveJudgement, while current: () -> Bool) async {
        explainingMoves.insert(move.ply)
        defer { if current() { explainingMoves.remove(move.ply) } }
        var request = move.explainRequest(playerLevel: review?.options.level, player: player)
        request.notation = usesNotation
        let text = try? await explainer.explain(request)
        guard current() else { return }
        if let text { explanations[move.ply] = text }
    }

    /// Switches explanations between plain words and notation, and redoes
    /// the ones already written.
    public func setUsesNotation(_ on: Bool) {
        guard on != usesNotation else { return }
        usesNotation = on
        rewriteExplanations()
    }

    /// Sets the side the player was, and rewords the explanations to match.
    public func setPlayer(_ side: Side?) {
        guard side != player else { return }
        player = side
        // The moments' boards, headlines and standings follow the side too.
        if let review { moments = KeyMoment.moments(in: review, player: side) }
        rewriteExplanations()
        recordGame()
    }

    /// Keeps the skill profile in step with the side the player says they
    /// played: adds the game as that side, takes it back if they pick
    /// "Both", and swaps it if they change sides.
    private func recordGame() {
        guard let skill, phase == .done, let review, let players = service?.humanPlayers else { return }
        sideChanges += 1
        let change = sideChanges
        let run = gameRun
        if let token = recordedToken {
            skill.takeBack(token)
            recordedToken = nil
            recordedSide = nil
        }
        guard let side = player else { return }
        let pgn = reviewedPgn
        let previous = recording
        recording = Task {
            await previous?.value
            guard let token = try? await skill.record(pgn: pgn, review: review, side: side, players: players)
            else { return }
            // A new game is on screen: this one stays recorded as picked.
            guard run == self.gameRun else { return }
            // The player changed sides while it was being recorded.
            guard change == self.sideChanges else {
                skill.takeBack(token)
                return
            }
            self.recordedToken = token
            self.recordedSide = side
        }
    }

    private func rewriteExplanations() {
        guard phase == .done else { return }
        task?.cancel()
        // A new generation, so explanations still being written in the old
        // setting go nowhere.
        generation += 1
        let mine = generation
        let asked = review?.moves.filter { askedMoves.contains($0.ply) } ?? []
        explainingMoves = Set(asked.map(\.ply))
        task = Task {
            self.explanations = [:]
            await self.explainMoments { mine == self.generation }
            // Then the moves the player asked about, in the new words.
            for move in asked {
                guard !Task.isCancelled, mine == self.generation else { return }
                if self.explanations[move.ply] == nil {
                    await self.explain(move) { mine == self.generation }
                } else {
                    self.explainingMoves.remove(move.ply)
                }
            }
        }
    }

    /// The moves this review judged, for the your-move screen to reuse, so a
    /// move gets the same verdict there as in the review.
    public func judgements(at fen: String) -> [MoveJudgement] {
        review?.moves.filter { $0.fenBefore == fen } ?? []
    }

    /// Loads a PGN file's text into the editor.
    public func load(contentsOf url: URL) throws {
        #if canImport(Darwin)
        let scoped = url.startAccessingSecurityScopedResource()
        defer { if scoped { url.stopAccessingSecurityScopedResource() } }
        #endif
        let data = try Data(contentsOf: url)
        // Some PGN tools still write Latin-1.
        pgnText = String(data: data, encoding: .utf8) ?? String(decoding: data, as: UTF8.self)
        if pgnText.contains("\u{FFFD}"), let latin = String(data: data, encoding: .isoLatin1) {
            pgnText = latin
        }
    }

    /// Starts reviewing `pgnText`, replacing any review under way.
    public func startReview() {
        task?.cancel()
        task = Task { await self.reviewNow() }
    }

    /// Back to an empty screen, ready for another game.
    public func clear() {
        cancel()
        pgnText = ""
        player = nil
        recordedSide = nil
        recordedToken = nil
        gameRun += 1
        generation += 1
        explanations = [:]
        askedMoves = []
        explainingMoves = []
        moments = []
        showsWholeGame = false
        review = nil
        game = nil
        selectedMomentID = nil
        phase = .idle
    }

    public func cancel() {
        task?.cancel()
        task = nil
        generation += 1
        explainingMoves = []
        if isBusy { phase = .idle }
    }

    /// Reviews `pgnText` and returns when done (or failed). Starting another
    /// review makes this one's results go nowhere.
    public func reviewNow() async {
        generation += 1
        let mine = generation
        func current() -> Bool { mine == generation }

        let pgn = pgnText
        // A new game: whose side the player was is asked again.
        player = nil
        recordedSide = nil
        recordedToken = nil
        gameRun += 1
        reviewedPgn = pgn
        explanations = [:]
        askedMoves = []
        explainingMoves = []
        showsWholeGame = false
        moments = []
        review = nil
        game = nil
        selectedMomentID = nil
        do {
            let game = try importPgn(pgn: pgn)
            self.game = game
            guard !game.moves.isEmpty else {
                phase = .failed("No moves found. Paste a game in PGN, like the ones chess.com and Lichess export.")
                return
            }
            let service = try await engine()
            guard current() else { return }
            phase = .reviewing(ReviewProgress(analysed: 0, total: game.moves.count + 1))
            // How players at about this level would play each mistake: the
            // player's level from their profile, or else the players'
            // ratings when the game has them.
            var options = self.options
            if options.level == nil { options.level = skill?.level ?? Self.level(of: game.headers) }
            let review = try await service.review(pgn: pgn, options: options) { progress in
                Task { @MainActor [weak self] in
                    guard let self, mine == self.generation,
                          case .reviewing(let shown) = self.phase,
                          progress.analysed > shown.analysed
                    else { return }
                    self.phase = .reviewing(progress)
                }
            }
            guard current() else { return }
            // Showing a new review starts a new generation of explanations.
            show(review)
            // A game of theirs from chess.com: told from their side, as if
            // they had picked it.
            if let side = Self.side(of: game.headers, names: knownNames()) {
                setPlayer(side)
                return
            }
            let shown = generation
            await explainMoments { shown == self.generation }
        } catch is CancellationError {
            if current(), isBusy { phase = .idle }
        } catch {
            if current() { phase = .failed(userMessage(for: error)) }
        }
    }

    /// The side a player going by one of `names` had in a game, from its
    /// White and Black headers (any case). Nil when neither matches.
    public static func side(of headers: GameHeaders, names: [String]) -> Side? {
        let known = Set(names.map { $0.trimmingCharacters(in: .whitespaces).lowercased() }.filter { !$0.isEmpty })
        func matches(_ name: String?) -> Bool {
            name.map { known.contains($0.trimmingCharacters(in: .whitespaces).lowercased()) } ?? false
        }
        switch (matches(headers.white), matches(headers.black)) {
        case (true, false): return .white
        case (false, true): return .black
        default: return nil
        }
    }

    /// The players' average rating, or the one rating the game has.
    static func level(of headers: GameHeaders) -> UInt16? {
        switch (headers.whiteElo, headers.blackElo) {
        case let (white?, black?): return UInt16((UInt32(white) + UInt32(black)) / 2)
        case let (white, black): return white ?? black
        }
    }

    /// Shows a finished review, e.g. one made elsewhere.
    public func show(_ review: GameReview) {
        if review != self.review {
            generation += 1
            explanations = [:]
            askedMoves = []
            explainingMoves = []
        }
        self.review = review
        moments = KeyMoment.moments(in: review, player: player)
        selectedMomentID = selectsFirstMoment ? moments.first?.id : nil
        phase = .done
    }

    /// The engine, started once even if two reviews ask at the same time.
    func engine() async throws -> CoachService {
        if let service { return service }
        let starting: Task<CoachService, any Error>
        if let engineStart {
            starting = engineStart
        } else {
            let make = makeService
            starting = Task { try await make() }
            engineStart = starting
        }
        phase = .startingEngine
        do {
            let started = try await starting.value
            service = started
            return started
        } catch {
            engineStart = nil
            throw error
        }
    }

    func explainMoments(while current: () -> Bool) async {
        let explainer = self.explainer
        for moment in moments {
            if Task.isCancelled || !current() { return }
            // Pitched at the review's level: more spelled out for newer
            // players, shorter for stronger ones.
            var request = moment.judgement.explainRequest(playerLevel: review?.options.level, player: player)
            request.notation = usesNotation
            let text = try? await explainer.explain(request)
            guard current() else { return }
            if let text { explanations[moment.ply] = text }
        }
    }
}
