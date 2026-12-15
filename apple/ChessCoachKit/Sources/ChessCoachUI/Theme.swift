import SwiftUI
import ImageIO
import ChessCoachKit
#if os(macOS)
import AppKit
#else
import UIKit
#endif

/// A board style and the look of the screens around it: square colours,
/// piece set, highlight colours, type and backgrounds. The screens read it
/// from the environment, so every screen changes together.
public struct ChessTheme: Identifiable, Hashable, Sendable {
    public let id: String
    public let name: String
    /// A folder under Pieces/ holding wK.png ... bP.png.
    public let pieceSet: String
    /// Who drew the pieces, for the credits.
    public let pieceCredit: String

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

    /// Buttons and links.
    public let accent: Color
    /// Behind everything.
    public let canvas: Color
    /// Behind each card.
    public let card: Color
    /// Headings use this design; body text stays in the system face.
    public let titleDesign: Font.Design
    /// Body text design.
    public let bodyDesign: Font.Design
    public let cornerRadius: CGFloat

    public static let club = ChessTheme(
        id: "club",
        name: "Club",
        pieceSet: "cburnett",
        pieceCredit: "Pieces by Colin M.L. Burnett (GPLv2+)",
        lightSquare: Color(hex: 0xF1E0C2),
        darkSquare: Color(hex: 0xA77B56),
        lastMove: Color(hex: 0xE8C547, alpha: 0.55),
        selected: Color(hex: 0x5D9B4F, alpha: 0.6),
        target: Color(hex: 0x2B2118, alpha: 0.28),
        badArrow: Color(hex: 0xC2452D, alpha: 0.85),
        goodArrow: Color(hex: 0x2F7D4F, alpha: 0.85),
        accent: Color(light: 0x2F6B4F, dark: 0x6DBB8E),
        canvas: Color(light: 0xF6F1E8, dark: 0x1B1814),
        card: Color(light: 0xFFFDF8, dark: 0x2A251F),
        titleDesign: .serif,
        bodyDesign: .default,
        cornerRadius: 10
    )

    public static let studio = ChessTheme(
        id: "studio",
        name: "Studio",
        pieceSet: "mpchess",
        pieceCredit: "Pieces by Maxime Chupin (GPLv3+)",
        lightSquare: Color(hex: 0xE3E8EE),
        darkSquare: Color(hex: 0x7F97A8),
        lastMove: Color(hex: 0x9AD0FF, alpha: 0.55),
        selected: Color(hex: 0x5B6CF0, alpha: 0.45),
        target: Color(hex: 0x1D2733, alpha: 0.28),
        badArrow: Color(hex: 0xE0533D, alpha: 0.85),
        goodArrow: Color(hex: 0x2E9E6A, alpha: 0.85),
        accent: Color(light: 0x4C5BD4, dark: 0x8E9BFF),
        canvas: Color(light: 0xF1F3F7, dark: 0x0F1217),
        card: Color(light: 0xFFFFFF, dark: 0x1B2028),
        titleDesign: .rounded,
        bodyDesign: .rounded,
        cornerRadius: 16
    )

    public static let paper = ChessTheme(
        id: "paper",
        name: "Paper",
        pieceSet: "papercut",
        pieceCredit: "Pieces by Nikolay Anzarov (CC BY 4.0)",
        lightSquare: Color(hex: 0xEDF0DE),
        darkSquare: Color(hex: 0x8FAA7D),
        lastMove: Color(hex: 0xF4C95D, alpha: 0.6),
        selected: Color(hex: 0xE0684B, alpha: 0.45),
        target: Color(hex: 0x24301C, alpha: 0.3),
        badArrow: Color(hex: 0xD9553A, alpha: 0.85),
        goodArrow: Color(hex: 0x3E8E5B, alpha: 0.85),
        accent: Color(light: 0xD45B3F, dark: 0xF08A6E),
        canvas: Color(light: 0xFAF6EC, dark: 0x171914),
        card: Color(light: 0xFFFFFF, dark: 0x23271F),
        titleDesign: .rounded,
        bodyDesign: .default,
        cornerRadius: 22
    )

    public static let all: [ChessTheme] = [.studio, .club, .paper]
    public static let standard: ChessTheme = .studio

    public static func named(_ id: String) -> ChessTheme {
        all.first { $0.id == id } ?? standard
    }

    public static func == (a: ChessTheme, b: ChessTheme) -> Bool { a.id == b.id }
    public func hash(into hasher: inout Hasher) { hasher.combine(id) }

    public func titleFont(_ style: Font.TextStyle, weight: Font.Weight = .bold) -> Font {
        .system(style, design: titleDesign, weight: weight)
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
