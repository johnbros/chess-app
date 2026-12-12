//! `coach`: review a chess game from a PGN file, or judge one move.

use std::io::{IsTerminal, Write};
use std::path::PathBuf;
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
use coach_core::review::{self, GameReview, MoveJudgement, ReviewOptions, SideSummary};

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
        /// Print the full review as JSON instead of text.
        #[arg(long)]
        json: bool,
        #[command(flatten)]
        engine: EngineArgs,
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

#[derive(Args)]
struct EngineArgs {
    /// Search depth per position.
    #[arg(long, default_value_t = 14, conflicts_with = "movetime")]
    depth: u32,
    /// Search time per position in milliseconds, instead of a fixed depth.
    #[arg(long)]
    movetime: Option<u64>,
    /// Lines to consider in each position (needed for "only move" and "why not X").
    #[arg(long, default_value_t = 3)]
    multipv: u32,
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
        match self.movetime {
            Some(ms) => SearchLimits::movetime(Duration::from_millis(ms)),
            None => SearchLimits::depth(self.depth),
        }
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
        Command::Review { pgn, side, moments, deepen, json, engine } => {
            let text = if pgn.as_os_str() == "-" {
                std::io::read_to_string(std::io::stdin())?
            } else {
                std::fs::read_to_string(&pgn).with_context(|| format!("reading {}", pgn.display()))?
            };
            let game = Game::from_pgn(&text)?;
            let options = ReviewOptions {
                limits: engine.limits(),
                multipv: engine.multipv,
                key_moments: moments,
                side: side.map(Side::from),
                deepen: deepen.map(SearchLimits::depth),
            };
            let mut eng = engine.open()?;
            let show_progress = std::io::stderr().is_terminal();
            let review = review::review_game(eng.as_mut(), &game, &options, &mut |done, total| {
                if show_progress {
                    eprint!("\ranalysing position {done}/{total}");
                    let _ = std::io::stderr().flush();
                }
            })?;
            if show_progress {
                eprintln!();
            }
            let level = |s: Side| engine.level.or(review.headers.elo(s.into()));
            let explained: Vec<(usize, Explanation)> = review
                .key_moments
                .iter()
                .chain(&review.great_moves)
                .map(|&i| {
                    let m = &review.moves[i];
                    explain(m, level(m.mover)).map(|e| (i, e))
                })
                .collect::<Result<_>>()?;
            if json {
                print_json(&ReviewOutput { review: &review, explanations: &explained })?;
            } else {
                print_review(&review, &explained);
            }
        }
        Command::Judge { fen, mv, json, engine } => {
            let pos: Chess = fen
                .parse::<Fen>()
                .context("bad FEN")?
                .into_position(CastlingMode::Standard)
                .context("illegal position")?;
            let mv = parse_move(&pos, &mv)?;
            let options = ReviewOptions { limits: engine.limits(), multipv: engine.multipv, ..Default::default() };
            let mut eng = engine.open()?;
            let j = review::judge_move(eng.as_mut(), &pos, mv, &options)?;
            let e = explain(&j, engine.level)?;
            if json {
                print_json(&JudgeOutput { judgement: &j, explanation: &e })?;
            } else {
                print_moment(&j, Some(&e));
            }
        }
    }
    Ok(())
}

fn explain(m: &MoveJudgement, level: Option<u16>) -> Result<Explanation> {
    Ok(TemplateExplainer.explain(&ExplainRequest::from_judgement(m, level))?)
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
    let depth = match (&r.options.limits.depth, &r.options.limits.movetime) {
        (Some(d), _) => format!("depth {d}"),
        (_, Some(t)) => format!("{} ms per position", t.as_millis()),
        _ => String::new(),
    };
    let deepened = r.options.deepen.as_ref().and_then(|d| d.depth).map(|d| format!(", key moments at depth {d}")).unwrap_or_default();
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
        && best.uci != m.played.uci {
            println!("    Better: {}   line: {}", best.san, m.best_line.join(" "));
        }
    if !m.refutation.is_empty() && m.verdict.is_error() {
        println!("    What happens after {}: {}", m.played.san, m.refutation.join(" "));
    }
    for f in &m.facts {
        println!("    - {}", describe(f));
    }
    if let Some(e) = explanation {
        println!("    Coach: {}", e.text);
    }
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
        Fact::MissedMate { mate_in, line } => format!("missed mate in {mate_in}: {}", line.join(" ")),
        Fact::ForcesMate { mate_in, line } => format!("forces mate in {mate_in}: {}", line.join(" ")),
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
        Fact::LosesMaterial { pawns, line, .. } => format!("loses {pawns} (pawn units): {}", line.join(" ")),
        Fact::MissedMaterial { pawns, line, recapture, .. } => format!(
            "best move {} {pawns}: {}",
            if *recapture { "takes back" } else { "wins" },
            line.join(" ")
        ),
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
