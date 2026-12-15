import SwiftUI
import UniformTypeIdentifiers
import ChessCoachKit

/// The review screen: a PGN goes in, key moments come out. On a Mac the
/// moments sit beside the board; on iPhone the list opens each moment.
public struct ReviewScreen: View {
    @Bindable var model: ReviewModel
    @State private var visibility = NavigationSplitViewVisibility.all

    public init(model: ReviewModel) {
        self.model = model
    }

    public var body: some View {
        NavigationSplitView(columnVisibility: $visibility) {
            ReviewSidebar(model: model)
                .navigationTitle("Review")
                #if os(macOS)
                .navigationSplitViewColumnWidth(min: 300, ideal: 340)
                #endif
        } detail: {
            if let moment = model.selectedMoment {
                MomentDetailView(
                    moment: moment,
                    explanation: model.explanation(for: moment),
                    service: model.service,
                    flipped: moment.judgement.mover == .black
                )
                .navigationTitle(moment.judgement.label)
            } else {
                ContentUnavailableView(
                    "No moment selected",
                    systemImage: "checkerboard.rectangle",
                    description: Text("Paste or open a game and review it to see its key moments.")
                )
            }
        }
    }
}

/// The left column: the PGN, the review's progress, the summary and the
/// list of key moments.
public struct ReviewSidebar: View {
    @Bindable var model: ReviewModel
    @State private var importing = false
    @State private var loadError: String?

    public init(model: ReviewModel) {
        self.model = model
    }

    public var body: some View {
        List(selection: $model.selectedMomentID) {
            Section("Game") {
                PGNInput(model: model, importing: $importing)
                if let loadError {
                    Label(loadError, systemImage: "exclamationmark.triangle").foregroundStyle(.red)
                }
            }
            status
            if let review = model.review {
                Section("Summary") {
                    GameSummaryView(review: review)
                }
                Section("Key moments") {
                    if model.moments.isEmpty {
                        Text("No big mistakes. Nice game.").foregroundStyle(.secondary)
                    }
                    ForEach(model.moments) { moment in
                        MomentRow(moment: moment)
                            .tag(moment.id)
                    }
                }
            }
        }
        .fileImporter(isPresented: $importing, allowedContentTypes: PGNInput.contentTypes) { result in
            switch result {
            case .success(let url):
                do {
                    try model.load(contentsOf: url)
                    loadError = nil
                } catch {
                    loadError = "Couldn't read \(url.lastPathComponent): \(error.localizedDescription)"
                }
            case .failure(let error):
                loadError = error.localizedDescription
            }
        }
    }

    @ViewBuilder
    private var status: some View {
        switch model.phase {
        case .idle, .done:
            EmptyView()
        case .startingEngine:
            Section {
                Label("Starting the engine…", systemImage: "gearshape")
                Button("Cancel", role: .cancel) { model.cancel() }
            }
        case .reviewing(let progress):
            Section {
                ProgressView(value: progress.fraction) {
                    Text("Reviewing \(progress.analysed) of \(progress.total) positions")
                }
                Button("Cancel", role: .cancel) { model.cancel() }
            }
        case .failed(let message):
            Section { Label(message, systemImage: "exclamationmark.triangle").foregroundStyle(.red) }
        }
    }
}

/// Where the PGN goes: typed, pasted or opened from a file.
struct PGNInput: View {
    @Bindable var model: ReviewModel
    @Binding var importing: Bool

    static var contentTypes: [UTType] {
        [UTType(filenameExtension: "pgn"), .plainText].compactMap { $0 }
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 8) {
            TextEditor(text: $model.pgnText)
                .font(.system(.footnote, design: .monospaced))
                .frame(minHeight: 120, maxHeight: 200)
                .scrollContentBackground(.hidden)
                .background(.quaternary.opacity(0.4), in: RoundedRectangle(cornerRadius: 8))
                .overlay(alignment: .topLeading) {
                    if model.pgnText.isEmpty {
                        Text("Paste a game in PGN here")
                            .font(.footnote)
                            .foregroundStyle(.tertiary)
                            .padding(8)
                            .allowsHitTesting(false)
                    }
                }
                .accessibilityLabel("PGN")
            HStack {
                Button("Open…") { importing = true }
                Spacer()
                Button {
                    model.startReview()
                } label: {
                    Label("Review", systemImage: "sparkle.magnifyingglass")
                }
                .buttonStyle(.borderedProminent)
                .disabled(model.pgnText.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty || model.isBusy)
                .keyboardShortcut(.return, modifiers: .command)
            }
        }
        .padding(.vertical, 4)
    }
}

/// Players, opening and accuracy.
public struct GameSummaryView: View {
    public let review: GameReview

    public init(review: GameReview) {
        self.review = review
    }

    public var body: some View {
        VStack(alignment: .leading, spacing: 6) {
            Text(review.headers.title).font(.headline)
            if let opening = review.opening {
                Text(opening.name).font(.subheadline).foregroundStyle(.secondary)
            }
            HStack(spacing: 16) {
                accuracy("White", review.white)
                accuracy("Black", review.black)
            }
            .padding(.top, 2)
        }
        .padding(.vertical, 2)
    }

    private func accuracy(_ side: String, _ s: SideSummary) -> some View {
        VStack(alignment: .leading, spacing: 2) {
            Text("\(side) \(Int(s.accuracy.rounded()))%")
                .font(.subheadline.bold().monospacedDigit())
            Text("^[\(s.blunders) blunder](inflect: true), ^[\(s.mistakes) mistake](inflect: true)")
                .font(.caption)
                .foregroundStyle(.secondary)
        }
    }
}

struct MomentRow: View {
    let moment: KeyMoment

    var body: some View {
        HStack(spacing: 10) {
            VerdictBadge(verdict: moment.kind == .great ? nil : moment.judgement.verdict)
                .frame(width: 92, alignment: .leading)
            VStack(alignment: .leading, spacing: 2) {
                Text(moment.judgement.label).font(.body.bold())
                if let best = moment.judgement.best, moment.kind == .miss {
                    Text("Better: \(best.san)").font(.caption).foregroundStyle(.secondary)
                }
            }
        }
        .padding(.vertical, 2)
    }
}
