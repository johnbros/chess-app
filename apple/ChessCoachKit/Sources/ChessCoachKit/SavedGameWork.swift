import Foundation

/// Reviewing one saved game and counting it toward the skill profile: what
/// opening a game does, and looking through several at once.
struct SavedGameWork: Sendable {
    let library: GameLibrary
    var options: ReviewOptions = .standard

    /// The review saved with the game, if there is one.
    func saved(_ game: SavedGameSummary) throws -> GameReview? {
        try library.review(id: game.id)
    }

    /// Reviews the game and keeps the review with it. `ready` is awaited
    /// before each position, to let the player's own moves go first.
    func review(
        _ game: SavedGameSummary,
        level: UInt16?,
        service: CoachService,
        progress: @escaping @Sendable (ReviewProgress) -> Void = { _ in },
        ready: @escaping @Sendable () async throws -> Void = {}
    ) async throws -> GameReview {
        let pgn = try library.pgn(id: game.id)
        var options = self.options
        options.side = game.player
        if options.level == nil {
            options.level = level ?? Self.ownRating(pgn, side: game.player)
        }
        // Against the bot its level says how hard it punishes; a
        // chess.com rating is on another scale, so it isn't used.
        options.opponentLevel = game.botLevel
        let review = try await service.review(pgn: pgn, options: options, progress: progress, ready: ready)
        try? library.saveReview(id: game.id, review: review)
        return review
    }

    /// Adds the game to the skill profile, once. The library's claim makes
    /// it once across screens too: the game played on the Play screen, or
    /// the same game open twice, counts a single time. False when it should
    /// be tried again.
    @MainActor
    func record(
        _ review: GameReview, of game: SavedGameSummary, skill: SkillStore, players: HumanPlayers
    ) async -> Bool {
        guard let side = game.player, let pgn = try? library.pgn(id: game.id) else { return true }
        guard (try? library.claimRecording(id: game.id)) == true else { return true }
        do {
            try await skill.record(
                pgn: pgn, review: review, side: side, players: players,
                opponentRating: game.botLevel, againstBot: game.botLevel != nil,
                hintedPlies: game.hintedPlies, played: game.date
            )
            try? library.finishRecording(id: game.id, counted: true)
            return true
        } catch {
            try? library.finishRecording(id: game.id, counted: false)
            return false
        }
    }

    /// The player's own rating from the game's headers, for pitching the
    /// review before the profile knows their level.
    static func ownRating(_ pgn: String, side: Side?) -> UInt16? {
        guard let headers = try? importPgn(pgn: pgn).headers, let side else { return nil }
        return side == .white ? headers.whiteElo : headers.blackElo
    }
}
