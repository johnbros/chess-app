import SwiftUI
import ChessCoachKit

/// The visible area of the screen a board sits on, so the board can be as
/// big as the screen allows. `themedScreen` measures it.
struct BoardRoom: Equatable {
    var width: CGFloat
    /// The height that's on screen, without the bars at the top and bottom.
    var height: CGFloat

    /// The biggest board that still fits on screen in one go.
    var maxSide: CGFloat { max(160, height - 16) }

    /// Wider than tall, enough to put things beside the board.
    var isWide: Bool { width > height * 1.15 }

    /// Whether to lay out wide before the screen is measured: a Mac window
    /// usually is, a phone usually isn't.
    #if os(macOS)
    static let wideBeforeMeasuring = true
    #else
    static let wideBeforeMeasuring = false
    #endif
}

extension EnvironmentValues {
    @Entry var boardRoom: BoardRoom? = nil
}

/// Measures the screen for `boardRoom`.
struct BoardRoomReader: ViewModifier {
    @State private var room: BoardRoom?

    func body(content: Content) -> some View {
        content
            .environment(\.boardRoom, room)
            .onGeometryChange(for: BoardRoom.self) { proxy in
                BoardRoom(
                    width: proxy.size.width,
                    height: proxy.size.height - proxy.safeAreaInsets.top - proxy.safeAreaInsets.bottom
                )
            } action: { room = $0 }
    }
}

extension View {
    /// A board with what goes with it (controls, a picker), in a card.
    func boardSection(padding: CGFloat = 14) -> some View {
        card(padding: padding)
    }

    /// For a scroll view with a board in it. On a Mac with a mouse the
    /// scroll bar takes room, so as words come and go it would come and go
    /// too, and shift the board sideways.
    ///
    /// Never wider than the screen either, whatever its content measures.
    func boardScroll() -> some View {
        #if os(macOS)
        return scrollIndicators(.never).frame(minWidth: 0, maxWidth: .infinity)
        #else
        return frame(minWidth: 0, maxWidth: .infinity)
        #endif
    }

    /// Keeps a board (with anything laid over it) no taller than what's on
    /// screen. Put it outside the board's overlays so they size with it.
    func boardFrame() -> some View {
        modifier(BoardFrame())
    }
}

struct BoardFrame: ViewModifier {
    @Environment(\.boardRoom) private var room

    func body(content: Content) -> some View {
        content.frame(maxWidth: room?.maxSide ?? .infinity)
    }
}

/// The column letters and row numbers in a margin round the board, big
/// enough to look squares up by, where a lesson teaches reading them. Use it
/// with a board that has `showsCoordinates` off, inside `boardFrame()`.
struct BoardEdgeLabels: ViewModifier {
    let geometry: BoardGeometry
    static let margin: CGFloat = 20
    @Environment(\.chessTheme) private var theme

    func body(content: Content) -> some View {
        content
            .padding(.leading, Self.margin)
            .padding(.bottom, Self.margin)
            .overlay {
                GeometryReader { proxy in
                    let cell = (min(proxy.size.width, proxy.size.height) - Self.margin) / 8
                    ForEach(0..<8, id: \.self) { i in
                        let along = (CGFloat(i) + 0.5) * cell
                        Text("\(geometry.leftRanks[i])")
                            .position(x: Self.margin * 0.35, y: along)
                        Text(String(geometry.bottomFiles[i]))
                            .position(x: Self.margin + along, y: 8 * cell + Self.margin * 0.6)
                    }
                }
                .font(.system(size: 15, weight: .heavy, design: theme.titleDesign))
                .foregroundStyle(.secondary)
                .allowsHitTesting(false)
                // Every square already says its name.
                .accessibilityHidden(true)
            }
    }
}

/// A board screen's layout: on a screen wider than tall (a phone or iPad
/// turned sideways, most Mac windows) the board is as tall as the screen
/// allows with everything else in a column beside it; otherwise the words
/// go above the board and the buttons below.
///
/// Whatever is above a board must keep its height while the board is in
/// use, or the board jumps. Where the words change as the player moves (a
/// status, a hint, a verdict), pass `boardFirst` and they go under it.
///
/// `reserve` is the height above this view that isn't board, such as a
/// lesson's progress bar, so the board still fits without scrolling.
struct BoardBeside<Board: View, Top: View, Bottom: View>: View {
    var reserve: CGFloat
    var boardFirst: Bool
    var board: Board
    var top: Top
    var bottom: Bottom
    @Environment(\.boardRoom) private var room

    init(
        reserve: CGFloat = 0,
        boardFirst: Bool = false,
        @ViewBuilder board: () -> Board,
        @ViewBuilder top: () -> Top,
        @ViewBuilder bottom: () -> Bottom
    ) {
        self.reserve = reserve
        self.boardFirst = boardFirst
        self.board = board()
        self.top = top()
        self.bottom = bottom()
    }

    var body: some View {
        if room?.isWide ?? BoardRoom.wideBeforeMeasuring {
            HStack(alignment: .top, spacing: 20) {
                board.frame(width: side)
                VStack(spacing: 16) {
                    top
                    bottom
                }
                .frame(minWidth: 260, maxWidth: 400)
            }
            .frame(maxWidth: .infinity)
        } else {
            VStack(spacing: 16) {
                if boardFirst {
                    board
                    top
                } else {
                    top
                    board
                }
                bottom
            }
            .frame(maxWidth: 620)
            .frame(minWidth: 0, maxWidth: .infinity)
        }
    }

    /// The board (in its card) is as tall as the screen less the margins,
    /// leaving at least 260 points beside it.
    private var side: CGFloat {
        guard let room else { return 560 }
        return max(240, min(room.height - 32 - reserve, room.width - 260 - 20 - 32, 640))
    }
}

extension BoardBeside where Bottom == EmptyView {
    init(
        reserve: CGFloat = 0, boardFirst: Bool = false,
        @ViewBuilder board: () -> Board, @ViewBuilder top: () -> Top
    ) {
        self.init(reserve: reserve, boardFirst: boardFirst, board: board, top: top, bottom: { EmptyView() })
    }
}

/// A screen's column: 620 points at most, so text stays readable, or
/// wider where boards go beside their words.
struct BoardColumnWidth: ViewModifier {
    @Environment(\.boardRoom) private var room

    func body(content: Content) -> some View {
        content
            .frame(maxWidth: (room?.isWide ?? BoardRoom.wideBeforeMeasuring) ? 1000 : 620)
            .frame(minWidth: 0, maxWidth: .infinity)
    }
}

/// Hears where a board is on screen each time that changes. The tests set
/// one (`onBoardFrame` in the environment) to check that boards stay put.
struct BoardFrameReport: Sendable {
    let report: @MainActor (CGRect) -> Void
}

extension EnvironmentValues {
    @Entry var onBoardFrame: BoardFrameReport? = nil
}

struct BoardFrameReporter: ViewModifier {
    @Environment(\.onBoardFrame) private var onBoardFrame

    func body(content: Content) -> some View {
        if let onBoardFrame {
            content.onGeometryChange(for: CGRect.self) { $0.frame(in: .global) } action: { onBoardFrame.report($0) }
        } else {
            content
        }
    }
}
