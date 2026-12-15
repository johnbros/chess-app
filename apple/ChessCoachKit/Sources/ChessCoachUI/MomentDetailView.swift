import SwiftUI
import ChessCoachKit

/// One key moment: what happened, the engine's line, and a way to try the
/// position yourself.
public struct MomentDetailView: View {
    public let moment: KeyMoment
    public let explanation: Explanation?
    public let service: CoachService?
    public var flipped: Bool

    @State private var showing: Line = .whatHappened
    @State private var refutation: BoardPlayback
    @State private var bestLine: BoardPlayback
    @State private var tryingIt = false

    enum Line: Hashable { case whatHappened, bestLine }

    public init(moment: KeyMoment, explanation: Explanation?, service: CoachService?, flipped: Bool = false) {
        self.moment = moment
        self.explanation = explanation
        self.service = service
        self.flipped = flipped
        var played = moment.refutation
        played.go(to: 1)
        _refutation = State(initialValue: played)
        _bestLine = State(initialValue: moment.bestLine)
    }

    public var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 16) {
                header
                if moment.kind == .miss && !moment.bestLine.steps.isEmpty {
                    Picker("Line", selection: $showing) {
                        Text("What happened").tag(Line.whatHappened)
                        Text("Best line").tag(Line.bestLine)
                    }
                    .pickerStyle(.segmented)
                    .labelsHidden()
                }
                Group {
                    if showing == .whatHappened {
                        LinePlayerView(playback: $refutation, flipped: flipped)
                    } else {
                        LinePlayerView(playback: $bestLine, flipped: flipped)
                    }
                }
                .frame(maxWidth: 560)
                .frame(maxWidth: .infinity)
                if service != nil {
                    Button {
                        tryingIt = true
                    } label: {
                        Label("Find a better move", systemImage: "hand.point.up.left")
                            .frame(maxWidth: .infinity)
                    }
                    .buttonStyle(.borderedProminent)
                    .controlSize(.large)
                }
            }
            .padding()
        }
        .sheet(isPresented: $tryingIt) {
            if let service {
                YourMoveSheet(fen: moment.fenBefore, service: service, flipped: flipped)
            }
        }
        .onChange(of: moment.id) {
            var played = moment.refutation
            played.go(to: 1)
            refutation = played
            bestLine = moment.bestLine
            showing = .whatHappened
        }
    }

    private var header: some View {
        VStack(alignment: .leading, spacing: 8) {
            HStack(spacing: 8) {
                VerdictBadge(verdict: moment.kind == .great ? nil : moment.judgement.verdict)
                Text(moment.title).font(.title2.bold())
            }
            Text(moment.summary)
                .foregroundStyle(.secondary)
            if let explanation {
                Text(explanation.text)
                    .fixedSize(horizontal: false, vertical: true)
                    .padding(12)
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .background(.quaternary.opacity(0.5), in: RoundedRectangle(cornerRadius: 10))
            }
        }
    }
}

/// A small colored tag for a verdict; nil shows a great move.
public struct VerdictBadge: View {
    public let verdict: Verdict?

    public init(verdict: Verdict?) {
        self.verdict = verdict
    }

    public var body: some View {
        Text(label)
            .font(.caption.bold())
            .padding(.horizontal, 8)
            .padding(.vertical, 3)
            .foregroundStyle(verdict == .inaccuracy ? Color.black : Color.white)
            .background(color, in: Capsule())
    }

    private var label: String {
        guard let verdict else { return "Great" }
        return verdict.name.capitalized
    }

    private var color: Color {
        switch verdict {
        case nil: .teal
        case .best?, .excellent?: .green
        case .good?: .gray
        case .inaccuracy?: .yellow.mix(with: .orange, by: 0.4)
        case .mistake?: .orange
        case .blunder?: .red
        }
    }
}
