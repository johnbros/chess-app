import Foundation
import Testing
@testable import ChessCoachKit

@MainActor
struct SkillTests {
    @Test func aNewProfileHasNoLevelUntilItHasSomethingToGoOn() {
        let skill = SkillStore(url: nil)
        #expect(!skill.hasEvidence)
        #expect(skill.level == nil)
        #expect(skill.summary.areas.count == 5)
        skill.setSeed(800, source: "chess.com rapid")
        #expect(skill.hasEvidence)
        #expect(skill.summary.seedRating == 800)
        #expect((700...900).contains(skill.level ?? 0))
        #expect(skill.levelWords.hasPrefix("about "))
    }

    @Test func theProfileIsSavedAndLoaded() throws {
        let file = FileManager.default.temporaryDirectory.appending(path: "skill-\(UUID().uuidString).json")
        defer { try? FileManager.default.removeItem(at: file) }
        let skill = SkillStore(url: file)
        skill.setSeed(1200, source: "my guess")
        #expect(FileManager.default.fileExists(atPath: file.path))
        let again = SkillStore(url: file)
        #expect(again.summary == skill.summary)
        #expect(again.summary.seedSource == "my guess")
        #expect(SkillArea.endgames.name == "Endgames")
    }
}
