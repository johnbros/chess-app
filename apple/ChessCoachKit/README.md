# ChessCoachKit

The Swift side of the chess coach, on top of the Rust core.

| Target | What it holds |
| --- | --- |
| `CoachCore` | The generated bindings to `crates/coach-ffi`, plus display helpers |
| `ChessCoachKit` | `CoachService` (owns the engine), `ReviewModel` (the review screen's state), `YourMoveModel` (the "your move" loop), `KeyMoment`, `BoardPlayback`, and the explainers (templates, Apple's on-device model) |

## Building

On a Mac with Xcode 26:

```sh
scripts/build-xcframework.sh   # from the repository root
scripts/fetch-net.sh           # Stockfish's network, for the engine tests
cd apple/ChessCoachKit
swift test
```

The script writes `Frameworks/coach_ffiFFI.xcframework` and
`Sources/CoachCore/Generated/coach_ffi.swift`; both are generated, so they
aren't committed. Run it again after changing the Rust side.

Open `Package.swift` in Xcode to work on it. The apps need Stockfish's network
file (`NetworkLocator.fileName`) as a bundle resource; `NetworkLocator` also
looks at `$CHESS_COACH_NET` and Application Support.

CI (`.github/workflows/apple.yml`) runs the same steps on a GitHub-hosted Mac
and builds the package for the iOS simulator.
