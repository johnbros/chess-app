import Foundation
import Testing
@testable import ChessCoachKit

/// Asking a language model and reading what it says, with the model played
/// by the test.
@Suite(.enabled(if: networkPath != nil, "needs Stockfish's network file"), .serialized)
struct ModelAnswersTests {
    /// What an iPhone showed on Dec 25 for a rook given away for a pawn,
    /// shortened: the prompt's own headings and move lists.
    static let phone = """
        The idea that decides it is to take back your pawn, so they can’t get it for free. That move lets them grab \
        your pawn with their rook, and now your rook can’t take theirs because nothing is protecting it.

        After the move played: they take your pawn with their rook. you take back with your rook. How it ends up: \
        they lose a rook for a pawn, after trading queens.

        After the better move: they move their rook. The move played falls short because it lets them build a \
        strong attack with no protection for their rook, costing you a rook.
        """
    static let good = "Their rook took your pawn, but your rook can take it right back. You win a rook for a pawn."

    /// Black's rook takes a pawn that White's rook guards; the reader has
    /// White.
    static func rookForAPawn() async throws -> ExplainRequest {
        let service = try await CoachService.start(networkPath: networkPath, threads: 1, hashMegabytes: 16)
        let fen = "r1bqr1k1/pp3ppp/2p5/8/4P3/2P5/PP3PPP/R1BQR1K1 b - - 0 15"
        let judged = try await service.judge(fen: fen, move: "Rxe4", options: quickOptions)
        #expect(judged.verdict.isError)
        return judged.explainRequest(playerLevel: 750, player: .white)
    }

    /// A model that gives these replies in turn, and the questions it got.
    private func play(
        _ replies: [ModelAnswers.Reply], _ request: ExplainRequest
    ) async throws -> (ModelAnswers.Outcome, [String]) {
        var asked: [String] = []
        let outcome = try await ModelAnswers.write(request, prompt: modelPrompt(request: request).prompt) { question in
            asked.append(question)
            return replies[min(asked.count, replies.count) - 1]
        }
        return (outcome, asked)
    }

    @Test func theAnswerFromThePhoneIsNeverShown() async throws {
        let request = try await Self.rookForAPawn()
        // Asked again, the model does better.
        let (outcome, asked) = try await play([.text(Self.phone), .text(Self.good)], request)
        #expect(outcome == .answered(Self.good, tries: 2, cut: false))
        #expect(asked.count == 2)
        #expect(asked[1].contains("two short sentences"))
        #expect(asked[1].hasSuffix("You don't lose a rook here."), "\(asked[1])")
        #expect(!asked[1].contains("The idea that decides"), "the bad answer isn't shown to the model again")

        // It never does better: the app's own words, not that answer.
        let (stuck, tries) = try await play([.text(Self.phone)], request)
        guard case .fellBack = stuck else { Issue.record("showed \(stuck)"); return }
        #expect(tries.count == ModelAnswers.tries)
    }

    @Test func savesTheOpeningOfARightAnswerThatRunsOn() async throws {
        let request = try await Self.rookForAPawn()
        let long = Self.good + "\n\nAfter the better move: they move their bishop. you move your queen."
        let (outcome, _) = try await play([.text(Self.phone), .text(long), .text(Self.phone)], request)
        guard case .answered(Self.good, _, cut: true) = outcome else { Issue.record("showed \(outcome)"); return }
        // The same when the model stops working after it.
        let (cut, asked) = try await play(
            [.text(long), .failed(.unavailable, detail: "", retry: false)], request)
        guard case .answered(Self.good, _, cut: true) = cut else { Issue.record("showed \(cut)"); return }
        #expect(asked.count == 2)
    }

    @Test func triesAgainAfterAnErrorOnlyWhenThatCanHelp() async throws {
        let request = try await Self.rookForAPawn()
        let (busy, asked) = try await play([.failed(.busy, detail: "", retry: true), .text(Self.good)], request)
        #expect(busy == .answered(Self.good, tries: 2, cut: false))
        #expect(asked[0] == asked[1])
        let (gone, once) = try await play([.failed(.unavailable, detail: "off", retry: false)], request)
        #expect(gone == .fellBack(.unavailable, detail: "off"))
        #expect(once.count == 1)
        let (empty, _) = try await play([.text(" ")], request)
        guard case .fellBack(.empty, _) = empty else { Issue.record("got \(empty)"); return }
    }
}

#if canImport(FoundationModels)
import FoundationModels

extension ModelAnswersTests {
    /// The real model, on a Mac that has Apple Intelligence switched on. The
    /// words are printed to read; elsewhere this only says why it can't run.
    @Test func appleModelOnTheSamePosition() async throws {
        print("Apple's model here: \(SystemLanguageModel.default.availability)")
        guard AppleExplainer.isAvailable else { return }
        let request = try await Self.rookForAPawn()
        for _ in 0..<3 {
            let said = try await AppleExplainer().explain(request)
            print("[\(said.explainer)] \(said.text)")
            #expect(said.text.count < 500)
        }
    }
}
#endif
