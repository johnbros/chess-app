import Foundation
import Observation

/// The app's parts, in the order the app shows them.
public enum CoachSection: String, CaseIterable, Hashable, Sendable {
    case home, learn, practice, play, games

    public var title: String {
        switch self {
        case .home: "Home"
        case .learn: "Learn"
        case .practice: "Practice"
        case .play: "Play"
        case .games: "Your games"
        }
    }

    public var systemImage: String {
        switch self {
        case .home: "house.fill"
        case .learn: "book.fill"
        case .practice: "figure.run"
        case .play: "checkerboard.rectangle"
        case .games: "list.bullet.rectangle.fill"
        }
    }
}

/// Everything the app shows, sharing one skill profile, one game library
/// and one engine (`SharedCoach`), so a game played or imported anywhere
/// shows up everywhere and only one engine runs.
@MainActor
@Observable
public final class CoachAppModel {
    /// The part on screen.
    public var section: CoachSection = .home

    public let skill: SkillStore
    public let library: GameLibrary
    public let play: PlayModel
    public let games: GamesModel
    public let learn: LearnModel
    public let practice: PracticeModel
    /// Pasting or opening a game from elsewhere to review it.
    public let review: ReviewModel

    public init(
        skill: SkillStore,
        library: GameLibrary,
        learnProgress: LearnProgressStore,
        practiceHistory: PracticeHistoryStore,
        unitPractice: UnitPracticeStore = UnitPracticeStore(url: nil),
        importer: ChessComImporter = ChessComImporter(),
        explainer: any Explainer = Explainers.best(),
        defaults: UserDefaults = .standard,
        makeService: @escaping @Sendable () async throws -> CoachService = { try await SharedCoach.service() }
    ) {
        self.skill = skill
        self.library = library
        self.play = PlayModel(
            library: library, skill: skill, explainer: explainer, defaults: defaults, makeService: makeService
        )
        self.games = GamesModel(
            library: library, skill: skill, importer: importer, explainer: explainer,
            defaults: defaults, makeService: makeService
        )
        self.learn = LearnModel(
            skill: skill, progress: learnProgress, unitPractice: unitPractice, explainer: explainer,
            makeService: makeService
        )
        self.practice = PracticeModel(
            skill: skill, history: practiceHistory, explainer: explainer, makeService: makeService
        )
        self.review = ReviewModel(explainer: explainer, skill: skill, makeService: makeService)
        // A pasted chess.com game of theirs is told from their side.
        let games = self.games
        self.review.knownNames = { [games.username] }
    }

    /// The app as the player uses it: everything kept in Application
    /// Support. If the games folder can't be made there, games are kept in
    /// the temporary folder for this run instead.
    public static func openDefault() -> CoachAppModel {
        let library = GameLibrary.openDefault() ?? temporaryLibrary()
        return CoachAppModel(
            skill: SkillStore(),
            library: library,
            learnProgress: LearnProgressStore(),
            practiceHistory: PracticeHistoryStore(),
            unitPractice: UnitPracticeStore()
        )
    }

    private static func temporaryLibrary() -> GameLibrary {
        let folder = FileManager.default.temporaryDirectory.appending(path: "ChessCoach/games")
        do {
            return try GameLibrary.open(folder: folder.path)
        } catch {
            fatalError("Can't keep games anywhere: \(error)")
        }
    }

    /// Shows the play screen with the unfinished game on the board. A game
    /// already on the board is left as it is.
    public func resumeGame() {
        switch play.phase {
        case .playing, .starting, .reviewing: break
        default: if play.resumable != nil { play.resume() }
        }
        section = .play
    }

    /// Shows the Learn tab with this lesson open.
    public func openLesson(_ next: SuggestedNext) {
        learn.requestedLesson = LessonRequest(id: next.lesson.id, step: next.step)
        section = .learn
    }

    /// Words for Home's play tile: "the bot at about 750".
    public var botWords: String { "Play the bot at \(PlayWords.level(play.botLevel))" }
}
