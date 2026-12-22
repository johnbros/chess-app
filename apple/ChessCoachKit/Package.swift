// swift-tools-version: 6.2
// The chess coach's Swift side: the Rust core (as an XCFramework), the review
// logic the apps share, the SwiftUI screens and the Mac app.
//
// Build the core first: scripts/build-xcframework.sh (on a Mac). It writes
// Frameworks/coach_ffiFFI.xcframework and Sources/CoachCore/Generated/.
import PackageDescription

let package = Package(
    name: "ChessCoachKit",
    platforms: [.iOS("26.0"), .macOS("26.0")],
    products: [
        .library(name: "ChessCoachKit", targets: ["ChessCoachKit"]),
        .library(name: "ChessCoachUI", targets: ["ChessCoachUI"]),
        .executable(name: "ChessCoachMac", targets: ["ChessCoachMac"]),
    ],
    targets: [
        .binaryTarget(name: "coach_ffiFFI", path: "Frameworks/coach_ffiFFI.xcframework"),
        // The generated bindings plus small Swift conveniences on their types.
        .target(
            name: "CoachCore",
            dependencies: ["coach_ffiFFI"],
            swiftSettings: [.swiftLanguageMode(.v5)],
            // Stockfish is C++.
            linkerSettings: [.linkedLibrary("c++")]
        ),
        // Review flow, board playback and explainers. No SwiftUI, so it is
        // easy to test.
        .target(name: "ChessCoachKit", dependencies: ["CoachCore"]),
        // The SwiftUI screens, shared by the Mac and iPhone apps.
        // Pieces/ holds the board styles' piece pictures, Sounds/ the moves'
        // sounds (see LICENSES.md in each).
        .target(name: "ChessCoachUI", dependencies: ["ChessCoachKit"], resources: [.copy("Pieces"), .copy("Sounds")]),
        // The Mac app: swift run ChessCoachMac.
        .executableTarget(name: "ChessCoachMac", dependencies: ["ChessCoachKit", "ChessCoachUI"]),
        // Reads the PGNs in samples/ at the repository root.
        .testTarget(name: "ChessCoachKitTests", dependencies: ["ChessCoachKit"]),
        // Renders the screens to PNGs when SCREENSHOT_DIR is set.
        .testTarget(name: "ChessCoachUITests", dependencies: ["ChessCoachUI"]),
    ]
)
