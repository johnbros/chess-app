import Foundation

/// Finds Stockfish's network file (about 100 MB). The apps ship it as a
/// resource rather than inside the binary, so updates that don't change the
/// engine don't download it again.
public enum NetworkLocator {
    /// The file name this Stockfish build expects, e.g. "nn-1c0000000000.nnue".
    public static var fileName: String { networkFileName() }

    static let savedPathKey = "ChessCoach.networkPath"

    /// The first place the network is found: $CHESS_COACH_NET, the app
    /// bundle, Application Support, or a file the player picked before.
    /// Nil means none of those; the engine then searches nets/ folders near
    /// the program itself.
    public static func find(bundle: Bundle = .main, defaults: UserDefaults = .standard) -> String? {
        candidates(bundle: bundle, defaults: defaults).first { isUsable($0) }
    }

    public static func candidates(bundle: Bundle = .main, defaults: UserDefaults = .standard) -> [String] {
        var paths: [String] = []
        if let env = ProcessInfo.processInfo.environment["CHESS_COACH_NET"], !env.isEmpty {
            paths.append(env)
        }
        let name = fileName
        let stem = (name as NSString).deletingPathExtension
        if let url = bundle.url(forResource: stem, withExtension: "nnue") {
            paths.append(url.path)
        }
        if let support = FileManager.default.urls(for: .applicationSupportDirectory, in: .userDomainMask).first {
            paths.append(support.appending(path: "ChessCoach/\(name)").path)
        }
        if let saved = defaults.string(forKey: savedPathKey) {
            paths.append(saved)
        }
        return paths
    }

    /// Remembers a network file the player picked.
    public static func remember(_ path: String, defaults: UserDefaults = .standard) {
        defaults.set(path, forKey: savedPathKey)
    }

    /// A file, or a folder holding the network file.
    static func isUsable(_ path: String) -> Bool {
        var isDir: ObjCBool = false
        guard FileManager.default.fileExists(atPath: path, isDirectory: &isDir) else { return false }
        if isDir.boolValue {
            return FileManager.default.fileExists(atPath: (path as NSString).appendingPathComponent(fileName))
        }
        return true
    }
}
