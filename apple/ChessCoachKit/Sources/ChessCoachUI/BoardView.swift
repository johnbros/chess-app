import SwiftUI
import ChessCoachKit

/// The board, drawn in SwiftUI from the core's `BoardState`. Tapping a
/// square calls `onTap` when it is set.
public struct BoardView: View {
    public var board: BoardState?
    public var geometry: BoardGeometry
    public var lastMove: MoveSquares?
    /// The last move took a piece, for its sound when the board jumps
    /// straight to it. Played from the position before, the board can tell.
    public var lastMoveTakes: Bool
    public var selected: Square?
    public var targets: Set<Square>
    /// An arrow for the next move of a line, or a hint.
    public var arrow: MoveSquares?
    /// True draws the arrow in the "good line" colour, false in the "this
    /// goes wrong" colour.
    public var arrowIsGood: Bool
    /// Slides the last move's piece in when the position changes.
    public var animatesLastMove: Bool
    public var showsCoordinates: Bool
    public var onTap: ((Square) -> Void)?
    @Environment(\.chessTheme) private var theme

    public init(
        board: BoardState?,
        geometry: BoardGeometry = BoardGeometry(),
        lastMove: MoveSquares? = nil,
        lastMoveTakes: Bool = false,
        selected: Square? = nil,
        targets: Set<Square> = [],
        arrow: MoveSquares? = nil,
        arrowIsGood: Bool = true,
        animatesLastMove: Bool = false,
        showsCoordinates: Bool = true,
        onTap: ((Square) -> Void)? = nil
    ) {
        self.board = board
        self.geometry = geometry
        self.lastMove = lastMove
        self.lastMoveTakes = lastMoveTakes
        self.selected = selected
        self.targets = targets
        self.arrow = arrow
        self.arrowIsGood = arrowIsGood
        self.animatesLastMove = animatesLastMove
        self.showsCoordinates = showsCoordinates
        self.onTap = onTap
    }

    public var body: some View {
        GeometryReader { proxy in
            let side = min(proxy.size.width, proxy.size.height)
            let cell = side / 8
            let pieces = piecesBySquare
            ZStack(alignment: .topLeading) {
                // Squares, highlights and coordinates; also where taps land.
                VStack(spacing: 0) {
                    ForEach(0..<8, id: \.self) { row in
                        HStack(spacing: 0) {
                            ForEach(0..<8, id: \.self) { column in
                                if let square = geometry.square(row: row, column: column) {
                                    squareView(square, row: row, column: column, cell: cell, piece: pieces[square])
                                }
                            }
                        }
                    }
                }
                // Pieces on top, so a moving piece passes over the squares.
                ForEach(Array(pieces.keys).sorted(), id: \.self) { square in
                    if let piece = pieces[square] {
                        pieceView(piece, on: square, cell: cell)
                            .position(center(of: square, cell: cell))
                            .zIndex(lastMove?.to == square ? 1 : 0)
                    }
                }
                .allowsHitTesting(false)
                // Rings round pieces that can be taken.
                ForEach(Array(targets).sorted(), id: \.self) { square in
                    if pieces[square] != nil {
                        Circle().strokeBorder(theme.target, lineWidth: cell * 0.08)
                            .frame(width: cell, height: cell)
                            .position(center(of: square, cell: cell))
                    }
                }
                .allowsHitTesting(false)
                if let arrow {
                    ArrowShape(from: center(of: arrow.from, cell: cell), to: center(of: arrow.to, cell: cell), width: cell * 0.16)
                        .fill(arrowIsGood ? theme.goodArrow : theme.badArrow)
                        .allowsHitTesting(false)
                }
            }
            .frame(width: side, height: side)
            .clipShape(RoundedRectangle(cornerRadius: min(theme.cornerRadius * 0.6, cell * 0.25), style: .continuous))
            .overlay {
                if theme.border > 0 {
                    RoundedRectangle(cornerRadius: min(theme.cornerRadius * 0.6, cell * 0.25), style: .continuous)
                        .strokeBorder(theme.edge, lineWidth: theme.border)
                }
            }
            .shadow(color: theme.border > 0 ? .clear : .black.opacity(0.18), radius: cell * 0.12, y: cell * 0.04)
        }
        .aspectRatio(1, contentMode: .fit)
        .modifier(BoardFrameReporter())
        .modifier(PlaysBoardFeedback(board: board, sliding: slidingMove))
        .accessibilityElement(children: .contain)
        .accessibilityLabel("Chess board")
    }

    private var slidingMove: MoveFeedback? {
        guard animatesLastMove, lastMove != nil else { return nil }
        return lastMoveTakes ? .capture : .move
    }

    private var piecesBySquare: [Square: PlacedPiece] {
        var out: [Square: PlacedPiece] = [:]
        for p in board?.pieces ?? [] {
            if let sq = Square(p.square) { out[sq] = p }
        }
        return out
    }

    private func center(of square: Square, cell: CGFloat) -> CGPoint {
        CGPoint(
            x: (CGFloat(geometry.column(of: square)) + 0.5) * cell,
            y: (CGFloat(geometry.row(of: square)) + 0.5) * cell
        )
    }

    @ViewBuilder
    private func pieceView(_ piece: PlacedPiece, on square: Square, cell: CGFloat) -> some View {
        if animatesLastMove, let move = lastMove, move.to == square {
            SlidingPiece(
                piece: piece,
                size: cell,
                from: CGSize(
                    width: CGFloat(geometry.column(of: move.from) - geometry.column(of: move.to)) * cell,
                    height: CGFloat(geometry.row(of: move.from) - geometry.row(of: move.to)) * cell
                )
            )
            .id(board?.fen ?? "")
        } else {
            PieceImage(piece: piece.piece, side: piece.side, size: cell)
        }
    }

    @ViewBuilder
    private func squareView(_ square: Square, row: Int, column: Int, cell: CGFloat, piece: PlacedPiece?) -> some View {
        let light = square.isLight
        ZStack {
            Rectangle().fill(light ? theme.lightSquare : theme.darkSquare)
            if lastMove?.from == square || lastMove?.to == square {
                Rectangle().fill(theme.lastMove)
            }
            if selected == square {
                Rectangle().fill(theme.selected)
            }
            if let piece, board?.inCheck == true, piece.piece == .king, piece.side == board?.sideToMove {
                RadialGradient(colors: [Color.red.opacity(0.8), .clear], center: .center, startRadius: 0, endRadius: cell * 0.6)
            }
            if targets.contains(square), piece == nil {
                Circle().fill(theme.target).frame(width: cell * 0.3, height: cell * 0.3)
            }
            if showsCoordinates {
                coordinates(square, row: row, column: column, cell: cell, light: light)
            }
        }
        .frame(width: cell, height: cell)
        .contentShape(Rectangle())
        .onTapGesture { onTap?(square) }
        .accessibilityElement(children: .ignore)
        .accessibilityLabel(accessibilityText(square, piece))
        .accessibilityValue(accessibilityState(square))
        .accessibilityAddTraits(onTap == nil ? [] : .isButton)
        .accessibilityAddTraits(selected == square ? .isSelected : [])
        .accessibilityAction { onTap?(square) }
    }

    @ViewBuilder
    private func coordinates(_ square: Square, row: Int, column: Int, cell: CGFloat, light: Bool) -> some View {
        let color = light ? theme.darkSquare : theme.lightSquare
        let font = Font.system(size: cell * 0.17, weight: .heavy, design: theme.titleDesign)
        ZStack {
            if column == 0 {
                Text("\(square.rank + 1)").font(font).foregroundStyle(color)
                    .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .topLeading)
                    .padding(cell * 0.04)
            }
            if row == 7 {
                Text(String(square.fileLetter)).font(font).foregroundStyle(color)
                    .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .bottomTrailing)
                    .padding(cell * 0.04)
            }
        }
        .allowsHitTesting(false)
    }

    private func accessibilityState(_ square: Square) -> String {
        var parts: [String] = []
        if targets.contains(square) { parts.append("possible move") }
        if lastMove?.from == square { parts.append("last move from here") }
        if lastMove?.to == square { parts.append("last move to here") }
        return parts.joined(separator: ", ")
    }

    private func accessibilityText(_ square: Square, _ piece: PlacedPiece?) -> String {
        guard let piece else { return square.name }
        return "\(square.name), \(piece.side.name) \(piece.piece.name)"
    }
}

/// One piece, drawn from the board style's piece set.
public struct PieceImage: View {
    public let piece: PieceKind
    public let side: Side
    public let size: CGFloat
    @Environment(\.chessTheme) private var theme

    public init(piece: PieceKind, side: Side, size: CGFloat) {
        self.piece = piece
        self.side = side
        self.size = size
    }

    public var body: some View {
        Group {
            if let image = PieceImages.image(set: theme.pieceSet, side: side, piece: piece) {
                Image(decorative: image, scale: 1)
                    .resizable()
                    .interpolation(.high)
                    .antialiased(true)
                    .padding(size * 0.02)
            } else {
                Text(piece.solidSymbol)
                    .font(.system(size: size * 0.78))
                    .foregroundStyle(side == .white ? Color.white : Color(white: 0.08))
            }
        }
        .frame(width: size, height: size)
        .accessibilityHidden(true)
    }
}

/// The piece that just moved, sliding from where it came from.
struct SlidingPiece: View {
    let piece: PlacedPiece
    let size: CGFloat
    let from: CGSize
    @State private var arrived = false
    @Environment(\.animatesMoves) private var animates

    var body: some View {
        PieceImage(piece: piece.piece, side: piece.side, size: size)
            .offset(arrived || !animates ? .zero : from)
            .onAppear {
                withAnimation(.easeOut(duration: 0.22)) { arrived = true }
            }
    }
}

extension PieceKind {
    /// The solid chess symbol, forced to text style (not emoji). Only used
    /// if a piece picture is missing.
    var solidSymbol: String {
        let base: String = switch self {
        case .king: "\u{265A}"
        case .queen: "\u{265B}"
        case .rook: "\u{265C}"
        case .bishop: "\u{265D}"
        case .knight: "\u{265E}"
        case .pawn: "\u{265F}"
        }
        return base + "\u{FE0E}"
    }

    public var name: String {
        switch self {
        case .king: "king"
        case .queen: "queen"
        case .rook: "rook"
        case .bishop: "bishop"
        case .knight: "knight"
        case .pawn: "pawn"
        }
    }
}

/// A straight arrow with a head, for showing a move.
struct ArrowShape: Shape {
    var from: CGPoint
    var to: CGPoint
    var width: CGFloat

    func path(in rect: CGRect) -> Path {
        let dx = to.x - from.x, dy = to.y - from.y
        let length = max(sqrt(dx * dx + dy * dy), 0.001)
        let ux = dx / length, uy = dy / length
        let nx = -uy, ny = ux
        let head = width * 2.6
        let shaftEnd = CGPoint(x: to.x - ux * head, y: to.y - uy * head)
        let start = CGPoint(x: from.x + ux * width, y: from.y + uy * width)
        var p = Path()
        p.move(to: CGPoint(x: start.x + nx * width / 2, y: start.y + ny * width / 2))
        p.addLine(to: CGPoint(x: shaftEnd.x + nx * width / 2, y: shaftEnd.y + ny * width / 2))
        p.addLine(to: CGPoint(x: shaftEnd.x + nx * width * 1.4, y: shaftEnd.y + ny * width * 1.4))
        p.addLine(to: to)
        p.addLine(to: CGPoint(x: shaftEnd.x - nx * width * 1.4, y: shaftEnd.y - ny * width * 1.4))
        p.addLine(to: CGPoint(x: shaftEnd.x - nx * width / 2, y: shaftEnd.y - ny * width / 2))
        p.addLine(to: CGPoint(x: start.x - nx * width / 2, y: start.y - ny * width / 2))
        p.closeSubpath()
        return p
    }
}
