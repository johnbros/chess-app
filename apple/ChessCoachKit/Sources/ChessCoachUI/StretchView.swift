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
/// better line to play through, the moves it turned on (either side's), and
/// each of the player's moves.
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
                            moment: moment, explanation: model.explanation(at: moment.ply), service: model.coachService,
                            flipped: model.flipped,
                            known: model.report?.review.moves.filter { $0.fenBefore == moment.fenBefore } ?? []
                        )
                        .navigationTitle(moment.isMine ? "Your move" : "Their move")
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
                turnsCard(report)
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
            turnsCard(report)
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
                Text(keyCaption(j))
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
                if let swing = turnedOnKey {
                    StandingChange(
                        before: PlainWords.standing(Double(swing.chanceBefore)),
                        after: PlainWords.standing(Double(swing.chanceAfter))
                    )
                }
                if let words = key.letOff { LetOffLine(text: words) }
            }
            .card()
        }
    }

    /// The key move's swing when it is the only one: the key card is then
    /// where the stretch turned, with no list of its own under it.
    private var turnedOnKey: StretchSwing? { model.turns.isEmpty ? model.keySwing : nil }

    private func keyCaption(_ j: MoveJudgement) -> String {
        if turnedOnKey != nil { return "Where it turned" }
        return j.verdict.isError ? "The moment to learn from" : "Your best moment"
    }

    /// Each move that changed who was ahead, the bot's slips too: whose it
    /// was, what it changed and why. Nothing when nothing turned, or only on
    /// the key move (its card says so).
    @ViewBuilder
    private func turnsCard(_ report: StretchReport) -> some View {
        let turns = model.turns
        if !turns.isEmpty {
            VStack(alignment: .leading, spacing: 4) {
                Text("Where it turned")
                    .font(.system(.caption, design: theme.titleDesign, weight: .heavy))
                    .foregroundStyle(.secondary)
                    .textCase(.uppercase)
                    .padding(.bottom, 6)
                ForEach(Array(turns.enumerated()), id: \.offset) { i, swing in
                    if i > 0 { Divider() }
                    Button { opened = model.moment(for: swing) } label: { turnRow(swing) }
                        .buttonStyle(.plain)
                        .accessibilityHint("Opens this move on its own board")
                }
            }
            .card()
        }
    }

    private func turnRow(_ swing: StretchSwing) -> some View {
        let better = swing.chanceAfter > swing.chanceBefore
        let color = TagColors.color(for: better ? .best : .blunder)
        return HStack(alignment: .top, spacing: 12) {
            Image(systemName: better ? "arrow.up.right" : "arrow.down.right")
                .font(.system(.subheadline, design: theme.titleDesign, weight: .heavy))
                .foregroundStyle(.white)
                .frame(width: 28, height: 28)
                .background(color, in: Circle())
                .accessibilityHidden(true)
            VStack(alignment: .leading, spacing: 4) {
                Text(swing.headline)
                    .font(.subheadline.weight(.semibold))
                    .fixedSize(horizontal: false, vertical: true)
                HStack(spacing: 6) {
                    Text(PlainWords.standing(Double(swing.chanceBefore)))
                    Image(systemName: "arrow.right").font(.caption2.weight(.heavy)).accessibilityLabel("to")
                    Text(PlainWords.standing(Double(swing.chanceAfter)))
                    if showsNotation, let j = model.judgement(for: swing) {
                        Text(j.played.san).monospaced().padding(.leading, 4)
                    }
                }
                .font(.footnote.weight(.semibold))
                .foregroundStyle(.secondary)
                turnWords(swing)
            }
            Spacer(minLength: 0)
            Image(systemName: "chevron.right")
                .font(.footnote.weight(.bold))
                .foregroundStyle(.secondary)
                .padding(.top, 6)
        }
        .padding(.vertical, 6)
        .contentShape(Rectangle())
    }

    /// Why it turned. The bot's slip gets the coach's words, since nothing
    /// else here explains it; the player's own move is explained in its own
    /// place, so only the short verdict is given.
    @ViewBuilder
    private func turnWords(_ swing: StretchSwing) -> some View {
        if model.isKey(swing) {
            Text("The coach talks you through this one above.")
                .font(.footnote)
                .foregroundStyle(.secondary)
                .fixedSize(horizontal: false, vertical: true)
        } else if let move = model.move(for: swing) {
            Text(move.note)
                .font(.subheadline)
                .fixedSize(horizontal: false, vertical: true)
            if let words = move.letOff { LetOffLine(text: words) }
        } else if let explanation = model.explanation(at: swing.ply) {
            Text(explanation.text)
                .font(.subheadline)
                .fixedSize(horizontal: false, vertical: true)
        } else {
            WritingLine()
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
        let opens = model.opens(move)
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
            if opens {
                Image(systemName: "chevron.right")
                    .font(.footnote.weight(.bold))
                    .foregroundStyle(.secondary)
                    .padding(.top, 6)
            }
        }
        .padding(.vertical, 6)
        .contentShape(Rectangle())
        if opens {
            Button { opened = model.moment(for: move) } label: { row }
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
            WritingLine()
        }
        // Said once: the key card and "Where it turned" have their own.
        if let words = move.letOff, !isKey, !model.turns.contains(where: { $0.ply == move.judgement.ply }) {
            LetOffLine(text: words)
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

/// A mistake the bot didn't punish: it still counts, and it says so.
private struct LetOffLine: View {
    let text: String

    var body: some View {
        Label {
            Text(text).fixedSize(horizontal: false, vertical: true)
        } icon: {
            Image(systemName: "eye.slash").foregroundStyle(TagColors.color(for: .inaccuracy))
        }
        .font(.subheadline.weight(.medium))
    }
}

/// While the coach's words on a move are still being written.
private struct WritingLine: View {
    var body: some View {
        HStack(spacing: 6) {
            ProgressView().controlSize(.small)
            Text("Writing about this move…")
        }
        .font(.footnote)
        .foregroundStyle(.secondary)
    }
}
