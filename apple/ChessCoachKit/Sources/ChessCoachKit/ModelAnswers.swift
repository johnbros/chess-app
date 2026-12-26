import CoachCore

/// Asks a language model for an explanation, reads the answer and asks again
/// when it can't be shown. It knows nothing of the model behind `ask`, so the
/// same steps hold for any model, and the tests can play one.
///
/// Every try is a fresh conversation. A small model asked to fix an answer it
/// can still see mostly repeats it, so the core writes a shorter question
/// instead (`ModelAnswerCheck.askAgain`).
struct ModelAnswers {
    /// What a model gives back for one question.
    enum Reply {
        case text(String)
        /// It threw: why, and whether asking again can help.
        case failed(ModelStats.Fallback, detail: String, retry: Bool)
    }

    enum Outcome: Equatable {
        /// The words to show. `cut`: only the opening of an answer that ran on.
        case answered(String, tries: Int, cut: Bool)
        case fellBack(ModelStats.Fallback, detail: String)
    }

    /// The first answer and up to two more.
    static let tries = 3

    static func write(
        _ request: ExplainRequest, prompt: String, ask: (String) async throws -> Reply
    ) async throws -> Outcome {
        var question = prompt
        var answers: [String] = []
        var last = Outcome.fellBack(.empty, detail: "")
        for attempt in 1...tries {
            switch try await ask(question) {
            case .failed(let why, let detail, let retry):
                last = .fellBack(why, detail: detail)
                if !retry { return best(request, answers, tries: attempt) ?? last }
            case .text(let text):
                let check = checkModelAnswer(request: request, text: text)
                guard let again = check.askAgain else {
                    return .answered(check.text, tries: attempt, cut: false)
                }
                if !check.text.isEmpty { answers.append(check.text) }
                let why: ModelStats.Fallback = check.text.isEmpty ? .empty : check.wrong.isEmpty ? .wordy : .wrongClaims
                last = .fellBack(why, detail: (check.wrong + check.style).joined(separator: "; "))
                question = again
            }
        }
        return best(request, answers, tries: tries) ?? last
    }

    /// What can be saved from answers that each had a problem.
    private static func best(_ request: ExplainRequest, _ answers: [String], tries: Int) -> Outcome? {
        bestModelAnswer(request: request, answers: answers).map { .answered($0, tries: tries, cut: true) }
    }
}
