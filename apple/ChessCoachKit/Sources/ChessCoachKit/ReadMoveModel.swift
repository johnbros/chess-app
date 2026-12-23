import Foundation
import Observation

/// A lesson's "play the move written here": the move is given in chess
/// notation, the player finds it on the board. There is one right move, so
/// it needs no engine; the core compares the two (`readLessonMove`) and says
/// what the part they missed means.
@MainActor
@Observable
public final class ReadMoveModel {
    public enum State: Equatable, Sendable {
        case choosing
        case played(ReadMoveResult)
    }

    public let step: ReadMoveStep
    public private(set) var state: State = .choosing
    public private(set) var selected: Square?
    /// The moves to pick from when a pawn reaches the last rank.
    public private(set) var promotionChoices: [BoardMove] = []
    /// What the board shows: the lead-in, then the move they played.
    public private(set) var playback: BoardPlayback
    public private(set) var showingHint = false
    /// The coach played the move for them.
    public private(set) var shown = false
    public let legalMoves: [BoardMove]

    private let leadIn: BoardPlayback

    public init(step: ReadMoveStep) {
        self.step = step
        var leadIn = (try? BoardPlayback.line(from: step.fen, moves: step.leadIn, player: step.playFen.sideToMove))
            ?? BoardPlayback(startFen: step.playFen, steps: [])
        leadIn.goToEnd()
        self.leadIn = leadIn
        self.playback = leadIn
        self.legalMoves = (try? CoachCore.legalMoves(fen: step.playFen)) ?? []
    }

    /// The side to move, which is the player here.
    public var side: Side { step.playFen.sideToMove }

    public var board: BoardState? { try? boardState(fen: playback.fen) }

    public var result: ReadMoveResult? {
        if case .played(let r) = state { return r }
        return nil
    }

    /// What the coach says: the question, then about the move played.
    public var words: String {
        guard let result else { return step.prompt }
        // No "Right." for a move the coach played.
        let praise = "Right. "
        return shown && result.text.hasPrefix(praise) ? String(result.text.dropFirst(praise.count)) : result.text
    }

    /// The written move has been played, by them or by the coach.
    public var isDone: Bool { result?.correct == true }

    /// True while the lead-in is still being played in.
    public var isPlayingLeadIn: Bool { state == .choosing && playback != leadIn }

    /// Squares the selected piece can move to.
    public var targets: Set<Square> {
        guard let selected else { return [] }
        return Set(legalMoves.filter { Square($0.from) == selected }.compactMap { Square($0.to) })
    }

    /// Plays the moves before this one in, so the player sees them happen.
    public func replayLeadIn() async {
        guard state == .choosing, !leadIn.steps.isEmpty else { return }
        playback.goToStart()
        for _ in leadIn.steps {
            try? await Task.sleep(for: .milliseconds(650))
            // Playing a move (or tapping a piece) meanwhile skips the rest.
            guard isPlayingLeadIn, !Task.isCancelled else { break }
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
                play(move)
                return
            }
        }
        let movable = legalMoves.contains { Square($0.from) == square }
        selected = movable && square != selected ? square : nil
    }

    /// Finishes a promotion with the piece picked.
    public func promote(to piece: PieceKind) {
        guard let move = promotionChoices.first(where: { $0.promotion == piece }) else { return }
        play(move)
    }

    public func cancelPromotion() { promotionChoices = [] }

    public func toggleHint() { showingHint.toggle() }

    public func play(_ move: BoardMove) {
        guard state == .choosing, let result = try? readLessonMove(step: step, played: move.uci) else { return }
        selected = nil
        promotionChoices = []
        playback = (try? BoardPlayback.line(from: step.playFen, moves: [move.uci])) ?? leadIn
        playback.goToEnd()
        state = .played(result)
    }

    /// Plays the written move for them.
    public func showMe() {
        tryAgain()
        guard let move = legalMoves.first(where: { $0.san == step.san }) else { return }
        shown = true
        play(move)
    }

    /// Back to the position, to read it again.
    public func tryAgain() {
        state = .choosing
        selected = nil
        promotionChoices = []
        shown = false
        playback = leadIn
    }
}
