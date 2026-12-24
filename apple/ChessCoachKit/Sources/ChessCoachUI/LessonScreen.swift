import SwiftUI
import ChessCoachKit

/// Builds the screen that plays a lesson's "play it out" step against the
/// bot: it gets the step and a `done` to call when the stretch has been
/// played and reviewed, which counts the step as done and moves on.
public typealias PlayOutBuilder<Content: View> = @MainActor (_ step: PlayOutStep, _ done: @escaping () -> Void) -> Content

/// One lesson, a step at a time, with a progress bar: the idea, an example
/// played out, "how would you move here?" positions graded by the coach, an
/// optional stretch against the bot, then the key idea again and the next
/// lesson. Works pushed in a NavigationStack and as a Mac detail pane.
///
/// The play-it-out step uses the screen `playOut` builds; `init(model:)`
/// uses `LessonPlayOutView`, Practice's "play a few moves against the bot,
/// then review them". The player can skip the step either way.
public struct LessonScreen<PlayOut: View>: View {
    @Bindable var model: LessonModel
    let playOut: PlayOutBuilder<PlayOut>?
    @State private var playing: PlayOutSession?
    @AppStorage(ChessSettings.notationKey) private var showsNotation = false
    @Environment(\.chessTheme) private var theme

    public init(
        model: LessonModel,
        @ViewBuilder playOut: @escaping @MainActor (_ step: PlayOutStep, _ done: @escaping () -> Void) -> PlayOut
    ) {
        self.model = model
        self.playOut = playOut
    }

    public var body: some View {
        ScrollViewReader { proxy in
            ScrollView {
                VStack(spacing: 16) {
                    LessonProgressHeader(model: model).id("top")
                    content
                }
                .padding()
                .modifier(BoardColumnWidth())
            }
            .onChange(of: model.index) { withAnimation { proxy.scrollTo("top", anchor: .top) } }
            .onChange(of: model.lesson.id) { proxy.scrollTo("top", anchor: .top) }
        }
        .boardScroll()
        .themedScreen(theme)
        .onChange(of: showsNotation, initial: true) { model.usesNotation = showsNotation }
        .navigationTitle(model.lesson.title)
        #if os(iOS)
        .navigationBarTitleDisplayMode(.inline)
        #endif
        .sheet(item: $playing) { session in
            if let playOut {
                NavigationStack {
                    playOut(session.step) {
                        playing = nil
                        model.completePlayOut()
                    }
                    .toolbar {
                        ToolbarItem(placement: .cancellationAction) {
                            Button("Close") { playing = nil }
                        }
                    }
                }
                #if os(macOS)
                .frame(minWidth: 560, minHeight: 760)
                #endif
            }
        }
    }

    /// A new identity for each step of each lesson, so a step's view starts
    /// fresh (and plays its lead-in) even when two lessons share a number.
    private var stepKey: String { "\(model.lesson.id)#\(model.index)" }

    @ViewBuilder
    private var content: some View {
        switch model.step {
        case .explain(let step)?:
            ExplainStepView(step: step, edgeLabels: model.offersNotation) { model.advance() }
                .id(stepKey)
        case .example(let step)?:
            ExampleStepView(step: step, model: model)
                .id(stepKey)
        case .yourMove?:
            if let move = model.move {
                LessonMoveView(model: move) { model.advance() }
                    .id(stepKey)
            }
        case .playOut(let step)?:
            PlayOutStepView(step: step, canPlay: playOut != nil) {
                playing = PlayOutSession(step: step)
            } skip: {
                model.advance()
            }
            .frame(maxWidth: 620)
            .id(stepKey)
        case .readMove?:
            if let reading = model.reading {
                ReadMoveView(model: reading) { model.advance() }
                    .id(stepKey)
            }
        case nil:
            LessonEndView(model: model)
                .frame(maxWidth: 620)
        }
    }
}

extension LessonScreen where PlayOut == LessonPlayOutView {
    /// A lesson screen whose play-it-out steps are played against the bot
    /// (`LessonPlayOutView`), with the player's profile and the lesson's
    /// engine.
    public init(model: LessonModel) {
        self.model = model
        self.playOut = { step, done in LessonPlayOutView(step: step, lesson: model, done: done) }
    }
}

/// A play-out step on its way to the sheet.
struct PlayOutSession: Identifiable {
    let id = UUID()
    let step: PlayOutStep
}

// MARK: - Header

/// The lesson's progress: one segment per step, and where the player is.
struct LessonProgressHeader: View {
    /// About how tall it is with the gap under it, so a board beside the
    /// lesson's words still fits on screen.
    static let height: CGFloat = 60

    let model: LessonModel
    @Environment(\.chessTheme) private var theme

    var body: some View {
        VStack(alignment: .leading, spacing: 10) {
            HStack(alignment: .firstTextBaseline) {
                // Keeps its room on the first step, where there's nothing
                // to go back to, so the board doesn't drop on the second.
                Button {
                    withAnimation { model.goBack() }
                } label: {
                    Label("Back", systemImage: "chevron.backward")
                        .font(.system(.subheadline, design: theme.titleDesign, weight: .bold))
                }
                .buttonStyle(.plain)
                .foregroundStyle(theme.accent)
                .opacity(model.canGoBack ? 1 : 0)
                .disabled(!model.canGoBack)
                .accessibilityHidden(!model.canGoBack)
                Spacer()
                Text(model.isAtEnd ? "Done" : "Step \(model.index + 1) of \(model.stepCount)")
                    .font(.system(.caption, design: theme.titleDesign, weight: .heavy))
                    .foregroundStyle(.secondary)
                    .textCase(.uppercase)
            }
            HStack(spacing: 5) {
                ForEach(0..<model.stepCount, id: \.self) { i in
                    Capsule()
                        .fill(i < model.index ? theme.accent : (i == model.index ? theme.accent.opacity(0.45) : theme.inset))
                        .frame(height: 8)
                        .overlay {
                            if theme.border > 0 {
                                Capsule().strokeBorder(theme.edge, lineWidth: theme.border * 0.6)
                            }
                        }
                }
            }
            .accessibilityElement(children: .ignore)
            .accessibilityLabel("Lesson progress")
            .accessibilityValue(model.isAtEnd ? "Finished" : "Step \(model.index + 1) of \(model.stepCount)")
        }
        .animation(.easeInOut(duration: 0.2), value: model.index)
    }
}

/// A small uppercase label at the top of a card.
struct CardLabel: View {
    let text: String
    var symbol: String?
    @Environment(\.chessTheme) private var theme

    init(_ text: String, symbol: String? = nil) {
        self.text = text
        self.symbol = symbol
    }

    var body: some View {
        HStack(spacing: 6) {
            if let symbol { Image(systemName: symbol).foregroundStyle(theme.accent) }
            Text(text).textCase(.uppercase)
        }
        .font(.system(.caption, design: theme.titleDesign, weight: .heavy))
        .foregroundStyle(.secondary)
    }
}

// MARK: - Boards

/// A board with squares marked and arrows drawn, for a lesson's explanation.
struct LessonBoard: View {
    let fen: String
    var highlight: [String] = []
    var arrows: [String] = []
    var flipped = false
    /// Big letters and numbers round the board, not small ones on it.
    var edgeLabels = false
    @Environment(\.chessTheme) private var theme

    var body: some View {
        if edgeLabels {
            board.modifier(BoardEdgeLabels(geometry: geometry)).boardFrame()
        } else {
            board.boardFrame()
        }
    }

    private var geometry: BoardGeometry { BoardGeometry(flipped: flipped) }

    private var board: some View {
        BoardView(board: try? boardState(fen: fen), geometry: geometry, showsCoordinates: !edgeLabels)
            .allowsHitTesting(false)
            .overlay {
                GeometryReader { proxy in
                    let cell = min(proxy.size.width, proxy.size.height) / 8
                    let center = { (square: Square) in
                        CGPoint(
                            x: (CGFloat(geometry.column(of: square)) + 0.5) * cell,
                            y: (CGFloat(geometry.row(of: square)) + 0.5) * cell
                        )
                    }
                    ZStack(alignment: .topLeading) {
                        ForEach(highlight.compactMap { Square($0) }, id: \.self) { square in
                            let shape = RoundedRectangle(cornerRadius: cell * 0.14, style: .continuous)
                            ZStack {
                                shape.fill(theme.selected.opacity(0.35))
                                shape.strokeBorder(theme.selected, lineWidth: cell * 0.07)
                            }
                            .frame(width: cell, height: cell)
                                .position(center(square))
                        }
                        ForEach(arrows, id: \.self) { arrow in
                            if let move = MoveSquares(uci: arrow) {
                                ArrowShape(from: center(move.from), to: center(move.to), width: cell * 0.16)
                                    .fill(theme.goodArrow)
                            }
                        }
                    }
                }
                .allowsHitTesting(false)
            }
            .accessibilityHint(highlight.isEmpty ? "" : "Marked: \(highlight.joined(separator: ", "))")
    }
}

// MARK: - Explain

struct ExplainStepView: View {
    let step: ExplainStep
    var edgeLabels = false
    let next: () -> Void
    @AppStorage(ChessSettings.notationKey) private var showsNotation = false
    @Environment(\.chessTheme) private var theme

    var body: some View {
        if let fen = step.fen {
            BoardBeside(reserve: LessonProgressHeader.height) {
                LessonBoard(
                    fen: fen, highlight: step.highlight, arrows: step.arrows,
                    flipped: fen.sideToMove == .black, edgeLabels: edgeLabels
                )
                    .boardSection()
            } top: {
                idea
            } bottom: {
                nextButton
            }
        } else {
            VStack(spacing: 16) {
                idea
                nextButton
            }
            .frame(maxWidth: 620)
        }
    }

    private var idea: some View {
        VStack(alignment: .leading, spacing: 12) {
            CardLabel("The idea", symbol: "lightbulb.fill")
            CoachSays { Text(step.text.shown(notation: showsNotation)) }
        }
        .card()
    }

    private var nextButton: some View {
        Button(action: { withAnimation { next() } }) {
            Label("Next", systemImage: "arrow.right")
        }
        .buttonStyle(.chunky)
        .keyboardShortcut(.return, modifiers: [])
    }
}

// MARK: - Example

/// A short line played out, a move at a time, with the lesson's note on each.
struct ExampleStepView: View {
    let step: ExampleStep
    @Bindable var model: LessonModel
    @AppStorage(ChessSettings.notationKey) private var showsNotation = false
    @Environment(\.chessTheme) private var theme

    var body: some View {
        let playback = model.example
        BoardBeside(reserve: LessonProgressHeader.height) {
            VStack(spacing: 14) {
                if let playback {
                    BoardView(
                        board: try? boardState(fen: playback.fen),
                        geometry: BoardGeometry(flipped: step.fen.sideToMove == .black),
                        lastMove: playback.lastMove,
                        lastMoveTakes: playback.lastMoveTakes,
                        arrow: playback.nextStep.flatMap { MoveSquares(uci: $0.uci) },
                        animatesLastMove: true
                    )
                    .allowsHitTesting(false)
                    .boardFrame()
                    note(playback)
                    HStack(spacing: 12) {
                        Button {
                            model.exampleBack()
                        } label: {
                            Label("Back", systemImage: "chevron.backward")
                        }
                        .buttonStyle(.chunkyQuiet)
                        .disabled(playback.isAtStart)
                        Button {
                            model.exampleForward()
                        } label: {
                            Label("Next move", systemImage: "chevron.forward")
                        }
                        .buttonStyle(.chunky)
                        .disabled(playback.isAtEnd)
                    }
                }
            }
            .boardSection()
        } top: {
            VStack(alignment: .leading, spacing: 12) {
                CardLabel("Watch", symbol: "play.rectangle.fill")
                CoachSays { Text(step.text.shown(notation: showsNotation)) }
            }
            .card()
        } bottom: {
            Button {
                withAnimation { model.advance() }
            } label: {
                Label("Continue", systemImage: "arrow.right")
            }
            .buttonStyle(playback?.isAtEnd ?? true ? ChunkyButtonStyle.chunky : .chunkyQuiet)
        }
    }

    private func note(_ playback: BoardPlayback) -> some View {
        VStack(alignment: .leading, spacing: 4) {
            Text(playback.isAtStart ? "Ready" : "Move \(playback.index) of \(playback.steps.count)")
                .font(.system(.caption, design: theme.titleDesign, weight: .heavy))
                .foregroundStyle(.secondary)
                .textCase(.uppercase)
            SteadyText(
                text: words(playback, at: playback.index),
                among: (0...playback.steps.count).map { words(playback, at: $0) }
            )
            .font(.body.weight(.semibold))
        }
        .frame(maxWidth: .infinity, minHeight: 64, alignment: .topLeading)
        .animation(.easeInOut(duration: 0.15), value: playback.index)
    }

    /// The lesson's note on the move at `index`, else the move in words.
    private func words(_ playback: BoardPlayback, at index: Int) -> String {
        guard index > 0, index <= playback.steps.count else { return "Press Next move to play the first move." }
        let note = index <= step.moves.count ? step.moves[index - 1].note : nil
        return note?.shown(notation: showsNotation) ?? playback.steps[index - 1].words
    }
}

// MARK: - Your move

/// The lesson's "how would you move here?": the board to move on, then the
/// coach's verdict, the line that follows, and what to do next.
public struct LessonMoveView: View {
    @Bindable var model: LessonMoveModel
    var onContinue: () -> Void
    @AppStorage(ChessSettings.notationKey) private var showsNotation = false
    @Environment(\.chessTheme) private var theme
    @Environment(\.animatesMoves) private var animates

    public init(model: LessonMoveModel, onContinue: @escaping () -> Void) {
        self.model = model
        self.onContinue = onContinue
    }

    public var body: some View {
        // The words change as the player tries moves, so they go under the
        // board, the verdict first.
        BoardBeside(reserve: LessonProgressHeader.height, boardFirst: true) {
            VStack(spacing: 14) {
                BoardView(
                    board: model.board,
                    geometry: BoardGeometry(flipped: model.side == .black),
                    lastMove: model.playback.lastMove,
                    lastMoveTakes: model.playback.lastMoveTakes,
                    selected: model.selected,
                    targets: model.targets,
                    arrow: model.judgement == nil ? nil : model.playback.nextStep.flatMap { MoveSquares(uci: $0.uci) },
                    arrowIsGood: isGoodLine,
                    animatesLastMove: model.judgement != nil || model.isPlayingLeadIn,
                    onTap: { model.tap($0) }
                )
                .overlay {
                    if !model.promotionChoices.isEmpty {
                        PromotionChoice(choices: model.promotionChoices, side: model.side) {
                            model.promote(to: $0.promotion ?? .queen)
                        } cancel: {
                            model.cancelPromotion()
                        }
                    }
                }
                .boardFrame()
                if model.judgement != nil {
                    PlaybackControls(
                        playback: $model.playback,
                        startHint: "This is the position before your move.",
                        showsNotation: showsNotation,
                        quietAt: 1
                    )
                }
            }
            .boardSection()
        } top: {
            prompt.card()
        } bottom: {
            actions
        }
        .task {
            if animates { await model.replayLeadIn() }
        }
    }

    private var isGoodLine: Bool {
        guard let g = model.grade else { return true }
        return model.showingAnswer || g.accepted
    }

    @ViewBuilder
    private var prompt: some View {
        switch model.state {
        case .choosing, .judging:
            VStack(alignment: .leading, spacing: 12) {
                CardLabel("Your move · you're \(model.side.name)", symbol: "hand.tap.fill")
                Text(model.step.prompt.shown(notation: showsNotation))
                    .font(theme.titleFont(.title3))
                    .fixedSize(horizontal: false, vertical: true)
                if case .judging = model.state {
                    HStack(spacing: 10) {
                        ProgressView().controlSize(.small)
                        Text("Thinking about your move…").font(theme.titleFont(.headline, weight: .bold))
                    }
                } else {
                    CoachSays { Text(choosingHint) }
                    hint
                }
            }
        case .judged(let g):
            VStack(alignment: .leading, spacing: 14) {
                if g.accepted {
                    MoveTag("Good move", verdict: g.judgement.verdict.isError ? Verdict.good : g.judgement.verdict)
                } else {
                    MoveTag("Not quite", verdict: g.judgement.verdict.isError ? g.judgement.verdict : Verdict.inaccuracy)
                }
                Text(model.headline ?? "")
                    .font(theme.titleFont(.title2))
                    .fixedSize(horizontal: false, vertical: true)
                if model.showingAnswer, let answer = model.answer {
                    CoachSays { Text(answer.feedback.shown(notation: showsNotation)) }
                } else if let feedback = model.feedback(notation: showsNotation) {
                    CoachSays { Text(feedback) }
                } else {
                    HStack(spacing: 10) {
                        ProgressView().controlSize(.small)
                        Text("Putting it into words…").foregroundStyle(.secondary)
                    }
                }
                if !g.accepted && g.judgement.verdict.isError && !model.showingAnswer {
                    StandingChange(before: g.judgement.standingBefore, after: g.judgement.standingAfter)
                }
            }
        case .failed(let message):
            VStack(alignment: .leading, spacing: 12) {
                Label(message, systemImage: "exclamationmark.triangle").foregroundStyle(.red)
                Button("Try again") { model.tryAgain() }.buttonStyle(.chunkyQuiet)
            }
        }
    }

    @ViewBuilder
    private var hint: some View {
        if let text = model.step.hint?.shown(notation: showsNotation) {
            HintLine(text: text, isShown: model.showingHint) { model.toggleHint() }
        }
    }

    private var choosingHint: String {
        if let selected = model.selected,
           let piece = model.board?.pieces.first(where: { $0.square == selected.name }) {
            return "Now tap where your \(piece.piece.name) should go."
        }
        return "Tap a piece, then the square it should go to."
    }

    @ViewBuilder
    private var actions: some View {
        if let g = model.grade {
            VStack(spacing: 12) {
                if g.accepted || model.showingAnswer {
                    Button(action: onContinue) {
                        Label("Continue", systemImage: "arrow.right")
                    }
                    .buttonStyle(.chunky)
                    if model.showingAnswer {
                        Button { model.showOwnLine() } label: {
                            Label("Back to my move", systemImage: "arrow.uturn.backward")
                        }
                        .buttonStyle(.chunkyQuiet)
                    }
                    Button { model.tryAgain() } label: {
                        Label(g.accepted ? "Try another move" : "Try again", systemImage: "arrow.counterclockwise")
                    }
                    .buttonStyle(.chunkyQuiet)
                } else {
                    Button { model.tryAgain() } label: {
                        Label("Try again", systemImage: "arrow.counterclockwise")
                    }
                    .buttonStyle(.chunky)
                    if model.answer != nil {
                        Button { model.showAnswer() } label: {
                            Label("Show me a good move", systemImage: "lightbulb")
                        }
                        .buttonStyle(.chunkyQuiet)
                    }
                    Button("Go on anyway", action: onContinue)
                        .buttonStyle(.plain)
                        .font(.system(.subheadline, design: theme.titleDesign, weight: .bold))
                        .foregroundStyle(.secondary)
                        .padding(.top, 2)
                }
            }
        }
    }
}

// MARK: - Play it out

struct PlayOutStepView: View {
    let step: PlayOutStep
    let canPlay: Bool
    let play: () -> Void
    let skip: () -> Void
    @AppStorage(ChessSettings.notationKey) private var showsNotation = false
    @Environment(\.chessTheme) private var theme

    var body: some View {
        VStack(spacing: 16) {
            VStack(alignment: .leading, spacing: 12) {
                CardLabel("Play it out", symbol: "figure.fencing")
                CoachSays { Text(step.prompt.shown(notation: showsNotation)) }
                HStack(spacing: 14) {
                    MiniBoard(fen: step.playFen, flipped: step.playFen.sideToMove == .black)
                        .frame(width: 96, height: 96)
                    VStack(alignment: .leading, spacing: 6) {
                        Label(step.goal.words, systemImage: "flag.checkered")
                            .font(theme.titleFont(.headline, weight: .bold))
                        Text("\(step.moves) \(step.moves == 1 ? "move" : "moves") against the bot, then a look back at how it went.")
                            .font(.subheadline)
                            .foregroundStyle(.secondary)
                            .fixedSize(horizontal: false, vertical: true)
                    }
                }
            }
            .card()
            if canPlay {
                Button(action: play) {
                    Label("Play it out", systemImage: "play.fill")
                }
                .buttonStyle(.chunky)
                Button(action: { withAnimation { skip() } }) {
                    Label("Skip for now", systemImage: "forward.fill")
                }
                .buttonStyle(.chunkyQuiet)
            } else {
                Text("Playing it out against the bot is coming. You can skip this step for now.")
                    .font(.footnote)
                    .foregroundStyle(.secondary)
                    .frame(maxWidth: .infinity, alignment: .leading)
                Button(action: { withAnimation { skip() } }) {
                    Label("Continue", systemImage: "arrow.right")
                }
                .buttonStyle(.chunky)
            }
        }
    }
}

// MARK: - Read the move

/// "Play the move written here": the move in big letters, and the board to
/// play it on.
struct ReadMoveView: View {
    @Bindable var model: ReadMoveModel
    var onContinue: () -> Void
    @Environment(\.chessTheme) private var theme
    @Environment(\.animatesMoves) private var animates

    var body: some View {
        // The words change as the player tries moves, so they go under the
        // board, like a your-move step's.
        BoardBeside(reserve: LessonProgressHeader.height, boardFirst: true) {
            BoardView(
                board: model.board,
                geometry: BoardGeometry(flipped: model.side == .black),
                lastMove: model.playback.lastMove,
                lastMoveTakes: model.playback.lastMoveTakes,
                selected: model.selected,
                targets: model.targets,
                animatesLastMove: model.result != nil || model.isPlayingLeadIn,
                showsCoordinates: false,
                onTap: { model.tap($0) }
            )
            .overlay {
                if !model.promotionChoices.isEmpty {
                    PromotionChoice(choices: model.promotionChoices, side: model.side) {
                        model.promote(to: $0.promotion ?? .queen)
                    } cancel: {
                        model.cancelPromotion()
                    }
                }
            }
            .modifier(BoardEdgeLabels(geometry: BoardGeometry(flipped: model.side == .black)))
            .boardFrame()
            .boardSection()
        } top: {
            words.card()
        } bottom: {
            actions
        }
        .task {
            if animates { await model.replayLeadIn() }
        }
    }

    private var words: some View {
        VStack(alignment: .leading, spacing: 12) {
            CardLabel("Read the move · you're \(model.side.name)", symbol: "text.magnifyingglass")
            HStack(alignment: .center, spacing: 12) {
                Text(model.step.san)
                    .font(theme.titleFont(.largeTitle))
                    .lineLimit(1)
                    .minimumScaleFactor(0.5)
                    .layoutPriority(1)
                    // Letter by letter, as it's written.
                    .accessibilityLabel(Text("The move to play: \(Text(model.step.san).speechSpellsOutCharacters())"))
                if let result = model.result {
                    Image(systemName: result.correct ? "checkmark.circle.fill" : "xmark.circle.fill")
                        .font(.title)
                        .foregroundStyle(TagColors.color(for: result.correct ? .best : .mistake))
                        .accessibilityLabel(result.correct ? "Right" : "Not that one")
                    if !result.correct {
                        Text("You played \(result.played)")
                            .font(theme.titleFont(.headline, weight: .bold))
                            .foregroundStyle(.secondary)
                            .accessibilityLabel(Text("You played \(Text(result.played).speechSpellsOutCharacters())"))
                    }
                }
            }
            CoachSays { Text(model.words) }
            if model.result == nil { hint }
        }
    }

    @ViewBuilder
    private var hint: some View {
        if let text = model.step.hint {
            HintLine(text: text, isShown: model.showingHint) { model.toggleHint() }
        }
    }

    @ViewBuilder
    private var actions: some View {
        if model.isDone {
            Button(action: onContinue) {
                Label("Continue", systemImage: "arrow.right")
            }
            .buttonStyle(.chunky)
            .keyboardShortcut(.return, modifiers: [])
        } else if model.result != nil {
            VStack(spacing: 12) {
                Button { model.tryAgain() } label: {
                    Label("Try again", systemImage: "arrow.counterclockwise")
                }
                .buttonStyle(.chunky)
                Button { model.showMe() } label: {
                    Label("Show me", systemImage: "lightbulb")
                }
                .buttonStyle(.chunkyQuiet)
            }
        }
    }
}

/// A lesson's hint, behind a button until they ask for it.
struct HintLine: View {
    let text: String
    let isShown: Bool
    let show: () -> Void
    @Environment(\.chessTheme) private var theme

    var body: some View {
        Group {
            if isShown {
                Label {
                    Text(text).fixedSize(horizontal: false, vertical: true)
                } icon: {
                    Image(systemName: "lightbulb.fill").foregroundStyle(theme.accent)
                }
                .font(.subheadline)
            } else {
                Button {
                    withAnimation { show() }
                } label: {
                    Label("Show a hint", systemImage: "lightbulb")
                        .font(.system(.subheadline, design: theme.titleDesign, weight: .bold))
                }
                .buttonStyle(.plain)
                .foregroundStyle(theme.accent)
            }
        }
        .padding(.leading, 48)
    }
}

// MARK: - End

/// The notation lesson's closing offer: the app's own "Show chess notation"
/// switch. Leaving it alone changes nothing.
struct NotationOffer: View {
    @Binding var isOn: Bool
    @Environment(\.chessTheme) private var theme

    var body: some View {
        VStack(alignment: .leading, spacing: 14) {
            if isOn {
                Label("Chess notation is on", systemImage: "checkmark.circle.fill")
                    .font(theme.titleFont(.headline, weight: .bold))
                    .foregroundStyle(theme.accent)
                Text("You can turn it off any time from the palette button on Home.")
                    .font(.subheadline)
                    .foregroundStyle(.secondary)
                    .fixedSize(horizontal: false, vertical: true)
            } else {
                CoachSays {
                    Text("Want moves written this way in your reviews and practice too? If not, nothing changes.")
                }
                Button {
                    withAnimation { isOn = true }
                } label: {
                    Label("Show chess notation", systemImage: "textformat")
                }
                .buttonStyle(.chunky)
            }
        }
        .frame(maxWidth: .infinity, alignment: .leading)
        .card()
    }
}

/// The lesson's end: the key idea to remember, and the next lesson.
struct LessonEndView: View {
    let model: LessonModel
    @AppStorage(ChessSettings.notationKey) private var showsNotation = false
    @Environment(\.chessTheme) private var theme

    var body: some View {
        VStack(spacing: 16) {
            VStack(alignment: .leading, spacing: 14) {
                HStack(spacing: 12) {
                    CoachAvatar(size: 52)
                    VStack(alignment: .leading, spacing: 2) {
                        Text("Lesson done!").font(theme.titleFont(.title2))
                        Text(model.lesson.title).font(.subheadline).foregroundStyle(.secondary)
                    }
                }
                CardLabel("Remember", symbol: "star.fill")
                Text(model.lesson.keyIdea)
                    .font(theme.titleFont(.title3, weight: .bold))
                    .fixedSize(horizontal: false, vertical: true)
                    .padding(14)
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .background(theme.inset, in: RoundedRectangle(cornerRadius: theme.cornerRadius * 0.6, style: .continuous))
            }
            .card()
            if model.offersNotation {
                NotationOffer(isOn: $showsNotation)
            }
            if model.offersUnitPractice {
                VStack(alignment: .leading, spacing: 10) {
                    CoachSays {
                        Text("That's the unit. Try its ideas in real positions, mixed together, against the bot.")
                    }
                    Button {
                        model.startUnitPractice()
                    } label: {
                        Label("Practice this unit", systemImage: "square.grid.3x3.fill")
                    }
                    .buttonStyle(.chunky)
                }
            }
            if let next = model.nextLesson {
                // One main button at a time: the offer above has it first.
                if model.offersUnitPractice || (model.offersNotation && !showsNotation) {
                    Button {
                        withAnimation { model.startNextLesson() }
                    } label: {
                        Label("Next lesson: \(next.title)", systemImage: "arrow.right")
                    }
                    .buttonStyle(.chunkyQuiet)
                } else {
                    Button {
                        withAnimation { model.startNextLesson() }
                    } label: {
                        Label("Next lesson: \(next.title)", systemImage: "arrow.right")
                    }
                    .buttonStyle(.chunky)
                }
            } else {
                Label("That's every lesson on the path. Well done!", systemImage: "trophy.fill")
                    .font(theme.titleFont(.headline, weight: .bold))
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .card()
            }
            Button {
                withAnimation { model.restart() }
            } label: {
                Label("Go through it again", systemImage: "arrow.counterclockwise")
            }
            .buttonStyle(.chunkyQuiet)
        }
    }
}
