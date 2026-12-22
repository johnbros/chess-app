import SwiftUI
import ImageIO
import ChessCoachKit
#if os(macOS)
import AppKit
#else
import UIKit
#endif

/// One of the app's looks: the board and pieces, and the colours, type and
/// shapes of the screens around them. The screens read it from the
/// environment, so every screen changes together.
public struct ChessTheme: Identifiable, Hashable, Sendable {
    public let id: String
    public let name: String
    /// A few words on the feel, for the picker.
    public let blurb: String
    /// A folder under Pieces/ holding wK.png ... bP.png.
    public let pieceSet: String
    /// Who drew the pieces, for the credits.
    public let pieceCredit: String

    // Board
    public let lightSquare: Color
    public let darkSquare: Color
    /// The two squares of the last move.
    public let lastMove: Color
    public let selected: Color
    /// Dots for where the picked piece can go.
    public let target: Color
    /// The arrow for the next move of a line that goes wrong.
    public let badArrow: Color
    /// The arrow for the next move of a good line.
    public let goodArrow: Color

    // Screens
    /// Buttons, links and the coach's badge.
    public let accent: Color
    /// Text and icons on the accent colour.
    public let onAccent: Color
    /// Behind everything.
    public let canvas: Color
    /// Behind each card.
    public let card: Color
    /// Insets inside a card: the before/after pills, the result badge.
    public let inset: Color
    /// Card and button outlines, the board's frame and hard shadows.
    public let edge: Color
    /// Width of those outlines; 0 for none.
    public let border: CGFloat
    /// A solid shadow this far down and right of cards and buttons; 0 for a
    /// soft one instead.
    public let hardShadow: CGFloat
    /// Colour of the soft shadow (when there is no hard one).
    public let glow: Color
    /// Behind the coach's knight.
    public let coach: Color
    /// The coach's speech bubble.
    public let bubble: Color
    /// White's and Black's colours in the chart and the player dots.
    public let whiteSide: Color
    public let blackSide: Color
    /// A look that is always dark (or light) whatever the device is set to.
    public let scheme: ColorScheme?

    // Type and shape
    public let titleDesign: Font.Design
    public let titleWeight: Font.Weight
    public let titleWidth: Font.Width
    public let bodyDesign: Font.Design
    public let cornerRadius: CGFloat

    /// Night: deep purple, coral and gold, glowing cards. Always dark.
    public static let grape = ChessTheme(
        id: "grape",
        name: "Grape",
        blurb: "Deep purple, coral and gold. Always dark.",
        pieceSet: "grape",
        pieceCredit: "Pieces drawn for Chess Coach (GPLv3)",
        lightSquare: Color(hex: 0xD9CCFA),
        darkSquare: Color(hex: 0x7A62D3),
        lastMove: Color(hex: 0xFF9F6E, alpha: 0.82),
        selected: Color(hex: 0xFFC23D, alpha: 0.85),
        target: Color(hex: 0x120C24, alpha: 0.38),
        badArrow: Color(hex: 0xFF5D5D, alpha: 0.92),
        goodArrow: Color(hex: 0x5BE3A0, alpha: 0.92),
        accent: Color(hex: 0xFF7A59),
        onAccent: Color(hex: 0x1D1030),
        canvas: Color(hex: 0x15112A),
        card: Color(hex: 0x231C45),
        inset: Color(hex: 0x1A1535),
        edge: Color(hex: 0x3D3478),
        border: 1.5,
        hardShadow: 0,
        glow: Color(hex: 0x7A62D3, alpha: 0.35),
        coach: Color(hex: 0xFFC23D),
        bubble: Color(hex: 0x2E2660),
        whiteSide: Color(hex: 0xFFF8EC),
        blackSide: Color(hex: 0x4A3C8C),
        scheme: .dark,
        titleDesign: .rounded,
        titleWeight: .black,
        titleWidth: .standard,
        bodyDesign: .rounded,
        cornerRadius: 22
    )

    /// Sticker: tangerine board, ink outlines and solid shadows, cobalt buttons.
    public static let pop = ChessTheme(
        id: "pop",
        name: "Pop",
        blurb: "Tangerine board, bold outlines, cobalt buttons.",
        pieceSet: "pop",
        pieceCredit: "Pieces drawn for Chess Coach (GPLv3)",
        lightSquare: Color(hex: 0xFFF6E3),
        darkSquare: Color(hex: 0xFF8A5B),
        lastMove: Color(hex: 0x8C9BFF, alpha: 0.8),
        selected: Color(hex: 0xFFD23F, alpha: 0.9),
        target: Color(hex: 0x1E1B2E, alpha: 0.32),
        badArrow: Color(hex: 0xE8324B, alpha: 0.92),
        goodArrow: Color(hex: 0x1DB873, alpha: 0.92),
        accent: Color(light: 0x3D5AFE, dark: 0x7086FF),
        onAccent: .white,
        canvas: Color(light: 0xFFF0D1, dark: 0x1B1A2C),
        card: Color(light: 0xFFFFFF, dark: 0x2A2842),
        inset: Color(light: 0xFFF0D1, dark: 0x1F1E33),
        edge: Color(light: 0x1E1B2E, dark: 0x0A0912),
        border: 2.5,
        hardShadow: 4,
        glow: .clear,
        coach: Color(hex: 0xFFD23F),
        bubble: Color(light: 0xFFF6E3, dark: 0x36335A),
        whiteSide: .white,
        blackSide: Color(hex: 0x2B2D42),
        scheme: nil,
        titleDesign: .rounded,
        titleWeight: .black,
        titleWidth: .expanded,
        bodyDesign: .rounded,
        cornerRadius: 16
    )

    /// Fresh: teal board, coral buttons, soft round cards.
    public static let lagoon = ChessTheme(
        id: "lagoon",
        name: "Lagoon",
        blurb: "Teal board, coral buttons, soft round cards.",
        pieceSet: "lagoon",
        pieceCredit: "Pieces drawn for Chess Coach (GPLv3)",
        lightSquare: Color(hex: 0xF1FAF4),
        darkSquare: Color(hex: 0x3AA99F),
        lastMove: Color(hex: 0xFF8F8F, alpha: 0.8),
        selected: Color(hex: 0xFFC857, alpha: 0.9),
        target: Color(hex: 0x08242B, alpha: 0.32),
        badArrow: Color(hex: 0xF0435E, alpha: 0.92),
        goodArrow: Color(hex: 0x0E8C6A, alpha: 0.92),
        accent: Color(light: 0xF2475F, dark: 0xFF6F84),
        onAccent: .white,
        canvas: Color(light: 0xDDF3EE, dark: 0x0A2026),
        card: Color(light: 0xFFFFFF, dark: 0x12323B),
        inset: Color(light: 0xE8F7F2, dark: 0x0C262D),
        edge: Color(light: 0xBFE3DA, dark: 0x1E4A55),
        border: 0,
        hardShadow: 0,
        glow: Color(hex: 0x1F7F76, alpha: 0.18),
        coach: Color(hex: 0x3AA99F),
        bubble: Color(light: 0xE8F7F2, dark: 0x18414B),
        whiteSide: Color(hex: 0xFFFDF7),
        blackSide: Color(hex: 0x17485A),
        scheme: nil,
        titleDesign: .rounded,
        titleWeight: .heavy,
        titleWidth: .standard,
        bodyDesign: .rounded,
        cornerRadius: 26
    )

    public static let all: [ChessTheme] = [.lagoon, .pop, .grape]
    public static let standard: ChessTheme = .lagoon

    public static func named(_ id: String) -> ChessTheme {
        all.first { $0.id == id } ?? standard
    }

    public static func == (a: ChessTheme, b: ChessTheme) -> Bool { a.id == b.id }
    public func hash(into hasher: inout Hasher) { hasher.combine(id) }

    /// The look's heading face. Without a weight, its own heavy weight.
    public func titleFont(_ style: Font.TextStyle, weight: Font.Weight? = nil) -> Font {
        .system(style, design: titleDesign, weight: weight ?? titleWeight).width(titleWidth)
    }
}

extension EnvironmentValues {
    @Entry public var chessTheme: ChessTheme = .standard
    /// Slide pieces into place. Off for still pictures of the screens.
    @Entry public var animatesMoves: Bool = true
}

/// Key for the board style the player picked.
public enum ChessSettings {
    public static let themeKey = "boardTheme"
    public static let notationKey = "showNotation"
    /// Moves make a sound, and a vibration on a phone. Both start on.
    public static let soundKey = "moveSounds"
    public static let vibrationKey = "moveVibration"
}

// MARK: - Tag colours

/// Colours for move tags, the same in every board style so a big mistake
/// always looks like one.
public enum TagColors {
    public static func color(for verdict: Verdict?) -> Color {
        switch verdict {
        case nil: Color(hex: 0x1F9DB0)
        case .best?, .excellent?: Color(hex: 0x2E9E5B)
        case .good?: Color(hex: 0x6B8E5A)
        case .inaccuracy?: Color(hex: 0xD9A21B)
        case .mistake?: Color(hex: 0xE07A1F)
        case .blunder?: Color(hex: 0xD63B2F)
        }
    }

    public static func symbol(for verdict: Verdict?) -> String {
        switch verdict {
        case nil: "star.fill"
        case .best?, .excellent?: "checkmark.circle.fill"
        case .good?: "checkmark"
        case .inaccuracy?: "arrow.turn.down.right"
        case .mistake?: "exclamationmark"
        case .blunder?: "exclamationmark.2"
        }
    }
}

// MARK: - Pieces

/// The piece pictures, loaded once from the package's resources.
enum PieceImages {
    private static let lock = NSLock()
    nonisolated(unsafe) private static var cache: [String: CGImage] = [:]

    static func image(set: String, side: Side, piece: PieceKind) -> CGImage? {
        let name = "\(side == .white ? "w" : "b")\(piece.letter)"
        let key = "\(set)/\(name)"
        lock.lock()
        defer { lock.unlock() }
        if let hit = cache[key] { return hit }
        guard let url = Bundle.module.url(forResource: name, withExtension: "png", subdirectory: "Pieces/\(set)"),
              let source = CGImageSourceCreateWithURL(url as CFURL, nil),
              let image = CGImageSourceCreateImageAtIndex(source, 0, nil)
        else { return nil }
        cache[key] = image
        return image
    }
}

extension PieceKind {
    var letter: String {
        switch self {
        case .king: "K"
        case .queen: "Q"
        case .rook: "R"
        case .bishop: "B"
        case .knight: "N"
        case .pawn: "P"
        }
    }
}

// MARK: - Colours from hex

extension Color {
    init(hex: UInt32, alpha: Double = 1) {
        self.init(
            .sRGB,
            red: Double((hex >> 16) & 0xFF) / 255,
            green: Double((hex >> 8) & 0xFF) / 255,
            blue: Double(hex & 0xFF) / 255,
            opacity: alpha
        )
    }

    /// One colour in light mode, another in dark mode.
    init(light: UInt32, dark: UInt32) {
        #if os(macOS)
        self.init(nsColor: NSColor(name: nil) { appearance in
            let isDark = appearance.bestMatch(from: [.aqua, .darkAqua]) == .darkAqua
            return NSColor(rgb: isDark ? dark : light)
        })
        #else
        self.init(uiColor: UIColor { traits in
            UIColor(rgb: traits.userInterfaceStyle == .dark ? dark : light)
        })
        #endif
    }
}

#if os(macOS)
extension NSColor {
    convenience init(rgb: UInt32) {
        self.init(
            srgbRed: CGFloat((rgb >> 16) & 0xFF) / 255,
            green: CGFloat((rgb >> 8) & 0xFF) / 255,
            blue: CGFloat(rgb & 0xFF) / 255,
            alpha: 1
        )
    }
}
#else
extension UIColor {
    convenience init(rgb: UInt32) {
        self.init(
            red: CGFloat((rgb >> 16) & 0xFF) / 255,
            green: CGFloat((rgb >> 8) & 0xFF) / 255,
            blue: CGFloat(rgb & 0xFF) / 255,
            alpha: 1
        )
    }
}
#endif
