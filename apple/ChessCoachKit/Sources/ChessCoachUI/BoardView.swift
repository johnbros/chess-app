import SwiftUI
import ChessCoachKit

/// The board, drawn in SwiftUI from the core's `BoardState`. Tapping a
/// square calls `onTap` when it is set.
public struct BoardView: View {
    public var board: BoardState?
    public var geometry: BoardGeometry
    public var lastMove: MoveSquares?
    public var selected: Square?
    public var targets: Set<Square>
    /// An arrow for the next move of a line, or a hint.
    public var arrow: MoveSquares?
    public var onTap: ((Square) -> Void)?

    public init(
        board: BoardState?,
        geometry: BoardGeometry = BoardGeometry(),
        lastMove: MoveSquares? = nil,
        selected: Square? = nil,
        targets: Set<Square> = [],
        arrow: MoveSquares? = nil,
        onTap: ((Square) -> Void)? = nil
    ) {
        self.board = board
        self.geometry = geometry
        self.lastMove = lastMove
        self.selected = selected
        self.targets = targets
        self.arrow = arrow
        self.onTap = onTap
    }

    public var body: some View {
        GeometryReader { proxy in
            let side = min(proxy.size.width, proxy.size.height)
            let cell = side / 8
            let pieces = piecesBySquare
            ZStack(alignment: .topLeading) {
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
                if let arrow {
                    ArrowShape(from: center(of: arrow.from, cell: cell), to: center(of: arrow.to, cell: cell), width: cell * 0.16)
                        .fill(BoardColors.arrow)
                        .allowsHitTesting(false)
                }
            }
            .frame(width: side, height: side)
            .clipShape(RoundedRectangle(cornerRadius: cell * 0.12))
        }
        .aspectRatio(1, contentMode: .fit)
        .accessibilityElement(children: .contain)
        .accessibilityLabel("Chess board")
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
    private func squareView(_ square: Square, row: Int, column: Int, cell: CGFloat, piece: PlacedPiece?) -> some View {
        let light = square.isLight
        ZStack {
            Rectangle().fill(light ? BoardColors.light : BoardColors.dark)
            if lastMove?.from == square || lastMove?.to == square {
                Rectangle().fill(BoardColors.lastMove)
            }
            if selected == square {
                Rectangle().fill(BoardColors.selected)
            }
            if let piece, board?.inCheck == true, piece.piece == .king, piece.side == board?.sideToMove {
                RadialGradient(colors: [BoardColors.check, .clear], center: .center, startRadius: 0, endRadius: cell * 0.6)
            }
            if let piece {
                PieceGlyph(piece: piece.piece, side: piece.side, size: cell)
            }
            if targets.contains(square) {
                if piece == nil {
                    Circle().fill(BoardColors.target).frame(width: cell * 0.3, height: cell * 0.3)
                } else {
                    Circle().strokeBorder(BoardColors.target, lineWidth: cell * 0.08)
                }
            }
            coordinates(square, row: row, column: column, cell: cell, light: light)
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
        let color = light ? BoardColors.dark : BoardColors.light
        let font = Font.system(size: cell * 0.17, weight: .semibold)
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

/// One piece, drawn with the chess symbols in the system font: the solid
/// shapes for both sides, filled white or black, so they read the same in
/// light and dark mode.
public struct PieceGlyph: View {
    public let piece: PieceKind
    public let side: Side
    public let size: CGFloat

    public init(piece: PieceKind, side: Side, size: CGFloat) {
        self.piece = piece
        self.side = side
        self.size = size
    }

    public var body: some View {
        let glyph = Text(piece.solidSymbol).font(.system(size: size * 0.78))
        ZStack {
            // An outline so white pieces stand out on light squares.
            glyph.foregroundStyle(side == .white ? Color.black.opacity(0.85) : Color.white.opacity(0.35))
                .offset(x: 0, y: size * 0.012)
                .blur(radius: size * 0.012)
            glyph.foregroundStyle(side == .white ? Color.white : Color(white: 0.08))
        }
        .frame(width: size, height: size)
        .accessibilityHidden(true)
    }
}

extension PieceKind {
    /// The solid chess symbol, forced to text style (not emoji).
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

enum BoardColors {
    static let light = Color(red: 0.93, green: 0.86, blue: 0.73)
    static let dark = Color(red: 0.69, green: 0.52, blue: 0.38)
    static let lastMove = Color(red: 0.95, green: 0.85, blue: 0.2).opacity(0.45)
    static let selected = Color(red: 0.35, green: 0.65, blue: 0.3).opacity(0.55)
    static let target = Color.black.opacity(0.22)
    static let check = Color.red.opacity(0.75)
    static let arrow = Color(red: 0.15, green: 0.45, blue: 0.85).opacity(0.75)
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
