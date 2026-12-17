//! `coach unit-pack`: find positions for each Learn lesson's idea and write
//! the bundled unit practice pack (`data/unit_practice/positions.json`).
//! See docs/UNIT_PRACTICE.md.
//!
//! Candidates come from Lichess puzzles and rated games
//! (`scripts/lichess/unit_candidates.py`) and from made-up endings
//! (`synth`). The engine looks at each one; a board check then asks
//! whether its best move shows a lesson's idea, and whether that move is
//! the point (the next best move is clearly worse). Positions that pass
//! also get a trap search: a tempting move with another idea from the same
//! unit or an earlier one that the engine shows going wrong.
//!
//! Analysis is cached by position, so the work can be split across
//! processes (`--shard 0/4` and so on) and the pack rebuilt from the cache
//! without the engine (`--offline`).

pub mod detect;
pub mod synth;

use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs::File;
use std::io::Write;
use std::path::Path;

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use shakmaty::fen::Fen;
use shakmaty::san::San;
use shakmaty::{CastlingMode, Chess, Color, Move, Position, Role};

use coach_core::engine::{Analysis, Engine, Score, SearchLimits};
use coach_core::facts::{Phase, parse_uci, phase};
use coach_core::game::fen;
use coach_core::ideas::{MoveIdea, move_idea};
use coach_core::lesson::Goal;
use coach_core::practice;
use coach_core::unit_practice::{Trap, UnitPack, UnitPosition};

use detect::{Line, balance, gain, san};
use synth::Made;

pub struct Options<'a> {
    pub puzzles: Option<&'a Path>,
    pub games: Option<&'a Path>,
    pub out: &'a Path,
    pub cache_dir: &'a Path,
    pub shard: Option<(usize, usize)>,
    pub offline: bool,
    pub per_lesson: usize,
    pub limits: SearchLimits,
    pub trap_limits: SearchLimits,
    pub engine_name: String,
    /// At most this many positions from games.
    pub game_positions: usize,
}

// ---------- candidates ----------

#[derive(Deserialize)]
struct PuzzleLine {
    id: String,
    fen: String,
    moves: Vec<String>,
    rating: u16,
    themes: Vec<String>,
    #[serde(default)]
    opening: Vec<String>,
}

#[derive(Deserialize)]
struct GameLine {
    site: String,
    rating: u16,
    #[serde(default)]
    opening: String,
    moves: Vec<String>,
}

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
enum Family {
    Open,
    Closed,
    Counter,
    Other,
}

#[derive(Clone, Debug)]
enum Origin {
    Puzzle { themes: Vec<String> },
    Game { family: Family, gambit: bool },
    Made(Made),
}

#[derive(Clone, Debug)]
struct Cand {
    id: String,
    pos: Chess,
    lead_in_fen: Option<String>,
    lead_in: Option<String>,
    rating: u16,
    origin: Origin,
    source: String,
}

fn parse_fen(s: &str) -> Option<Chess> {
    s.parse::<Fen>().ok()?.into_position(CastlingMode::Standard).ok()
}

fn hash(s: &str) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in s.bytes() {
        h ^= u64::from(b);
        h = h.wrapping_mul(0x0100_0000_01b3);
    }
    h
}

fn puzzle_rating(r: u16) -> u16 {
    ((f32::from(r) * 0.9 - 150.0).clamp(400.0, 2200.0)) as u16
}

fn load_puzzles(path: &Path) -> Result<Vec<Cand>> {
    let text = std::fs::read_to_string(path).with_context(|| format!("reading {}", path.display()))?;
    let mut out = Vec::new();
    for line in text.lines() {
        let Ok(p) = serde_json::from_str::<PuzzleLine>(line) else { continue };
        let Some(start) = parse_fen(&p.fen) else { continue };
        let Some(first) = p.moves.first().and_then(|u| parse_uci(&start, u)) else { continue };
        let mut pos = start.clone();
        let lead = San::from_move(&start, first).to_string();
        pos.play_unchecked(first);
        let mut themes = p.themes;
        if !p.opening.is_empty() {
            themes.push("hasOpening".to_owned());
        }
        out.push(Cand {
            id: format!("p:{}", p.id),
            pos,
            lead_in_fen: Some(p.fen),
            lead_in: Some(lead),
            rating: puzzle_rating(p.rating),
            origin: Origin::Puzzle { themes },
            source: format!("https://lichess.org/training/{}", p.id),
        });
    }
    Ok(out)
}

fn family(moves: &[String]) -> Family {
    let m0 = moves.first().map(String::as_str).unwrap_or("");
    let m1 = moves.get(1).map(String::as_str).unwrap_or("");
    match (m0, m1) {
        ("e4", "e5") => Family::Open,
        ("d4", "d5") => Family::Closed,
        ("e4", "c5" | "e6" | "c6" | "d5" | "Nf6" | "d6" | "g6") | ("d4", "Nf6" | "f5" | "c5") => Family::Counter,
        _ => Family::Other,
    }
}

fn load_games(path: &Path, cap: usize) -> Result<Vec<Cand>> {
    let text = std::fs::read_to_string(path).with_context(|| format!("reading {}", path.display()))?;
    let mut out = Vec::new();
    let mut endgames = 0usize;
    let mut openings = 0usize;
    let mut middles = 0usize;
    let each = cap / 3;
    for line in text.lines() {
        let Ok(g) = serde_json::from_str::<GameLine>(line) else { continue };
        let gid = g.site.rsplit('/').next().unwrap_or("").to_owned();
        let h = hash(&gid);
        // Replay.
        let mut positions: Vec<Chess> = vec![Chess::default()];
        let mut sans: Vec<String> = Vec::new();
        for m in &g.moves {
            let p = positions.last().unwrap().clone();
            let Ok(san) = m.parse::<San>() else { break };
            let Ok(mv) = san.to_move(&p) else { break };
            let mut q = p.clone();
            q.play_unchecked(mv);
            positions.push(q);
            sans.push(San::from_move(&p, mv).to_string());
        }
        if positions.len() < 21 {
            continue;
        }
        let fam = family(&g.moves);
        let gambit = g.opening.contains("Gambit");
        let pick = |ply: usize, out: &mut Vec<Cand>| {
            let Some(pos) = positions.get(ply) else { return };
            let before = &positions[ply - 1];
            out.push(Cand {
                id: format!("g:{gid}-{ply}"),
                pos: pos.clone(),
                lead_in_fen: Some(fen(before)),
                lead_in: Some(sans[ply - 1].clone()),
                rating: g.rating.clamp(400, 2200),
                origin: Origin::Game { family: fam, gambit },
                source: format!("https://lichess.org/{gid}#{ply}"),
            });
        };
        // An opening moment, for the openings unit's families.
        if openings < each && (fam != Family::Other || gambit) {
            let ply = 7 + (h % 14) as usize;
            pick(ply, &mut out);
            openings += 1;
        }
        // A middlegame moment.
        let mids: Vec<usize> = (20..positions.len().saturating_sub(2))
            .filter(|&i| phase(&positions[i]) == Phase::Middlegame)
            .collect();
        if middles < each && !mids.is_empty() {
            pick(mids[(h >> 8) as usize % mids.len()], &mut out);
            middles += 1;
        }
        // Up to two endgame moments.
        let ends: Vec<usize> = (20..positions.len().saturating_sub(1))
            .filter(|&i| phase(&positions[i]) == Phase::Endgame)
            .collect();
        if endgames < each && !ends.is_empty() {
            pick(ends[(h >> 16) as usize % ends.len()], &mut out);
            endgames += 1;
            if ends.len() > 6 {
                let second = ends[(h >> 24) as usize % ends.len()];
                if second != ends[(h >> 16) as usize % ends.len()] {
                    pick(second, &mut out);
                    endgames += 1;
                }
            }
        }
        if openings >= each && middles >= each && endgames >= each {
            break;
        }
    }
    Ok(out)
}

fn load_made() -> Vec<Cand> {
    let mut out = Vec::new();
    for made in Made::ALL {
        for (i, pos) in synth::positions(made).into_iter().enumerate() {
            out.push(Cand {
                id: format!("m:{}-{i}", made.key()),
                pos,
                lead_in_fen: None,
                lead_in: None,
                rating: made.rating(),
                origin: Origin::Made(made),
                source: String::new(),
            });
        }
    }
    out
}

// ---------- analysis cache ----------

#[derive(Serialize, Deserialize)]
struct Cached {
    key: String,
    analysis: Analysis,
}

struct Cache {
    map: HashMap<String, Analysis>,
    out: Option<File>,
    misses: usize,
    searched: usize,
}

impl Cache {
    fn open(dir: &Path, shard: Option<(usize, usize)>, offline: bool) -> Result<Cache> {
        std::fs::create_dir_all(dir).with_context(|| format!("creating {}", dir.display()))?;
        let mut map = HashMap::new();
        for entry in std::fs::read_dir(dir)? {
            let path = entry?.path();
            if path.extension().is_some_and(|e| e == "jsonl") {
                let text = std::fs::read_to_string(&path)?;
                for line in text.lines() {
                    if let Ok(c) = serde_json::from_str::<Cached>(line) {
                        map.insert(c.key, c.analysis);
                    }
                }
            }
        }
        let out = if offline {
            None
        } else {
            let name = match shard {
                Some((i, n)) => format!("shard-{i}-of-{n}.jsonl"),
                None => "main.jsonl".to_owned(),
            };
            Some(std::fs::OpenOptions::new().create(true).append(true).open(dir.join(name))?)
        };
        Ok(Cache { map, out, misses: 0, searched: 0 })
    }

    fn get(&mut self, engine: &mut Option<&mut dyn Engine>, pos: &Chess, limits: &SearchLimits, multipv: u32) -> Option<Analysis> {
        let f = fen(pos);
        let key = format!("{f}|{}|{multipv}", limits.depth.unwrap_or(0));
        if let Some(a) = self.map.get(&key) {
            return Some(a.clone());
        }
        let Some(eng) = engine.as_deref_mut() else {
            self.misses += 1;
            return None;
        };
        let a = eng.analyse(&f, limits, multipv).ok()?;
        self.searched += 1;
        if let Some(out) = self.out.as_mut() {
            let line = serde_json::to_string(&Cached { key: key.clone(), analysis: a.clone() }).ok()?;
            let _ = writeln!(out, "{line}");
        }
        self.map.insert(key, a.clone());
        Some(a)
    }
}

// ---------- judging a candidate ----------

struct Ctx {
    lines: Vec<Line>,
    good: Vec<usize>,
    gap: f64,
}

fn lines(pos: &Chess, a: &Analysis) -> Vec<Line> {
    let mut out = Vec::new();
    for l in &a.lines {
        let Some(first) = l.pv.first() else { continue };
        let Some(mv) = parse_uci(pos, first) else { continue };
        out.push(Line { mv, san: san(pos, mv), chance: l.score.win_chance(), score: l.score, pv: l.pv.clone() });
    }
    out
}

fn ctx(pos: &Chess, a: &Analysis) -> Option<Ctx> {
    let lines = lines(pos, a);
    let best = lines.first()?;
    let good: Vec<usize> = lines
        .iter()
        .enumerate()
        .filter(|(_, l)| match (best.score, l.score) {
            (Score::Mate(n), Score::Mate(m)) if n > 0 => m > 0 && m <= n + 1,
            (Score::Mate(n), _) if n > 0 => false,
            _ => l.chance >= best.chance - 0.07,
        })
        .map(|(i, _)| i)
        .collect();
    let legal = pos.legal_moves().len();
    let gap = match lines.iter().enumerate().find(|(i, _)| !good.contains(i)) {
        Some((_, l)) => best.chance - l.chance,
        None if lines.len() >= legal => 0.0,
        None => 0.0,
    };
    Some(Ctx { lines, good, gap })
}

#[derive(Clone, Debug)]
struct Match {
    lesson: &'static str,
    idea: String,
    idea_moves: Vec<String>,
    goal: Option<Goal>,
}

fn is_draw(l: &Line) -> bool {
    matches!(l.score, Score::Cp(cp) if cp.abs() <= 60)
}

fn themes(c: &Cand) -> &[String] {
    match &c.origin {
        Origin::Puzzle { themes } => themes,
        _ => &[],
    }
}

fn has(c: &Cand, t: &str) -> bool {
    themes(c).iter().any(|x| x == t)
}

/// The lessons whose idea the best move shows here.
fn matches(c: &Cand, cx: &Ctx) -> Vec<Match> {
    let pos = &c.pos;
    let me = pos.turn();
    let best = &cx.lines[0];
    let ph = phase(pos);
    let bal = balance(pos, me);
    let gained = gain(pos, &best.pv, 8);
    let mating = matches!(best.score, Score::Mate(n) if n > 0);
    let mut out: Vec<Match> = Vec::new();

    let good_lines: Vec<&Line> = cx.good.iter().map(|&i| &cx.lines[i]).collect();
    let mut add = |lesson: &'static str, det: &dyn Fn(&Line) -> Option<String>, goal: Option<Goal>| {
        // For the plan lessons, where several moves are about as good, the
        // idea may be the second or third of the good moves.
        let near = NEAR_ENOUGH.contains(&lesson);
        let found = det(best).or_else(|| {
            if !near {
                return None;
            }
            good_lines.iter().take(3).skip(1).find_map(|l| det(l))
        });
        if let Some(idea) = found {
            let idea_moves: Vec<String> = good_lines.iter().filter(|l| det(l).is_some()).map(|l| l.san.clone()).collect();
            out.push(Match { lesson, idea, idea_moves, goal });
        }
    };

    if let Origin::Made(made) = c.origin {
        let all_good = |_: &Line| Some(String::new());
        let _ = all_good;
        match made {
            Made::QueenMate | Made::RookMate | Made::LadderMate | Made::DontStalemate => {
                let Score::Mate(n) = best.score else { return out };
                let (lo, hi) = match made {
                    Made::QueenMate => (4, 9),
                    Made::RookMate => (6, 12),
                    Made::LadderMate => (3, 7),
                    _ => (2, 8),
                };
                if n < lo || n > hi {
                    return out;
                }
                let what = match made {
                    Made::QueenMate => "the queen",
                    Made::RookMate => "the rook",
                    Made::LadderMate => "your two big pieces",
                    _ => "the queen",
                };
                let det = move |l: &Line| -> Option<String> {
                    match l.score {
                        Score::Mate(m) if m > 0 && m <= n + 1 => Some(match made {
                            Made::LadderMate => format!("{} keeps the ladder going: one piece holds a row while the other checks, and it's mate in {n}", best.san),
                            Made::DontStalemate => format!("{} keeps squeezing while leaving their king a move, so it's mate in {n}, not stalemate", best.san),
                            _ => format!("{} works with your king and {what} to push their king to the edge: mate in {n}", best.san),
                        }),
                        _ => None,
                    }
                };
                add(made.lesson(), &det, Some(Goal::Checkmate));
            }
            Made::KingAndPawn => {
                if best.chance >= 0.9 && cx.gap >= 0.3 && best.mv.role() == Role::King {
                    add(made.lesson(), &|l: &Line| (l.mv.role() == Role::King).then(|| format!("{} puts your king in front of the pawn, so the pawn can walk through", l.san)), None);
                }
            }
            Made::KingPawnDefense | Made::WrongBishop | Made::QueenVsPawn => {
                if is_draw(best) && cx.gap >= 0.25 && best.mv.role() == Role::King {
                    let text = match made {
                        Made::KingPawnDefense => "keeps your king in front of the pawn, so it can't get through: a draw",
                        Made::WrongBishop => "heads for the corner the bishop can't cover: their king can't drive you out, so it's a draw",
                        _ => "keeps your king by the pawn, so taking it or queening leaves you stalemated: a draw",
                    };
                    add(made.lesson(), &|l: &Line| (l.mv.role() == Role::King && is_draw(l)).then(|| format!("{} {text}", l.san)), Some(Goal::Draw));
                }
            }
            Made::LastPawn => {
                if is_draw(best) && cx.gap >= 0.2 && best.mv.capture() == Some(Role::Pawn) {
                    add(made.lesson(), &|l: &Line| {
                        if !is_draw(l) || l.mv.capture() != Some(Role::Pawn) {
                            return None;
                        }
                        detect::line_insufficient(pos, &l.pv).map(|what| {
                            format!("{} takes their last pawn: they're left with {what}, which can't mate, so it's a draw", l.san)
                        })
                    }, Some(Goal::Draw));
                }
            }
            Made::RookDefense => {
                if is_draw(best) && cx.gap >= 0.2 && matches!(best.mv.role(), Role::Rook | Role::King) {
                    add(made.lesson(), &rook_defense, Some(Goal::Draw));
                }
            }
        }
        return out;
    }

    let tactic_gate = cx.gap >= 0.12 && best.chance >= 0.6 && (gained >= 2 || mating);
    let puzzle = matches!(c.origin, Origin::Puzzle { .. });

    // Unit 3: tactics.
    if tactic_gate {
        // Mate in one is mate, whatever else the move happens to do; and a
        // pin or skewer made by taking a piece is really the capture.
        let mates_now = |l: &Line| l.san.ends_with('#');
        let takes_piece = |l: &Line| l.mv.capture().is_some_and(|r| detect::value(r) >= 3);
        add("tactics/forks", &|l: &Line| if mates_now(l) { None } else { detect::fork(pos, l.mv) }, None);
        add("tactics/pins", &|l: &Line| if mates_now(l) || takes_piece(l) { None } else { detect::pin(pos, l.mv) }, None);
        add("tactics/skewers", &|l: &Line| if mates_now(l) || takes_piece(l) { None } else { detect::skewer(pos, l.mv) }, None);
        add("tactics/discovered-attacks", &|l: &Line| if mates_now(l) { None } else { detect::discovered(pos, l.mv) }, None);
        add("tactics/removing-the-defender", &|l: &Line| if mates_now(l) { None } else { detect::removes_defender(pos, l) }, None);
        add("tactics/back-rank", &|l: &Line| detect::back_rank(pos, l), None);
    }

    // Unit 1: blunder check.
    if tactic_gate {
        add("blunder-check/hanging-pieces", &|l: &Line| detect::hanging(pos, l.mv), None);
        add("blunder-check/counting", &|l: &Line| detect::counting(pos, l), None);
        if !has(c, "mateIn1") {
            add("blunder-check/forcing-moves", &|l: &Line| detect::forcing(pos, l), None);
        }
    }
    if c.lead_in.is_some() && cx.gap >= 0.15 && best.chance >= 0.3 && ph != Phase::Endgame {
        add("blunder-check/their-move", &|l: &Line| detect::answers_threat(pos, l), None);
    }

    // Unit 2: openings.
    let early = pos.fullmoves().get() <= 12;
    if early && tactic_gate && (ph == Phase::Opening || has(c, "opening")) {
        let det = |l: &Line| -> Option<String> {
            let s = &l.san;
            detect::fork(pos, l.mv)
                .or_else(|| detect::pin(pos, l.mv))
                .or_else(|| detect::hanging(pos, l.mv))
                .map(|t| format!("{t}: their opening slip gets punished"))
                .or_else(|| match l.score {
                    Score::Mate(n) if n > 0 => Some(format!("{s} punishes their early mistake with mate")),
                    _ => (gain(pos, &l.pv, 8) >= 2).then(|| format!("{s} punishes their opening slip and wins material")),
                })
        };
        add("openings/early-traps", &det, None);
    }
    if let Origin::Game { family, gambit } = c.origin
        && early
        && ph == Phase::Opening
        && cx.gap >= 0.04
        && (0.3..=0.85).contains(&best.chance)
    {
        let kind = |l: &Line| detect::opening_idea(pos, l).map(|(k, _)| k);
        add("openings/three-jobs", &|l: &Line| match kind(l) {
            Some("develop" | "castle") => detect::opening_idea(pos, l).map(|x| x.1),
            _ => None,
        }, None);
        add("openings/pawn-moves", &|l: &Line| match kind(l) {
            Some("center") => detect::opening_idea(pos, l).map(|x| x.1),
            _ => None,
        }, None);
        add("openings/tempo", &|l: &Line| detect::tempo(pos, l.mv), None);
        let plan = |l: &Line| detect::pawn_break(pos, l.mv).or_else(|| detect::tempo(pos, l.mv)).or_else(|| detect::opening_idea(pos, l).map(|x| x.1));
        if gambit && pos.fullmoves().get() <= 10 {
            add("openings/gambits", &|l: &Line| plan(l).map(|t| format!("{t}: in a gambit, quick development matters more than a pawn")), None);
        }
        match family {
            Family::Open => add("openings/open-games", &plan, None),
            Family::Closed => add("openings/closed-games", &plan, None),
            Family::Counter if me == Color::Black => {
                add("openings/counterattacks", &|l: &Line| detect::pawn_break(pos, l.mv).or_else(|| detect::tempo(pos, l.mv)), None)
            }
            _ => {}
        }
    }

    // Unit 4: middlegame plans.
    if ph != Phase::Endgame {
        let attack_theme = has(c, "kingsideAttack") || has(c, "queensideAttack") || has(c, "attackingF2F7") || (!puzzle && mating);
        if attack_theme && cx.gap >= 0.15 && best.chance >= 0.7 {
            add("middlegame-plans/king-attack", &|l: &Line| detect::king_attack(pos, l), None);
        }
    }
    if ph == Phase::Middlegame && !puzzle {
        if cx.gap >= 0.06 && (0.3..=0.9).contains(&best.chance) {
            add("middlegame-plans/active-pieces", &|l: &Line| detect::activates(pos, l.mv), None);
        }
        if cx.gap >= 0.05 && (0.3..=0.9).contains(&best.chance) {
            add("middlegame-plans/open-files", &|l: &Line| detect::open_file(pos, l.mv), None);
        }
        if cx.gap >= 0.06 && best.chance >= 0.4 {
            add("middlegame-plans/weak-pawns", &|l: &Line| detect::hits_weak_pawn(pos, l), None);
        }
    }
    if ph != Phase::Opening && cx.gap >= 0.03 && best.chance >= 0.75 && bal >= 2 && !mating {
        add("middlegame-plans/trades", &|l: &Line| detect::trades_when_ahead(pos, l), None);
    }

    // Unit 5: endgames when ahead.
    if ph == Phase::Endgame {
        if bal >= 2 && best.chance >= 0.75 && cx.gap >= 0.08 {
            add("endgames-ahead/use-the-extra-material", &|l: &Line| {
                detect::trades_when_ahead(pos, l).or_else(|| detect::passed_push(pos, l)).or_else(|| {
                    matches!(move_idea(pos, l.mv, &l.pv[1.min(l.pv.len())..], None), MoveIdea::ActivateKing)
                        .then(|| format!("{} brings your king up: with fewer pieces left, it's a strong piece", l.san))
                })
            }, None);
        }
        if best.chance >= 0.6 && cx.gap >= 0.15 {
            add("endgames-ahead/passed-pawns", &|l: &Line| detect::passed_push(pos, l), None);
        }
        if detect::only_kings_and_pawns(pos) && best.chance >= 0.8 && cx.gap >= 0.3 && best.mv.role() == Role::King {
            add("endgames-ahead/king-and-pawn", &|l: &Line| {
                (l.mv.role() == Role::King).then(|| format!("{} gets your king ahead of your pawns, the way they need to go", l.san))
            }, None);
        }
    }

    // Unit 6: endgames when behind, saving the draw.
    if ph == Phase::Endgame && bal <= -1 && is_draw(best) && cx.gap >= 0.2 {
        let behind = bal <= -2;
        if behind {
            add("endgames-behind/stalemate-tricks", &|l: &Line| {
                (is_draw(l) && detect::line_stalemates(pos, &l.pv)).then(|| format!("{} aims for stalemate: if they take, your king has no move and it's a draw", l.san))
            }, Some(Goal::Draw));
            add("endgames-behind/perpetual-check", &|l: &Line| {
                (is_draw(l) && detect::checks_in_a_row(pos, &l.pv) >= 3).then(|| format!("{} starts checks their king can't get away from: a draw", l.san))
            }, Some(Goal::Draw));
            add("endgames-behind/too-little-material", &|l: &Line| {
                if !is_draw(l) {
                    return None;
                }
                detect::line_insufficient(pos, &l.pv).map(|what| format!("{} heads for a position where they're left with {what}, which can't mate", l.san))
            }, Some(Goal::Draw));
        }
        if detect::only_kings_and_pawns(pos) && best.mv.role() == Role::King {
            add("endgames-behind/king-pawn-defense", &|l: &Line| {
                (l.mv.role() == Role::King && is_draw(l)).then(|| format!("{} keeps your king in front of their pawns, so it's a draw", l.san))
            }, Some(Goal::Draw));
        }
        if detect::only_rooks_and_pawns(pos) && matches!(best.mv.role(), Role::Rook | Role::King) {
            add("endgames-behind/rook-defense", &rook_defense, Some(Goal::Draw));
        }
        add("endgames-behind/what-to-trade", &|l: &Line| {
            (is_draw(l) && l.mv.role() == Role::Pawn && l.mv.capture() == Some(Role::Pawn))
                .then(|| format!("{} trades pawns: the fewer pawns they have, the harder their extra piece is to use", l.san))
        }, Some(Goal::Draw));
    }

    out
}

/// Lessons about a plan rather than a tactic, where the idea counts when
/// it's one of the top few good moves, not only the very best.
const NEAR_ENOUGH: [&str; 4] = [
    "openings/pawn-moves",
    "middlegame-plans/trades",
    "endgames-ahead/use-the-extra-material",
    "endgames-behind/what-to-trade",
];

fn rook_defense(l: &Line) -> Option<String> {
    (is_draw(l) && matches!(l.mv.role(), Role::Rook | Role::King)).then(|| match l.mv.role() {
        Role::Rook if san_is_check(&l.san) => format!("{} checks from a distance, which keeps their king busy: it holds the draw", l.san),
        Role::Rook => format!("{} keeps your rook active, which holds the draw", l.san),
        _ => format!("{} keeps your king in the way of their pawn, which holds the draw", l.san),
    })
}

fn san_is_check(s: &str) -> bool {
    s.ends_with('+')
}

// ---------- traps ----------

const ORDER: [&str; 6] = ["blunder-check", "openings", "tactics", "middlegame-plans", "endgames-ahead", "endgames-behind"];

fn unit_index(lesson: &str) -> usize {
    let unit = lesson.split('/').next().unwrap_or("");
    ORDER.iter().position(|u| *u == unit).unwrap_or(0)
}

/// A move that looks like an idea from the lessons.
struct Tempting {
    mv: Move,
    lesson: &'static str,
    looks: String,
    appeal: i32,
}

fn tempting(pos: &Chess, cx: &Ctx, winning: bool) -> Vec<Tempting> {
    let good: HashSet<Move> = cx.good.iter().map(|&i| cx.lines[i].mv).collect();
    let mut out = Vec::new();
    for mv in pos.legal_moves() {
        if good.contains(&mv) {
            continue;
        }
        let s = san(pos, mv);
        let t = if let Some(x) = detect::fork(pos, mv) {
            Some(("tactics/forks", x, 8))
        } else if let Some(x) = detect::pin(pos, mv) {
            Some(("tactics/pins", x, 7))
        } else if let Some(x) = detect::skewer(pos, mv) {
            Some(("tactics/skewers", x, 7))
        } else if let Some(x) = detect::discovered(pos, mv) {
            Some(("tactics/discovered-attacks", x, 7))
        } else if winning && detect::after(pos, mv).is_stalemate() {
            Some(("endgames-ahead/queen-mate", format!("{s} takes away the king's last squares"), 9))
        } else if let Some(c) = mv.capture() {
            let free = detect::defenders(pos, mv.to(), pos.turn().other()).is_empty();
            if free {
                Some(("blunder-check/hanging-pieces", format!("{s} grabs the {}, which looks free", detect::name(c)), 4 + detect::value(c).min(9)))
            } else if detect::value(c) >= detect::value(mv.role()) {
                Some(("blunder-check/counting", format!("{s} takes the {}", detect::name(c)), 3 + detect::value(c).min(9)))
            } else {
                None
            }
        } else if detect::after(pos, mv).is_check() {
            Some(("blunder-check/forcing-moves", format!("{s} gives check"), 5))
        } else {
            None
        };
        if let Some((lesson, looks, appeal)) = t {
            out.push(Tempting { mv, lesson, looks, appeal });
        }
    }
    out.sort_by(|a, b| b.appeal.cmp(&a.appeal).then_with(|| san(pos, a.mv).cmp(&san(pos, b.mv))));
    out.truncate(3);
    out
}

#[derive(Clone, Debug)]
struct TrapFound {
    trap: Trap,
    /// "Nc7+ forks the king and the rook, but Qxc7 takes the knight."
    text: String,
}

fn find_trap(
    c: &Cand,
    cx: &Ctx,
    unit_max: usize,
    cache: &mut Cache,
    engine: &mut Option<&mut dyn Engine>,
    limits: &SearchLimits,
) -> Option<TrapFound> {
    let pos = &c.pos;
    let best = &cx.lines[0];
    let winning = best.chance >= 0.8;
    for t in tempting(pos, cx, winning) {
        if unit_index(t.lesson) > unit_max {
            continue;
        }
        let a = detect::after(pos, t.mv);
        if a.is_stalemate() {
            let loss = (best.chance - 0.5) as f32;
            if loss >= 0.2 {
                return Some(TrapFound {
                    trap: Trap { mv: san(pos, t.mv), lesson: t.lesson.to_owned(), reply: String::new(), loss },
                    text: format!("{}, but it's stalemate: their king has no move and isn't in check, so it's a draw", t.looks),
                });
            }
            continue;
        }
        let analysis = cache.get(engine, &a, limits, 1)?;
        let their = analysis.lines.first()?;
        let ours = 1.0 - their.score.win_chance();
        let loss = best.chance - ours;
        let opening = unit_index(t.lesson) == 1;
        if loss < if opening { 0.15 } else { 0.2 } {
            continue;
        }
        let reply_mv = their.pv.first().and_then(|u| parse_uci(&a, u))?;
        let reply = san(&a, reply_mv);
        // A piece that simply hangs isn't a tempting idea that fails, it's
        // a blunder: look for a better trap (the safety check is the
        // exception, since that's its lesson).
        let given = t.mv.capture().map_or(0, detect::value);
        if t.lesson != "blunder-check/safety-check"
            && reply_mv.to() == t.mv.to()
            && reply_mv.is_capture()
            && detect::value(t.mv.role()) > given + 1
            && !matches!(their.score, Score::Mate(n) if n > 0)
        {
            continue;
        }
        // What they win over the next few moves, from their side.
        let their_gain = gain(&a, &their.pv, 8);
        let reply_text = match (their.score, reply_mv.capture()) {
            (Score::Mate(n), _) if n > 0 && n <= 1 => format!("they mate with {reply}"),
            (Score::Mate(n), _) if n > 0 => format!("after {reply} they have a forced mate"),
            (_, Some(cap)) if reply_mv.to() == t.mv.to() || their_gain <= detect::value(cap) + 1 => {
                format!("{reply} takes your {}", detect::name(cap))
            }
            _ if their_gain >= 2 => format!("after {reply} you lose material"),
            _ => format!("after {reply} you're worse off"),
        };
        return Some(TrapFound {
            trap: Trap { mv: san(pos, t.mv), lesson: t.lesson.to_owned(), reply, loss: (loss as f32 * 100.0).round() / 100.0 },
            text: format!("{}, but {reply_text}", t.looks),
        });
    }
    None
}

// ---------- the whole run ----------

struct Found {
    cand: Cand,
    best: String,
    good: Vec<String>,
    gap: f64,
    length: u8,
    matches: Vec<Match>,
    trap: Option<TrapFound>,
    safety: bool,
}

fn length(pos: &Chess, a: &Analysis, best: &Line) -> u8 {
    if let Score::Mate(n) = best.score
        && n > 0
    {
        return n.clamp(1, 10) as u8;
    }
    practice::score_position(pos, a).map_or(4, |p| p.length)
}

pub fn run(opts: Options<'_>, mut engine: Option<&mut dyn Engine>) -> Result<()> {
    let mut cands: Vec<Cand> = Vec::new();
    if let Some(p) = opts.puzzles {
        cands.extend(load_puzzles(p)?);
    }
    if let Some(g) = opts.games {
        cands.extend(load_games(g, opts.game_positions)?);
    }
    cands.extend(load_made());
    eprintln!("{} candidates", cands.len());

    let mut cache = Cache::open(opts.cache_dir, opts.shard, opts.offline)?;
    let mut found: Vec<Found> = Vec::new();
    let started = std::time::Instant::now();
    for (i, c) in cands.into_iter().enumerate() {
        if let Some((k, n)) = opts.shard
            && i % n != k
        {
            continue;
        }
        if i % 2000 == 0 {
            eprintln!("{i} ({} searched, {:.0}s)", cache.searched, started.elapsed().as_secs_f64());
        }
        let Some(a) = cache.get(&mut engine, &c.pos, &opts.limits, 4) else { continue };
        let Some(cx) = ctx(&c.pos, &a) else { continue };
        let ms = matches(&c, &cx);
        // Any lively position may also hold a trap worth a safety check.
        let lively = ms.is_empty()
            && matches!(c.origin, Origin::Game { .. } | Origin::Puzzle { .. })
            && cx.lines[0].chance >= 0.35
            && cx.lines[0].chance <= 0.95
            && phase(&c.pos) != Phase::Endgame;
        if ms.is_empty() && !lively {
            continue;
        }
        let unit_max = ms.iter().map(|m| unit_index(m.lesson)).max().unwrap_or(0);
        let trap = find_trap(&c, &cx, unit_max, &mut cache, &mut engine, &opts.trap_limits);
        let safety = lively
            && trap.as_ref().is_some_and(|t| t.trap.lesson.starts_with("blunder-check/") && t.trap.loss >= 0.25);
        if ms.is_empty() && !safety {
            continue;
        }
        let best = &cx.lines[0];
        found.push(Found {
            best: best.san.clone(),
            good: cx.good.iter().map(|&i| cx.lines[i].san.clone()).collect(),
            gap: cx.gap,
            length: length(&c.pos, &a, best),
            matches: ms,
            trap,
            safety,
            cand: c,
        });
    }
    eprintln!("searched {} positions, {} cache misses, {} matched", cache.searched, cache.misses, found.len());
    if opts.shard.is_some() {
        return Ok(());
    }
    let pack = select(found, &opts);
    write(&pack, opts.out)?;
    report(&pack);
    Ok(())
}

pub const LESSONS: [&str; 38] = [
    "blunder-check/their-move",
    "blunder-check/hanging-pieces",
    "blunder-check/counting",
    "blunder-check/forcing-moves",
    "blunder-check/safety-check",
    "openings/three-jobs",
    "openings/pawn-moves",
    "openings/tempo",
    "openings/gambits",
    "openings/early-traps",
    "openings/open-games",
    "openings/closed-games",
    "openings/counterattacks",
    "tactics/forks",
    "tactics/pins",
    "tactics/skewers",
    "tactics/discovered-attacks",
    "tactics/removing-the-defender",
    "tactics/back-rank",
    "middlegame-plans/active-pieces",
    "middlegame-plans/trades",
    "middlegame-plans/open-files",
    "middlegame-plans/weak-pawns",
    "middlegame-plans/king-attack",
    "endgames-ahead/queen-mate",
    "endgames-ahead/rook-mate",
    "endgames-ahead/ladder-mate",
    "endgames-ahead/dont-stalemate",
    "endgames-ahead/use-the-extra-material",
    "endgames-ahead/king-and-pawn",
    "endgames-ahead/passed-pawns",
    "endgames-behind/stalemate-tricks",
    "endgames-behind/perpetual-check",
    "endgames-behind/what-to-trade",
    "endgames-behind/too-little-material",
    "endgames-behind/king-pawn-defense",
    "endgames-behind/known-draws",
    "endgames-behind/rook-defense",
];

/// One position as filed under a lesson.
fn position(f: &Found, m: Option<&Match>, lesson: &str) -> UnitPosition {
    let pos = &f.cand.pos;
    let (idea, idea_moves, goal) = match m {
        Some(m) => (m.idea.clone(), m.idea_moves.clone(), m.goal),
        None => (
            format!("{} is safe and strong: before you take or check, look at their best answer", f.best),
            f.good.clone(),
            None,
        ),
    };
    let mut idea = idea;
    if !idea.ends_with('.') {
        idea.push('.');
    }
    // Keep the trap only when it's another idea than the one practised,
    // or for the safety check, where the trap is the point.
    let trap = f.trap.as_ref().filter(|t| t.trap.lesson != lesson || m.is_none() || lesson == "endgames-ahead/dont-stalemate");
    let note = match trap {
        Some(t) => {
            format!("{}. Better here: {}", capitalise(&t.text), uncapitalise(&idea))
        }
        None => String::new(),
    };
    let rating = match f.cand.origin {
        // Longer to finish and fewer moves that work make it harder.
        Origin::Made(_) => f
            .cand
            .rating
            .saturating_add(u16::from(f.length) * 15)
            .saturating_add((3 - f.good.len().clamp(1, 3) as u16) * 90),
        _ => f.cand.rating,
    };
    UnitPosition {
        id: f.cand.id.clone(),
        fen: fen(pos),
        lead_in_fen: f.cand.lead_in_fen.clone(),
        lead_in: f.cand.lead_in.clone().into_iter().collect(),
        side: pos.turn().into(),
        phase: phase(pos),
        rating: rating.clamp(400, 2200),
        length: f.length,
        lesson: lesson.to_owned(),
        best: f.best.clone(),
        good_moves: f.good.clone(),
        idea_moves: if idea_moves.is_empty() { vec![f.best.clone()] } else { idea_moves },
        idea,
        goal,
        trap: trap.map(|t| t.trap.clone()),
        note,
        source: f.cand.source.clone(),
    }
}

/// Lower-cases the first letter of a sentence put after a colon, unless it
/// opens with a move ("Qg5 pins", "O-O gets").
fn uncapitalise(s: &str) -> String {
    let first = s.split_whitespace().next().unwrap_or("");
    let is_move = first.starts_with("O-O")
        || (first.len() >= 2
            && first.starts_with(['K', 'Q', 'R', 'B', 'N'])
            && first[1..].chars().all(|c| matches!(c, 'a'..='h' | '1'..='8' | 'x' | '+' | '#' | '=' | 'Q' | 'R' | 'B' | 'N')));
    if is_move {
        return s.to_owned();
    }
    let mut c = s.chars();
    match c.next() {
        Some(f) => f.to_lowercase().collect::<String>() + c.as_str(),
        None => String::new(),
    }
}

fn capitalise(s: &str) -> String {
    // A pawn move like "c5" or "exd5" keeps its small letter.
    let b = s.as_bytes();
    if b.len() >= 2 && (b'a'..=b'h').contains(&b[0]) && (b[1].is_ascii_digit() || b[1] == b'x') {
        return s.to_owned();
    }
    let mut c = s.chars();
    match c.next() {
        Some(f) => f.to_uppercase().collect::<String>() + c.as_str(),
        None => String::new(),
    }
}

fn select(found: Vec<Found>, opts: &Options<'_>) -> UnitPack {
    // Every (position, lesson) pair on offer.
    let mut pools: BTreeMap<&'static str, Vec<(usize, Option<usize>)>> = BTreeMap::new();
    for (i, f) in found.iter().enumerate() {
        for (j, m) in f.matches.iter().enumerate() {
            pools.entry(m.lesson).or_default().push((i, Some(j)));
        }
        if f.safety {
            pools.entry("blunder-check/safety-check").or_default().push((i, None));
        }
    }
    // Scarce lessons choose first, so a position that fits several goes
    // where it's needed most.
    let mut order: Vec<&'static str> = LESSONS.to_vec();
    order.sort_by_key(|l| pools.get(l).map_or(0, Vec::len));
    let mut used: HashSet<usize> = HashSet::new();
    let mut seen_fen: HashSet<String> = HashSet::new();
    let mut chosen: Vec<UnitPosition> = Vec::new();
    for lesson in order {
        let Some(pool) = pools.get(lesson) else { continue };
        // Bands of 200 rating points; the best-looking first in each.
        let mut bands: BTreeMap<u16, Vec<(f64, usize, Option<usize>)>> = BTreeMap::new();
        for &(i, j) in pool {
            if used.contains(&i) {
                continue;
            }
            let f = &found[i];
            let trap_bonus = if f.trap.as_ref().is_some_and(|t| t.trap.lesson != lesson) { 0.25 } else { 0.0 };
            let source_bonus = match f.cand.origin {
                Origin::Puzzle { .. } => 0.05,
                _ => 0.0,
            };
            let tiebreak = (hash(&f.cand.id) % 1000) as f64 / 100_000.0;
            let score = f.gap.min(0.5) + trap_bonus + source_bonus + tiebreak;
            bands.entry(f.cand.rating / 200).or_default().push((score, i, j));
        }
        for b in bands.values_mut() {
            b.sort_by(|x, y| y.0.total_cmp(&x.0));
        }
        // At most half the lesson's positions carry a tempting wrong idea,
        // unless there aren't enough plain ones; the safety check is all
        // about the trap, so it keeps them all.
        let trap_cap = if lesson == "blunder-check/safety-check" { usize::MAX } else { opts.per_lesson / 2 };
        let has_trap = |f: &Found| f.trap.as_ref().is_some_and(|t| t.trap.lesson != lesson);
        let mut taken = 0;
        let mut traps = 0;
        for pass in 0..2 {
            let mut round = 0;
            while taken < opts.per_lesson {
                let mut any = false;
                for b in bands.values() {
                    if taken >= opts.per_lesson {
                        break;
                    }
                    let Some(&(_, i, j)) = b.get(round) else { continue };
                    any = true;
                    if used.contains(&i) {
                        continue;
                    }
                    let f = &found[i];
                    if pass == 0 && has_trap(f) && traps >= trap_cap {
                        continue;
                    }
                    let fen_key = fen(&f.cand.pos);
                    if seen_fen.contains(&fen_key) {
                        continue;
                    }
                    seen_fen.insert(fen_key);
                    used.insert(i);
                    if has_trap(f) {
                        traps += 1;
                    }
                    chosen.push(position(f, j.map(|j| &f.matches[j]), lesson));
                    taken += 1;
                }
                if !any {
                    break;
                }
                round += 1;
            }
        }
    }
    chosen.sort_by(|a, b| {
        let ka = LESSONS.iter().position(|l| *l == a.lesson).unwrap_or(99);
        let kb = LESSONS.iter().position(|l| *l == b.lesson).unwrap_or(99);
        ka.cmp(&kb).then(a.rating.cmp(&b.rating)).then(a.id.cmp(&b.id))
    });
    UnitPack {
        version: 1,
        source: "Lichess puzzle database and rated games from database.lichess.org (CC0), plus made-up endings".to_owned(),
        engine: opts.engine_name.clone(),
        positions: chosen,
    }
}

fn write(pack: &UnitPack, out: &Path) -> Result<()> {
    // One position per line, so a diff shows what changed.
    let mut s = String::new();
    s.push_str(&format!(
        "{{\"version\":{},\"source\":{},\"engine\":{},\"positions\":[\n",
        pack.version,
        serde_json::to_string(&pack.source)?,
        serde_json::to_string(&pack.engine)?
    ));
    for (i, p) in pack.positions.iter().enumerate() {
        s.push_str(&serde_json::to_string(p)?);
        if i + 1 < pack.positions.len() {
            s.push(',');
        }
        s.push('\n');
    }
    s.push_str("]}\n");
    if let Some(dir) = out.parent() {
        std::fs::create_dir_all(dir)?;
    }
    std::fs::write(out, s).with_context(|| format!("writing {}", out.display()))?;
    Ok(())
}

fn report(pack: &UnitPack) {
    let mut by: BTreeMap<&str, (usize, usize, u16, u16)> = BTreeMap::new();
    for p in &pack.positions {
        let e = by.entry(p.lesson.as_str()).or_insert((0, 0, u16::MAX, 0));
        e.0 += 1;
        if p.trap.is_some() {
            e.1 += 1;
        }
        e.2 = e.2.min(p.rating);
        e.3 = e.3.max(p.rating);
    }
    for l in LESSONS {
        let (n, t, lo, hi) = by.get(l).copied().unwrap_or((0, 0, 0, 0));
        eprintln!("{l:45} {n:3} positions, {t:3} with a trap, rating {lo}-{hi}");
    }
    let traps = pack.positions.iter().filter(|p| p.trap.is_some()).count();
    eprintln!("{} positions, {} with a trap", pack.positions.len(), traps);
}
