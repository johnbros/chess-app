# What the app downloads, and how big it is

Measured on the files the build uses (December 2026). Sizes are on disk;
app stores compress the download a little more.

| Piece | Size | Bundled? | What it does |
|---|---|---|---|
| Stockfish NNUE network (`nn-1a298aa575a0.nnue`) | 94 MB | Yes, inside the engine | How strong the engine is. Every review, verdict and bot above 1900 needs it. |
| Stockfish and the coach core (code) | about 5 MB | Yes | Search, the fact layer, profile, templates. |
| Maia-1 networks, 1100 to 1900 (9 files) | 11.6 MB in all, about 1.3 MB each | Yes | "Would a player at your level find this?", "would they punish it?", and the bot inside 1100 to 1900. |
| Lessons (36, JSON) | 0.2 MB | Yes | The curriculum. |
| Apple's on-device model | 0 MB | Part of iOS/macOS | Writes the explanations on devices that have Apple Intelligence. |
| Maia-2 (rapid model) | about 93 MB as float32, about 47 MB as float16 | No | Not used. See [SKILL.md](SKILL.md#maia-2-and-lower-ratings). |
| A small open model for older phones | about 300 MB to 1 GB, by model | No | Not chosen yet. See [EXPLANATIONS.md](EXPLANATIONS.md). |

**The app as it stands is about 110 MB.** Nearly all of that is the
Stockfish network.

## What could be a later, optional download

- **The fallback explanation model.** Only older phones without Apple's
  model need it, and it is the biggest piece by far. Templates cover those
  phones until they fetch it.
- **Maia-2, if it ever earns a place.** It would be a second opinion
  below 1100, not a replacement, so it should not grow the base app.
- **Tablebases and an opening book from the Lichess database.** Both run
  to gigabytes; any use would be a small, chosen slice fetched later.

## What should stay in the base app

- **The Stockfish network.** Nothing works without it. A smaller network
  would play weaker than the levels the bot needs above 1900, and would
  change verdicts.
- **All nine Maia-1 networks.** At 1.3 MB each, fetching them later would
  save little and would break judging until they arrive.

## Measuring again

```sh
scripts/fetch-net.sh && scripts/fetch-maia.sh
du -b nets/*
cargo build --release -p coach-cli && ls -l target/release/coach
```

The `coach` binary has the Stockfish network embedded, so its size minus
the network's is the code.
