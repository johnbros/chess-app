import Foundation

/// Plain words for games played and imported: who the opponent was, how it
/// ended, when. No notation and no engine numbers.
public enum PlayWords {
    /// "about 900": levels shown to the nearest ten.
    public static func level(_ level: UInt16) -> String {
        "about \((Int(level) + 5) / 10 * 10)"
    }

    /// "Bot, about 900", "rival_one (744)", or "Opponent".
    public static func opponent(_ game: SavedGameSummary) -> String {
        if let bot = game.botLevel { return "Bot, \(level(bot))" }
        guard let name = game.opponentName, !name.isEmpty else { return "Opponent" }
        if let rating = game.opponentRating { return "\(name) (\(rating))" }
        return name
    }

    /// "Won", "Lost", "Draw" or "Unfinished".
    public static func result(_ result: PlayerResult?) -> String {
        switch result {
        case .won?: "Won"
        case .lost?: "Lost"
        case .drew?: "Draw"
        case nil: "Unfinished"
        }
    }

    /// "1 move", "34 moves": full moves, as players count them.
    public static func moves(plies: UInt32) -> String {
        let n = (Int(plies) + 1) / 2
        return n == 1 ? "1 move" : "\(n) moves"
    }

    /// How a game ended, for the player: "You checkmated them", "You ran out
    /// of time", "Stalemate". Nil when there's nothing to add.
    public static func ending(_ end: EndReason?, result: PlayerResult?) -> String? {
        let won = result == .won
        switch end {
        case .checkmate?: return won ? "You checkmated them" : "Checkmated"
        case .resigned?: return won ? "They resigned" : "You resigned"
        case .timeout?: return won ? "They ran out of time" : "You ran out of time"
        case .abandoned?: return won ? "They left the game" : "You left the game"
        case .stalemate?: return "Stalemate: no legal move, but not in check"
        case .repetition?: return "The same position came up three times"
        case .fiftyMoves?: return "Fifty moves each without a capture or a pawn move"
        case .insufficientMaterial?: return "Not enough pieces left to checkmate"
        case .agreed?: return "Agreed to a draw"
        case .other?, nil: return nil
        }
    }

    /// The headline when a game against the bot ends: "You won!", "The bot
    /// won", "It's a draw".
    public static func headline(_ over: GameOver, player: Side) -> String {
        guard let winner = over.winner else { return "It's a draw" }
        return winner == player ? "You won!" : "The bot won"
    }

    /// "1 hint used", "3 hints used", or nil for none: moves the player
    /// asked for a hint on.
    public static func hints(_ count: Int) -> String? {
        guard count > 0 else { return nil }
        return count == 1 ? "1 hint used" : "\(count) hints used"
    }

    /// "Rapid", "Blitz", "Bullet", "Daily".
    public static func timeClass(_ name: String?) -> String? {
        guard let name, !name.isEmpty else { return nil }
        return name.prefix(1).uppercased() + name.dropFirst()
    }

    /// "Today", "Yesterday", or a short date such as "Dec 14" ("Dec 14,
    /// 2025" in another year), for a time in seconds since 1970.
    public static func date(_ seconds: UInt64, now: Date = Date(), calendar: Calendar = .current) -> String {
        let date = Date(timeIntervalSince1970: TimeInterval(seconds))
        if calendar.isDate(date, inSameDayAs: now) { return "Today" }
        if let yesterday = calendar.date(byAdding: .day, value: -1, to: now),
           calendar.isDate(date, inSameDayAs: yesterday) {
            return "Yesterday"
        }
        if calendar.component(.year, from: date) == calendar.component(.year, from: now) {
            return date.formatted(.dateTime.month(.abbreviated).day())
        }
        return date.formatted(.dateTime.month(.abbreviated).day().year())
    }
}

extension SavedGameSummary: Identifiable {
    public var isFinished: Bool { result != nil }
}

extension GameStoreError {
    /// The core's own message, for showing to the player.
    public var message: String {
        switch self {
        case .Io(let message), .NotFound(let message), .BadData(let message), .ChessCom(let message):
            message
        }
    }
}

/// A readable message for any error from playing or the game list.
public func gameMessage(for error: any Error) -> String {
    if let error = error as? GameStoreError { return error.message }
    if let error = error as? ChessComImportError { return error.message }
    if let error = error as? PlayModelError { return error.message }
    return userMessage(for: error)
}
