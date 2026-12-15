/// A board square, a1 to h8.
public struct Square: Hashable, Sendable, Comparable, CustomStringConvertible {
    /// 0 for the a-file to 7 for the h-file.
    public let file: Int
    /// 0 for the first rank to 7 for the eighth.
    public let rank: Int

    public init?(file: Int, rank: Int) {
        guard (0..<8).contains(file), (0..<8).contains(rank) else { return nil }
        self.file = file
        self.rank = rank
    }

    /// Parses "e4". Anything else gives nil.
    public init?(_ name: some StringProtocol) {
        let chars = Array(name)
        guard chars.count == 2,
              let f = Self.files.firstIndex(of: chars[0]),
              let r = chars[1].wholeNumberValue, (1...8).contains(r)
        else { return nil }
        self.init(file: f, rank: r - 1)
    }

    public var name: String { "\(Self.files[file])\(rank + 1)" }
    public var description: String { name }
    public var fileLetter: Character { Self.files[file] }
    /// a1 is dark, h1 is light.
    public var isLight: Bool { (file + rank) % 2 == 1 }

    public static func < (a: Square, b: Square) -> Bool {
        (a.rank, a.file) < (b.rank, b.file)
    }

    public static let all: [Square] = (0..<8).flatMap { r in (0..<8).map { f in Square(file: f, rank: r)! } }
    static let files: [Character] = Array("abcdefgh")
}

/// The two squares of a move, read from its UCI form ("e2e4", "e7e8q").
/// Castling arrives as the king's move (e1g1).
public struct MoveSquares: Hashable, Sendable {
    public let from: Square
    public let to: Square

    public init(from: Square, to: Square) {
        self.from = from
        self.to = to
    }

    public init?(uci: String) {
        guard uci.count >= 4,
              let from = Square(uci.prefix(2)),
              let to = Square(uci.dropFirst(2).prefix(2))
        else { return nil }
        self.init(from: from, to: to)
    }
}

/// Where squares sit on screen. Row 0 is the top row.
public struct BoardGeometry: Hashable, Sendable {
    /// True shows the board from Black's side.
    public var flipped: Bool

    public init(flipped: Bool = false) {
        self.flipped = flipped
    }

    public func square(row: Int, column: Int) -> Square? {
        flipped ? Square(file: 7 - column, rank: row) : Square(file: column, rank: 7 - row)
    }

    public func row(of square: Square) -> Int { flipped ? square.rank : 7 - square.rank }
    public func column(of square: Square) -> Int { flipped ? 7 - square.file : square.file }

    /// File letters along the bottom edge, left to right.
    public var bottomFiles: [Character] {
        (0..<8).map { square(row: 7, column: $0)!.fileLetter }
    }

    /// Rank numbers down the left edge, top to bottom.
    public var leftRanks: [Int] {
        (0..<8).map { square(row: $0, column: 0)!.rank + 1 }
    }
}
