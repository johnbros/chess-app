import Foundation
import Observation

/// A lesson's "how would you move here?": the opponent's last move plays in,
/// the player picks a move on the board, and the core grades it against the
/// lesson (`judgeLessonMove`): the lesson's own words for the moves it lists,
/// an explanation from the engine's facts for any other. Then the board plays
/// out what follows, and the player can try again, ask to see a good move,
/// or go on.
///
/// Like `YourMoveModel`, with what a lesson adds: a lead-in, a hint, grading
/// by the lesson's rules (accepted moves, mate in time), and a choice of
/// piece on promotion, which some lessons are about.
@MainActor
@Observable
public final class LessonMoveModel {
    public enum State: Equatable, Sendable {
        case choosing
        case judging(BoardMove)
        case judged(LessonGrade)
        case failed(String)
    }

    public let step: YourMoveStep
    public private(set) var state: State = .choosing
    public private(set) var selected: Square?
    /// The moves to pick from when a pawn reaches the last rank.
    public private(set) var promotionChoices: [BoardMove] = []
    /// What the board shows: the lead-in, then after judging the move and
    /// the line that follows it.
    public var playback: BoardPlayback
    /// For a move the lesson didn't list: the explainer's words.
    public private(set) var explanation: Explanation?
    public private(set) var showingHint = false
    /// True while the board shows the lesson's answer instead of the
    /// player's move.
    public private(set) var showingAnswer = false
    /// Moves played here so far.
    public private(set) var attempts = 0
    /// An accepted move has been played.
    public private(set) var solved = false
    /// The first move played was accepted.
    public private(set) var solvedFirstTry = false
    public let legalMoves: [BoardMove]

    private let service: @MainActor () async throws -> CoachService
    private let options: ReviewOptions
    private let explainer: any Explainer
    private let level: UInt16?
    let usesNotation: Bool
    private let leadIn: BoardPlayback
    @ObservationIgnored private var task: Task<Void, Never>?

    public init(
        step: YourMoveStep,
        service: @escaping @MainActor () async throws -> CoachService,
        options: ReviewOptions = .standard,
        explainer: any Explainer = Explainers.best(),
        level: UInt16? = nil,
        usesNotation: Bool = false
    ) {
        self.step = step
        self.service = service
        self.options = options
        self.explainer = explainer
        self.level = level
        self.usesNotation = usesNotation
        // Told from the side the player will move: the lead-in's moves are
        // mostly the opponent's.
        var leadIn = (try? BoardPlayback.line(from: step.fen, moves: step.leadIn, player: step.playFen.sideToMove))
            ?? BoardPlayback(startFen: step.playFen, steps: [])
        leadIn.goToEnd()
        self.leadIn = leadIn
        self.playback = leadIn
        self.legalMoves = (try? CoachCore.legalMoves(fen: step.playFen)) ?? []
    }

    /// The side to move, which is the player here.
    public var side: Side {
        step.playFen.split(separator: " ").dropFirst().first == "b" ? .black : .white
    }

    public var board: BoardState? { try? boardState(fen: playback.fen) }

    public var grade: LessonGrade? {
        if case .judged(let g) = state { return g }
        return nil
    }

    public var judgement: MoveJudgement? { grade?.judgement }

    /// True while the lead-in is still being played in.
    public var isPlayingLeadIn: Bool { state == .choosing && playback != leadIn }

    /// Squares the selected piece can move to.
    public var targets: Set<Square> {
        guard let selected else { return [] }
        return Set(legalMoves.filter { Square($0.from) == selected }.compactMap { Square($0.to) })
    }

    /// Squares holding a piece that can move.
    public var movable: Set<Square> { Set(legalMoves.compactMap { Square($0.from) }) }

    /// Plays the opponent's last move in again, so the player sees it
    /// happen. Does nothing without a lead-in.
    public func replayLeadIn() async {
        guard state == .choosing, !leadIn.steps.isEmpty else { return }
        playback.goToStart()
        for _ in leadIn.steps {
            try? await Task.sleep(for: .milliseconds(650))
            guard state == .choosing, !Task.isCancelled else { break }
            playback.stepForward()
        }
        if state == .choosing { playback = leadIn }
    }

    /// Tap to pick a piece, tap a target to play.
    public func tap(_ square: Square) {
        guard state == .choosing, promotionChoices.isEmpty else { return }
        if playback != leadIn { playback = leadIn }
        if let from = selected {
            let moves = legalMoves.filter { Square($0.from) == from && Square($0.to) == square }
            if moves.count > 1 {
                selected = nil
                promotionChoices = moves
                return
            }
            if let move = moves.first {
                selected = nil
                play(move)
                return
            }
        }
        selected = movable.contains(square) && square != selected ? square : nil
    }

    /// Finishes a promotion with the piece picked.
    public func promote(to piece: PieceKind) {
        guard let move = promotionChoices.first(where: { $0.promotion == piece }) else { return }
        promotionChoices = []
        play(move)
    }

    public func cancelPromotion() { promotionChoices = [] }

    public func toggleHint() { showingHint.toggle() }

    /// Plays `move` and asks the coach about it.
    public func play(_ move: BoardMove) {
        guard state == .choosing else { return }
        selected = nil
        attempts += 1
        state = .judging(move)
        playback = (try? BoardPlayback.line(from: step.playFen, moves: [move.uci])) ?? playback
        playback.goToEnd()
        task = Task { await judge(move) }
    }

    func judge(_ move: BoardMove) async {
        do {
            let service = try await self.service()
            let step = self.step
            let options = self.options
            let grade = try await service.perform {
                try judgeLessonMove(engine: $0, step: step, played: move.uci, options: options)
            }
            guard state == .judging(move) else { return }
            if grade.accepted {
                if !solved && attempts == 1 { solvedFirstTry = true }
                solved = true
            }
            let j = grade.judgement
            let line = try? BoardPlayback.line(from: step.playFen, moves: [j.played.uci] + j.refutation)
            playback = BoardPlayback(startFen: step.playFen, steps: line?.steps ?? playback.steps, index: 1)
            state = .judged(grade)
            if grade.feedback == .generated {
                var request = j.explainRequest(playerLevel: level)
                request.notation = usesNotation
                let text = try? await explainer.explain(request)
                guard state == .judged(grade) else { return }
                explanation = text
            }
        } catch is CancellationError {
            return
        } catch {
            if state == .judging(move) { state = .failed(userMessage(for: error)) }
        }
    }

    /// A short line for the top of the feedback.
    public var headline: String? {
        guard let g = grade else { return nil }
        if g.accepted { return g.judgement.verdict == .best ? "That's the move!" : "Good move!" }
        if g.judgement.verdict.isError { return g.judgement.headline }
        return step.mateSlack != nil ? "That wins, but too slowly" : "Not the idea here"
    }

    /// What the coach says about the move: the lesson's own words, or the
    /// explanation from the engine's facts (nil until it is written).
    /// `notation` is the app's switch, for the lesson's words; the
    /// explanation was written for `usesNotation`.
    public func feedback(notation: Bool) -> String? {
        switch grade?.feedback {
        case .authored(let text)?: text.shown(notation: notation)
        case .generated?: explanation?.text
        case nil: nil
        }
    }

    /// The lesson's best answer, to show after a miss.
    public var answer: LessonAnswer? { step.answers.first }

    /// Shows the lesson's best answer on the board, with what follows it
    /// when the engine's line starts with it.
    public func showAnswer() {
        guard let answer, judgement != nil else { return }
        var moves = [answer.san]
        if let j = judgement, let first = j.bestLine.first, Self.sameSan(first, answer.san) {
            moves += j.bestLine.dropFirst().prefix(5)
        }
        guard let line = try? BoardPlayback.line(from: step.playFen, moves: moves) else { return }
        playback = BoardPlayback(startFen: step.playFen, steps: line.steps, index: 1)
        showingAnswer = true
    }

    /// Back to the player's own move and what follows it.
    public func showOwnLine() {
        guard let j = judgement,
              let line = try? BoardPlayback.line(from: step.playFen, moves: [j.played.uci] + j.refutation)
        else { return }
        playback = BoardPlayback(startFen: step.playFen, steps: line.steps, index: 1)
        showingAnswer = false
    }

    /// Back to the position, to try another move.
    public func tryAgain() {
        task?.cancel()
        task = nil
        state = .choosing
        selected = nil
        promotionChoices = []
        explanation = nil
        showingAnswer = false
        playback = leadIn
    }

    public func stepForward() { playback.stepForward() }
    public func stepBack() { playback.stepBack() }

    static func sameSan(_ a: String, _ b: String) -> Bool {
        let trim = CharacterSet(charactersIn: "+#!?")
        return a.trimmingCharacters(in: trim) == b.trimmingCharacters(in: trim)
    }
}
