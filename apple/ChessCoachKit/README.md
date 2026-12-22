# ChessCoachKit

The Swift side of the chess coach, on top of the Rust core.

| Target | What it holds |
| --- | --- |
| `CoachCore` | The generated bindings to `crates/coach-ffi`, plus display helpers |
| `ChessCoachKit` | `CoachService` (owns the engine), `ReviewModel` (the review screen's state), `YourMoveModel` (the "your move" loop), `KeyMoment`, `BoardPlayback`, and the explainers (templates, Apple's on-device model) |
| `ChessCoachUI` | The SwiftUI screens: `BoardView` (drawn in SwiftUI), `ReviewScreen`, `MomentDetailView`, `YourMoveView` |
| `ChessCoachMac` | The Mac app, a window with `ReviewScreen` |

## Building

On a Mac with Xcode 26:

```sh
scripts/build-xcframework.sh   # from the repository root
scripts/fetch-net.sh           # Stockfish's network
cd apple/ChessCoachKit
swift test
swift run ChessCoachMac        # the Mac app
```

The script writes `Frameworks/coach_ffiFFI.xcframework` and
`Sources/CoachCore/Generated/coach_ffi.swift`; both are generated, so they
aren't committed. Run it again after changing the Rust side.

Open `Package.swift` in Xcode to work on it, and pick the `ChessCoachMac`
scheme to run the app. The iPhone app is in `apple/ChessCoachiOS`: run
`scripts/fetch-maia.sh` too, then `xcodegen generate` there (`brew install
xcodegen`), open `ChessCoach.xcodeproj`, set your own team and bundle ID in
`project.yml` if you aren't the repository owner, and run it on a phone. It shows
`CoachAppView(model: CoachAppModel.openDefault())`, as
`ChessCoachMac/ChessCoachApp.swift` does: Home, Learn, Practice, Play and
the game list, as tabs on iPhone and a sidebar on the Mac. Either app needs Stockfish's network file
(`NetworkLocator.fileName`): as a bundle resource, in Application Support, at
`$CHESS_COACH_NET`, or (for `swift run`) in `nets/` at the repository root.

## Sounds and vibration

Every `BoardView` plays a sound and, on a phone, a vibration when a piece
moves, is taken or gives check (`BoardFeedback.swift`; what counts as which is
`MoveFeedback` in `ChessCoachKit`). Both have a switch in the settings menu.
`scripts/make-board-sounds.py` makes the sounds: change the numbers there and
run it to try others.

## Screenshots

`Tests/ChessCoachUITests` renders the main screens from a real review of
`samples/club-game.pgn` when `SCREENSHOT_DIR` is set: the Mac window under
`swift test`, and iPhone-size screens on the iOS simulator under `xcodebuild
test`. CI does this when the UI code changes and keeps the PNGs as a build
artifact for a few days.

CI (`.github/workflows/apple.yml`) runs these steps on a GitHub-hosted Mac.
