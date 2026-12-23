//! Makes `samples/progress/`: what the app keeps after 24 games by one
//! improving player, for the Swift tests and screenshots. The games come
//! from the app's own bot (`scripts/sample-progress.sh`), so nobody's real
//! games are in it.
//!
//! Usage: sample_progress GAMES_DIR OUT_DIR, with GAMES_DIR/00.pgn to
//! 23.pgn, the player White in the even ones.

use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use coach_core::games::{GameKind, Opponent, PlayerResult, SavedGame};
use coach_core::own_games::OwnGames;
use coach_core::profile::{self, Seed, SkillProfile};
use coach_core::{Game, GameReview, HumanModel, ReviewOptions, SearchLimits, Side, review_game};
use coach_stockfish::Stockfish;

const DAY: u64 = 86_400;
/// 20 December 2026, 18:00 UTC: the day of the last game.
const LAST: u64 = 1_797_789_600;

fn reviewed(path: &Path, n: usize) -> Result<(SavedGame, Game, GameReview)> {
    let pgn = std::fs::read_to_string(path).with_context(|| format!("reading {}", path.display()))?;
    let game = Game::from_pgn(&pgn)?;
    let side = if n.is_multiple_of(2) { Side::White } else { Side::Black };
    let mut engine = Stockfish::new()?.with_network_search(None)?;
    let options = ReviewOptions {
        limits: SearchLimits::depth(12),
        side: Some(side),
        level: Some(750),
        ..Default::default()
    };
    let review = review_game(&mut engine, &game, &options, &mut |_, _| {})?;
    let ended = LAST - (23 - n as u64) * 5 * DAY / 2;
    let result = game.headers.result.as_deref().and_then(|r| PlayerResult::from_pgn(r, side));
    let saved = SavedGame {
        format: coach_core::games::FORMAT,
        id: format!("sample-{n:02}"),
        kind: GameKind::Played,
        pgn,
        player: Some(side),
        opponent: Opponent { bot_level: Some(opponent(n)), ..Default::default() },
        result: Some(result.unwrap_or(PlayerResult::Drew)),
        end: None,
        plies: game.moves.len() as u32,
        started: ended,
        ended: Some(ended),
        updated: ended,
        url: None,
        time_class: None,
        recorded: true,
        play: None,
        review_judging: 0,
    };
    Ok((saved, game, review))
}

/// The other bot's level in game `n`, as `scripts/sample-progress.sh` sets it.
fn opponent(n: usize) -> u16 {
    630 + 13 * n as u16
}

fn main() -> Result<()> {
    let mut args = std::env::args().skip(1).map(PathBuf::from);
    let games = args.next().context("the folder with the games")?;
    let out = args.next().context("the folder to write to")?;
    let model = HumanModel::load_dir(Path::new("nets"))?;
    let results: Vec<_> = std::thread::scope(|s| {
        let workers: Vec<_> = (0..4)
            .map(|w| {
                let games = &games;
                s.spawn(move || {
                    (w..24)
                        .step_by(4)
                        .map(|n| (n, reviewed(&games.join(format!("{n:02}.pgn")), n)))
                        .collect::<Vec<_>>()
                })
            })
            .collect();
        workers.into_iter().flat_map(|w| w.join().expect("a worker")).collect()
    });
    let mut results = results;
    results.sort_by_key(|(n, _)| *n);

    let mut own = OwnGames::new();
    let mut skill = SkillProfile::new();
    skill.set_seed(Some(Seed::new(700, "chess.com rapid")));
    for (n, r) in results {
        let (saved, game, review) = r?;
        let side = saved.player.expect("set above");
        assert!(own.take_in(&saved, &review), "game {n}");
        let mut ev = profile::game_evidence(&game, &review.moves, side, &model, Some((opponent(n), true)));
        ev.played = saved.ended;
        skill.add_game(ev);
    }
    std::fs::create_dir_all(&out)?;
    std::fs::write(out.join("own-games.json"), own.to_json())?;
    std::fs::write(out.join("skill-profile.json"), skill.to_json())?;
    for p in skill.level_history() {
        println!("{} {:?}", (LAST - p.at) / DAY, p.estimate);
    }
    println!("{:?}", profile::level_change(&skill.level_history()));
    for f in own.report().findings {
        println!("{:5.1} {}: {}", f.cost, f.title, f.detail);
    }
    println!("{} positions", own.mistakes.len());
    Ok(())
}
