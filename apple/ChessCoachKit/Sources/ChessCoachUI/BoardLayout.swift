import SwiftUI

/// The visible area of the screen a board sits on, so the board can be as
/// big as the screen allows. `themedScreen` measures it.
struct BoardRoom: Equatable {
    var width: CGFloat
    /// The height that's on screen, without the bars at the top and bottom.
    var height: CGFloat

    /// The biggest board that still fits on screen in one go.
    var maxSide: CGFloat { max(160, height - 16) }

    /// A phone held upright (or a narrow window): boards go edge to edge.
    var isNarrowUpright: Bool { width < 600 && height >= width }

    /// Wider than tall, enough to put things beside the board.
    var isWide: Bool { width > height * 1.15 }
}

extension EnvironmentValues {
    @Entry var boardRoom: BoardRoom? = nil
    /// True where a board is drawn edge to edge: square corners, no shadow,
    /// as wide as the screen.
    @Entry var boardBleeds: Bool = false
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
    /// A board with what goes with it (controls, a picker): edge to edge
    /// on a phone held upright, in a card everywhere else.
    func boardSection(padding: CGFloat = 14) -> some View {
        modifier(BoardSection(padding: padding))
    }

    /// Sizes a board (with anything laid over it) to the screen: as wide as
    /// the screen where boards go edge to edge, and never taller than what's
    /// on screen. Put it outside the board's overlays so they size with it.
    func boardFrame() -> some View {
        modifier(BoardFrame())
    }
}

struct BoardSection: ViewModifier {
    var padding: CGFloat
    @Environment(\.boardRoom) private var room

    func body(content: Content) -> some View {
        if Self.bleeds(room) {
            content.environment(\.boardBleeds, true)
        } else {
            content.card(padding: padding)
        }
    }

    static func bleeds(_ room: BoardRoom?) -> Bool {
        #if os(iOS)
        return room?.isNarrowUpright ?? false
        #else
        return false
        #endif
    }
}

struct BoardFrame: ViewModifier {
    @Environment(\.boardRoom) private var room
    @Environment(\.boardBleeds) private var bleeds

    func body(content: Content) -> some View {
        if bleeds, let room {
            let side = min(room.width, room.maxSide)
            BleedLayout {
                content.frame(width: side, height: side)
            }
        } else {
            content.frame(maxWidth: room?.maxSide ?? .infinity)
        }
    }
}

/// Lays its one view out wider than the space it's given, centred on it:
/// a board inside padded content still reaches the screen's edges. Takes
/// the width it's offered and the view's own height.
struct BleedLayout: Layout {
    func sizeThatFits(proposal: ProposedViewSize, subviews: Subviews, cache: inout ()) -> CGSize {
        let size = subviews.first?.sizeThatFits(.unspecified) ?? .zero
        return CGSize(width: proposal.width ?? size.width, height: size.height)
    }

    func placeSubviews(in bounds: CGRect, proposal: ProposedViewSize, subviews: Subviews, cache: inout ()) {
        for view in subviews {
            let size = view.sizeThatFits(.unspecified)
            view.place(at: CGPoint(x: bounds.midX, y: bounds.minY), anchor: .top, proposal: ProposedViewSize(size))
        }
    }
}
