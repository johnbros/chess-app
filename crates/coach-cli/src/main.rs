//! `coach`: review a chess game from a PGN file, or judge one move.

use std::io::{IsTerminal, Write};
use std::path::{Path, PathBuf};
use std::time::Duration;

use anyhow::{Context, Result, bail};
use clap::{Args, Parser, Subcommand, ValueEnum};
use serde::Serialize;
use shakmaty::fen::Fen;
use shakmaty::san::San;
use shakmaty::uci::UciMove;
use shakmaty::{CastlingMode, Chess, Move};

use coach_core::engine::{Engine, Score, SearchLimits};
use coach_core::explain::{ExplainRequest, Explainer, Explanation, TemplateExplainer};
use coach_core::facts::Fact;
use coach_core::game::{Game, Side};
use coach_core::lesson;
use coach_core::practice;
use coach_core::report::{self, PlayerReport};
use coach_core::review::{self, GameReview, MoveJudgement, ReviewOptions, SideSummary};

mod practice_pack;
mod unit_pack;

#[derive(Parser)]
#[command(name = "coach", version, about = "Offline chess coach: game review powered by Stockfish")]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Review a game: accuracy, key moments, better moves and why.
    Review {
        /// PGN file (the first game in it is reviewed). Use - for stdin.
        pgn: PathBuf,
        /// Only review one side's moves.
        #[arg(long, value_enum)]
        side: Option<SideArg>,
        /// Key moments to show per side.
        #[arg(long, default_value_t = 5)]
        moments: usize,
        /// Analyse the key moments again at this depth before printing.
        #[arg(long)]
        deepen: Option<u32>,
        /// The side you played: the coach then talks about your opponent's
        /// moves as "they" instead of "you".
        #[arg(long, value_enum)]
        you: Option<SideArg>,
        /// Print the full review as JSON instead of text.
        #[arg(long)]
        json: bool,
        /// Also print what a language model explainer would be given for
        /// each explained moment, to try the prompt with a model by hand.
        #[arg(long, conflicts_with = "json")]
        model_prompt: bool,
        /// Also explain these moves, like the app's "Explain this move"
        /// button: any move, either side, a key moment or not. "12" is
        /// White's 12th move, "12..." Black's. Repeat or separate with
        /// commas.
        #[arg(long, value_delimiter = ',')]
        explain: Vec<String>,
        /// Folder with Maia networks (maia-1100.pb.gz, ...; see
        /// scripts/fetch-maia.sh), used to say how players at --level (or
        /// the players' ratings) would play each mistake.
        #[arg(long, default_value = "nets")]
        maia: PathBuf,
        /// Don't use Maia even if its networks are there.
        #[arg(long)]
        no_maia: bool,
        /// With --side: your opponent's rating (or the bot's level). Your
        /// mistakes are then judged by whether an opponent this strong would
        /// punish them. Defaults to --level.
        #[arg(long, requires = "side")]
        opponent_level: Option<u16>,
        #[command(flatten)]
        engine: EngineArgs,
    },
    /// Estimate a player's rating and strengths by area from their games,
    /// and show what the app would do with it: lesson order, practice
    /// window, bot strength.
    Profile {
        /// PGN files with the player's games, oldest first.
        #[arg(required = true)]
        pgn: Vec<PathBuf>,
        /// The player, matched against the White and Black headers.
        /// Defaults to the name in the most games.
        #[arg(long, conflicts_with = "side")]
        player: Option<String>,
        /// Use this side in every game instead of a named player.
        #[arg(long, value_enum)]
        side: Option<SideArg>,
        /// A rating to start from (e.g. your chess.com rating).
        #[arg(long)]
        seed: Option<u16>,
        /// Where --seed came from.
        #[arg(long, default_value = "given")]
        seed_source: String,
        /// The opponents' rating on the app's scale, to count results too
        /// (header ratings are not used: they may be on another site's scale).
        #[arg(long)]
        opponent_rating: Option<u16>,
        /// The opponent was the app's bot (with --opponent-rating as its level).
        #[arg(long, requires = "opponent_rating")]
        bot: bool,
        /// Start from this saved profile (JSON) instead of an empty one.
        #[arg(long)]
        load: Option<PathBuf>,
        /// Save the profile (JSON) here afterwards.
        #[arg(long)]
        save: Option<PathBuf>,
        /// Folder of lesson units, for the lesson order.
        #[arg(long, default_value = "lessons")]
        lessons: PathBuf,
        /// Folder with the Maia networks.
        #[arg(long, default_value = "nets")]
        maia: PathBuf,
        /// Print the summary as JSON.
        #[arg(long)]
        json: bool,
        #[command(flatten)]
        engine: EngineArgs,
    },
    /// Play games between two Maia networks, sampling their moves (as the
    /// bot does), and print them as PGN: test games at a known level.
    MaiaGames {
        /// White's level.
        #[arg(long)]
        white: u16,
        /// Black's level.
        #[arg(long)]
        black: u16,
        #[arg(long, default_value_t = 1)]
        games: usize,
        /// Random seed, so the games can be made again.
        #[arg(long, default_value_t = 1)]
        seed: u64,
        /// Stop a game after this many moves (result "*").
        #[arg(long, default_value_t = 80)]
        max_moves: usize,
        #[arg(long, default_value = "nets")]
        maia: PathBuf,
    },
    /// Play games with the app's bot and print them as PGN, each bot move
    /// marked with why it was played. A player is `bot:LEVEL` (the bot),
    /// `maia:LEVEL` (a Maia network sampled as the bot used to: made more
    /// random below 1100) or `sf` (the engine's best move).
    BotGames {
        #[arg(long)]
        white: String,
        #[arg(long)]
        black: String,
        #[arg(long, default_value_t = 1)]
        games: usize,
        /// Random seed, so the games can be made again.
        #[arg(long, default_value_t = 1)]
        seed: u64,
        /// Stop a game after this many moves (result "*").
        #[arg(long, default_value_t = 100)]
        max_moves: usize,
        /// Areas the bot's slips should leave chances in, e.g. tactics.
        #[arg(long, value_enum)]
        teach: Vec<FocusArg>,
        /// Override how much a bot above 1900 leans towards the engine's
        /// favourites (for calibrating; see docs/BOT.md).
        #[arg(long)]
        tilt: Option<f32>,
        #[arg(long, default_value = "nets")]
        maia: PathBuf,
        #[command(flatten)]
        engine: EngineArgs,
    },
    /// Count mistakes in games the way the bot's rates were measured on
    /// Lichess: Stockfish scores every position, and a move that loses 0.1,
    /// 0.2 or 0.3 of winning chances (Lichess's -1 to 1 scale) is an
    /// inaccuracy, mistake or blunder. Grouped by player name, or by rating
    /// band with --by-rating.
    MistakeRates {
        #[arg(required = true)]
        pgn: Vec<PathBuf>,
        /// Group by 200-point bands of the WhiteElo/BlackElo headers.
        #[arg(long)]
        by_rating: bool,
        /// Also say how likely this Maia network finds each move: the share
        /// of moves it gives under 2% ("moves people rarely play").
        #[arg(long)]
        likely_network: Option<u16>,
        #[arg(long, default_value = "nets")]
        maia: PathBuf,
        #[arg(long)]
        json: bool,
        #[command(flatten)]
        engine: EngineArgs,
    },
    /// Report patterns over many games: how openings go, which move decided
    /// each game, kinds of misses by phase, endgames and finishing won games.
    Report {
        /// PGN files, each holding one or more games (a chess.com or Lichess export works).
        #[arg(required = true)]
        pgn: Vec<PathBuf>,
        /// The player to report on, matched against the White and Black
        /// headers. Defaults to the name that appears in the most games.
        #[arg(long, conflicts_with = "side")]
        player: Option<String>,
        /// Report on this side in every game instead of a named player.
        #[arg(long, value_enum)]
        side: Option<SideArg>,
        /// Only the last N games (in file order).
        #[arg(long)]
        last: Option<usize>,
        #[arg(long)]
        json: bool,
        #[command(flatten)]
        engine: EngineArgs,
    },
    /// Score positions for practice: how many moves to play out, how hard,
    /// and the moves that keep the advantage.
    Practice {
        /// A position in FEN (repeat for more).
        #[arg(long)]
        fen: Vec<String>,
        /// A file of positions: one FEN per line, or the Lichess puzzle CSV.
        #[arg(long)]
        file: Option<PathBuf>,
        /// Take the positions before the player's mistakes in these games.
        #[arg(long)]
        pgn: Option<PathBuf>,
        /// With --pgn: whose mistakes (matched against White and Black).
        #[arg(long, requires = "pgn")]
        player: Option<String>,
        /// With --pgn: whose mistakes, by colour.
        #[arg(long, value_enum, requires = "pgn", conflicts_with = "player")]
        side: Option<SideArg>,
        /// Score at most this many positions.
        #[arg(long)]
        limit: Option<usize>,
        /// One JSON object per line instead of text.
        #[arg(long)]
        json: bool,
        #[command(flatten)]
        engine: EngineArgs,
    },
    /// Build the bundled practice positions from Lichess games: score the
    /// candidates scripts/lichess/practice_games.py picked and keep a mix of
    /// levels and phases (docs/PRACTICE.md).
    PracticePack {
        /// The candidates, one game per line (JSON).
        games: PathBuf,
        /// Where to write the pack.
        #[arg(long, default_value = "data/practice/positions.json")]
        out: PathBuf,
        /// Keep every scored candidate here, so a rerun only scores new ones.
        #[arg(long)]
        cache: Option<PathBuf>,
        /// At most this many positions per rating band and phase.
        #[arg(long, default_value_t = 18)]
        per_cell: usize,
        #[command(flatten)]
        engine: EngineArgs,
    },
    /// Build the unit practice pack: positions for each lesson's idea, from
    /// Lichess puzzles and games and made-up endings (docs/UNIT_PRACTICE.md).
    UnitPack {
        /// Puzzle candidates, one per line (scripts/lichess/unit_candidates.py).
        #[arg(long)]
        puzzles: Option<PathBuf>,
        /// Game candidates, one per line.
        #[arg(long)]
        games: Option<PathBuf>,
        /// Where to write the pack.
        #[arg(long, default_value = "data/unit_practice/positions.json")]
        out: PathBuf,
        /// Folder for the analysis cache (shared by shards).
        #[arg(long)]
        cache: PathBuf,
        /// Only analyse every n-th candidate, starting at i ("i/n"), and
        /// write nothing but the cache.
        #[arg(long)]
        shard: Option<String>,
        /// Build from the cache alone, without the engine.
        #[arg(long)]
        offline: bool,
        /// At most this many positions per lesson.
        #[arg(long, default_value_t = 30)]
        per_lesson: usize,
        /// At most this many positions from games.
        #[arg(long, default_value_t = 24000)]
        game_positions: usize,
        #[command(flatten)]
        engine: EngineArgs,
    },
    /// Lessons for the Learn path: check them against the engine, or print one.
    Lessons {
        #[command(subcommand)]
        command: LessonsCommand,
    },
    /// Judge one move in a position: was it good, and why (or what did it miss)?
    Judge {
        /// Position in FEN.
        #[arg(long)]
        fen: String,
        /// The move, in SAN (Nf3) or UCI (g1f3).
        #[arg(long = "move")]
        mv: String,
        #[arg(long)]
        json: bool,
        #[command(flatten)]
        engine: EngineArgs,
    },
}

#[derive(Subcommand)]
enum LessonsCommand {
    /// Check unit files (or folders of them): format, legal positions and
    /// moves, then the engine: accepted moves are good, wrong moves really
    /// lose, and the kind of miss matches the feedback.
    Check {
        /// Unit files (.toml) or folders holding them.
        #[arg(required = true)]
        paths: Vec<PathBuf>,
        /// Skip the engine: only the format, positions and moves.
        #[arg(long)]
        no_engine: bool,
        /// Print what the engine saw in every position, not only problems.
        #[arg(long, short)]
        verbose: bool,
        /// Print the reports as JSON.
        #[arg(long)]
        json: bool,
        #[command(flatten)]
        engine: EngineArgs,
    },
    /// Print a unit, or one lesson, as text to read it through.
    Show {
        file: PathBuf,
        /// Only this lesson (its id).
        #[arg(long)]
        lesson: Option<String>,
        /// Show the words for players who read chess notation.
        #[arg(long)]
        notation: bool,
    },
}

#[derive(Args)]
struct EngineArgs {
    /// Search depth per position [default: 14; 18 for `lessons check`].
    #[arg(long, conflicts_with = "movetime")]
    depth: Option<u32>,
    /// Search time per position in milliseconds, instead of a fixed depth.
    #[arg(long)]
    movetime: Option<u64>,
    /// Lines to consider in each position (needed for "only move" and "why not X")
    /// [default: 3; 5 for `lessons check`].
    #[arg(long)]
    multipv: Option<u32>,
    /// Engine threads.
    #[arg(long, default_value_t = 1)]
    threads: u32,
    /// Hash table size in MB.
    #[arg(long, default_value_t = 64)]
    hash: u32,
    /// Stockfish network file (or a folder holding it), if it isn't built in.
    #[arg(long)]
    net: Option<PathBuf>,
    /// Use an external UCI engine binary instead of the built-in Stockfish.
    #[arg(long)]
    uci: Option<PathBuf>,
    /// The player's rating, so explanations can be pitched right.
    #[arg(long)]
    level: Option<u16>,
}

#[derive(Copy, Clone, ValueEnum)]
enum SideArg {
    White,
    Black,
}

impl From<SideArg> for Side {
    fn from(s: SideArg) -> Side {
        match s {
            SideArg::White => Side::White,
            SideArg::Black => Side::Black,
        }
    }
}

impl EngineArgs {
    fn limits(&self) -> SearchLimits {
        self.limits_or(14)
    }

    fn limits_or(&self, depth: u32) -> SearchLimits {
        match self.movetime {
            Some(ms) => SearchLimits::movetime(Duration::from_millis(ms)),
            None => SearchLimits::depth(self.depth.unwrap_or(depth)),
        }
    }

    fn multipv(&self) -> u32 {
        self.multipv.unwrap_or(3)
    }

    fn open(&self) -> Result<Box<dyn Engine>> {
        if let Some(path) = &self.uci {
            let mut e = coach_uci::UciEngine::start(path)?;
            e.set_option("Threads", &self.threads.to_string())?;
            e.set_option("Hash", &self.hash.to_string())?;
            return Ok(Box::new(e));
        }
        let mut sf = coach_stockfish::Stockfish::new()?.with_network_search(self.net.as_deref())?;
        sf.set_option("Threads", &self.threads.to_string())?;
        sf.set_option("Hash", &self.hash.to_string())?;
        Ok(Box::new(sf))
    }
}

fn main() {
    if let Err(e) = run(Cli::parse()) {
        eprintln!("error: {e:#}");
        std::process::exit(1);
    }
}

fn run(cli: Cli) -> Result<()> {
    match cli.command {
        Command::Profile {
            pgn,
            player,
            side,
            seed,
            seed_source,
            opponent_rating,
            bot,
            load,
            save,
            lessons,
            maia,
            json,
            engine,
        } => {
            let opts = ProfileArgs { player, side: side.map(Side::from), seed, seed_source, opponent_rating, bot, load, save };
            run_profile(&pgn, opts, &lessons, &maia, json, &engine)?;
        }
        Command::MaiaGames { white, black, games, seed, max_moves, maia } => {
            run_maia_games(white, black, games, seed, max_moves, &maia)?;
        }
        Command::BotGames { white, black, games, seed, max_moves, teach, tilt, maia, engine } => {
            let teach: Vec<report::Focus> = teach.into_iter().map(Into::into).collect();
            run_bot_games(&white, &black, games, seed, max_moves, &teach, tilt, &maia, &engine)?;
        }
        Command::MistakeRates { pgn, by_rating, likely_network, maia, json, engine } => {
            run_mistake_rates(&pgn, by_rating, likely_network.map(|n| (n, maia)), json, &engine)?;
        }
        Command::Review {
            pgn,
            side,
            moments,
            deepen,
            you,
            json,
            model_prompt,
            explain: asked,
            maia,
            no_maia,
            opponent_level,
            engine,
        } => {
            let text = if pgn.as_os_str() == "-" {
                std::io::read_to_string(std::io::stdin())?
            } else {
                std::fs::read_to_string(&pgn).with_context(|| format!("reading {}", pgn.display()))?
            };
            let game = Game::from_pgn(&text)?;
            // The reader's level: --level, else the rating of the side
            // they played, else the average of both players' ratings.
            let header_level = |s: Side| game.headers.elo(s.into());
            let reader_level = engine.level.or(you.and_then(|y| header_level(Side::from(y)))).or_else(|| {
                match (header_level(Side::White), header_level(Side::Black)) {
                    (Some(a), Some(b)) => Some(((u32::from(a) + u32::from(b)) / 2) as u16),
                    (a, b) => a.or(b),
                }
            });
            let options = ReviewOptions {
                limits: engine.limits(),
                multipv: engine.multipv(),
                key_moments: moments,
                side: side.map(Side::from),
                deepen: deepen.map(SearchLimits::depth),
                level: reader_level,
                opponent_level,
            };
            let mut eng = engine.open()?;
            let show_progress = std::io::stderr().is_terminal();
            let mut live = review::LiveReview::from_game(&game, options);
            if !no_maia && maia.is_dir() {
                let model = coach_core::HumanModel::load_dir(&maia)
                    .with_context(|| format!("loading Maia networks from {}", maia.display()))?;
                if !model.is_empty() {
                    live.set_human(std::sync::Arc::new(model));
                }
            }
            live.analyse_all(eng.as_mut(), &mut |done, total| {
                if show_progress {
                    eprint!("\ranalysing position {done}/{total}");
                    let _ = std::io::stderr().flush();
                }
            })?;
            let review = live.finish(eng.as_mut())?;
            if show_progress {
                eprintln!();
            }
            let level = |s: Side| engine.level.or(review.headers.elo(s.into()));
            let asked: Vec<usize> = asked.iter().map(|a| move_index(&review, a)).collect::<Result<_>>()?;
            let mut explained: Vec<(usize, Explanation)> = review
                .key_moments
                .iter()
                .chain(&review.great_moves)
                .map(|&i| {
                    let m = &review.moves[i];
                    explain(m, level(you.map_or(m.mover, Side::from)), you.map(Side::from)).map(|e| (i, e))
                })
                .collect::<Result<_>>()?;
            for &i in &asked {
                if !explained.iter().any(|(j, _)| *j == i) {
                    let m = &review.moves[i];
                    explained.push((i, explain(m, level(you.map_or(m.mover, Side::from)), you.map(Side::from))?));
                }
            }
            if json {
                print_json(&ReviewOutput { review: &review, explanations: &explained })?;
            } else {
                print_review(&review, &explained);
                if !asked.is_empty() {
                    println!("\nMoves you asked about");
                    for &i in &asked {
                        println!();
                        print!("  > ");
                        print_moment(
                            &review.moves[i],
                            explained.iter().find(|(j, _)| *j == i).map(|(_, e)| e),
                        );
                    }
                }
                if model_prompt {
                    print_model_prompts(&review, &explained, level, you.map(Side::from));
                }
            }
        }
        Command::Report { pgn, player, side, last, json, engine } => {
            run_report(&pgn, player, side.map(Side::from), last, json, &engine)?;
        }
        Command::PracticePack { games, out, cache, per_cell, engine } => {
            let mut eng = engine.open()?;
            let limits = engine.limits_or(12);
            let engine_name = format!("{}, depth {}, 4 lines", eng.name(), limits.depth.unwrap_or(0));
            let opts = practice_pack::Options {
                games: &games,
                out: &out,
                cache: cache.as_deref(),
                per_cell,
                limits,
                engine_name,
            };
            practice_pack::run(opts, eng.as_mut())?;
        }
        Command::UnitPack { puzzles, games, out, cache, shard, offline, per_lesson, game_positions, engine } => {
            let shard = match shard {
                Some(s) => {
                    let (i, n) = s.split_once('/').context("--shard wants i/n")?;
                    Some((i.parse()?, n.parse()?))
                }
                None => None,
            };
            // A node cap too: now and then a made-up ending sends a
            // depth-limited search on for an hour.
            let cap = Some(30_000_000);
            let limits = SearchLimits { nodes: cap, ..engine.limits_or(14) };
            let depth = limits.depth.unwrap_or(0);
            let engine_name = format!("Stockfish, depth {depth}, 4 lines; traps depth {}", depth.saturating_sub(2));
            let opts = unit_pack::Options {
                puzzles: puzzles.as_deref(),
                games: games.as_deref(),
                out: &out,
                cache_dir: &cache,
                shard,
                offline,
                per_lesson,
                trap_limits: SearchLimits { nodes: cap, ..SearchLimits::depth(depth.saturating_sub(2).max(8)) },
                limits,
                engine_name,
                game_positions,
            };
            if offline {
                unit_pack::run(opts, None)?;
            } else {
                let mut eng = engine.open()?;
                unit_pack::run(opts, Some(eng.as_mut()))?;
            }
        }
        Command::Practice { fen, file, pgn, player, side, limit, json, engine } => {
            run_practice(fen, file, pgn, player, side.map(Side::from), limit, json, &engine)?;
        }
        Command::Lessons { command: LessonsCommand::Check { paths, no_engine, verbose, json, engine } } => {
            run_lessons_check(&paths, no_engine, verbose, json, &engine)?;
        }
        Command::Lessons { command: LessonsCommand::Show { file, lesson, notation } } => {
            run_lessons_show(&file, lesson.as_deref(), notation)?;
        }
        Command::Judge { fen, mv, json, engine } => {
            let pos: Chess = fen
                .parse::<Fen>()
                .context("bad FEN")?
                .into_position(CastlingMode::Standard)
                .context("illegal position")?;
            let mv = parse_move(&pos, &mv)?;
            let options = ReviewOptions { limits: engine.limits(), multipv: engine.multipv(), ..Default::default() };
            let mut eng = engine.open()?;
            let j = review::judge_move(eng.as_mut(), &pos, mv, &options)?;
            let e = explain(&j, engine.level, None)?;
            if json {
                print_json(&JudgeOutput { judgement: &j, explanation: &e })?;
            } else {
                print_moment(&j, Some(&e));
            }
        }
    }
    Ok(())
}

fn run_report(
    files: &[PathBuf],
    player: Option<String>,
    side: Option<Side>,
    last: Option<usize>,
    json: bool,
    engine: &EngineArgs,
) -> Result<()> {
    let mut games = Vec::new();
    for path in files {
        let text = std::fs::read_to_string(path).with_context(|| format!("reading {}", path.display()))?;
        for (i, g) in Game::all_from_pgn(&text).into_iter().enumerate() {
            match g {
                Ok(g) => games.push(g),
                Err(e) => eprintln!("skipping game {} in {}: {e}", i + 1, path.display()),
            }
        }
    }
    if let Some(n) = last {
        let skip = games.len().saturating_sub(n);
        games.drain(..skip);
    }
    if games.is_empty() {
        bail!("no games to report on");
    }

    let player = match (player, side) {
        (Some(p), _) => Some(p),
        (None, Some(_)) => None,
        (None, None) => Some(
            most_common_player(&games)
                .context("couldn't tell whose games these are: pass --player NAME or --side white|black")?,
        ),
    };
    let side_in = |g: &Game| -> Option<Side> {
        match &player {
            None => side,
            Some(p) => player_side(g, p),
        }
    };

    let mut eng = engine.open()?;
    let show_progress = std::io::stderr().is_terminal();
    let selected: Vec<(&Game, Side)> = games.iter().filter_map(|g| side_in(g).map(|s| (g, s))).collect();
    if selected.is_empty() {
        bail!("none of the games has {} as a player", player.as_deref().unwrap_or("that side"));
    }
    let mut insights = Vec::new();
    for (n, (game, s)) in selected.iter().enumerate() {
        let options =
            ReviewOptions { limits: engine.limits(), multipv: engine.multipv(), side: Some(*s), ..Default::default() };
        let review = review::review_game(eng.as_mut(), game, &options, &mut |done, total| {
            if show_progress {
                eprint!("\rgame {}/{}: position {done}/{total}   ", n + 1, selected.len());
                let _ = std::io::stderr().flush();
            }
        })?;
        insights.push(report::game_insights(game, &review, *s));
    }
    if show_progress {
        eprintln!();
    }
    let r = report::player_report(player, insights);
    if json {
        print_json(&r)
    } else {
        print_report(&r);
        Ok(())
    }
}

struct ProfileArgs {
    player: Option<String>,
    side: Option<Side>,
    seed: Option<u16>,
    seed_source: String,
    opponent_rating: Option<u16>,
    bot: bool,
    load: Option<PathBuf>,
    save: Option<PathBuf>,
}

fn run_profile(
    files: &[PathBuf],
    args: ProfileArgs,
    lessons_dir: &Path,
    maia: &Path,
    json: bool,
    engine: &EngineArgs,
) -> Result<()> {
    use coach_core::profile::{self, SkillProfile};
    let mut games = Vec::new();
    for path in files {
        let text = std::fs::read_to_string(path).with_context(|| format!("reading {}", path.display()))?;
        for (i, g) in Game::all_from_pgn(&text).into_iter().enumerate() {
            match g {
                Ok(g) => games.push(g),
                Err(e) => eprintln!("skipping game {} in {}: {e}", i + 1, path.display()),
            }
        }
    }
    let player = match (args.player, args.side) {
        (Some(p), _) => Some(p),
        (None, Some(_)) => None,
        (None, None) => Some(
            most_common_player(&games)
                .context("couldn't tell whose games these are: pass --player NAME or --side white|black")?,
        ),
    };
    let selected: Vec<(&Game, Side)> = games
        .iter()
        .filter_map(|g| match &player {
            None => args.side.map(|s| (g, s)),
            Some(p) => player_side(g, p).map(|s| (g, s)),
        })
        .collect();
    if selected.is_empty() {
        bail!("none of the games has {} as a player", player.as_deref().unwrap_or("that side"));
    }
    let model = coach_core::HumanModel::load_dir(maia)
        .with_context(|| format!("loading Maia networks from {} (run scripts/fetch-maia.sh)", maia.display()))?;
    if model.is_empty() {
        bail!("no Maia networks in {} (run scripts/fetch-maia.sh)", maia.display());
    }
    let mut prof = match &args.load {
        Some(path) => SkillProfile::from_json(
            &std::fs::read_to_string(path).with_context(|| format!("reading {}", path.display()))?,
        )?,
        None => SkillProfile::new(),
    };
    if let Some(r) = args.seed {
        prof.set_seed(Some(profile::Seed::new(r, args.seed_source.clone())));
    }

    let mut eng = engine.open()?;
    let show_progress = std::io::stderr().is_terminal();
    for (n, (game, s)) in selected.iter().enumerate() {
        let options =
            ReviewOptions { limits: engine.limits(), multipv: engine.multipv(), side: Some(*s), ..Default::default() };
        let review = review::review_game(eng.as_mut(), game, &options, &mut |done, total| {
            if show_progress {
                eprint!("\rgame {}/{}: position {done}/{total}   ", n + 1, selected.len());
                let _ = std::io::stderr().flush();
            }
        })?;
        let opponent = args.opponent_rating.map(|r| (r, args.bot));
        prof.add_game(profile::game_evidence(game, &review.moves, *s, &model, opponent));
    }
    if show_progress {
        eprintln!();
    }
    if let Some(path) = &args.save {
        std::fs::write(path, prof.to_json()).with_context(|| format!("writing {}", path.display()))?;
    }
    let summary = prof.summary();
    let units: Vec<lesson::Unit> = if lessons_dir.is_dir() {
        unit_files(&[lessons_dir.to_path_buf()])?.iter().map(load_unit).collect::<Result<_>>()?
    } else {
        Vec::new()
    };
    let plan = profile::lesson_plan(&summary, &units);
    let challenge = profile::bot_challenge(&prof, &summary);
    let bot = profile::bot_for(challenge.level, &model);
    if json {
        #[derive(Serialize)]
        struct Out<'a> {
            player: Option<&'a str>,
            summary: &'a profile::SkillSummary,
            lesson_plan: &'a [profile::PlannedUnit],
            practice_window: (u16, u16),
            bot: Option<profile::BotSettings>,
            challenge: &'a coach_core::bot::Challenge,
        }
        return print_json(&Out {
            player: player.as_deref(),
            summary: &summary,
            lesson_plan: &plan,
            practice_window: profile::practice_window(&summary),
            bot,
            challenge: &challenge,
        });
    }
    print_profile(player.as_deref(), &summary, &plan, bot.as_ref(), &challenge);
    Ok(())
}

fn print_profile(
    player: Option<&str>,
    s: &coach_core::profile::SkillSummary,
    plan: &[coach_core::profile::PlannedUnit],
    bot: Option<&coach_core::profile::BotSettings>,
    challenge: &coach_core::bot::Challenge,
) {
    use coach_core::profile::{self, BotPlayer};
    println!("Skill profile{}", player.map(|p| format!(" for {p}")).unwrap_or_default());
    println!(
        "  Rating: about {}{} (likely {} to {}), from {} game{} ({} moves){}",
        s.overall.rating,
        if s.overall.at_least { " or more" } else { "" },
        s.overall.low,
        s.overall.high,
        s.games,
        if s.games == 1 { "" } else { "s" },
        s.moves,
        s.seed.as_ref().map(|d| format!(", started from {} ({})", d.rating, d.source)).unwrap_or_default()
    );
    println!("  Judged with: {}", s.band.name());
    if let Some(t) = s.trend {
        println!("  Change over the last 10 games: {t:+}");
    }
    println!("  By area, weakest first:");
    for a in &s.areas {
        let est = a.estimate.as_ref().map(|e| format!("about {} ({}-{})", e.rating, e.low, e.high));
        println!(
            "    {:<26} {:<22} {:<20} {} moves, {:.0}% inaccurate or worse, {} blunder{}",
            a.area.name(),
            a.standing.name(),
            est.unwrap_or_else(|| "-".into()),
            a.moves,
            a.error_rate * 100.0,
            a.blunders,
            if a.blunders == 1 { "" } else { "s" }
        );
    }
    if !plan.is_empty() {
        println!("  Lesson order:");
        for (i, u) in plan.iter().enumerate() {
            let fit = match u.fit {
                profile::Fit::Now => "now",
                profile::Fit::Review => "review",
                profile::Fit::Later => "later",
            };
            println!("    {}. Unit {}: {} ({fit})", i + 1, u.number, u.title);
        }
    }
    let (low, high) = profile::practice_window(s);
    println!("  Practice positions rated {low} to {high}");
    if let Some(b) = bot {
        let how = match &b.player {
            BotPlayer::Human { network, rates } => format!(
                "moves Maia {network} finds likely; blunders on {:.0}% of moves and misses {:.0}% of free chances, like Lichess players at {}",
                rates.blunder * 100.0,
                rates.miss * 100.0,
                b.rating
            ),
            BotPlayer::Stockfish { elo: Some(e) } => format!("Stockfish held to {e}"),
            BotPlayer::Stockfish { elo: None } => "Stockfish at full strength".into(),
        };
        println!("  Bot: plays at {} ({how})", b.rating);
        let mut why = vec![format!("{:+} for a score of a bit under half", challenge.stretch)];
        if challenge.recent_games > 0 {
            why.push(format!(
                "{:+} from {} of {} in recent games against it",
                challenge.nudge, challenge.recent_score, challenge.recent_games
            ));
        }
        if challenge.ease > 0 {
            why.push(format!("-{} after {} losses in a row", challenge.ease, challenge.losing_streak));
        }
        println!("    from your {}: {}", challenge.player, why.join(", "));
    }
}

/// "Maia 1500", or "Maia 1900 + 43% engine" above Maia's range.
fn model_words(p: &coach_core::HumanPick) -> String {
    if p.engine_share > 0.0 {
        format!("Maia {} + {:.0}% engine", p.model_rating, p.engine_share * 100.0)
    } else {
        format!("Maia {}", p.model_rating)
    }
}

fn run_maia_games(white: u16, black: u16, games: usize, seed: u64, max_moves: usize, maia: &Path) -> Result<()> {
    use shakmaty::{Color, KnownOutcome, Outcome, Position};
    let model = coach_core::HumanModel::load_dir(maia)
        .with_context(|| format!("loading Maia networks from {}", maia.display()))?;
    if model.is_empty() {
        bail!("no Maia networks in {} (run scripts/fetch-maia.sh)", maia.display());
    }
    // xorshift64*: small, and the same games for the same seed everywhere.
    let mut state = seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1;
    let mut random = move || {
        state ^= state >> 12;
        state ^= state << 25;
        state ^= state >> 27;
        (state.wrapping_mul(0x2545_F491_4F6C_DD1D) >> 40) as f32 / (1u64 << 24) as f32
    };
    for n in 0..games {
        let mut history = vec![Chess::default()];
        let mut sans = Vec::new();
        while sans.len() < max_moves * 2 {
            let pos = history.last().unwrap().clone();
            if pos.is_game_over() {
                break;
            }
            let level = if pos.turn() == Color::White { white } else { black };
            let probs = model.move_probs(&history, level);
            let mut r = random();
            let mut pick = probs[0].0;
            for (m, p) in &probs {
                if r < *p {
                    pick = *m;
                    break;
                }
                r -= p;
            }
            sans.push(San::from_move(&pos, pick).to_string());
            let mut next = pos;
            next.play_unchecked(pick);
            history.push(next);
        }
        let end = history.last().unwrap();
        let result = match end.outcome() {
            Outcome::Known(KnownOutcome::Decisive { winner: Color::White }) => "1-0",
            Outcome::Known(KnownOutcome::Decisive { winner: Color::Black }) => "0-1",
            Outcome::Known(KnownOutcome::Draw) => "1/2-1/2",
            Outcome::Unknown => "*",
        };
        println!("[Event \"Maia {white} v Maia {black}, game {}\"]", n + 1);
        println!("[White \"Maia {white}\"]\n[Black \"Maia {black}\"]\n[Result \"{result}\"]\n");
        let mut text = String::new();
        for (i, san) in sans.iter().enumerate() {
            if i % 2 == 0 {
                text.push_str(&format!("{}. ", i / 2 + 1));
            }
            text.push_str(san);
            text.push(' ');
        }
        text.push_str(result);
        println!("{text}\n");
    }
    Ok(())
}

#[derive(Copy, Clone, ValueEnum)]
enum FocusArg {
    BlunderCheck,
    Openings,
    Tactics,
    Converting,
    Endgames,
}

impl From<FocusArg> for report::Focus {
    fn from(f: FocusArg) -> report::Focus {
        match f {
            FocusArg::BlunderCheck => report::Focus::BlunderCheck,
            FocusArg::Openings => report::Focus::OpeningPrinciples,
            FocusArg::Tactics => report::Focus::Tactics,
            FocusArg::Converting => report::Focus::Converting,
            FocusArg::Endgames => report::Focus::Endgames,
        }
    }
}

enum Player {
    Bot(Box<coach_core::bot::HumanBot>),
    Maia(u16),
    Engine,
}

impl Player {
    fn parse(
        spec: &str,
        model: &coach_core::HumanModel,
        seed: u64,
        teach: &[report::Focus],
        tilt: Option<f32>,
    ) -> Result<Player> {
        let (kind, level) = spec.split_once(':').unwrap_or((spec, ""));
        let level = || level.parse::<u16>().with_context(|| format!("bad level in {spec:?}"));
        Ok(match kind {
            "bot" => {
                let highest = coach_core::bot::BOT_HIGHEST;
                let mut bot = coach_core::bot::HumanBot::new(level()?, model, seed)
                    .with_context(|| format!("no bot for {spec:?} (it plays up to {highest}; Maia networks loaded?)"))?
                    .with_teaching(coach_core::bot::Teaching { areas: teach.to_vec(), topics: Vec::new() });
                if let Some(t) = tilt.filter(|_| bot.level > coach_core::profile::MAIA_HIGHEST) {
                    bot.tilt = t;
                }
                Player::Bot(Box::new(bot))
            }
            "maia" => Player::Maia(level()?),
            "sf" => Player::Engine,
            _ => bail!("unknown player {spec:?}: use bot:LEVEL, maia:LEVEL or sf"),
        })
    }

    fn name(spec: &str) -> String {
        match spec.split_once(':') {
            Some(("bot", l)) => format!("Bot {l}"),
            Some(("maia", l)) => format!("Maia {l}"),
            _ => "Stockfish".into(),
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn run_bot_games(
    white: &str,
    black: &str,
    games: usize,
    seed: u64,
    max_moves: usize,
    teach: &[report::Focus],
    tilt: Option<f32>,
    maia: &Path,
    engine_args: &EngineArgs,
) -> Result<()> {
    use coach_core::bot::BotMoveKind;
    use shakmaty::{Color, KnownOutcome, Outcome, Position};
    let model = coach_core::HumanModel::load_dir(maia)
        .with_context(|| format!("loading Maia networks from {}", maia.display()))?;
    if model.is_empty() {
        bail!("no Maia networks in {} (run scripts/fetch-maia.sh)", maia.display());
    }
    let mut engine = coach_core::engine::CachedEngine::new(engine_args.open()?);
    let limits = engine_args.limits();
    let mut state = seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1;
    let mut random = move || {
        state ^= state >> 12;
        state ^= state << 25;
        state ^= state >> 27;
        (state.wrapping_mul(0x2545_F491_4F6C_DD1D) >> 40) as f32 / (1u64 << 24) as f32
    };
    let mut kinds: Vec<(String, BotMoveKind, usize)> = Vec::new();
    for n in 0..games {
        let game_seed = seed.wrapping_mul(1000).wrapping_add(n as u64);
        let mut players = [
            Player::parse(white, &model, game_seed.wrapping_mul(2).wrapping_add(1), teach, tilt)?,
            Player::parse(black, &model, game_seed.wrapping_mul(2).wrapping_add(2), teach, tilt)?,
        ];
        engine.clear();
        engine.new_game()?;
        let mut history = vec![Chess::default()];
        let mut last: Option<Move> = None;
        let mut text = String::new();
        let mut ply = 0;
        while ply < max_moves * 2 {
            let pos = history.last().unwrap().clone();
            if pos.is_game_over() || drawn_by_rule(&history) {
                break;
            }
            let side = usize::from(pos.turn() == Color::Black);
            let spec = if side == 0 { white } else { black };
            let (mv, note) = match &mut players[side] {
                Player::Bot(bot) => {
                    let m = bot.choose(&history, last, &mut engine, &model)?;
                    match kinds.iter_mut().find(|k| k.0 == spec && k.1 == m.kind) {
                        Some(k) => k.2 += 1,
                        None => kinds.push((spec.to_string(), m.kind, 1)),
                    }
                    let note = match m.kind {
                        BotMoveKind::Natural | BotMoveKind::Forced => None,
                        k => Some(format!(
                            "{}{}{}",
                            serde_json::to_value(k)?.as_str().unwrap_or_default(),
                            m.concept.map(|c| format!(", {}", serde_json::to_value(c).unwrap().as_str().unwrap_or_default())).unwrap_or_default(),
                            if m.teaches { ", teaches" } else { "" }
                        )),
                    };
                    (coach_core::facts::parse_uci(&pos, &m.uci).context("bot move")?, note)
                }
                Player::Maia(level) => {
                    let probs = model.move_probs(&history, *level);
                    let mut r = random();
                    let mut pick = probs[0].0;
                    for (m, p) in &probs {
                        if r < *p {
                            pick = *m;
                            break;
                        }
                        r -= p;
                    }
                    (pick, None)
                }
                Player::Engine => {
                    let a = engine.analyse(&coach_core::game::fen(&pos), &limits, 1)?;
                    let uci = a.best().and_then(|l| l.pv.first()).context("no engine move")?;
                    (coach_core::facts::parse_uci(&pos, uci).context("engine move")?, None)
                }
            };
            if ply % 2 == 0 {
                text.push_str(&format!("{}. ", ply / 2 + 1));
            }
            text.push_str(&San::from_move(&pos, mv).to_string());
            text.push(' ');
            if let Some(n) = note {
                text.push_str(&format!("{{ {n} }} "));
                if ply % 2 == 0 {
                    text.push_str(&format!("{}... ", ply / 2 + 1));
                }
            }
            let mut next = pos;
            next.play_unchecked(mv);
            history.push(next);
            last = Some(mv);
            ply += 1;
        }
        let end = history.last().unwrap();
        let result = match end.outcome() {
            Outcome::Known(KnownOutcome::Decisive { winner: Color::White }) => "1-0",
            Outcome::Known(KnownOutcome::Decisive { winner: Color::Black }) => "0-1",
            Outcome::Known(KnownOutcome::Draw) => "1/2-1/2",
            Outcome::Unknown if drawn_by_rule(&history) => "1/2-1/2",
            Outcome::Unknown => "*",
        };
        println!("[Event \"{white} v {black}, game {}\"]", n + 1);
        println!("[White \"{}\"]\n[Black \"{}\"]\n[Result \"{result}\"]\n", Player::name(white), Player::name(black));
        text.push_str(result);
        println!("{text}\n");
        std::io::stdout().flush()?;
    }
    for (spec, kind, n) in kinds {
        eprintln!("{spec}: {kind:?} {n}");
    }
    Ok(())
}

/// A draw the players can claim: the same position a third time, or 50
/// moves each without a capture or pawn move.
fn drawn_by_rule(history: &[Chess]) -> bool {
    let Some(last) = history.last() else { return false };
    if shakmaty::Position::halfmoves(last) >= 100 {
        return true;
    }
    let key = |p: &Chess| {
        let f = coach_core::game::fen(p);
        f.rsplitn(3, ' ').nth(2).unwrap_or_default().to_string()
    };
    let now = key(last);
    history.iter().filter(|p| key(p) == now).count() >= 3
}

fn run_mistake_rates(
    paths: &[PathBuf],
    by_rating: bool,
    likely: Option<(u16, PathBuf)>,
    json: bool,
    engine_args: &EngineArgs,
) -> Result<()> {
    use coach_core::bot::{RateTally, chances, mated_chances};
    use shakmaty::{Color, Position};
    let mut engine = engine_args.open()?;
    let limits = engine_args.limits();
    let model = match &likely {
        Some((_, dir)) => Some(coach_core::HumanModel::load_dir(dir).with_context(|| format!("loading {}", dir.display()))?),
        None => None,
    };
    // Per group: the tally, moves checked against Maia, and how many of them
    // it gave under 2%.
    let mut groups: Vec<(String, RateTally, u32, u32)> = Vec::new();
    let mut add = |key: String, t: RateTally, checked: u32, rare: u32| match groups.iter_mut().find(|g| g.0 == key) {
        Some(g) => {
            g.1.merge(&t);
            g.2 += checked;
            g.3 += rare;
        }
        None => groups.push((key, t, checked, rare)),
    };
    for path in paths {
        let text = std::fs::read_to_string(path).with_context(|| format!("reading {}", path.display()))?;
        for game in Game::all_from_pgn(&text).into_iter().flatten() {
            if game.moves.len() < 10 {
                continue;
            }
            engine.new_game()?;
            let positions = game.positions();
            let white_chances = |pos: &Chess, engine: &mut Box<dyn Engine>| -> Result<f32> {
                if pos.is_checkmate() {
                    let mated = mated_chances();
                    return Ok(if pos.turn() == Color::White { mated } else { -mated });
                }
                if pos.is_game_over() {
                    return Ok(0.0);
                }
                let a = engine.analyse(&coach_core::game::fen(pos), &limits, 1)?;
                let c = a.best().map_or(0.0, |l| chances(l.score));
                Ok(if pos.turn() == Color::White { c } else { -c })
            };
            let start = white_chances(&positions[0], &mut engine)?;
            let mut after = Vec::new();
            for pos in &positions[1..] {
                after.push(white_chances(pos, &mut engine)?);
            }
            for color in [Color::White, Color::Black] {
                let key = if by_rating {
                    match game.headers.elo(color) {
                        Some(e) => {
                            let lo = e / 200 * 200;
                            format!("{lo}-{}", lo + 199)
                        }
                        None => continue,
                    }
                } else {
                    game.headers.player(color).unwrap_or("?").to_string()
                };
                let mut t = RateTally::default();
                t.add_game(start, &after, color == Color::White, positions[0].turn() == Color::White);
                let (mut checked, mut rare) = (0, 0);
                if let (Some(model), Some((network, _))) = (&model, &likely) {
                    for (i, mv) in game.moves.iter().enumerate() {
                        if positions[i].turn() != color || positions[i].legal_moves().len() < 2 {
                            continue;
                        }
                        let probs = model.move_probs(&positions[..=i], *network);
                        let p = probs.iter().find(|(m, _)| m == mv).map_or(0.0, |(_, p)| *p);
                        checked += 1;
                        if p < 0.02 {
                            rare += 1;
                        }
                    }
                }
                add(key, t, checked, rare);
            }
        }
    }
    groups.sort_by(|a, b| a.0.cmp(&b.0));
    let rare_share = |checked: u32, rare: u32| if checked == 0 { None } else { Some(rare as f32 / checked as f32) };
    if json {
        let out: Vec<serde_json::Value> = groups
            .iter()
            .map(|(k, t, c, r)| {
                serde_json::json!({ "group": k, "tally": t, "rates": t.rates(), "rare_moves": rare_share(*c, *r) })
            })
            .collect();
        println!("{}", serde_json::to_string_pretty(&out)?);
        return Ok(());
    }
    println!(
        "{:<16} {:>6} {:>7} {:>9} {:>9} {:>9} {:>7} {:>9} {:>8} {:>7} {:>7}",
        "group", "games", "moves", "blunder", "mistake", "inaccur", "loss", "blun/game", "chances", "missed", "rare"
    );
    for (k, t, c, rr) in &groups {
        let r = t.rates();
        println!(
            "{:<16} {:>6} {:>7} {:>8.1}% {:>8.1}% {:>8.1}% {:>7.4} {:>9.2} {:>8} {:>6.0}% {:>7}",
            k,
            t.games,
            t.moves,
            r.blunder * 100.0,
            r.mistake * 100.0,
            t.inaccuracy_rate() * 100.0,
            t.mean_loss(),
            t.blunders_per_game(),
            t.chances,
            r.miss * 100.0,
            rare_share(*c, *rr).map_or("-".into(), |s| format!("{:.1}%", s * 100.0))
        );
    }
    Ok(())
}

/// The name that appears (as White or Black) in the most games, if it's in
/// more than one game or there is only one game with a single named player.
fn most_common_player(games: &[Game]) -> Option<String> {
    let mut counts: Vec<(String, usize)> = Vec::new();
    for g in games {
        for name in [&g.headers.white, &g.headers.black].into_iter().flatten() {
            if name.is_empty() || name == "?" {
                continue;
            }
            match counts.iter_mut().find(|(n, _)| n.eq_ignore_ascii_case(name)) {
                Some((_, c)) => *c += 1,
                None => counts.push((name.clone(), 1)),
            }
        }
    }
    counts.sort_by_key(|c| std::cmp::Reverse(c.1));
    match counts.as_slice() {
        [(name, c), rest @ ..] if *c > 1 && rest.first().is_none_or(|(_, d)| d < c) => Some(name.clone()),
        _ => None,
    }
}

fn games(n: usize) -> String {
    if n == 1 { "1 game".into() } else { format!("{n} games") }
}

fn print_report(r: &PlayerReport) {
    let who = r.player.as_deref().unwrap_or("the chosen side");
    println!(
        "Report for {who}: {} ({} won, {} drawn, {} lost), average accuracy {:.0}%",
        games(r.games),
        r.wins,
        r.draws,
        r.losses,
        r.accuracy
    );
    println!();
    let focus: Vec<&str> = r.focus.iter().map(|f| f.name()).collect();
    println!("Suggested order for lessons: {}", focus.join(", "));

    println!();
    println!("Mistakes by kind (opening / middlegame / endgame):");
    if r.misses.is_empty() {
        println!("  none");
    }
    for t in &r.misses {
        println!(
            "  {:<22} {:>3}   ({} / {} / {}), {} of them blunders",
            t.kind.name(),
            t.total(),
            t.opening,
            t.middlegame,
            t.endgame,
            t.blunders
        );
    }

    let o = &r.opening;
    if o.games > 0 {
        println!();
        println!("Openings ({}, {} reached move 10):", games(o.games), o.full_games);
        if o.full_games > 0 {
            println!("  minor pieces out by move 10: {:.1} of 4 on average", o.avg_minor_pieces_developed);
            println!("  castled by move 10: {:.0}% of games", o.castled_by_10 * 100.0);
            println!("  queen moves in the first 10: {:.1} on average", o.avg_queen_moves);
        }
        if o.games_past_15 > 0 {
            println!(
                "  material after move 15: {:+.1} on average, down 2 or more in {}",
                o.avg_material_after_15,
                games(o.down_after_15)
            );
        }
    }

    let d = &r.decided;
    if d.games > 0 {
        println!();
        println!(
            "Decided games: {} (around move {:.0} on average); {} turned on your own mistake",
            d.games, d.avg_move, d.by_own_error
        );
        println!("  decided in the opening {}, middlegame {}, endgame {}", d.in_opening, d.in_middlegame, d.in_endgame);
    }

    let e = &r.endgames;
    let bucket = |name: &str, b: &report::EndgameBucket| {
        if b.games > 0 {
            println!("  {name:<6} {}: {} won, {} drawn, {} lost", games(b.games), b.wins, b.draws, b.losses);
        }
    };
    if e.up.games + e.even.games + e.down.games > 0 {
        println!();
        println!("Endgames, by material going in:");
        bucket("up", &e.up);
        bucket("even", &e.even);
        bucket("down", &e.down);
    }

    let c = &r.conversion;
    if c.wins > 0 {
        println!();
        print!("Finishing won games: {:.0} moves on average from clearly winning to the end", c.avg_moves_to_finish);
        if c.mates_measured > 0 {
            print!(", {:.1} moves slower than the fastest mate", c.avg_extra_mate_moves);
        }
        println!();
    }

    println!();
    println!("Games:");
    for g in &r.per_game {
        let names = format!("{} vs {}", g.white.as_deref().unwrap_or("?"), g.black.as_deref().unwrap_or("?"));
        let outcome = match g.outcome {
            report::Outcome::Win => "won",
            report::Outcome::Loss => "lost",
            report::Outcome::Draw => "drew",
            report::Outcome::Unknown => "unfinished",
        };
        let decided = g.decisive.as_ref().map_or(String::new(), |d| {
            let why = d.miss.filter(|_| d.verdict.is_error()).map_or(String::new(), |m| format!(", {}", m.name()));
            format!(", decided at {}{}", d.label, why)
        });
        println!("  {names}: {outcome}, accuracy {:.0}%{decided}", g.accuracy);
    }
}

/// A position to score and where it came from.
struct Source {
    label: String,
    position: Chess,
    rating: Option<u16>,
    themes: Vec<String>,
    pitfall: Option<practice::Pitfall>,
}

#[derive(Serialize)]
struct PracticeOutput<'a> {
    source: &'a str,
    #[serde(skip_serializing_if = "Option::is_none")]
    source_rating: Option<u16>,
    #[serde(skip_serializing_if = "<[String]>::is_empty")]
    themes: &'a [String],
    #[serde(flatten)]
    position: &'a practice::PracticePosition,
}

#[allow(clippy::too_many_arguments)]
fn run_practice(
    fens: Vec<String>,
    file: Option<PathBuf>,
    pgn: Option<PathBuf>,
    player: Option<String>,
    side: Option<Side>,
    limit: Option<usize>,
    json: bool,
    engine: &EngineArgs,
) -> Result<()> {
    let mut sources = Vec::new();
    for f in fens {
        sources.push(Source { position: parse_fen(&f)?, label: f, rating: None, themes: Vec::new(), pitfall: None });
    }
    if let Some(path) = &file {
        let text = std::fs::read_to_string(path).with_context(|| format!("reading {}", path.display()))?;
        for (n, line) in text.lines().enumerate() {
            let line = line.trim();
            if line.is_empty() || line.starts_with('#') || line.starts_with("PuzzleId") {
                continue;
            }
            if line.contains(',') {
                match practice::parse_lichess_puzzle(line) {
                    Some(p) => sources.push(Source {
                        label: format!("lichess puzzle {}", p.id),
                        position: p.position,
                        rating: p.rating,
                        themes: p.themes,
                        pitfall: None,
                    }),
                    None => eprintln!("skipping line {} of {}: not a puzzle row", n + 1, path.display()),
                }
            } else {
                match parse_fen(line) {
                    Ok(p) => sources.push(Source {
                        label: line.to_owned(),
                        position: p,
                        rating: None,
                        themes: Vec::new(),
                        pitfall: None,
                    }),
                    Err(e) => eprintln!("skipping line {} of {}: {e:#}", n + 1, path.display()),
                }
            }
        }
    }

    let mut eng = engine.open()?;
    let multipv = engine.multipv().max(4);
    let limits = engine.limits();

    if let Some(path) = &pgn {
        let text = std::fs::read_to_string(path).with_context(|| format!("reading {}", path.display()))?;
        let games: Vec<Game> = Game::all_from_pgn(&text).into_iter().filter_map(|g| g.ok()).collect();
        let player = match (player, side) {
            (Some(p), _) => Some(p),
            (None, Some(_)) => None,
            (None, None) => Some(
                most_common_player(&games).context("pass --player NAME or --side white|black with --pgn")?,
            ),
        };
        for game in &games {
            let s = match &player {
                None => side,
                Some(p) => player_side(game, p),
            };
            let Some(s) = s else { continue };
            let options = ReviewOptions { limits: limits.clone(), multipv: engine.multipv(), side: Some(s), ..Default::default() };
            let review = review::review_game(eng.as_mut(), game, &options, &mut |_, _| {})?;
            let positions = game.positions();
            for &i in &review.key_moments {
                let m = &review.moves[i];
                sources.push(Source {
                    label: format!(
                        "{} vs {}, before {}",
                        game.headers.white.as_deref().unwrap_or("?"),
                        game.headers.black.as_deref().unwrap_or("?"),
                        m.label()
                    ),
                    position: positions[i].clone(),
                    rating: None,
                    themes: Vec::new(),
                    pitfall: Some(practice::Pitfall { played: m.played.san.clone(), loss: m.win_chance_loss }),
                });
            }
        }
    }
    if let Some(n) = limit {
        sources.truncate(n);
    }
    if sources.is_empty() {
        bail!("no positions: pass --fen, --file or --pgn");
    }

    let mut kept = 0;
    for src in &sources {
        let a = eng.analyse(&coach_core::game::fen(&src.position), &limits, multipv)?;
        let scored = match &src.pitfall {
            Some(pf) => practice::score_mistake(&src.position, &a, pf.clone()),
            None => practice::score_position(&src.position, &a),
        };
        let Some(p) = scored else {
            if !json {
                println!("{}: not a practice position (nothing to play for)\n", src.label);
            }
            continue;
        };
        kept += 1;
        if json {
            let out = PracticeOutput {
                source: &src.label,
                source_rating: src.rating,
                themes: &src.themes,
                position: &p,
            };
            println!("{}", serde_json::to_string(&out)?);
        } else {
            print_practice(src, &p);
        }
    }
    if !json {
        println!("{kept} of {} positions are worth practising.", sources.len());
    }
    Ok(())
}

fn print_practice(src: &Source, p: &practice::PracticePosition) {
    println!("{}", src.label);
    if src.label != p.fen {
        println!("  {}", p.fen);
    }
    let rated = src.rating.map_or(String::new(), |r| format!(" (source rating {r})"));
    println!(
        "  {} to move. {} for {} moves, about {} level{rated}",
        p.side.name(),
        p.tier.name(),
        p.length,
        p.rating_estimate
    );
    let payoff = match p.payoff {
        practice::Payoff::Mate { plies } => format!("mate in {}", plies.div_ceil(2)),
        practice::Payoff::Material { pawns, .. } => format!("wins {pawns} pawns' worth"),
        practice::Payoff::Convert => "a won endgame to finish".into(),
        practice::Payoff::Positional if p.chance >= 0.6 => "keeps a lasting edge".into(),
        practice::Payoff::Positional => "holds the position".into(),
    };
    println!("  Best: {} ({payoff}): {}", p.best, p.best_line.join(" "));
    if p.good_moves.len() > 1 {
        println!("  Also good: {}", p.good_moves[1..].join(", "));
    }
    if let Some(pf) = &p.pitfall {
        println!("  In the game: {} lost {:.0}% winning chances", pf.played, pf.loss * 100.0);
    }
    if !src.themes.is_empty() {
        println!("  Themes: {}", src.themes.join(", "));
    }
    println!();
}

/// Unit files from the paths given: files as they are, folders' .toml files
/// in name order.
fn unit_files(paths: &[PathBuf]) -> Result<Vec<PathBuf>> {
    let mut files = Vec::new();
    for p in paths {
        if p.is_dir() {
            let mut found: Vec<PathBuf> = std::fs::read_dir(p)
                .with_context(|| format!("reading {}", p.display()))?
                .filter_map(|e| e.ok().map(|e| e.path()))
                .filter(|f| f.extension().is_some_and(|x| x == "toml"))
                .collect();
            found.sort();
            files.extend(found);
        } else {
            files.push(p.clone());
        }
    }
    if files.is_empty() {
        bail!("no unit files found");
    }
    Ok(files)
}

fn load_unit(file: &PathBuf) -> Result<lesson::Unit> {
    let text =
        std::fs::read_to_string(file).with_context(|| format!("reading {}", file.display()))?;
    lesson::Unit::from_toml(&text).with_context(|| format!("in {}", file.display()))
}

fn run_lessons_check(
    paths: &[PathBuf],
    no_engine: bool,
    verbose: bool,
    json: bool,
    engine: &EngineArgs,
) -> Result<()> {
    let files = unit_files(paths)?;
    let options = lesson::CheckOptions {
        limits: engine.limits_or(18),
        multipv: engine.multipv.unwrap_or(5),
    };
    let mut eng = if no_engine {
        None
    } else {
        Some(engine.open()?)
    };
    let show_progress = std::io::stderr().is_terminal() && !json;
    let mut reports = Vec::new();
    let mut errors = 0;
    let mut warnings = 0;
    for file in &files {
        let unit = match load_unit(file) {
            Ok(u) => u,
            Err(e) => {
                eprintln!("error: {e:#}");
                errors += 1;
                continue;
            }
        };
        let report = match eng.as_mut() {
            Some(eng) => {
                let report =
                    lesson::check_unit(&unit, eng.as_mut(), &options, &mut |done, total| {
                        if show_progress {
                            eprint!("\r{}: checking position {done}/{total}", unit.id);
                            let _ = std::io::stderr().flush();
                        }
                    })?;
                if show_progress {
                    eprintln!();
                }
                report
            }
            None => lesson::CheckReport {
                unit: unit.id.clone(),
                engine: "none".into(),
                lessons: unit.lessons.len(),
                positions: Vec::new(),
                issues: lesson::check_structure(&unit),
            },
        };
        errors += report.errors();
        warnings += report.warnings();
        if !json {
            print_lesson_report(&file.display().to_string(), &report, verbose);
        }
        reports.push(report);
    }
    if json {
        print_json(&reports)?;
    } else {
        println!(
            "{} unit(s): {errors} error(s), {warnings} warning(s)",
            files.len()
        );
    }
    if errors > 0 {
        bail!("{errors} error(s) in the lessons");
    }
    Ok(())
}

fn print_lesson_report(file: &str, r: &lesson::CheckReport, verbose: bool) {
    let verdict = if r.passed() { "passed" } else { "FAILED" };
    println!(
        "{file} ({}): {verdict}. {} lessons, {} positions checked with {}; {} error(s), {} warning(s)",
        r.unit,
        r.lessons,
        r.positions.len(),
        r.engine,
        r.errors(),
        r.warnings()
    );
    for issue in &r.issues {
        println!("  {issue}");
    }
    if verbose {
        for p in &r.positions {
            println!(
                "  [{} step {}] {}  eval {}  best: {}",
                p.lesson,
                p.step,
                p.kind,
                p.eval.display(),
                p.best_line.join(" ")
            );
            if !p.good_moves.is_empty() {
                println!("      good moves: {}", p.good_moves.join(", "));
            }
            for m in &p.moves {
                let tag = if m.accepted { "answer" } else { "wrong " };
                let miss = m
                    .miss
                    .map(|k| format!(", {}", k.name()))
                    .unwrap_or_default();
                let mate = m.mate.map(|n| format!(", mate in {n}")).unwrap_or_default();
                println!(
                    "      {tag} {:<7} loses {:>3.0}%  {}{miss}{mate}  then: {}",
                    m.san,
                    m.loss * 100.0,
                    m.verdict.name(),
                    m.refutation.join(" ")
                );
            }
        }
    }
}

fn run_lessons_show(file: &PathBuf, only: Option<&str>, notation: bool) -> Result<()> {
    let unit = load_unit(file)?;
    println!(
        "Unit {}: {} ({} to {})",
        unit.number, unit.title, unit.level[0], unit.level[1]
    );
    println!("{}\n", unit.summary.trim());
    let mut shown = 0;
    for (n, l) in unit.lessons.iter().enumerate() {
        if only.is_some_and(|id| id != l.id) {
            continue;
        }
        shown += 1;
        println!("{}.{} {}  [{}]", unit.number, n + 1, l.title, l.id);
        println!("Key idea: {}\n", l.key_idea.trim());
        for (i, step) in l.steps.iter().enumerate() {
            match step {
                lesson::Step::Explain(e) => {
                    println!("  {}. Explain", i + 1);
                    print_wrapped(e.text.shown(notation), "     ");
                    if let Some(fen) = &e.fen {
                        println!("     Board: {fen}");
                    }
                }
                lesson::Step::Example(e) => {
                    println!("  {}. Example", i + 1);
                    print_wrapped(e.text.shown(notation), "     ");
                    println!("     Board: {}", e.fen);
                    for m in &e.moves {
                        println!("       {}  {}", m.san, m.note.as_ref().map_or("", |n| n.shown(notation)));
                    }
                }
                lesson::Step::YourMove(y) => {
                    println!("  {}. Your move", i + 1);
                    print_wrapped(y.prompt.shown(notation), "     ");
                    println!("     Board: {}", y.fen);
                    if !y.lead_in.is_empty() {
                        println!("     First: {}", y.lead_in.join(" "));
                    }
                    if let Some(h) = &y.hint {
                        println!("     Hint: {}", h.shown(notation).trim());
                    }
                    if let Some(s) = y.mate_slack {
                        println!("     Mate: within {s} move(s) of the fastest");
                    }
                    for a in &y.answers {
                        println!("     + {}: {}", a.mv, a.feedback.shown(notation).trim());
                    }
                    for w in &y.wrong {
                        println!("     - {}: {}", w.mv, w.feedback.shown(notation).trim());
                    }
                }
                lesson::Step::PlayOut(p) => {
                    println!(
                        "  {}. Play it out ({} moves, goal {:?})",
                        i + 1,
                        p.moves,
                        p.goal
                    );
                    print_wrapped(p.prompt.shown(notation), "     ");
                    println!("     Board: {}", p.fen);
                }
                lesson::Step::ReadMove(r) => {
                    println!("  {}. Read the move: {}", i + 1, r.mv);
                    print_wrapped(&r.prompt, "     ");
                    println!("     Board: {}", r.fen);
                    if !r.lead_in.is_empty() {
                        println!("     First: {}", r.lead_in.join(" "));
                    }
                    if let Some(h) = &r.hint {
                        println!("     Hint: {}", h.trim());
                    }
                    println!("     + {}", r.feedback.trim());
                }
            }
            println!();
        }
    }
    if shown == 0 {
        bail!("no lesson {} in {}", only.unwrap_or("?"), file.display());
    }
    Ok(())
}

fn print_wrapped(text: &str, indent: &str) {
    for para in text.trim().split("\n\n") {
        let mut line = String::new();
        for word in para.split_whitespace() {
            if !line.is_empty() && line.len() + word.len() + 1 > 76 {
                println!("{indent}{line}");
                line.clear();
            }
            if !line.is_empty() {
                line.push(' ');
            }
            line.push_str(word);
        }
        if !line.is_empty() {
            println!("{indent}{line}");
        }
    }
}

fn parse_fen(s: &str) -> Result<Chess> {
    s.parse::<Fen>().context("bad FEN")?.into_position(CastlingMode::Standard).context("illegal position")
}

fn player_side(game: &Game, name: &str) -> Option<Side> {
    let is = |n: &Option<String>| n.as_deref().is_some_and(|n| n.eq_ignore_ascii_case(name));
    if is(&game.headers.white) {
        Some(Side::White)
    } else if is(&game.headers.black) {
        Some(Side::Black)
    } else {
        None
    }
}

fn print_model_prompts(
    review: &GameReview,
    explained: &[(usize, Explanation)],
    level: impl Fn(Side) -> Option<u16>,
    you: Option<Side>,
) {
    let mut last_instructions = String::new();
    for (i, _) in explained {
        let m = &review.moves[*i];
        let request = ExplainRequest::from_judgement(m, level(you.unwrap_or(m.mover))).for_player(you);
        let mp = coach_core::model_prompt(&request);
        println!();
        if mp.instructions != last_instructions {
            println!("=== Model instructions ===\n{}\n", mp.instructions);
            last_instructions = mp.instructions.clone();
        }
        println!("=== Model prompt for move {} ({}) ===\n{}", m.move_number, m.played.san, mp.prompt.trim_end());
        // A model that only repeats what it is told must pass the checker.
        for line in mp.prompt.lines() {
            let said = line.trim_start_matches(|c: char| c.is_ascii_digit() || c == '.' || c == '-').trim();
            let problems = coach_core::check_plain(&request, said);
            if !problems.is_empty() {
                println!("  [check: {}: {}]", said, problems.join("; "));
            }
        }
    }
}

/// The index into `review.moves` of a move named like "12" (White's 12th
/// move) or "12..." (Black's).
fn move_index(review: &GameReview, name: &str) -> Result<usize> {
    let name = name.trim();
    let (number, side) = match name.strip_suffix("...") {
        Some(n) => (n, Side::Black),
        None => (name.trim_end_matches('.'), Side::White),
    };
    let number: u32 = number
        .parse()
        .with_context(|| format!("{name}: name a move like 12 or 12..."))?;
    review
        .moves
        .iter()
        .position(|m| m.move_number == number && m.mover == side)
        .with_context(|| format!("{name}: no such move in this game's review"))
}

fn explain(m: &MoveJudgement, level: Option<u16>, you: Option<Side>) -> Result<Explanation> {
    let request = ExplainRequest::from_judgement(m, level).for_player(you);
    let mut e = TemplateExplainer.explain(&request)?;
    // The templates must pass the same check a model's words get.
    let problems = coach_core::check_plain(&request, &e.text);
    if !problems.is_empty() {
        e.text.push_str(&format!("  [check: {}]", problems.join("; ")));
    }
    Ok(e)
}

fn parse_move(pos: &Chess, s: &str) -> Result<Move> {
    if let Ok(m) = s.parse::<San>().map_err(|_| ()).and_then(|san| san.to_move(pos).map_err(|_| ())) {
        return Ok(m);
    }
    if let Ok(m) = s.parse::<UciMove>().map_err(|_| ()).and_then(|u| u.to_move(pos).map_err(|_| ())) {
        return Ok(m);
    }
    bail!("{s} is not a legal move in this position")
}

#[derive(Serialize)]
struct ReviewOutput<'a> {
    review: &'a GameReview,
    /// (index into review.moves, explanation)
    explanations: &'a [(usize, Explanation)],
}

#[derive(Serialize)]
struct JudgeOutput<'a> {
    judgement: &'a MoveJudgement,
    explanation: &'a Explanation,
}

fn print_json<T: Serialize>(value: &T) -> Result<()> {
    let mut out = std::io::stdout().lock();
    serde_json::to_writer_pretty(&mut out, value)?;
    writeln!(out)?;
    Ok(())
}

fn print_review(r: &GameReview, explained: &[(usize, Explanation)]) {
    let h = &r.headers;
    let player = |name: &Option<String>, elo: Option<u16>| {
        let name = name.clone().unwrap_or_else(|| "?".into());
        match elo {
            Some(e) => format!("{name} ({e})"),
            None => name,
        }
    };
    println!(
        "{} vs {}   {}",
        player(&h.white, h.white_elo),
        player(&h.black, h.black_elo),
        h.result.as_deref().unwrap_or("*")
    );
    if let Some(event) = h.event.as_deref().filter(|e| !e.is_empty() && *e != "?") {
        println!("{event}{}", h.date.as_deref().map(|d| format!(", {d}")).unwrap_or_default());
    }
    if let Some(o) = &r.opening {
        println!("Opening: {} {} (by move {})", o.eco, o.name, o.ply.div_ceil(2));
    }
    let depth = match (&r.options.limits.depth, &r.options.limits.movetime) {
        (Some(d), _) => format!("depth {d}"),
        (_, Some(t)) => format!("{} ms per position", t.as_millis()),
        _ => String::new(),
    };
    let deepened = r
        .options
        .deepen
        .as_ref()
        .and_then(|d| d.depth)
        .map(|d| format!(", key moments at depth {d}"))
        .unwrap_or_default();
    println!("Engine: {}, {depth}{deepened}\n", r.engine);

    let summary = |s: &SideSummary| {
        format!(
            "{:>5.1}% accuracy, {} inaccurac{}, {} mistake{}, {} blunder{}",
            s.accuracy,
            s.inaccuracies,
            if s.inaccuracies == 1 { "y" } else { "ies" },
            s.mistakes,
            if s.mistakes == 1 { "" } else { "s" },
            s.blunders,
            if s.blunders == 1 { "" } else { "s" },
        )
    };
    for side in [Side::White, Side::Black] {
        if r.options.side.is_none_or(|s| s == side) {
            println!("{:<6} {}", side.name(), summary(r.summary(side)));
        }
    }

    let find = |i: usize| explained.iter().find(|(j, _)| *j == i).map(|(_, e)| e);
    println!("\nKey moments");
    if r.key_moments.is_empty() {
        println!("  None: no inaccuracies, mistakes or blunders at this depth.");
    }
    for (n, &i) in r.key_moments.iter().enumerate() {
        println!();
        print!("{:>2}. ", n + 1);
        print_moment(&r.moves[i], find(i));
    }
    if !r.great_moves.is_empty() {
        println!("\nGood finds");
        for &i in &r.great_moves {
            println!();
            print!("  * ");
            print_moment(&r.moves[i], find(i));
        }
    }
}

fn print_moment(m: &MoveJudgement, explanation: Option<&Explanation>) {
    let miss = m.miss.map(|k| format!(", {}", k.name())).unwrap_or_default();
    println!("{}{}  {}{miss}", m.label(), m.verdict.symbol(), m.verdict.name());
    println!(
        "    Eval for {}: {} before, {} after (winning chances {:.0}% to {:.0}%)",
        m.mover.name(),
        show(m.eval_before),
        show(m.eval_after),
        m.win_chance_before * 100.0,
        m.win_chance_after * 100.0
    );
    if let Some(best) = &m.best
        && best.uci != m.played.uci
    {
        println!("    Better: {}   line: {}", best.san, m.best_line.join(" "));
    }
    if let Some(s) = &m.best_story
        && m.best.is_some()
        && s.value() != 0
    {
        println!("    ...which comes to: {}", outcome_line(s));
    }
    if !m.refutation.is_empty() && m.verdict.is_error() {
        println!("    What happens after {}: {}", m.played.san, m.refutation.join(" "));
        if let Some(s) = &m.played_story {
            println!("    ...which comes to: {}", outcome_line(s));
        }
    }
    if m.stake >= 100 {
        let allows = m.played_story.as_ref().is_some_and(|s| s.value() == -100);
        println!("    {}", if allows { "Allows checkmate" } else { "Misses a checkmate" });
    } else if m.stake > 0 {
        println!("    Gives away: {} compared with the better move", stake_words(m.stake));
    }
    if !m.game_next.is_empty() && m.verdict.is_error() {
        let punished = match m.punished_in_game {
            Some(true) => " (took advantage)",
            Some(false) => " (didn't take advantage)",
            None => "",
        };
        println!("    In the game: {}{punished}", m.game_next.join(" "));
    }
    if let Some(h) = &m.human {
        let approx = if h.pick.approximate { ", approximated" } else { "" };
        let mut parts = vec![format!("played by {:.0}%", h.played_chance * 100.0)];
        if let Some(f) = h.find_chance {
            parts.push(format!("better move found by {:.0}%", f * 100.0));
        }
        if let Some(p) = h.punish_chance {
            match &h.opponent {
                Some(o) => parts.push(format!("punished by {:.0}% (opponents rated ~{}, {})", p * 100.0, o.level, model_words(o))),
                None => parts.push(format!("punished by {:.0}%", p * 100.0)),
            }
        }
        println!("    Players rated ~{} ({}{approx}): {}", h.pick.level, model_words(&h.pick), parts.join(", "));
        if let Some(l) = &h.likely_line {
            println!("    Likely at that level: {}  ...{}", l.san.join(" "), outcome_line(l));
        }
    }
    for f in &m.facts {
        println!("    - {}", describe(f));
    }
    // Ideas are worded from the mover's side ("your" = whoever moved).
    let phrase = |i: &coach_core::MoveIdea| i.phrase(true, coach_core::ideas::VerbForm::Base);
    if let Some(i) = &m.played_idea {
        println!("    Idea of the move: {}", phrase(i));
    }
    let best_idea = m.best.as_ref().and_then(|b| m.candidates.iter().find(|c| c.uci == b.uci)).and_then(|c| c.idea.as_ref());
    if let Some(i) = best_idea {
        println!("    Idea of the better move: {}", phrase(i));
    }
    if let Some(e) = explanation {
        println!("    Coach: {}", e.text);
        if let Some(tip) = &e.tip {
            println!("    Tip: {tip}");
        }
    }
}

/// What a line comes to, from the mover's side, for the text report.
fn outcome_line(s: &coach_core::LineStory) -> String {
    let (me, them) = (s.side.name(), s.side.other().name());
    let words = coach_core::story::outcome_words(s)
        .replace("{you} win ", &format!("{me} wins "))
        .replace("{you} lose ", &format!("{me} loses "))
        .replace("and come out", "and comes out")
        .replace("{they} checkmate {you_obj}", &format!("{them} checkmates {me}"))
        .replace("{you} checkmate {them}", &format!("{me} checkmates {them}"));
    let end = match s.end {
        coach_core::LineEnd::Unfinished => " (line not finished)",
        _ => "",
    };
    format!("{words}{end}")
}

fn stake_words(stake: i32) -> String {
    coach_core::explain::material(stake)
}

fn show(s: Score) -> String {
    match s {
        Score::Mate(0) => "checkmate".into(),
        Score::Mate(n) if n > 0 => format!("mate in {n}"),
        Score::Mate(n) => format!("mated in {}", -n),
        Score::Cp(_) => s.display(),
    }
}

/// One line per fact, close to the data, for checking what the explainer was given.
fn describe(f: &Fact) -> String {
    match f {
        Fact::AllowsMate { mate_in, first_move } => format!("allows mate in {mate_in}, starting {first_move}"),
        Fact::MissedMate { mate_in, line } => {
            format!("missed mate in {mate_in}: {}", line.join(" "))
        }
        Fact::ForcesMate { mate_in, line } => {
            format!("forces mate in {mate_in}: {}", line.join(" "))
        }
        Fact::HangingPiece { piece, defended, captured_by, reply, already_attacked, .. } => format!(
            "{} on {} can be taken by {} ({}){}{}",
            piece.piece.name(),
            piece.square,
            captured_by.name(),
            reply,
            if *defended { ", defended but worth more than the attacker" } else { ", undefended" },
            if *already_attacked { ", it was already attacked" } else { "" }
        ),
        Fact::AllowsFork { attacker, targets, reply } => format!(
            "allows a fork: {} {} hits {}",
            attacker.piece.name(),
            reply,
            targets.iter().map(|t| format!("{} {}", t.piece.name(), t.square)).collect::<Vec<_>>().join(", ")
        ),
        Fact::MissedFork { attacker, targets, best_move } => format!(
            "missed a fork: {} {} hits {}",
            attacker.piece.name(),
            best_move,
            targets.iter().map(|t| format!("{} {}", t.piece.name(), t.square)).collect::<Vec<_>>().join(", ")
        ),
        Fact::LosesMaterial { pawns, line, .. } => {
            format!("loses {pawns} (pawn units): {}", line.join(" "))
        }
        Fact::MissedMaterial { pawns, line, recapture, .. } => {
            format!("best move {} {pawns}: {}", if *recapture { "takes back" } else { "wins" }, line.join(" "))
        }
        Fact::WinsMaterial { pawns, line, .. } => format!("wins {pawns}: {}", line.join(" ")),
        Fact::OnlyMove { best_move, second_best, found } => format!(
            "only move: {best_move} (next best {second_best} is much worse){}",
            if *found { ", found it" } else { "" }
        ),
        Fact::AlternativeFails { alternative, line, loses_pawns, allows_mate_in, win_chance_drop } => format!(
            "{alternative} instead fails: {} ({}{:.0}% winning chances)",
            line.join(" "),
            match (allows_mate_in, loses_pawns) {
                (Some(n), _) => format!("mate in {n}, "),
                (None, p) if *p > 0 => format!("loses {p}, "),
                _ => String::new(),
            },
            -win_chance_drop * 100.0
        ),
    }
}
