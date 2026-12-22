import SwiftUI
import ChessCoachKit

/// A few moves against the bot, then how they went: the board with
/// tap-to-move while the stretch is on, the results once it is reviewed.
/// Practice shows it for each position; a lesson's play-out step can show it
/// too, from a `StretchModel` made with the step's FEN, lead-in, move count,
/// bot and goal. `onContinue` is the button under the results ("Next
/// position", "Continue"). The model's `onFinish` hears when the review is
/// done.
public struct StretchView: View {
    @Bindable var model: StretchModel
    /// What to do, for a lesson's play-out ("Win the rook, then keep it").
    var prompt: String?
    var continueTitle: String
    var onContinue: (() -> Void)?
    @AppStorage(ChessSettings.notationKey) private var showsNotation = false
    @Environment(\.chessTheme) private var theme

    public init(
        model: StretchModel,
        prompt: String? = nil,
        continueTitle: String = "Continue",
        onContinue: (() -> Void)? = nil
    ) {
        self.model = model
        self.prompt = prompt
        self.continueTitle = continueTitle
        self.onContinue = onContinue
    }

    public var body: some View {
        Group {
            if model.stage == .done, model.report != nil {
                StretchResultsView(model: model, continueTitle: continueTitle, onContinue: onContinue)
            } else {
                playing
            }
        }
        .animation(.easeInOut(duration: 0.2), value: model.stage == .done)
    }

    private var playing: some View {
        // The status changes with every move, so it goes under the board.
        BoardBeside(boardFirst: true) {
            boardCard
        } top: {
            status.card()
            if let prompt { CoachSays { Text(prompt) } }
        }
        .frame(maxWidth: 1000)
        .frame(maxWidth: .infinity)
    }

    private var status: some View {
        VStack(alignment: .leading, spacing: 10) {
            HStack(alignment: .firstTextBaseline) {
                Text(title)
                    .font(theme.titleFont(.title2))
                    .contentTransition(.opacity)
                Spacer()
                Text(moveCount)
                    .font(.system(.subheadline, design: theme.titleDesign, weight: .heavy))
                    .foregroundStyle(.secondary)
                    .monospacedDigit()
                    .accessibilityLabel(moveCount)
            }
            // Practice works its length out as it goes, so it shows no
            // total: it would change under the player.
            if model.showsLength {
                MoveDots(done: model.playerMoves, total: model.target)
            }
            // Always two lines' room, so what's under it stays put too.
            ZStack(alignment: .topLeading) {
                Text(" ").font(.subheadline).lineLimit(2, reservesSpace: true).hidden()
                subtitle
            }
        }
        .animation(.easeInOut(duration: 0.15), value: model.stage)
    }

    private var moveCount: String {
        model.showsLength ? "Move \(model.moveNumber) of \(model.target)" : "Move \(model.moveNumber)"
    }

    private var title: String {
        switch model.stage {
        case .starting, .leadIn: "Get ready"
        case .yourMove: "Your move"
        case .botThinking: "Their move"
        case .reviewing: "Let's look at it"
        case .done: "Done"
        case .failed: "Something went wrong"
        }
    }

    @ViewBuilder
    private var subtitle: some View {
        switch model.stage {
        case .starting, .leadIn:
            Text(model.lastMoveWords ?? "Watch their last move.")
                .font(.subheadline).foregroundStyle(.secondary)
        case .yourMove:
            Text(yourMoveHint)
                .font(.subheadline).foregroundStyle(.secondary)
                .fixedSize(horizontal: false, vertical: true)
        case .botThinking:
            HStack(spacing: 8) {
                ProgressView().controlSize(.small)
                Text("Bot is thinking…").font(.subheadline).foregroundStyle(.secondary)
            }
        case .reviewing:
            HStack(spacing: 8) {
                ProgressView().controlSize(.small)
                Text("Going over your moves…").font(.subheadline).foregroundStyle(.secondary)
            }
        case .done:
            EmptyView()
        case .failed(let message):
            Label(message, systemImage: "exclamationmark.triangle")
                .font(.subheadline)
                .foregroundStyle(.red)
        }
    }

    private var yourMoveHint: String {
        if let selected = model.selected,
           let piece = model.board?.pieces.first(where: { $0.square == selected.name }) {
            return "Now tap where your \(piece.piece.name) should go."
        }
        if let words = model.lastMoveWords, model.playerMoves > 0 || model.lastMove != nil {
            return words
        }
        return "You're \(model.player.name). Tap a piece, then where it goes."
    }

    private var boardCard: some View {
        VStack(spacing: 12) {
            BoardView(
                board: model.board,
                geometry: BoardGeometry(flipped: model.flipped),
                lastMove: model.lastMove,
                selected: model.selected,
                targets: model.targets,
                animatesLastMove: true,
                onTap: { model.tap($0) }
            )
            .overlay {
                if let choices = model.promotionChoices {
                    PromotionChoice(choices: choices, side: model.player) { model.promote(to: $0) } cancel: {
                        model.cancelPromotion()
                    }
                }
            }
            .boardFrame()
            if showsNotation, let last = model.lastMove {
                Text("\(last.from.name)–\(last.to.name)")
                    .font(.footnote.monospaced())
                    .foregroundStyle(.secondary)
            }
        }
        .boardSection()
    }
}

/// One dot per move of the stretch, filled as they're played.
struct MoveDots: View {
    let done: Int
    let total: Int
    @Environment(\.chessTheme) private var theme

    var body: some View {
        HStack(spacing: 6) {
            ForEach(0..<max(total, 0), id: \.self) { i in
                Capsule()
                    .fill(i < done ? theme.accent : theme.inset)
                    .overlay {
                        if theme.border > 0 { Capsule().strokeBorder(theme.edge, lineWidth: theme.border * 0.6) }
                    }
                    .frame(height: 8)
            }
        }
        .animation(.easeOut(duration: 0.2), value: done)
        .accessibilityHidden(true)
    }
}

/// How the stretch went: the headline, the key moment explained with the
/// better line to play through, and each of the player's moves.
struct StretchResultsView: View {
    let model: StretchModel
    var continueTitle: String
    var onContinue: (() -> Void)?
    @State private var showing: Line = .better
    @State private var line = BoardPlayback(startFen: "", steps: [])
    @State private var opened: KeyMoment?
    @AppStorage(ChessSettings.notationKey) private var showsNotation = false
    @Environment(\.chessTheme) private var theme

    enum Line: Hashable { case yours, better, whole }

    var body: some View {
        if let report = model.report {
            content(report)
                .environment(\.boardIsCovered, opened != nil)
                .onAppear { setLine(initialLine) }
                .onChange(of: showing) { setLine(showing) }
                .sheet(item: $opened) { moment in
                    NavigationStack {
                        MomentDetailView(
                            moment: moment, explanation: nil, service: model.coachService,
                            flipped: model.flipped,
                            known: model.report?.moves.map(\.judgement).filter { $0.fenBefore == moment.fenBefore } ?? []
                        )
                        .navigationTitle("Your move")
                        #if os(iOS)
                        .navigationBarTitleDisplayMode(.inline)
                        #endif
                        .toolbar {
                            ToolbarItem(placement: .confirmationAction) {
                                Button("Done") { opened = nil }
                            }
                        }
                    }
                    .environment(\.chessTheme, theme)
                    #if os(macOS)
                    .frame(minWidth: 560, minHeight: 760)
                    #endif
                }
        }
    }

    @ViewBuilder
    private func content(_ report: StretchReport) -> some View {
        #if os(macOS)
        HStack(alignment: .top, spacing: 20) {
            VStack(spacing: 16) {
                lineCard(report)
            }
            .frame(minWidth: 420, idealWidth: 560, maxWidth: 600)
            VStack(spacing: 16) {
                summaryCard(report)
                keyCard(report)
                movesCard(report)
                continueButton
            }
            .frame(minWidth: 280, maxWidth: 420)
        }
        .frame(maxWidth: 1100)
        .frame(maxWidth: .infinity)
        #else
        VStack(spacing: 16) {
            summaryCard(report)
            keyCard(report)
            lineCard(report)
            movesCard(report)
            continueButton
        }
        .frame(maxWidth: 620)
        .frame(maxWidth: .infinity)
        #endif
    }

    private var keyIsMistake: Bool { model.keyMove?.judgement.verdict.isError == true }

    private var initialLine: Line { keyIsMistake ? .better : .whole }

    private func setLine(_ which: Line) {
        guard let report = model.report else { return }
        switch which {
        case .whole:
            line = model.replay
        case .yours:
            guard let j = model.keyMove?.judgement else { return }
            var p = (try? BoardPlayback.line(from: j.fenBefore, moves: [j.played.uci] + j.refutation, player: model.player))
                ?? BoardPlayback(startFen: j.fenBefore, steps: [])
            p.go(to: 1)
            line = p
        case .better:
            guard let j = model.keyMove?.judgement else { line = model.replay; return }
            line = (try? BoardPlayback.line(from: j.fenBefore, moves: j.shownBestLine, player: model.player))
                ?? BoardPlayback(startFen: report.startFen, steps: [])
        }
    }

    private func summaryCard(_ report: StretchReport) -> some View {
        VStack(alignment: .leading, spacing: 12) {
            HStack(spacing: 8) {
                if let met = report.goalMet {
                    Label(met ? "Goal reached" : "Goal missed", systemImage: met ? "flag.checkered" : "flag")
                        .font(.system(.caption, design: theme.titleDesign, weight: .heavy))
                        .padding(.horizontal, 10).padding(.vertical, 5)
                        .foregroundStyle(.white)
                        .background(met ? TagColors.color(for: .best) : TagColors.color(for: .mistake), in: Capsule())
                }
                Spacer()
                Text(report.moves.count == 1 ? "1 move" : "\(report.moves.count) moves")
                    .font(.system(.subheadline, design: theme.titleDesign, weight: .bold))
                    .foregroundStyle(.secondary)
            }
            Text(report.headline)
                .font(theme.titleFont(.title2))
                .fixedSize(horizontal: false, vertical: true)
            Text(report.summary)
                .fixedSize(horizontal: false, vertical: true)
            StandingChange(
                before: PlainWords.standing(Double(report.chanceBefore)),
                after: PlainWords.standing(Double(report.chanceAfter))
            )
        }
        .card()
    }

    @ViewBuilder
    private func keyCard(_ report: StretchReport) -> some View {
        if let key = model.keyMove {
            let j = key.judgement
            VStack(alignment: .leading, spacing: 12) {
                Text(j.verdict.isError ? "The moment to learn from" : "Your best moment")
                    .font(.system(.caption, design: theme.titleDesign, weight: .heavy))
                    .foregroundStyle(.secondary)
                    .textCase(.uppercase)
                HStack(spacing: 8) {
                    MoveTag(j.verdict.plainName, verdict: j.verdict)
                    Text("Your move \(moveIndex(of: j, in: report))")
                        .font(.system(.subheadline, design: theme.titleDesign, weight: .bold))
                        .foregroundStyle(.secondary)
                    if showsNotation {
                        Text(j.played.san).font(.subheadline.monospaced()).foregroundStyle(.secondary)
                    }
                }
                Text(j.verdict.isError ? j.headline : key.note)
                    .font(theme.titleFont(.title3))
                    .fixedSize(horizontal: false, vertical: true)
                CoachSays {
                    if let text = model.explanation?.text {
                        Text(text)
                    } else {
                        Text(key.note).foregroundStyle(.secondary)
                    }
                }
                if let tip = model.explanation?.tip {
                    TipLine(text: tip)
                }
            }
            .card()
        }
    }

    private func lineCard(_ report: StretchReport) -> some View {
        VStack(spacing: 14) {
            Picker("Line", selection: $showing) {
                if keyIsMistake {
                    Text("Better move").tag(Line.better)
                    Text("Your move").tag(Line.yours)
                }
                Text("All moves").tag(Line.whole)
            }
            .pickerStyle(.segmented)
            .labelsHidden()
            LinePlayerView(
                playback: $line,
                flipped: model.flipped,
                isGoodLine: showing != .yours,
                startHint: startHint,
                showsNotation: showsNotation
            )
        }
        .boardSection()
        .onAppear { showing = initialLine }
    }

    private var startHint: String {
        switch showing {
        case .better: "The arrow shows the better move. Press play to see what follows."
        case .yours: "This is the position before your move."
        case .whole: "Press play to go through the stretch again."
        }
    }

    private func movesCard(_ report: StretchReport) -> some View {
        VStack(alignment: .leading, spacing: 4) {
            Text("Your moves")
                .font(.system(.caption, design: theme.titleDesign, weight: .heavy))
                .foregroundStyle(.secondary)
                .textCase(.uppercase)
                .padding(.bottom, 6)
            ForEach(Array(report.moves.enumerated()), id: \.offset) { i, move in
                if i > 0 { Divider() }
                moveRow(i, move)
            }
        }
        .card()
    }

    @ViewBuilder
    private func moveRow(_ i: Int, _ move: StretchMove) -> some View {
        let j = move.judgement
        let moment = model.moment(for: move)
        let row = HStack(alignment: .top, spacing: 12) {
            Text("\(i + 1)")
                .font(.system(.headline, design: theme.titleDesign, weight: .heavy))
                .frame(width: 28, height: 28)
                .background(theme.inset, in: Circle())
            VStack(alignment: .leading, spacing: 4) {
                HStack(spacing: 6) {
                    MoveTag(j.verdict.plainName, verdict: j.verdict)
                    if showsNotation {
                        Text(j.played.san).font(.footnote.monospaced()).foregroundStyle(.secondary)
                    }
                }
                moveWords(move, isKey: model.keyMove?.judgement.ply == j.ply)
            }
            Spacer(minLength: 0)
            if moment != nil {
                Image(systemName: "chevron.right")
                    .font(.footnote.weight(.bold))
                    .foregroundStyle(.secondary)
                    .padding(.top, 6)
            }
        }
        .padding(.vertical, 6)
        .contentShape(Rectangle())
        if let moment {
            Button { opened = moment } label: { row }
                .buttonStyle(.plain)
                .accessibilityHint("Opens this move on its own board")
        } else {
            row
        }
    }

    /// What the coach says about one of the player's moves: the short
    /// verdict for a miss, then the explanation (the key move's is in the
    /// card above).
    @ViewBuilder
    private func moveWords(_ move: StretchMove, isKey: Bool) -> some View {
        let explanation = model.explanation(for: move)
        if move.judgement.verdict.isError || explanation == nil || isKey {
            Text(move.note)
                .font(.subheadline.weight(.semibold))
                .fixedSize(horizontal: false, vertical: true)
        }
        if isKey {
            Text("The coach talks you through this one above.")
                .font(.footnote)
                .foregroundStyle(.secondary)
                .fixedSize(horizontal: false, vertical: true)
        } else if let explanation {
            Text(explanation.text)
                .font(.subheadline)
                .fixedSize(horizontal: false, vertical: true)
        } else if model.isExplaining(move) {
            HStack(spacing: 6) {
                ProgressView().controlSize(.small)
                Text("Writing about this move…")
            }
            .font(.footnote)
            .foregroundStyle(.secondary)
        }
    }

    @ViewBuilder
    private var continueButton: some View {
        if let onContinue {
            Button(action: onContinue) {
                Label(continueTitle, systemImage: "arrow.right")
            }
            .buttonStyle(.chunky)
        }
    }

    private func moveIndex(of j: MoveJudgement, in report: StretchReport) -> Int {
        (report.moves.firstIndex { $0.judgement.ply == j.ply } ?? 0) + 1
    }
}
