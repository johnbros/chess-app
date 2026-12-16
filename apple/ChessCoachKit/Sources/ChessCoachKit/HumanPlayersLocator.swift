import Foundation

/// Finds the Maia networks (maia-1100.pb.gz and so on, about 1.3 MB each)
/// that say how players at a rating play: how often they'd spot a mistake
/// and what they'd most likely play next. They're optional; a review without
/// them works the same, it just leaves that part out.
public enum HumanPlayersLocator {
    /// The first folder holding Maia networks: $CHESS_COACH_MAIA, the app
    /// bundle, Application Support/ChessCoach/maia, or a nets/ folder in the
    /// working directory or a few folders above it.
    public static func find(bundle: Bundle = .main) -> String? {
        candidates(bundle: bundle).first { hasNetworks($0) }
    }

    public static func candidates(bundle: Bundle = .main) -> [String] {
        var paths: [String] = []
        if let env = ProcessInfo.processInfo.environment["CHESS_COACH_MAIA"], !env.isEmpty {
            paths.append(env)
        }
        if let url = bundle.url(forResource: "maia-1100.pb", withExtension: "gz") {
            paths.append(url.deletingLastPathComponent().path)
        }
        if let support = FileManager.default.urls(for: .applicationSupportDirectory, in: .userDomainMask).first {
            paths.append(support.appending(path: "ChessCoach/maia").path)
        }
        var dir = URL(fileURLWithPath: FileManager.default.currentDirectoryPath)
        for _ in 0..<5 {
            paths.append(dir.appending(path: "nets").path)
            dir = dir.deletingLastPathComponent()
        }
        return paths
    }

    static func hasNetworks(_ folder: String) -> Bool {
        let names = (try? FileManager.default.contentsOfDirectory(atPath: folder)) ?? []
        return names.contains { $0.hasPrefix("maia-") && ($0.hasSuffix(".pb.gz") || $0.hasSuffix(".pb")) }
    }

    /// The networks found, loaded, or nil when there are none or they don't load.
    public static func load(bundle: Bundle = .main) -> HumanPlayers? {
        guard let folder = find(bundle: bundle) else { return nil }
        return try? HumanPlayers.load(folder: folder)
    }
}
