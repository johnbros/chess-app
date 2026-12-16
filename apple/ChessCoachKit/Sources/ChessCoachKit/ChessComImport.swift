import Foundation
#if canImport(FoundationNetworking)
import FoundationNetworking
#endif

/// Fetches a web address: the one network call the app makes, and only
/// when the player imports. A protocol so tests can answer from fixtures.
public protocol HTTPFetching: Sendable {
    /// The body and the HTTP status code.
    func get(_ url: URL) async throws -> (Data, Int)
}

/// Fetching with URLSession, as the open source app it is: the User-Agent
/// names the app and nobody in it.
public struct URLSessionFetcher: HTTPFetching {
    public static let userAgent = "OfflineChessCoach/0.1 (open source)"

    public init() {}

    public func get(_ url: URL) async throws -> (Data, Int) {
        var request = URLRequest(url: url)
        request.setValue(Self.userAgent, forHTTPHeaderField: "User-Agent")
        request.setValue("application/json", forHTTPHeaderField: "Accept")
        request.timeoutInterval = 30
        let (data, response) = try await URLSession.shared.data(for: request)
        return (data, (response as? HTTPURLResponse)?.statusCode ?? 0)
    }
}

public enum ChessComImportError: Error, Equatable, Sendable {
    case badUsername
    case noSuchPlayer(String)
    case offline
    case unavailable
    case badReply

    public var message: String {
        switch self {
        case .badUsername: "That doesn't look like a chess.com username. They use letters, numbers, - and _."
        case .noSuchPlayer(let name): "No chess.com player called \(name)."
        case .offline: "No internet connection. Importing needs the internet; everything else works offline."
        case .unavailable: "chess.com didn't answer. Try again in a minute."
        case .badReply: "chess.com sent something unexpected. Try again later."
        }
    }
}

/// Imports a player's recent games from chess.com's public API (no sign-in):
/// the list of their monthly archives, then the newest one or two months.
/// The core reads the replies and stores the games, skipping ones already
/// in the library (docs/PLAY.md).
public struct ChessComImporter: Sendable {
    let fetcher: any HTTPFetching
    /// How many of the newest months to bring in.
    let months: Int

    public init(fetcher: any HTTPFetching = URLSessionFetcher(), months: Int = 2) {
        self.fetcher = fetcher
        self.months = months
    }

    public func run(username raw: String, into library: GameLibrary) async throws -> ChessComImport {
        let username = raw.trimmingCharacters(in: .whitespacesAndNewlines)
        guard chesscomUsernameValid(username: username),
              let archives = URL(string: try chesscomArchivesUrl(username: username))
        else { throw ChessComImportError.badUsername }

        let list = try await fetch(archives, player: username)
        let monthURLs: [String]
        do {
            monthURLs = try chesscomNewestArchives(json: list, count: UInt32(months))
        } catch {
            throw ChessComImportError.badReply
        }
        var total = ChessComImport(added: 0, alreadyHad: 0, notStandard: 0, unreadable: 0)
        for address in monthURLs {
            guard let url = URL(string: address) else { continue }
            let month = try await fetch(url, player: username)
            let report: ChessComImport
            do {
                report = try library.importChesscomMonth(json: month, username: username)
            } catch GameStoreError.ChessCom {
                throw ChessComImportError.badReply
            }
            total.added += report.added
            total.alreadyHad += report.alreadyHad
            total.notStandard += report.notStandard
            total.unreadable += report.unreadable
        }
        _ = library.prune(keep: gamesKept())
        return total
    }

    private func fetch(_ url: URL, player: String) async throws -> String {
        let data: Data
        let status: Int
        do {
            (data, status) = try await fetcher.get(url)
        } catch let error as URLError {
            switch error.code {
            case .notConnectedToInternet, .networkConnectionLost, .cannotFindHost,
                 .cannotConnectToHost, .dnsLookupFailed, .dataNotAllowed, .internationalRoamingOff:
                throw ChessComImportError.offline
            default:
                throw ChessComImportError.unavailable
            }
        }
        switch status {
        case 200: break
        case 404, 410: throw ChessComImportError.noSuchPlayer(player)
        default: throw ChessComImportError.unavailable
        }
        guard let text = String(data: data, encoding: .utf8) else { throw ChessComImportError.badReply }
        return text
    }
}
