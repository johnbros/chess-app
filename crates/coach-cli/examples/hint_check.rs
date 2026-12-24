//! Measures the hints given while playing (`coach_core::hint`): how many
//! warnings don't hold up on a much deeper look, how many real threats go
//! unmentioned, and what a hint costs.
//!
//! Usage: hint_check GAMES.pgn OUT.jsonl CACHE.jsonl [EVERY] [SHARD/SHARDS] [DEPTH] [CONFIRM]
//!
//! For one position in EVERY of each game it asks for a hint, then checks it
//! against a fresh engine at DEPTH (16): that engine shares nothing with the
//! one that made the hint. Each position becomes one line of OUT, tallied by
//! `scripts/lichess/hint_tally.py`. Deep searches are kept in CACHE, so
//! trying a change to the hints again is quick. CONFIRM is the depth of a
//! hint's own second look, when it isn't the app's.

use std::collections::HashMap;
use std::io::Write;
use std::time::Instant;

use anyhow::{Context, Result};
use coach_core::engine::{Analysis, Engine, EngineError, Score, SearchLimits};
use coach_core::hint::{HintOptions, hint_request, template_hint};
use coach_core::{Game, HumanModel, game, settle_line};
use coach_stockfish::Stockfish;
use serde_json::{Value, json};
use shakmaty::uci::UciMove;
use shakmaty::{Chess, Position};

/// Counts the searches a hint makes.
struct Counted {
    inner: Stockfish,
    searches: u32,
}

impl Engine for Counted {
    fn name(&self) -> String {
        self.inner.name()
    }
    fn analyse(&mut self, fen: &str, limits: &SearchLimits, multipv: u32) -> Result<Analysis, EngineError> {
        self.searches += 1;
        self.inner.analyse(fen, limits, multipv)
    }
}

/// The deep engine, with what it has already looked at.
struct Deep {
    engine: Stockfish,
    depth: u32,
    seen: HashMap<String, Analysis>,
    file: std::fs::File,
}

impl Deep {
    /// One line at the full depth, or several a little less deep.
    fn look(&mut self, pos: &Chess, multipv: u32) -> Result<Analysis> {
        let fen = game::fen(pos);
        let depth = if multipv > 1 { self.depth - 2 } else { self.depth };
        let key = format!("{fen}|{depth}|{multipv}");
        if let Some(a) = self.seen.get(&key) {
            return Ok(a.clone());
        }
        self.engine.new_game()?;
        let a = self.engine.analyse(&fen, &SearchLimits::depth(depth), multipv)?;
        writeln!(self.file, "{}", serde_json::to_string(&(&key, &a))?)?;
        self.seen.insert(key, a.clone());
        Ok(a)
    }
}

fn cp(s: Score) -> i32 {
    match s {
        Score::Cp(c) => c.clamp(-1500, 1500),
        Score::Mate(n) if n > 0 => 3000,
        Score::Mate(_) => -3000,
    }
}

/// What a deep line starting with their move does for them: its score for
/// them, and the material it wins by the first point where it settles.
fn outcome(swapped: &Chess, line: &[String], score: Score) -> Value {
    let s = settle_line(swapped, line, swapped.turn());
    json!({
        "mv": line.first(), "cp": cp(score), "win": score.win_chance(),
        "mate": matches!(score, Score::Mate(n) if n > 0),
        "net": s.value(), "plies": s.uci.len(), "end": format!("{:?}", s.end),
        "line": line.iter().take(12).collect::<Vec<_>>(),
    })
}

/// [`outcome`] of one of their moves, at the full depth.
fn judge(deep: &mut Deep, swapped: &Chess, uci: &str) -> Result<Value> {
    let m = uci.parse::<UciMove>()?.to_move(swapped)?;
    let mut after = swapped.clone();
    after.play_unchecked(m);
    let mut line = vec![uci.to_owned()];
    if after.is_checkmate() {
        return Ok(outcome(swapped, &line, Score::Mate(1)));
    }
    let a = deep.look(&after, 1)?;
    let score = a.best().map_or(Score::Cp(0), |l| l.score.flip());
    line.extend(a.best().into_iter().flat_map(|l| l.pv.iter().cloned()));
    Ok(outcome(swapped, &line, score))
}

fn main() -> Result<()> {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let [pgn, out, cache, ..] = a.as_slice() else {
        anyhow::bail!("usage: hint_check GAMES.pgn OUT.jsonl CACHE.jsonl [EVERY] [SHARD/SHARDS] [DEPTH] [CONFIRM]");
    };
    let every: usize = a.get(3).map_or(Ok(6), |s| s.parse())?;
    let (shard, shards) = match a.get(4).and_then(|s| s.split_once('/')) {
        Some((x, y)) => (x.parse::<usize>()?, y.parse::<usize>()?),
        None => (0, 1),
    };
    let depth: u32 = a.get(5).map_or(Ok(16), |s| s.parse())?;
    let mut options = HintOptions::default();
    if let Some(d) = a.get(6) {
        options.confirm = SearchLimits::depth(d.parse()?);
    }
    let model = HumanModel::load_dir("nets".as_ref()).context("run scripts/fetch-maia.sh")?;
    let mut quick = Counted { inner: Stockfish::new()?.with_network_search(None)?, searches: 0 };
    let seen = std::fs::read_to_string(cache)
        .unwrap_or_default()
        .lines()
        .filter_map(|l| serde_json::from_str::<(String, Analysis)>(l).ok())
        .collect();
    let mut deep = Deep {
        engine: Stockfish::new()?.with_network_search(None)?,
        depth,
        seen,
        file: std::fs::OpenOptions::new().create(true).append(true).open(cache)?,
    };
    let mut out = std::fs::File::create(out)?;
    let text = std::fs::read_to_string(pgn)?;
    for (g, parsed) in Game::all_from_pgn(&text).into_iter().enumerate() {
        if g % shards != shard {
            continue;
        }
        let Ok(parsed) = parsed else { continue };
        let positions = parsed.positions();
        for i in (4..positions.len()).filter(|i| (i + g) % every == 0) {
            let pos = &positions[i];
            if pos.is_check() || pos.legal_moves().is_empty() {
                continue;
            }
            let Ok(swapped) = pos.clone().swap_turn() else { continue };
            if swapped.legal_moves().is_empty() {
                continue;
            }
            quick.searches = 0;
            quick.inner.new_game()?;
            let t = Instant::now();
            let r = hint_request(&positions[..=i], 900, Some(800), &mut quick, &model, &options)?;
            let ms = t.elapsed().as_secs_f64() * 1000.0;

            // The truth, as deep as DEPTH sees it.
            let base = deep.look(pos, 1)?;
            let best = base.best().and_then(|l| l.pv.first().cloned());
            let base = base.best().map_or(Score::Cp(0), |l| l.score.flip());
            // Their best moves with a free move, looked at again when they
            // seem to win something.
            let mut theirs = Vec::new();
            for l in deep.look(&swapped, 4)?.lines {
                let first = outcome(&swapped, &l.pv, l.score);
                let wins = first["mate"] == true || first["net"].as_i64() >= Some(1);
                theirs.push(if wins { judge(&mut deep, &swapped, &l.pv[0])? } else { first });
            }
            let hinted = match r.threat_move.as_deref() {
                None => Value::Null,
                Some(u) => judge(&mut deep, &swapped, u)?,
            };
            let row = json!({
                "game": g, "ply": i, "fen": r.fen, "kind": r.kind, "mv": r.threat_move, "pawns": r.pawns,
                "won": r.won, "chance": r.chance, "quick_line": r.threat_line, "mate_in": r.mate_in,
                "text": template_hint(&r).text, "opened": r.opened, "ms": ms, "searches": quick.searches,
                "best": best, "base": cp(base), "base_win": base.win_chance(), "hinted": hinted, "theirs": theirs,
            });
            writeln!(out, "{row}")?;
        }
    }
    Ok(())
}
