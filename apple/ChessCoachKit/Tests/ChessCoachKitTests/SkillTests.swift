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

    @Test func theLevelCanBeSetByHand() {
        let skill = SkillStore(url: nil)
        #expect(!skill.levelWasSet)
        skill.setLevel(1100)
        #expect(skill.levelWasSet)
        #expect(skill.hasEvidence)
        #expect((1050...1150).contains(skill.level ?? 0))
        skill.setLevel(1500)
        #expect((1450...1550).contains(skill.level ?? 0))
        #expect(LevelChoice.snapped(1123) == 1100)
        #expect(LevelChoice.snapped(90) == LevelChoice.lowest)
        #expect(LevelChoice.snapped(9000) == LevelChoice.highest)
        #expect(LevelChoice.words(for: 300) == "New to chess")
        #expect(LevelChoice.words(for: 1250) == "Play now and then")
        #expect(LevelChoice.presets.allSatisfy { LevelChoice.snapped($0.rating) == $0.rating })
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

    @Test func anUnreadableProfileIsMovedAsideNotOverwritten() throws {
        let folder = FileManager.default.temporaryDirectory.appending(path: "skill-\(UUID().uuidString)")
        try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: folder) }
        let file = folder.appending(path: "skill-profile.json")
        try "{\"version\": 999}".write(to: file, atomically: true, encoding: .utf8)
        let skill = SkillStore(url: file)
        #expect(!skill.hasEvidence)
        let kept = try FileManager.default.contentsOfDirectory(atPath: folder.path)
        #expect(kept.contains { $0.contains("unreadable") })
    }
}
