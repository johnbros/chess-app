//! What the player's own games teach: the positions they got wrong, brought
//! back as practice, and the patterns across their games.
//!
//! Each reviewed game is taken in once ([`OwnGames::take_in`]): its facts for
//! the report ([`crate::report::game_insights`]) and the positions before the
//! player's worst blunders. A position comes back as "your move" a couple of
//! days after the game, then again on a widening schedule
//! ([`AGAIN_DAYS`]), and is learned once the player gets it right that many
//! times in a row. A miss starts it over. See `docs/OWN_GAMES.md`.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use shakmaty::san::SanPlus;
use shakmaty::uci::UciMove;
use shakmaty::{Chess, Position};

use crate::engine::{Analysis, EngineLine};
use crate::facts::Phase;
use crate::game::{Game, Side, fen, parse_fen};
use crate::games::{GameKind, Opponent, PlayerResult, SavedGame};
use crate::practice::{GOOD_MOVE_MARGIN, Pitfall, score_mistake};
use crate::practice_pack::{PackPosition, pack_rating};
use crate::report::{Finding, FindingKind, GameInsights, findings, game_insights};
use crate::review::{Candidate, GameReview, MissKind, MoveJudgement, Verdict};
use crate::story::settle_line;

const DAY: i64 = 24 * 3600;
/// A blunder first comes back this long after the game, so it's found again
/// and not just remembered.
pub const FIRST_AFTER: i64 = 2 * DAY;
/// Days until a position comes back after getting it right once, then twice
/// in a row. Right once more after that and it's learned.
pub const AGAIN_DAYS: [i64; 2] = [3, 10];
/// A miss comes back the next day (a little under, so practising at the same
/// time each day works).
pub const MISSED_BACK_AFTER: i64 = 20 * 3600;
/// At most this many positions from one game, the ones that cost most:
/// a bad game shouldn't fill the week.
pub const PER_GAME: usize = 3;
/// Blunders closer together than this (in half-moves) are the same trouble
/// going on: only the worst is kept.
pub const APART: usize = 10;
/// Games kept for the report, and positions kept to practise.
pub const KEEP_GAMES: usize = 200;
pub const KEEP_MISTAKES: usize = 500;
/// The report reads this many of the newest games, and compares them with as
/// many before.
pub const REPORT_GAMES: usize = 20;
/// Games on each side before the two are compared.
pub const COMPARE_MIN_GAMES: usize = 5;
/// The rating a position is given when the review had no level.
const DEFAULT_LEVEL: u16 = 800;
pub const VERSION: u32 = 1;

/// A reviewed game, as the report needs it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct OwnGame {
    /// When it was played (unix seconds).
    pub played: i64,
    pub kind: GameKind,
    pub opponent: Opponent,
    pub result: Option<PlayerResult>,
    pub insights: GameInsights,
    /// The judging version of the review it was taken in from (0: before
    /// reviews were marked). A newer review takes it in again.
    #[serde(default)]
    pub judging: u32,
}

/// A game a position went wrong in, enough to say which it was after the
/// game itself is no longer kept.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Occurrence {
    pub game: String,
    pub played: i64,
    pub kind: GameKind,
    pub opponent: Opponent,
}

/// A position the player got wrong in a game of theirs, and how practising
/// it is going.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct OwnMistake {
    /// The game's id and the ply: "chesscom-live-123-31".
    pub id: String,
    /// The games it happened in, the newest first. Never empty.
    pub games: Vec<Occurrence>,
    /// The position, ready to practise. `pitfall` is the move played (SAN).
    pub position: PackPosition,
    pub miss: MissKind,
    /// How much it cost: the winning chance it lost (in hundredths) and what
    /// it gave away on the board. Orders new positions.
    pub cost: i32,
    /// The player's winning chance before the move.
    pub chance: f32,
    /// Got right this many times in a row, each when it was due.
    #[serde(default)]
    pub step: u8,
    /// When it comes back (unix seconds).
    pub due: i64,
    #[serde(default)]
    pub tries: u32,
    #[serde(default)]
    pub right: u32,
    #[serde(default)]
    pub learned: bool,
}

impl OwnMistake {
    /// The newest game it happened in.
    pub fn latest(&self) -> &Occurrence {
        &self.games[0]
    }

    /// Whether practising it works on `finding`.
    pub fn fits(&self, finding: FindingKind) -> bool {
        match finding {
            FindingKind::LostWins => f64::from(self.chance) >= 0.85,
            FindingKind::SlowFinish => self.miss == MissKind::MissedMate && self.position.phase == Phase::Endgame,
            FindingKind::SlowStart => self.position.phase == Phase::Opening,
            kind => FindingKind::of(self.miss) == Some(kind),
        }
    }
}

/// How a try at an own mistake went.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct OwnResult {
    /// The first move was good this time.
    pub right: bool,
    /// They played the same move as in the game.
    pub same_move: bool,
    /// Right often enough: it won't come back.
    pub learned: bool,
    /// When it comes back otherwise.
    pub back: i64,
}

/// How many positions there are to practise.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct OwnCounts {
    /// Due now.
    pub ready: u32,
    /// Coming back later.
    pub waiting: u32,
    pub learned: u32,
    /// When the next one is due, if none is now.
    pub next: Option<i64>,
}

/// A position picked to practise.
#[derive(Clone, Debug, PartialEq)]
pub struct OwnPick<'a> {
    pub mistake: &'a OwnMistake,
    /// It isn't due yet: the player asked for more.
    pub early: bool,
}

/// Blunders a game, lately and before.
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct BlunderRate {
    pub games: u32,
    pub per_game: f32,
}

/// What the player's games say about them.
#[derive(Clone, Debug, PartialEq)]
pub struct OwnReport {
    /// The newest games it reads (at most [`REPORT_GAMES`]).
    pub games: u32,
    pub wins: u32,
    pub draws: u32,
    pub losses: u32,
    /// The costliest pattern first.
    pub findings: Vec<Finding>,
    pub blunders: BlunderRate,
    /// The same for as many games before those, once there are enough.
    pub blunders_before: Option<BlunderRate>,
}

/// The player's games taken in so far. The app keeps it as JSON next to the
/// skill profile.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct OwnGames {
    pub version: u32,
    #[serde(default)]
    pub games: BTreeMap<String, OwnGame>,
    #[serde(default)]
    pub mistakes: Vec<OwnMistake>,
    /// Games taken in and since dropped past [`KEEP_GAMES`], so they aren't
    /// taken in again: everything played before this.
    #[serde(default)]
    pub dropped_before: i64,
}

impl Default for OwnGames {
    fn default() -> Self {
        OwnGames { version: VERSION, games: BTreeMap::new(), mistakes: Vec::new(), dropped_before: i64::MIN }
    }
}

impl OwnGames {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn from_json(json: &str) -> Result<Self, serde_json::Error> {
        let own: OwnGames = serde_json::from_str(json)?;
        if own.version > VERSION {
            return Err(serde::de::Error::custom(format!(
                "own games version {} is newer than this app reads ({VERSION})",
                own.version
            )));
        }
        Ok(own)
    }

    pub fn to_json(&self) -> String {
        serde_json::to_string(self).unwrap_or_default()
    }

    /// True when a finished game played at `played` hasn't been taken in,
    /// or was taken in from a review older than one judged at `judging`.
    pub fn wants(&self, id: &str, played: i64, judging: u32) -> bool {
        match self.games.get(id) {
            Some(g) => g.judging < judging,
            None => played > self.dropped_before,
        }
    }

    /// Take in a reviewed game, from the side the player had. False when
    /// it's here already, isn't finished, or nobody knows which side was
    /// theirs.
    pub fn take_in(&mut self, saved: &SavedGame, review: &GameReview) -> bool {
        let played = saved.sort_time() as i64;
        let Some(side) = saved.player else { return false };
        if !saved.is_finished() || !self.wants(&saved.id, played, review.judging) {
            return false;
        }
        // Taken in before from an older review: its facts and positions go,
        // keeping how practising each position was going.
        let progress = if self.games.contains_key(&saved.id) { self.retake(&saved.id) } else { Vec::new() };
        let Ok(game) = Game::from_pgn(&saved.pgn) else { return false };
        if game.moves.len() < review.moves.len() || review.evals_white.len() != review.moves.len() + 1 {
            return false;
        }
        let mut insights = game_insights(&game, review, side);
        // The store knows the result even where the PGN doesn't say.
        if let Some(r) = saved.result {
            use crate::report::Outcome;
            insights.outcome = match r {
                PlayerResult::Won => Outcome::Win,
                PlayerResult::Lost => Outcome::Loss,
                PlayerResult::Drew => Outcome::Draw,
            };
        }
        self.games.insert(
            saved.id.clone(),
            OwnGame {
                played,
                kind: saved.kind,
                opponent: saved.opponent.clone(),
                result: saved.result,
                insights,
                judging: review.judging,
            },
        );
        let here =
            Occurrence { game: saved.id.clone(), played, kind: saved.kind, opponent: saved.opponent.clone() };
        for mut m in mistakes_of(&game, review, side, &here) {
            let key = position_key(&m.position.fen);
            if let Some(old) = progress.iter().find(|o| position_key(&o.position.fen) == key) {
                m.step = old.step;
                m.due = old.due;
                m.tries = old.tries;
                m.right = old.right;
                m.learned = old.learned;
            }
            self.add_mistake(m);
        }
        self.tidy();
        true
    }

    /// The same position gone wrong again counts as one, starting over: it
    /// wasn't learned after all.
    fn add_mistake(&mut self, m: OwnMistake) {
        let key = position_key(&m.position.fen);
        let Some(old) = self.mistakes.iter_mut().find(|o| position_key(&o.position.fen) == key) else {
            self.mistakes.push(m);
            return;
        };
        // Looking back through older games adds to the count alone.
        let newest = m.latest().played > old.latest().played;
        old.games.extend(m.games);
        old.games.sort_by_key(|g| std::cmp::Reverse(g.played));
        if newest {
            old.position.pitfall = m.position.pitfall;
            old.position.lead_in_fen = m.position.lead_in_fen;
            old.position.lead_in = m.position.lead_in;
            old.miss = m.miss;
            old.cost = m.cost;
            old.step = 0;
            old.learned = false;
            old.due = m.due;
        }
    }

    fn tidy(&mut self) {
        while self.games.len() > KEEP_GAMES {
            let Some((id, played)) =
                self.games.iter().min_by_key(|(_, g)| g.played).map(|(id, g)| (id.clone(), g.played))
            else {
                break;
            };
            self.games.remove(&id);
            self.dropped_before = self.dropped_before.max(played);
        }
        if self.mistakes.len() > KEEP_MISTAKES {
            // Learned ones go first, then the oldest never tried.
            self.mistakes.sort_by_key(|m| (m.learned, m.tries == 0, std::cmp::Reverse(m.latest().played)));
            self.mistakes.truncate(KEEP_MISTAKES);
        }
    }

    /// Takes a game out to take it in again from a newer review: like
    /// [`forget`](Self::forget), but returns the positions that went wrong
    /// in it alone, so their practice carries on.
    fn retake(&mut self, game: &str) -> Vec<OwnMistake> {
        self.games.remove(game);
        let mut gone = Vec::new();
        self.mistakes.retain_mut(|m| {
            m.games.retain(|g| g.game != game);
            if m.games.is_empty() {
                gone.push(m.clone());
                false
            } else {
                true
            }
        });
        gone
    }

    /// The player deleted a game: its facts go, and the positions that went
    /// wrong in no other game.
    pub fn forget(&mut self, game: &str) {
        self.games.remove(game);
        self.mistakes.retain_mut(|m| {
            m.games.retain(|g| g.game != game);
            !m.games.is_empty()
        });
    }

    pub fn mistake(&self, id: &str) -> Option<&OwnMistake> {
        self.mistakes.iter().find(|m| m.id == id)
    }

    fn fitting(&self, finding: Option<FindingKind>) -> impl Iterator<Item = &OwnMistake> {
        self.mistakes.iter().filter(move |m| finding.is_none_or(|f| m.fits(f)))
    }

    /// How many there are, all of them or those that work on `finding`.
    pub fn counts(&self, finding: Option<FindingKind>, now: i64) -> OwnCounts {
        let mut c = OwnCounts::default();
        for m in self.fitting(finding) {
            if m.learned {
                c.learned += 1;
            } else if m.due <= now {
                c.ready += 1;
            } else {
                c.waiting += 1;
                c.next = Some(c.next.map_or(m.due, |n: i64| n.min(m.due)));
            }
        }
        if c.ready > 0 {
            c.next = None;
        }
        c
    }

    /// The next position to practise: ones tried before that are due again,
    /// then new ones, the ones that keep happening and the newest games
    /// first. `seen` are the ones already shown in this sitting, the latest
    /// last: they come round again only after the rest, and two from one game
    /// don't follow each other while there are others. With none due, `early`
    /// gives the one that is due soonest.
    pub fn pick(&self, finding: Option<FindingKind>, seen: &[String], early: bool, now: i64) -> Option<OwnPick<'_>> {
        let last_game = seen.last().and_then(|id| self.mistake(id)).map(|m| m.latest().game.as_str());
        let shown = |m: &OwnMistake| seen.iter().rposition(|id| *id == m.id);
        self.fitting(finding)
            .filter(|m| !m.learned && (early || m.due <= now))
            .min_by_key(|m| {
                let waiting = m.due > now;
                let again = m.tries > 0;
                (
                    shown(m),
                    waiting,
                    !again,
                    if again || waiting { m.due } else { 0 },
                    last_game == Some(m.latest().game.as_str()),
                    std::cmp::Reverse((m.games.len(), m.latest().played, m.cost)),
                )
            })
            .map(|mistake| OwnPick { mistake, early: mistake.due > now })
    }

    /// Record a try: the first move (SAN), and the stretch's verdict on it. Best,
    /// excellent and good are right, and so is an inaccuracy the game's
    /// review found as good; the game's own mistake never is. Getting it right before it is
    /// due doesn't move it on, so it can't be learned in one sitting.
    pub fn record(&mut self, id: &str, first_move: &str, verdict: Verdict, now: i64) -> Option<OwnResult> {
        let m = self.mistakes.iter_mut().find(|m| m.id == id)?;
        let same = |a: &str, b: &str| a.trim_end_matches(['+', '#']) == b.trim_end_matches(['+', '#']);
        let same_move = m.position.pitfall.as_deref().is_some_and(|p| same(p, first_move));
        // A move the game's review listed as good is right though it reads as
        // a slip here, but never against a verdict of a mistake.
        let listed = m.position.good_moves.iter().any(|g| same(g, first_move));
        let right = !same_move && (!verdict.is_error() || listed && verdict < Verdict::Mistake);
        m.tries += 1;
        if right {
            m.right += 1;
            if m.due <= now && !m.learned {
                match AGAIN_DAYS.get(usize::from(m.step)) {
                    Some(days) => m.due = now + days * DAY,
                    None => m.learned = true,
                }
                m.step += 1;
            }
        } else {
            m.step = 0;
            m.learned = false;
            m.due = now + MISSED_BACK_AFTER;
        }
        Some(OwnResult { right, same_move, learned: m.learned, back: m.due })
    }

    /// The report over the newest games.
    pub fn report(&self) -> OwnReport {
        let mut newest: Vec<&OwnGame> = self.games.values().collect();
        newest.sort_by_key(|g| std::cmp::Reverse(g.played));
        let recent: Vec<&GameInsights> = newest.iter().take(REPORT_GAMES).map(|g| &g.insights).collect();
        let before: Vec<&GameInsights> =
            newest.iter().skip(REPORT_GAMES.min(newest.len() / 2)).take(REPORT_GAMES).map(|g| &g.insights).collect();
        // With fewer than two full sets, the newer half against the older.
        let lately: Vec<&GameInsights> =
            newest.iter().take(REPORT_GAMES.min(newest.len() / 2)).map(|g| &g.insights).collect();
        let compare = lately.len() >= COMPARE_MIN_GAMES && before.len() >= COMPARE_MIN_GAMES;
        let count = |r: PlayerResult| newest.iter().take(REPORT_GAMES).filter(|g| g.result == Some(r)).count() as u32;
        OwnReport {
            games: recent.len() as u32,
            wins: count(PlayerResult::Won),
            draws: count(PlayerResult::Drew),
            losses: count(PlayerResult::Lost),
            findings: findings(&recent),
            blunders: blunder_rate(if compare { &lately } else { &recent }),
            blunders_before: compare.then(|| blunder_rate(&before)),
        }
    }
}

fn blunder_rate(games: &[&GameInsights]) -> BlunderRate {
    let blunders: usize =
        games.iter().map(|g| g.misses.iter().filter(|(_, _, v)| *v == Verdict::Blunder).count()).sum();
    BlunderRate {
        games: games.len() as u32,
        per_game: if games.is_empty() { 0.0 } else { blunders as f32 / games.len() as f32 },
    }
}

/// The position without its move counters.
fn position_key(fen: &str) -> String {
    fen.split(' ').take(4).collect::<Vec<_>>().join(" ")
}

/// The blunders in a reviewed game worth practising, for one side: the
/// [`PER_GAME`] that cost most, in game order.
fn mistakes_of(game: &Game, review: &GameReview, side: Side, here: &Occurrence) -> Vec<OwnMistake> {
    let positions = game.positions();
    let mut found: Vec<(usize, OwnMistake)> = review
        .moves
        .iter()
        .filter(|j| j.mover == side && j.verdict == Verdict::Blunder)
        .filter_map(|j| {
            let position = practice_position(j, &here.game, review.options.level.unwrap_or(DEFAULT_LEVEL), game, &positions)?;
            let mistake = OwnMistake {
                id: position.id.clone(),
                games: vec![here.clone()],
                position,
                miss: j.miss.unwrap_or(MissKind::Positional),
                cost: cost_of(j),
                chance: j.win_chance_before,
                step: 0,
                due: here.played + FIRST_AFTER,
                tries: 0,
                right: 0,
                learned: false,
            };
            Some((j.ply, mistake))
        })
        .collect();
    found.sort_by_key(|(_, m)| std::cmp::Reverse(m.cost));
    let mut kept: Vec<(usize, OwnMistake)> = Vec::new();
    for (ply, m) in found {
        if kept.len() < PER_GAME && kept.iter().all(|(p, _)| p.abs_diff(ply) >= APART) {
            kept.push((ply, m));
        }
    }
    kept.sort_by_key(|(ply, _)| *ply);
    kept.into_iter().map(|(_, m)| m).collect()
}

/// What a blunder cost: mostly the winning chance it lost, so missing a mate
/// in a game that's won anyway comes after hanging a queen in a level one.
fn cost_of(j: &MoveJudgement) -> i32 {
    (j.win_chance_loss * 100.0).round() as i32 + 5 * j.stake.clamp(0, 9)
}

/// The position before a judged blunder, ready to practise, scored from the
/// lines the review kept. None when there's nothing to practise: a lost
/// position, or only one move.
fn practice_position(
    j: &MoveJudgement,
    game_id: &str,
    level: u16,
    game: &Game,
    positions: &[Chess],
) -> Option<PackPosition> {
    let pos = positions.get(j.ply)?;
    // The review and the game must agree on the position.
    if parse_fen(&j.fen_before).as_ref().map(fen) != Some(fen(pos)) {
        return None;
    }
    let lines = j
        .candidates
        .iter()
        .enumerate()
        .map(|(i, c)| EngineLine {
            rank: i as u32 + 1,
            depth: 0,
            score: c.score,
            pv: to_uci(pos, &c.line),
            wdl: None,
        })
        .collect();
    let analysis = Analysis { lines };
    let pitfall = Pitfall { played: j.played.san.clone(), loss: j.win_chance_loss };
    let scored = score_mistake(pos, &analysis, pitfall)?;
    let lead_in = j.ply.checked_sub(1).map(|i| {
        let m = game.moves[i];
        (fen(&positions[i]), SanPlus::from_move(positions[i].clone(), m).to_string())
    });
    Some(PackPosition {
        id: format!("{game_id}-{}", j.ply),
        fen: fen(pos),
        lead_in_fen: lead_in.as_ref().map(|(f, _)| f.clone()),
        lead_in: lead_in.map(|(_, m)| m).into_iter().collect(),
        side: j.mover,
        phase: j.phase,
        band: level / 200 * 200,
        rating: pack_rating(level, &scored),
        length: scored.length,
        tier: scored.tier,
        payoff: scored.payoff.into(),
        area: FindingKind::of(j.miss.unwrap_or(MissKind::Positional))
            .map_or(crate::report::Focus::BlunderCheck, FindingKind::area),
        best: scored.best,
        good_moves: good_moves(j, pos),
        pitfall: Some(j.played.san.clone()),
        source: String::new(),
    })
}

/// The moves the review saw that count as getting it right: about as good as
/// the best one for the player's chances, and on the board. In a won game
/// the chances alone would let nearly anything through, the blunder too.
fn good_moves(j: &MoveJudgement, pos: &Chess) -> Vec<String> {
    let value = |c: &Candidate| settle_line(pos, &to_uci(pos, &c.line), pos.turn()).value();
    let Some(best) = j.candidates.first() else { return Vec::new() };
    let worth = value(best);
    j.candidates
        .iter()
        .filter(|c| f64::from(best.win_chance - c.win_chance) <= GOOD_MOVE_MARGIN)
        .filter(|c| c.san != j.played.san && value(c) >= worth - 1)
        .map(|c| c.san.clone())
        .collect()
}

/// A line in SAN as UCI, as far as it's legal.
fn to_uci(start: &Chess, line: &[String]) -> Vec<String> {
    let mut pos = start.clone();
    let mut out = Vec::new();
    for san in line {
        let Some(m) = san.parse::<SanPlus>().ok().and_then(|s| s.san.to_move(&pos).ok()) else { break };
        out.push(UciMove::from_standard(m).to_string());
        pos.play_unchecked(m);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::{Engine, EngineError, Score, SearchLimits};
    use crate::games::FORMAT;
    use crate::play::EndReason;
    use crate::review::{ReviewOptions, analysis, review_game};
    use std::collections::HashMap;

    struct TableEngine(HashMap<String, Analysis>);

    impl Engine for TableEngine {
        fn name(&self) -> String {
            "table".into()
        }
        fn analyse(&mut self, fen: &str, _: &SearchLimits, _: u32) -> Result<Analysis, EngineError> {
            Ok(self.0.get(fen).cloned().unwrap_or_default())
        }
    }

    const PGN: &str = "[Result \"1-0\"]\n\n1. e4 e5 2. Qh5 Nc6 3. Bc4 Nf6 4. Qxf7# 1-0";

    /// The scholar's mate, played on day `day` with the player on `side`.
    fn scholars(id: &str, day: i64, side: Side) -> (SavedGame, GameReview) {
        let g = Game::from_pgn(PGN).unwrap();
        let pos = g.positions();
        let f = |i: usize| fen(&pos[i]);
        let mut t = HashMap::new();
        t.insert(f(0), analysis(vec![(Score::Cp(30), vec!["e2e4"])]));
        t.insert(f(1), analysis(vec![(Score::Cp(-30), vec!["e7e5"])]));
        t.insert(f(2), analysis(vec![(Score::Cp(30), vec!["g1f3"])]));
        t.insert(f(3), analysis(vec![(Score::Cp(20), vec!["b8c6"])]));
        t.insert(f(4), analysis(vec![(Score::Cp(-10), vec!["g1f3"])]));
        t.insert(
            f(5),
            analysis(vec![
                (Score::Cp(-20), vec!["g7g6", "h5f3"]),
                (Score::Cp(-25), vec!["d8e7", "g1f3"]),
                (Score::Mate(-1), vec!["g8f6", "h5f7"]),
            ]),
        );
        t.insert(f(6), analysis(vec![(Score::Mate(1), vec!["h5f7"])]));
        let options = ReviewOptions { side: Some(side), ..Default::default() };
        let review = review_game(&mut TableEngine(t), &g, &options, &mut |_, _| {}).unwrap();
        let ended = (day * DAY) as u64;
        let won = side == Side::White;
        let saved = SavedGame {
            format: FORMAT,
            id: id.into(),
            kind: GameKind::ChessCom,
            pgn: PGN.into(),
            player: Some(side),
            opponent: Opponent::default(),
            result: Some(if won { PlayerResult::Won } else { PlayerResult::Lost }),
            end: Some(EndReason::Checkmate),
            plies: 7,
            started: ended,
            ended: Some(ended),
            updated: ended,
            url: None,
            time_class: None,
            recorded: false,
            play: None,
            review_judging: 0,
        };
        (saved, review)
    }

    /// The same game with another blunder position: for tests of picking.
    fn copy_of(own: &OwnGames, id: &str, game: &str, fen: &str, played: i64, cost: i32) -> OwnMistake {
        let mut m = own.mistakes[0].clone();
        m.id = id.into();
        m.games = vec![Occurrence { game: game.into(), played, ..own.mistakes[0].games[0].clone() }];
        m.position.id = id.into();
        m.position.fen = fen.into();
        m.due = played + FIRST_AFTER;
        m.cost = cost;
        m
    }

    #[test]
    fn a_blunder_comes_back_from_the_side_the_player_had() {
        let mut own = OwnGames::new();
        let (g, r) = scholars("a", 100, Side::Black);
        assert!(own.take_in(&g, &r));
        assert!(!own.take_in(&g, &r), "once");
        assert_eq!(own.mistakes.len(), 1);
        let m = &own.mistakes[0];
        assert_eq!(m.id, "a-5");
        assert_eq!(m.position.side, Side::Black);
        assert_eq!(m.position.pitfall.as_deref(), Some("Nf6"));
        assert_eq!(m.position.lead_in, ["Bc4"]);
        assert_eq!(m.position.good_moves, ["g6", "Qe7"]);
        assert_eq!(m.miss, MissKind::AllowedMate);
        assert!(m.fits(FindingKind::GotMated) && m.fits(FindingKind::SlowStart) && !m.fits(FindingKind::LostWins));

        // The same game with White: nothing of theirs went wrong, and Black's
        // blunder isn't theirs.
        let mut white = OwnGames::new();
        let (g, r) = scholars("w", 100, Side::White);
        assert!(white.take_in(&g, &r));
        assert!(white.mistakes.is_empty());
        assert_eq!(white.report().wins, 1);

        // Nobody knows whose side it was, or it isn't over.
        let (mut g, r) = scholars("b", 100, Side::Black);
        g.player = None;
        assert!(!own.take_in(&g, &r));
        let (mut g, r) = scholars("c", 100, Side::Black);
        g.result = None;
        assert!(!own.take_in(&g, &r));
    }

    #[test]
    fn a_review_is_marked_with_the_judging_that_made_it() {
        use crate::review::JUDGING_VERSION;
        let store = crate::games::tests::temp_store("judging");
        let (game, review) = scholars("g", 100, Side::Black);
        assert_eq!(review.judging, JUDGING_VERSION, "a new review is marked");
        store.save(&game).unwrap();
        // A review as saved before reviews were marked: no "judging" at all.
        let mut json = serde_json::to_value(&review).unwrap();
        json.as_object_mut().unwrap().remove("judging");
        let old: GameReview = serde_json::from_value(json).unwrap();
        assert_eq!(old.judging, 0);
        assert!(!old.is_current());
        store.save_review("g", &old).unwrap();
        let row = store.list().remove(0);
        assert!(row.has_review && !row.review_is_current, "out of date");

        store.save_review("g", &review).unwrap();
        assert!(store.list()[0].review_is_current);
        assert_eq!(store.load("g").unwrap().review_judging, JUDGING_VERSION);
        // Saving the game again (as a game being played is, every move)
        // keeps the mark.
        store.save(&game).unwrap();
        assert!(store.list()[0].review_is_current);
        let _ = std::fs::remove_dir_all(store.dir());
    }

    #[test]
    fn a_game_reviewed_again_is_taken_in_again_once_keeping_its_practice() {
        let mut own = OwnGames::new();
        let (g, mut r) = scholars("a", 100, Side::Black);
        // Taken in from a review saved before reviews were marked.
        r.judging = 0;
        assert!(own.take_in(&g, &r));
        let now = 100 * DAY + FIRST_AFTER;
        own.record("a-5", "g6", Verdict::Good, now).unwrap();
        let before = own.mistakes[0].clone();
        assert_eq!(before.tries, 1);
        assert!(!own.take_in(&g, &r), "the same old review again is nothing new");

        // Its review made again by this app's judging: taken in again.
        r.judging = crate::review::JUDGING_VERSION;
        assert!(own.wants("a", 100 * DAY, r.judging));
        assert!(own.take_in(&g, &r));
        assert_eq!(own.games.len(), 1, "one game, not two");
        assert_eq!(own.mistakes.len(), 1, "one position, not two");
        let after = &own.mistakes[0];
        assert_eq!(after.games.len(), 1);
        assert_eq!((after.tries, after.right, after.step, after.due), (before.tries, before.right, before.step, before.due));
        assert_eq!(own.games["a"].judging, crate::review::JUDGING_VERSION);
        assert!(!own.take_in(&g, &r), "and then once only");
        assert_eq!(own.report().games, 1);
    }

    #[test]
    fn it_comes_back_days_later_until_its_learned() {
        let mut own = OwnGames::new();
        let (g, r) = scholars("a", 100, Side::Black);
        own.take_in(&g, &r);
        let played = 100 * DAY;
        assert!(own.pick(None, &[], false, played + DAY).is_none(), "not the day after");
        assert!(own.pick(None, &[], true, played + DAY).unwrap().early);
        assert_eq!(own.counts(None, played).next, Some(played + FIRST_AFTER));

        let mut now = played + FIRST_AFTER;
        assert_eq!(own.pick(None, &[], false, now).unwrap().mistake.id, "a-5");
        // The same slip, however the stretch judged it.
        let r = own.record("a-5", "Nf6", Verdict::Good, now).unwrap();
        assert!(!r.right && r.same_move);
        assert_eq!(r.back, now + MISSED_BACK_AFTER);
        now = r.back;
        // A move the review listed, unless the stretch calls it a mistake.
        assert!(!own.clone().record("a-5", "Qe7", Verdict::Blunder, now).unwrap().right);
        // Right, but practised again at once: that doesn't move it on.
        let first = own.record("a-5", "Qe7", Verdict::Inaccuracy, now).unwrap();
        assert!(first.right && !first.learned);
        assert_eq!(first.back, now + AGAIN_DAYS[0] * DAY);
        let again = own.record("a-5", "g6", Verdict::Good, now + 60).unwrap();
        assert!(again.right && again.back == first.back);
        now = first.back;
        let second = own.record("a-5", "g6", Verdict::Good, now).unwrap();
        assert_eq!(second.back, now + AGAIN_DAYS[1] * DAY);
        now = second.back;
        assert!(own.record("a-5", "Qf6", Verdict::Good, now).unwrap().learned, "a strong move the review didn't list counts");
        assert!(own.pick(None, &[], true, now + 100 * DAY).is_none());
        assert_eq!(own.counts(None, now), OwnCounts { learned: 1, ..Default::default() });
        assert_eq!(own.mistakes[0].tries, 5);

        // The same blunder in a new game: it starts over.
        let (g, r) = scholars("b", 200, Side::Black);
        own.take_in(&g, &r);
        assert_eq!(own.mistakes.len(), 1);
        let m = &own.mistakes[0];
        assert_eq!((m.games.len(), m.learned, m.step, m.latest().game.as_str()), (2, false, 0, "b"));
        // An older game with it only counts.
        let (g, r) = scholars("c", 50, Side::Black);
        own.take_in(&g, &r);
        assert_eq!((own.mistakes[0].games.len(), own.mistakes[0].latest().game.as_str()), (3, "b"));
        // Deleting one of the games keeps it for the others.
        own.forget("b");
        assert_eq!((own.mistakes[0].games.len(), own.mistakes[0].latest().game.as_str()), (2, "a"));
        assert!(own.record("nothing", "e4", Verdict::Good, now).is_none());
    }

    #[test]
    fn picks_the_due_ones_first_and_mixes_the_games() {
        let mut own = OwnGames::new();
        let (g, r) = scholars("a", 100, Side::Black);
        own.take_in(&g, &r);
        let fens: Vec<String> = Game::from_pgn(PGN).unwrap().positions().iter().map(fen).collect();
        let b1 = copy_of(&own, "b-1", "b", &fens[1], 105 * DAY, 9);
        let b2 = copy_of(&own, "b-2", "b", &fens[2], 105 * DAY, 3);
        let mut again = copy_of(&own, "c-1", "c", &fens[3], 90 * DAY, 3);
        again.tries = 1;
        own.mistakes.extend([b2, b1, again]);
        let now = 120 * DAY;
        assert_eq!(own.counts(None, now).ready, 4);
        assert_eq!(own.pick(None, &[], false, now).unwrap().mistake.id, "c-1", "tried before");
        own.record("c-1", "zz", Verdict::Blunder, now);
        assert_eq!(own.pick(None, &["c-1".into()], false, now).unwrap().mistake.id, "b-1", "newest game, most lost");
        own.record("b-1", "zz", Verdict::Blunder, now);
        assert_eq!(own.pick(None, &["b-1".into()], false, now).unwrap().mistake.id, "a-5", "another game next");
        // Asked for another each time, every one comes up before any again.
        let mut seen: Vec<String> = Vec::new();
        for _ in 0..4 {
            let next = own.pick(None, &seen, true, now).unwrap().mistake.id.clone();
            assert!(!seen.contains(&next), "{next} after {seen:?}");
            seen.push(next);
        }
        assert_eq!(own.pick(None, &seen, true, now).unwrap().mistake.id, seen[0], "then round again");
        assert!(own.pick(Some(FindingKind::LeftPieces), &[], true, now).is_none());

        own.forget("b");
        assert_eq!(own.mistakes.len(), 2);
        let back = OwnGames::from_json(&own.to_json()).unwrap();
        assert_eq!(back, own);
        assert!(OwnGames::from_json(&own.to_json().replacen("\"version\":1", "\"version\":2", 1)).is_err());
    }

    #[test]
    fn the_report_reads_the_newest_games_and_compares() {
        let mut own = OwnGames::new();
        // Twelve losses, then ten wins.
        for day in 0..12 {
            let (g, r) = scholars(&format!("l{day}"), 10 + day, Side::Black);
            own.take_in(&g, &r);
        }
        let report = own.report();
        assert_eq!((report.games, report.losses), (12, 12));
        assert_eq!(report.findings[0].kind, FindingKind::GotMated);
        assert_eq!(report.blunders_before.unwrap().per_game, 1.0);
        for day in 0..30 {
            let (g, r) = scholars(&format!("w{day}"), 100 + day, Side::White);
            own.take_in(&g, &r);
        }
        let report = own.report();
        assert_eq!((report.games, report.wins), (20, 20));
        assert!(report.findings.is_empty());
        assert_eq!(report.blunders.per_game, 0.0);
        assert_eq!(report.blunders_before.unwrap().per_game, 0.5, "ten wins and ten of the losses");
    }

    #[test]
    fn only_so_many_games_are_kept_and_dropped_ones_stay_dropped() {
        let mut own = OwnGames::new();
        let (g, r) = scholars("x", 0, Side::White);
        for day in 0..KEEP_GAMES as i64 + 5 {
            let mut g = g.clone();
            g.id = format!("g{day}");
            g.ended = Some(((day + 1) * DAY) as u64);
            own.take_in(&g, &r);
        }
        assert_eq!(own.games.len(), KEEP_GAMES);
        assert!(!own.wants("g0", DAY, 0));
        assert!(own.wants("new", 1000 * DAY, 0));
    }
}
