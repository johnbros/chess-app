# Plan: iOS and Mac apps on top of the core

The apps are thin native SwiftUI shells. Everything chess-specific (engine,
facts, review, explanation requests) stays in the Rust core so Windows,
Linux and Android apps get the same behavior later.

## How Swift calls the core

**Recommendation: UniFFI**, with a new `coach-ffi` crate as the only crate
Swift sees.

- UniFFI generates Swift types and functions from Rust, so `MoveJudgement`,
  `Fact` and `ExplainRequest` arrive as real Swift structs and enums instead of
  JSON strings. That keeps the explainer code on the Swift side type-safe.
- It handles strings, errors (Rust `Result` becomes Swift `throws`), and
  callback interfaces, which we need for the explainer (below).
- The alternative, a hand-written C ABI with JSON payloads, is smaller but
  pushes all the typing onto Swift and duplicates the schema. We'd only fall
  back to it if UniFFI's async or callback support got in the way.

`coach-ffi` exposes a narrow surface:

| Swift call | Rust behind it |
| --- | --- |
| `CoachEngine(networkPath:)` | `Stockfish::new().with_network_search(...)` |
| `LiveReview(startFEN:options:)` | `review::LiveReview` |
| `live.pushMove(uci:)` / `live.analyseNext()` / `live.judgement(ply:)` | same |
| `live.finish()` | `LiveReview::finish` (deepens key moments) |
| `judgeMove(fen:move:)` | `review::judge_move` (the "your move" loop) |
| `importPGN(_:)` | `Game::from_pgn` |
| `explainRequest(for:level:)` | `ExplainRequest::from_judgement` |
| `templateExplanation(_:)` | `TemplateExplainer` |

## Packaging

- Build static libraries for `aarch64-apple-ios`, `aarch64-apple-ios-sim`, and
  `aarch64-apple-darwin` (plus `x86_64-apple-darwin` if Intel Macs matter),
  combine them into an XCFramework, and ship it with the generated Swift
  bindings as a local Swift package (`apple/CoachCore`).
- Stockfish's C++ is compiled by the same `cc` build script. Cross builds use
  `COACH_PORTABLE=1` so nothing is tuned to the build machine; on Apple silicon
  the NEON and dot-product paths are picked from the target automatically.
- One script (`scripts/build-xcframework.sh`) does the whole thing, so the
  Xcode project never runs Cargo itself.

## The Stockfish network

- About 100 MB. On iOS it's shipped as a bundle resource (or an On-Demand
  Resource if app size becomes a problem) and loaded with
  `load_network(path)`, rather than embedded in the binary, so app updates that
  don't change the engine don't re-download it.
- The Mac app can do the same. Embedding stays available for the CLI.

## Running analysis in the background

- One `Stockfish` per app, owned by a Swift actor that runs on a background
  thread. During a game the actor calls `analyseNext()` whenever the engine is
  idle and the player is thinking, so review is nearly done when the game ends.
- `StopHandle` lets the UI cancel a search instantly (player moved, app went to
  the background).
- Threads and hash are set per device: 2 threads and a small hash on phones,
  more on Macs. Moderate depth during play; `finish()` deepens only the key
  moments.

## Explanations with Apple's on-device model

- Swift defines `protocol Explainer { func explain(_ request: ExplainRequest) async throws -> Explanation }`.
- `AppleExplainer` uses the Foundation Models framework (on-device, offline,
  iOS 26 / macOS 26 on Apple Intelligence devices). It sends what the core's
  `modelPrompt` builds (instructions, both lines move by move in plain words
  with the idea of each move, the engine's facts as sentences), and the
  model writes the explanation itself from them. The answer is shown only if
  the core's `checkExplanation` finds no notation, numbers or pieces the facts
  don't back; otherwise the template draft is.
- Guided generation constrains the output to a small struct (`CoachNote`).
- `TemplateExplainer` (from Rust) is the fallback on devices without Apple
  Intelligence, and the baseline we compare model output against.
- Later, a small open pretrained model (via llama.cpp or similar) plugs into
  the same protocol for older phones and for Windows, Linux and Android. The
  app must tell players its explanations are less proven. We don't train our
  own model; that is only a possible experiment for later.
  See [EXPLANATIONS.md](EXPLANATIONS.md).

## Status

- `crates/coach-ffi` is the bridge (UniFFI 0.33, proc macros). Its types
  mirror the core's field for field, converted by hand both ways so a core
  change can't silently drop data. Besides the table above it exports
  `analysePosition`, `importPgnGames`, `explainRequestJson` (the JSON an
  on-device model gets), and the board helpers `boardState`, `legalMoves` and
  `playLine`, so the apps never re-implement chess rules.
- `scripts/build-xcframework.sh` builds the XCFramework and the Swift bindings
  on a Mac. It builds with `COACH_SF_NO_EMBED=1`, so the network ships as a
  resource and is passed to `CoachEngine(networkPath:)`.
- Swift links Stockfish's C++, so the app target links `libc++`.
- `apple/ChessCoachKit` is the Swift package: `CoachService` runs engine calls
  one at a time on a background queue (cancelling stops the search),
  `ReviewModel` and `YourMoveModel` hold the screens' state, and the
  explainers are `TemplateExplainer` and `AppleExplainer` (Foundation Models,
  falling back to templates). Its tests review the sample PGNs with the real
  engine. CI runs them on a GitHub-hosted Mac and builds for the iOS simulator.
- `ChessCoachUI` has the screens, drawn in SwiftUI (the board too), and
  `ChessCoachMac` is the Mac app (`swift run ChessCoachMac`). `CoachAppView`
  ties them together: Home (your level, the unfinished game, the next lesson),
  Learn, Practice, Play and your games, as tabs on iPhone and a sidebar on
  the Mac, sharing one skill profile, one game library and one engine
  (`CoachAppModel`). The iPhone app needs an Xcode project that shows it. When the screens
  change, CI renders them from a real review, Mac window and iPhone size, light
  and dark, as a build artifact.

## First app milestone

1. `coach-ffi` crate and the XCFramework script, with a Swift test that reviews
   the sample PGNs.
2. A Mac app first (faster to iterate): paste or open a PGN, see the review
   with a board that plays out the best line and the refutation.
3. The same views on iPhone, plus chess.com import by username.
4. Play mode against the engine, with `LiveReview` running underneath.

## Open questions

- Minimum OS: iOS 26 gives us Foundation Models; going lower means template
  explanations only on older devices. Leaning iOS 26 / macOS 26.
- Board UI: draw our own in SwiftUI (likely, it's small) or use an existing
  GPL-compatible package.
