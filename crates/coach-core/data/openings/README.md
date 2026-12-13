# Opening names

`a.tsv` to `e.tsv` are the opening list from
[lichess-org/chess-openings](https://github.com/lichess-org/chess-openings),
copied unchanged on 2026-12-13. They are released under CC0 (`COPYING.txt`).
Each row is an ECO code, a name and the moves that reach it.

`src/openings.rs` bundles them into the binary and looks games up by the
position reached, so transpositions get the same name. To update, copy the
five files from upstream again and run `cargo test -p coach-core openings`.
