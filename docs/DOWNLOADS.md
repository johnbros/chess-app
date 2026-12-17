# What the app downloads, and how big it is

Measured on the files the build uses (December 2026). Sizes are on disk;
app stores compress the download a little more.

| Piece | Size | Bundled? | What it does |
|---|---|---|---|
| Stockfish NNUE network (`nn-1a298aa575a0.nnue`) | 94 MB | Yes, inside the engine | How strong the engine is. Every review, verdict and bot move needs it. |
| Stockfish and the coach core (code) | about 5 MB | Yes | Search, the fact layer, profile, templates. |
| Maia-1 networks, 1100 to 1900 (9 files) | 11.6 MB in all, about 1.3 MB each | Yes | "Would a player at your level find this?", "would they punish it?", and the bot's likely moves (the 1900 network's above 1900). |
| Lessons (36, JSON) | 0.2 MB | Yes | The curriculum. |
| Apple's on-device model | 0 MB | Part of iOS/macOS | Writes the explanations on devices that have Apple Intelligence. |
| Maia-2 (rapid model) | about 93 MB as float32, about 47 MB as float16 | No, would be an optional pack | Not used. See [SKILL.md](SKILL.md#maia-2-and-lower-ratings). |
| A small open model for older phones | about 300 MB to 1 GB, by model | No, an optional pack | Not chosen yet. See [EXPLANATIONS.md](EXPLANATIONS.md). |

**The app as it stands is about 110 MB.** Nearly all of that is the
Stockfish network.

## Optional downloads ("packs")

The base app stays about 110 MB and works fully offline on its own.
Anything bigger is an optional pack the player chooses to download, once,
after which it works offline too.

**Where they live.** Packs are files attached to releases of this public
repository (GitHub Releases), free to host, up to 2 GB per file. A pack
too big for one file is split into parts.

**Checking them.** The app ships with a list of every pack it knows: its
name, version, size, file names and the SHA-256 of each file. It downloads
from the release, checks every file against that list before using it,
and throws away anything that doesn't match. A pack the list doesn't name
is never used, so a swapped or tampered file can't get in, and a new pack
arrives with an app update that adds it to the list.

Likely packs:

| Pack | Size | What it adds |
|---|---|---|
| Endgame tables (Syzygy, up to 5 pieces) | about 1 GB | Perfect play and verdicts in endgames with 5 pieces or fewer. |
| More practice positions | depends on the set | Extra practice sets mined from the Lichess database, beyond the ones bundled. |
| Backup explanation model | about 700 MB | Written explanations on older phones without Apple's on-device model. Templates cover them until it's downloaded. |
| Maia-2, if it ever earns a place | about 47 to 93 MB | A second opinion below 1100. See [SKILL.md](SKILL.md#maia-2-and-lower-ratings). |

**Build-time sources aren't runtime downloads.** `database.lichess.org`
(games and puzzles) and `tablebase.lichess.ovh` are used only when the app
and its packs are built: bundled practice positions are mined from the
database then, and lessons are checked then (by Stockfish today, and by
tablebases once the build can reach them). The base app never calls
either site.

## What should stay in the base app

- **The Stockfish network.** Nothing works without it. A smaller network
  would judge the strong bot's moves (up to 2600) less well, and would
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
