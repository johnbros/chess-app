import Foundation
import Observation

/// "It's your move here": the player picks a move on the board, the engine
/// judges it, and the board plays out why it works or what it allows.
@MainActor
@Observable
public final class YourMoveModel {
    public enum State: Equatable, Sendable {
        case choosing
        case judging(BoardMove)
        case judged(MoveJudgement)
        case failed(String)
    }

    public let fen: String
    public private(set) var state: State = .choosing
    public private(set) var selected: Square?
    /// What the board shows: the position, then after judging the move and
    /// the line that follows it.
    public var playback: BoardPlayback
    public private(set) var explanation: Explanation?
    /// True while the board shows the engine's better move.
    public private(set) var showingBetterLine = false
    public let legalMoves: [BoardMove]

    private let service: CoachService
    private let options: ReviewOptions
    private let explainer: any Explainer
    /// Judgements already made in this position (by a review), reused when
    /// the player tries the same move so it can't get a different verdict.
    private let known: [MoveJudgement]
    private let usesNotation: Bool
    @ObservationIgnored private var task: Task<Void, Never>?

    public init(
        fen: String,
        service: CoachService,
        options: ReviewOptions = .standard,
        explainer: any Explainer = Explainers.best(),
        known: [MoveJudgement] = [],
        usesNotation: Bool = false
    ) {
        self.fen = fen
        self.known = known.filter { $0.fenBefore == fen }
        self.usesNotation = usesNotation
        self.service = service
        self.options = options
        self.explainer = explainer
        self.playback = BoardPlayback(startFen: fen, steps: [])
        self.legalMoves = (try? CoachCore.legalMoves(fen: fen)) ?? []
    }

    /// The side to move, which is the player here.
    public var side: Side {
        fen.split(separator: " ").dropFirst().first == "b" ? .black : .white
    }

    public var board: BoardState? { try? boardState(fen: playback.fen) }

    /// Squares the selected piece can move to.
    public var targets: Set<Square> {
        guard let selected else { return [] }
        return Set(legalMoves.filter { Square($0.from) == selected }.compactMap { Square($0.to) })
    }

    /// Squares holding a piece that can move.
    public var movable: Set<Square> {
        Set(legalMoves.compactMap { Square($0.from) })
    }

    public var judgement: MoveJudgement? {
        if case .judged(let j) = state { return j }
        return nil
    }

    /// Tap to pick a piece, tap a target to play. Promotions become queens.
    public func tap(_ square: Square) {
        guard state == .choosing else { return }
        if let from = selected, let move = move(from: from, to: square) {
            selected = nil
            play(move)
        } else if movable.contains(square) {
            selected = square == selected ? nil : square
        } else {
            selected = nil
        }
    }

    func move(from: Square, to: Square) -> BoardMove? {
        let matches = legalMoves.filter { Square($0.from) == from && Square($0.to) == to }
        return matches.first { $0.promotion == .queen } ?? matches.first
    }

    /// Plays `move` and asks the engine about it.
    public func play(_ move: BoardMove) {
        guard state == .choosing else { return }
        state = .judging(move)
        playback = (try? BoardPlayback.line(from: fen, moves: [move.uci])) ?? playback
        playback.goToEnd()
        task = Task { await judge(move) }
    }

    func judge(_ move: BoardMove) async {
        do {
            let judgement: MoveJudgement
            if let seen = known.first(where: { $0.played.uci == move.uci }) {
                judgement = seen
            } else {
                judgement = try await service.judge(fen: fen, move: move.uci, options: options)
            }
            // Reset (or another move) since then: this result is stale.
            guard state == .judging(move) else { return }
            let line = (try? BoardPlayback.line(from: fen, moves: [judgement.played.uci] + judgement.refutation))
            playback = BoardPlayback(startFen: fen, steps: line?.steps ?? playback.steps, index: 1)
            state = .judged(judgement)
            var request = judgement.explainRequest()
            request.notation = usesNotation
            let text = try? await explainer.explain(request)
            guard state == .judged(judgement) else { return }
            explanation = text
        } catch is CancellationError {
            return
        } catch {
            if state == .judging(move) { state = .failed(userMessage(for: error)) }
        }
    }

    /// Back to the position, to try another move.
    public func reset() {
        task?.cancel()
        task = nil
        state = .choosing
        selected = nil
        explanation = nil
        showingBetterLine = false
        playback = BoardPlayback(startFen: fen, steps: [])
    }

    public func stepForward() { playback.stepForward() }
    public func stepBack() { playback.stepBack() }
    public func goToStart() { playback.goToStart() }
    public func goToEnd() { playback.goToEnd() }

    /// The engine's better move and its line, once a move has been judged as
    /// a mistake: the board shows it instead of what the player's move allows.
    public func showBetterLine() {
        guard let j = judgement, !j.bestLine.isEmpty,
              let line = try? BoardPlayback.line(from: fen, moves: j.bestLine)
        else { return }
        playback = BoardPlayback(startFen: fen, steps: line.steps, index: 1)
        showingBetterLine = true
    }

    /// Back to the player's own move and what follows it.
    public func showOwnLine() {
        guard let j = judgement,
              let line = try? BoardPlayback.line(from: fen, moves: [j.played.uci] + j.refutation)
        else { return }
        playback = BoardPlayback(startFen: fen, steps: line.steps, index: 1)
        showingBetterLine = false
    }
}
