//! Tries what a model explainer is given (`coach_core::model_prompt`) on
//! real games, without a model: are the notes short, do they pass the check
//! a model's answer has to pass, and how do they read?
//!
//! Usage: prompt_check GAMES.pgn CACHE.jsonl [SAMPLES] [SHARD/SHARDS]
//!
//! Reviews every game once (kept in CACHE, so trying a change to the words
//! again takes a second) and, for each move told to each player, checks the
//! notes as if a model had copied them word for word. Prints how long they
//! are, every note that would be refused, and SAMPLES prompts of each kind.

use std::collections::BTreeMap;
use std::io::Write;
use std::path::Path;
use std::sync::Arc;

use anyhow::{Context, Result};
use coach_core::engine::SearchLimits;
use coach_core::explain::ExplainRequest;
use coach_core::review::{LiveReview, MoveJudgement, ReviewOptions};
use coach_core::{Game, Side, check_model, model_prompt};
use coach_stockfish::Stockfish;

fn main() -> Result<()> {
    let args: Vec<String> = std::env::args().collect();
    let (pgn, cache) = (args.get(1).context("GAMES.pgn")?, args.get(2).context("CACHE.jsonl")?);
    let samples: usize = args.get(3).map_or(Ok(3), |s| s.parse())?;
    let (shard, shards) = match args.get(4).and_then(|s| s.split_once('/')) {
        Some((a, b)) => (a.parse::<usize>()?, b.parse::<usize>()?),
        None => (0, 1),
    };
    if !Path::new(cache).exists() {
        review_all(&std::fs::read_to_string(pgn)?, cache, shard, shards)?;
    }

    let (mut told, mut words, mut longest, mut refused) = (0, 0, 0, 0);
    let mut shown: BTreeMap<String, usize> = BTreeMap::new();
    for line in std::fs::read_to_string(cache)?.lines() {
        let j: MoveJudgement = serde_json::from_str(line)?;
        for player in [Side::White, Side::Black] {
            let r = ExplainRequest::from_judgement(&j, Some(750)).for_player(Some(player));
            let mp = model_prompt(&r);
            let (_, notes) = mp.prompt.split_once("\n\n").context("no notes")?;
            let said = notes.replace('\n', " ");
            let n = said.split_whitespace().count();
            told += 1;
            words += n;
            longest = longest.max(n);
            let problems = check_model(&r, &said);
            if !problems.is_empty() {
                refused += 1;
                println!("REFUSED {} {}\n  {said}\n  {problems:?}\n", j.fen_before, j.played.san);
            }
            // For players who read notation, only that they pass.
            let mut read = r.clone();
            read.notation = true;
            let mp_read = model_prompt(&read);
            let notes = mp_read.prompt.split_once("\n\n").map_or("", |(_, n)| n).replace('\n', " ");
            let problems = check_model(&read, &notes);
            if !problems.is_empty() {
                refused += 1;
                println!("REFUSED with notation {} {}\n  {notes}\n  {problems:?}\n", j.fen_before, j.played.san);
            }
            let kind = match (j.verdict.is_error(), j.miss) {
                (true, m) => format!("{m:?} {}", if player == j.mover { "mine" } else { "theirs" }),
                _ => format!("good {}", if player == j.mover { "mine" } else { "theirs" }),
            };
            let seen = shown.entry(kind.clone()).or_default();
            *seen += 1;
            // Spread out over the games.
            if *seen % 7 == 1 && *seen / 7 < samples {
                println!("[{kind}] {} {}\n{}\n  template: {}\n", j.fen_before, j.played.san, mp.prompt, mp.draft.text);
            }
        }
    }
    println!("{told} told, {:.1} words on average, longest {longest}, {refused} refused\n{shown:?}", words as f64 / told as f64);
    Ok(())
}

fn review_all(pgn: &str, cache: &str, shard: usize, shards: usize) -> Result<()> {
    let mut engine = Stockfish::new()?.with_network_search(None)?;
    let people = coach_core::HumanModel::load_dir(Path::new("nets")).ok().map(Arc::new);
    let mut out = std::io::BufWriter::new(std::fs::File::create(cache)?);
    for (i, game) in Game::all_from_pgn(pgn).into_iter().enumerate() {
        if i % shards != shard {
            continue;
        }
        let Ok(game) = game else { continue };
        let options = ReviewOptions { limits: SearchLimits::depth(10), level: Some(750), ..Default::default() };
        let mut live = LiveReview::from_game(&game, options);
        if let Some(m) = &people {
            live.set_human(m.clone());
        }
        live.analyse_all(&mut engine, &mut |_, _| {})?;
        let review = live.finish(&mut engine)?;
        for j in &review.moves {
            writeln!(out, "{}", serde_json::to_string(j)?)?;
        }
    }
    Ok(())
}
