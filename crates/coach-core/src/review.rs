//! Judging moves and reviewing whole games.
//!
//! [`judge_move`] answers the coach's core question for one move: was it good,
//! and why (or what did it miss, and what happens next)? [`review_game`] runs
//! the same judgement over every move of a game and picks the key moments.

use serde::{Deserialize, Serialize};
use shakmaty::uci::UciMove;
use shakmaty::{Chess, Color, Move, Position};

use crate::engine::{Analysis, Engine, EngineError, EngineLine, Score, SearchLimits};
use crate::facts::{self, Concept, Fact, MoveContext, Phase};
use crate::game::{self, Game, GameHeaders, Ply, Side};
use crate::ideas::{self, MoveIdea};
use crate::openings::Opening;

/// How many plies of the opponent's reply line we keep for display.
const REFUTATION_PLIES: usize = 6;
/// How many plies of the best line we keep for display.
const BEST_LINE_PLIES: usize = 6;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ReviewOptions {
    pub limits: SearchLimits,
    /// Lines per position. Two or more lets the coach spot only-moves and say
    /// why alternatives fail.
    pub multipv: u32,
    /// How many key moments to pick per reviewed side.
    pub key_moments: usize,
    /// Review one side only (e.g. the user's), or both when None.
    pub side: Option<Side>,
    /// When set, the key moments found with `limits` are analysed again with
    /// these (deeper) limits before the review is finished.
    pub deepen: Option<SearchLimits>,
}

impl Default for ReviewOptions {
    fn default() -> Self {
        ReviewOptions {
            limits: SearchLimits::depth(14),
            multipv: 3,
            key_moments: 5,
            side: None,
            deepen: None,
        }
    }
}

/// How good a move was, from the drop in winning chances.
#[derive(Copy, Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Verdict {
    Best,
    Excellent,
    Good,
    Inaccuracy,
    Mistake,
    Blunder,
}

impl Verdict {
    /// Thresholds on the loss in winning chances (0.0 to 1.0). The three bad
    /// bands match the ones Lichess uses.
    pub fn from_loss(loss: f64, played_best: bool) -> Verdict {
        if played_best {
            Verdict::Best
        } else if loss < 0.02 {
            Verdict::Excellent
        } else if loss < 0.10 {
            Verdict::Good
        } else if loss < 0.20 {
            Verdict::Inaccuracy
        } else if loss < 0.30 {
            Verdict::Mistake
        } else {
            Verdict::Blunder
        }
    }

    pub fn is_error(self) -> bool {
        self >= Verdict::Inaccuracy
    }

    pub fn name(self) -> &'static str {
        match self {
            Verdict::Best => "best move",
            Verdict::Excellent => "excellent",
            Verdict::Good => "good",
            Verdict::Inaccuracy => "inaccuracy",
            Verdict::Mistake => "mistake",
            Verdict::Blunder => "blunder",
        }
    }

    pub fn symbol(self) -> &'static str {
        match self {
            Verdict::Inaccuracy => "?!",
            Verdict::Mistake => "?",
            Verdict::Blunder => "??",
            _ => "",
        }
    }
}

/// What kind of miss an error was. This is what the coach teaches from.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MissKind {
    /// Let them force checkmate.
    AllowedMate,
    /// Left a piece where it could be taken.
    HungPiece,
    /// They were already threatening to take something, and the move didn't
    /// deal with it.
    IgnoredThreat,
    /// Allowed a tactic (a fork, or a sequence that wins material).
    AllowedTactic,
    /// Had a forced checkmate and missed it.
    MissedMate,
    /// Had a tactic of your own (winning material, a fork, an only move) and missed it.
    MissedTactic,
    /// No tactic either way: a positional or long-term slip.
    Positional,
}

impl MissKind {
    /// Short label for the kind of miss, e.g. "hung a piece".
    pub fn name(self) -> &'static str {
        match self {
            MissKind::AllowedMate => "allowed mate",
            MissKind::HungPiece => "hung a piece",
            MissKind::IgnoredThreat => "missed their threat",
            MissKind::AllowedTactic => "allowed a tactic",
            MissKind::MissedMate => "missed a mate",
            MissKind::MissedTactic => "missed a tactic",
            MissKind::Positional => "positional",
        }
    }

    fn from_facts(facts: &[Fact]) -> MissKind {
        let find = |f: fn(&Fact) -> bool| facts.iter().any(f);
        if find(|f| matches!(f, Fact::AllowsMate { .. })) {
            MissKind::AllowedMate
        } else if find(|f| matches!(f, Fact::HangingPiece { already_attacked: true, .. })) {
            MissKind::IgnoredThreat
        } else if find(|f| matches!(f, Fact::HangingPiece { .. })) {
            MissKind::HungPiece
        } else if find(|f| matches!(f, Fact::MissedMate { .. })) {
            MissKind::MissedMate
        } else if find(|f| matches!(f, Fact::AllowsFork { .. } | Fact::LosesMaterial { .. })) {
            MissKind::AllowedTactic
        } else if find(|f| {
            matches!(
                f,
                Fact::MissedFork { .. } | Fact::MissedMaterial { .. } | Fact::OnlyMove { found: false, .. }
            )
        }) {
            MissKind::MissedTactic
        } else {
            MissKind::Positional
        }
    }
}

/// One of the engine's top moves in the position before the move, with the
/// line that follows it. The best move comes first.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Candidate {
    pub san: String,
    pub uci: String,
    /// The engine's line starting with this move (SAN).
    pub line: Vec<String>,
    /// From the mover's point of view.
    pub score: Score,
    pub win_chance: f32,
    /// What the move is for, from the board.
    pub idea: Option<MoveIdea>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MoveRef {
    pub san: String,
    pub uci: String,
}

/// The coach's judgement of one move.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct MoveJudgement {
    /// 0-based index of the move in the game.
    pub ply: usize,
    pub move_number: u32,
    pub mover: Side,
    pub fen_before: String,
    pub played: MoveRef,
    /// The engine's choice, when it differs from the move played.
    pub best: Option<MoveRef>,
    /// The engine's line from the position before the move (SAN).
    pub best_line: Vec<String>,
    /// What happens after the move played: their best reply and the
    /// continuation (SAN, starting with their move).
    pub refutation: Vec<String>,
    /// Evaluations from the mover's point of view.
    pub eval_before: Score,
    pub eval_after: Score,
    pub win_chance_before: f32,
    pub win_chance_after: f32,
    /// Drop in winning chances, 0.0 to 1.0.
    pub win_chance_loss: f32,
    /// Lichess-style move accuracy, 0 to 100.
    pub accuracy: f32,
    pub verdict: Verdict,
    /// Set for inaccuracies, mistakes and blunders.
    pub miss: Option<MissKind>,
    pub facts: Vec<Fact>,
    pub concept: Concept,
    pub phase: Phase,
    /// The engine's top moves before the move, best first, each with its
    /// line: the other plans there were. Empty in reviews saved before this
    /// field existed.
    #[serde(default)]
    pub candidates: Vec<Candidate>,
    /// What the move played is for, from the board and their reply.
    #[serde(default)]
    pub played_idea: Option<MoveIdea>,
}

impl MoveJudgement {
    /// "14. Nf6" or "14... Nf6".
    pub fn label(&self) -> String {
        let dots = if self.mover == Side::White { "." } else { "..." };
        format!("{}{} {}", self.move_number, dots, self.played.san)
    }
}

/// Side-to-move evaluation of a position, or None if the engine gave nothing.
fn position_eval(pos: &Chess, analysis: &Analysis) -> Option<Score> {
    if pos.is_checkmate() {
        Some(Score::Mate(0))
    } else if pos.is_game_over() {
        Some(Score::Cp(0))
    } else {
        analysis.best().map(|l| l.score)
    }
}

/// Judge one move from the engine's analysis of the positions before and
/// after it. Pure: no engine calls, so it can be tested with fixed lines.
pub fn judge(ply: &Ply, before: &Analysis, after: &Analysis) -> MoveJudgement {
    let mover = ply.mover();
    let best_line_uci: &[String] = before.best().map(|l| l.pv.as_slice()).unwrap_or(&[]);
    let best_move: Option<Move> = best_line_uci.first().and_then(|u| facts::parse_uci(&ply.before, u));
    let played_best = best_move == Some(ply.mv);

    let eval_before = position_eval(&ply.before, before).unwrap_or(Score::Cp(0));
    let (eval_after, chance_after) = if ply.after.is_checkmate() {
        let shown = if let Score::Mate(n) = eval_before { Score::Mate(n.max(1)) } else { Score::Mate(1) };
        (shown, 1.0)
    } else {
        let s = position_eval(&ply.after, after).map(Score::flip).unwrap_or(eval_before);
        (s, s.win_chance())
    };
    let chance_before = eval_before.win_chance();
    // Two separate searches can disagree slightly; the best move loses nothing.
    let loss = if played_best { 0.0 } else { (chance_before - chance_after).max(0.0) };
    let verdict = Verdict::from_loss(loss, played_best);

    let fact_list = facts::find_facts(&MoveContext {
        before: &ply.before,
        played: ply.mv,
        after: &ply.after,
        last_move: ply.last,
        before_lines: &before.lines,
        after_lines: &after.lines,
    });

    let reply_pv: Vec<String> = after.best().map(|l| l.pv.clone()).unwrap_or_default();
    let refutation = after
        .best()
        .map(|l| facts::san_line(&ply.after, &l.pv, REFUTATION_PLIES))
        .unwrap_or_default();

    MoveJudgement {
        ply: ply.index,
        move_number: ply.move_number(),
        mover: mover.into(),
        fen_before: game::fen(&ply.before),
        played: MoveRef { san: ply.san(), uci: ply.uci() },
        best: match (best_move, played_best) {
            (Some(m), false) => Some(MoveRef {
                san: facts::san_line(&ply.before, &best_line_uci[..1], 1).remove(0),
                uci: UciMove::from_standard(m).to_string(),
            }),
            _ => None,
        },
        best_line: facts::san_line(&ply.before, best_line_uci, BEST_LINE_PLIES),
        refutation,
        eval_before,
        eval_after,
        win_chance_before: chance_before as f32,
        win_chance_after: chance_after as f32,
        win_chance_loss: loss as f32,
        accuracy: move_accuracy(loss) as f32,
        verdict,
        miss: verdict.is_error().then(|| MissKind::from_facts(&fact_list)),
        concept: facts::concept(&fact_list),
        facts: fact_list,
        phase: facts::phase(&ply.before),
        candidates: candidates(&ply.before, before, ply.last),
        played_idea: Some(ideas::move_idea(&ply.before, ply.mv, &reply_pv, ply.last)),
    }
}

fn candidates(pos: &Chess, analysis: &Analysis, previous: Option<Move>) -> Vec<Candidate> {
    analysis
        .lines
        .iter()
        .filter_map(|l| {
            let m = facts::parse_uci(pos, l.pv.first()?)?;
            Some(Candidate {
                san: facts::san_line(pos, &l.pv[..1], 1).into_iter().next()?,
                uci: UciMove::from_standard(m).to_string(),
                line: facts::san_line(pos, &l.pv, BEST_LINE_PLIES),
                score: l.score,
                win_chance: l.score.win_chance() as f32,
                idea: Some(ideas::move_idea(pos, m, &l.pv[1..], previous)),
            })
        })
        .collect()
}

/// Lichess's move accuracy formula: 100 for no loss, falling off quickly.
pub fn move_accuracy(loss: f64) -> f64 {
    let pct = loss * 100.0;
    (103.1668 * (-0.04354 * pct).exp() - 3.1669).clamp(0.0, 100.0)
}

fn analyse(
    engine: &mut dyn Engine,
    pos: &Chess,
    options: &ReviewOptions,
) -> Result<Analysis, EngineError> {
    analyse_with(engine, pos, &options.limits, options.multipv)
}

fn analyse_with(
    engine: &mut dyn Engine,
    pos: &Chess,
    limits: &SearchLimits,
    multipv: u32,
) -> Result<Analysis, EngineError> {
    if pos.is_game_over() {
        return Ok(Analysis::default());
    }
    engine.analyse(&game::fen(pos), limits, multipv.max(1))
}

/// Judge a single move in a position: the "how would you move here?" loop.
pub fn judge_move(
    engine: &mut dyn Engine,
    pos: &Chess,
    mv: Move,
    options: &ReviewOptions,
) -> Result<MoveJudgement, EngineError> {
    let mut after = pos.clone();
    after.play_unchecked(mv);
    let ply = Ply { index: 0, before: pos.clone(), mv, after, last: None };
    let before_analysis = analyse(engine, &ply.before, options)?;
    let after_analysis = analyse(engine, &ply.after, options)?;
    Ok(judge(&ply, &before_analysis, &after_analysis))
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SideSummary {
    pub moves: usize,
    /// Mean move accuracy, 0 to 100.
    pub accuracy: f32,
    pub inaccuracies: usize,
    pub mistakes: usize,
    pub blunders: usize,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct GameReview {
    pub headers: GameHeaders,
    pub engine: String,
    pub options: ReviewOptions,
    pub moves: Vec<MoveJudgement>,
    /// Indices into `moves` of the biggest errors, in game order.
    pub key_moments: Vec<usize>,
    /// Indices into `moves` where an only move was found, in game order.
    pub great_moves: Vec<usize>,
    pub white: SideSummary,
    pub black: SideSummary,
    /// Evaluation of every position from White's point of view (moves + 1).
    /// A final checkmate shows as `Mate(1)` when White won, `Mate(-1)` when Black won.
    pub evals_white: Vec<Score>,
    /// The named opening the game reached, from the bundled opening list.
    #[serde(default)]
    pub opening: Option<Opening>,
}

impl GameReview {
    pub fn summary(&self, side: Side) -> &SideSummary {
        match side {
            Side::White => &self.white,
            Side::Black => &self.black,
        }
    }
}

/// Review that grows move by move, so analysis can run while the game is
/// played: push each move as it happens, call [`LiveReview::analyse_next`]
/// whenever the engine is free (on a background thread in the apps), and each
/// move is judged as soon as the positions on both sides of it are analysed.
/// [`LiveReview::finish`] then picks the key moments and, if
/// [`ReviewOptions::deepen`] is set, analyses just those again more deeply.
///
/// Nothing here shows the player a judgement early; when to reveal is the
/// app's choice.
#[derive(Clone)]
pub struct LiveReview {
    headers: GameHeaders,
    options: ReviewOptions,
    positions: Vec<Chess>,
    moves: Vec<Move>,
    analyses: Vec<Option<Analysis>>,
    judgements: Vec<Option<MoveJudgement>>,
    started: bool,
}

impl LiveReview {
    pub fn new(start: Chess, options: ReviewOptions) -> LiveReview {
        LiveReview {
            headers: GameHeaders::default(),
            options,
            positions: vec![start],
            moves: Vec::new(),
            analyses: vec![None],
            judgements: Vec::new(),
            started: false,
        }
    }

    /// A review of a finished game, with every move already pushed.
    pub fn from_game(game: &Game, options: ReviewOptions) -> LiveReview {
        let mut live = LiveReview::new(game.start.clone(), options);
        live.headers = game.headers.clone();
        for &m in &game.moves {
            live.push_unchecked(m);
        }
        live
    }

    pub fn set_headers(&mut self, headers: GameHeaders) {
        self.headers = headers;
    }

    /// Add the next move of the game. Returns false (and changes nothing) if
    /// it is not legal in the current position.
    pub fn push_move(&mut self, mv: Move) -> bool {
        let legal = self.positions.last().is_some_and(|p| p.is_legal(mv));
        if legal {
            self.push_unchecked(mv);
        }
        legal
    }

    fn push_unchecked(&mut self, mv: Move) {
        let mut next = self.positions.last().expect("at least the start position").clone();
        next.play_unchecked(mv);
        self.positions.push(next);
        self.moves.push(mv);
        self.analyses.push(None);
        self.judgements.push(None);
    }

    /// The current position.
    pub fn position(&self) -> &Chess {
        self.positions.last().expect("at least the start position")
    }

    pub fn moves(&self) -> &[Move] {
        &self.moves
    }

    /// Positions not analysed yet.
    pub fn pending(&self) -> usize {
        self.analyses.iter().filter(|a| a.is_none()).count()
    }

    /// The judgement of move `ply` (0-based), once both sides of it are analysed.
    pub fn judgement(&self, ply: usize) -> Option<&MoveJudgement> {
        self.judgements.get(ply)?.as_ref()
    }

    /// Analyse the earliest position still waiting. Returns the plies that
    /// got judged as a result (none if there was nothing to do).
    pub fn analyse_next(&mut self, engine: &mut dyn Engine) -> Result<Vec<usize>, EngineError> {
        let Some(index) = self.analyses.iter().position(Option::is_none) else {
            return Ok(Vec::new());
        };
        if !self.started {
            engine.new_game()?;
            self.started = true;
        }
        let analysis = analyse_with(engine, &self.positions[index], &self.options.limits, self.options.multipv)?;
        self.analyses[index] = Some(analysis);
        Ok(self.rejudge_around(index))
    }

    /// Analyse everything still waiting; `progress` gets (done, total).
    pub fn analyse_all(
        &mut self,
        engine: &mut dyn Engine,
        progress: &mut dyn FnMut(usize, usize),
    ) -> Result<(), EngineError> {
        let total = self.positions.len();
        while self.pending() > 0 {
            self.analyse_next(engine)?;
            progress(total - self.pending(), total);
        }
        Ok(())
    }

    /// Judge the plies on either side of position `index` if both of their
    /// positions are analysed.
    fn rejudge_around(&mut self, index: usize) -> Vec<usize> {
        let mut judged = Vec::new();
        for ply in [index.checked_sub(1), Some(index)].into_iter().flatten() {
            if ply >= self.moves.len() {
                continue;
            }
            if let (Some(before), Some(after)) = (&self.analyses[ply], &self.analyses[ply + 1]) {
                let p = Ply {
                    index: ply,
                    before: self.positions[ply].clone(),
                    mv: self.moves[ply],
                    after: self.positions[ply + 1].clone(),
                    last: ply.checked_sub(1).map(|i| self.moves[i]),
                };
                self.judgements[ply] = Some(judge(&p, before, after));
                judged.push(ply);
            }
        }
        judged
    }

    fn key_moments(&self, moves: &[MoveJudgement]) -> Vec<usize> {
        let wanted = |m: &MoveJudgement| self.options.side.is_none_or(|s| s == m.mover);
        let mut errors: Vec<usize> =
            (0..moves.len()).filter(|&i| wanted(&moves[i]) && moves[i].verdict.is_error()).collect();
        errors.sort_by(|&a, &b| moves[b].win_chance_loss.total_cmp(&moves[a].win_chance_loss));
        let mut key = Vec::new();
        for side in [Side::White, Side::Black] {
            key.extend(errors.iter().copied().filter(|&i| moves[i].mover == side).take(self.options.key_moments));
        }
        key.sort_unstable();
        key
    }

    /// Finish the review: analyse anything left, deepen the key moments if
    /// asked, and assemble the result.
    pub fn finish(mut self, engine: &mut dyn Engine) -> Result<GameReview, EngineError> {
        self.analyse_all(engine, &mut |_, _| {})?;

        if let Some(deep) = self.options.deepen.clone() {
            let current: Vec<MoveJudgement> = self.judgements.iter().flatten().cloned().collect();
            let mut targets: Vec<usize> = self.key_moments(&current).into_iter().flat_map(|i| [i, i + 1]).collect();
            targets.sort_unstable();
            targets.dedup();
            for &index in &targets {
                let a = analyse_with(engine, &self.positions[index], &deep, self.options.multipv)?;
                self.analyses[index] = Some(a);
            }
            for &index in &targets {
                self.rejudge_around(index);
            }
        }

        let moves: Vec<MoveJudgement> = self.judgements.iter().flatten().cloned().collect();
        let evals_white = self
            .positions
            .iter()
            .zip(&self.analyses)
            .map(|(pos, a)| {
                if pos.is_checkmate() {
                    // A finished mate shows as #1 for the winner (#-1 for the loser).
                    return if pos.turn() == Color::White { Score::Mate(-1) } else { Score::Mate(1) };
                }
                let s = a.as_ref().and_then(|a| position_eval(pos, a)).unwrap_or(Score::Cp(0));
                if pos.turn() == Color::White { s } else { s.flip() }
            })
            .collect();
        let key_moments = self.key_moments(&moves);
        let wanted = |m: &MoveJudgement| self.options.side.is_none_or(|s| s == m.mover);
        let great_moves = (0..moves.len())
            .filter(|&i| {
                wanted(&moves[i]) && moves[i].facts.iter().any(|f| matches!(f, Fact::OnlyMove { found: true, .. }))
            })
            .collect();

        Ok(GameReview {
            headers: self.headers,
            engine: engine.name(),
            options: self.options,
            white: summarize(&moves, Side::White),
            black: summarize(&moves, Side::Black),
            moves,
            key_moments,
            great_moves,
            evals_white,
            opening: crate::openings::name_game(&self.positions),
        })
    }
}

/// Review a whole finished game: the batch form of [`LiveReview`].
/// `progress` is called with (positions done, total) as the review runs.
pub fn review_game(
    engine: &mut dyn Engine,
    game: &Game,
    options: &ReviewOptions,
    progress: &mut dyn FnMut(usize, usize),
) -> Result<GameReview, EngineError> {
    let mut live = LiveReview::from_game(game, options.clone());
    live.analyse_all(engine, progress)?;
    live.finish(engine)
}

fn summarize(moves: &[MoveJudgement], color: Side) -> SideSummary {
    let mine: Vec<&MoveJudgement> = moves.iter().filter(|m| m.mover == color).collect();
    let count = |v: Verdict| mine.iter().filter(|m| m.verdict == v).count();
    let accuracy = if mine.is_empty() {
        0.0
    } else {
        mine.iter().map(|m| m.accuracy).sum::<f32>() / mine.len() as f32
    };
    SideSummary {
        moves: mine.len(),
        accuracy,
        inaccuracies: count(Verdict::Inaccuracy),
        mistakes: count(Verdict::Mistake),
        blunders: count(Verdict::Blunder),
    }
}

/// Convenience for building fixed analyses in tests and tools.
pub fn analysis(lines: Vec<(Score, Vec<&str>)>) -> Analysis {
    Analysis {
        lines: lines
            .into_iter()
            .enumerate()
            .map(|(i, (score, pv))| EngineLine {
                rank: i as u32 + 1,
                depth: 1,
                score,
                pv: pv.into_iter().map(str::to_owned).collect(),
                wdl: None,
            })
            .collect(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    /// An engine that answers from a fixed table keyed by FEN.
    struct TableEngine(HashMap<String, Analysis>);

    impl Engine for TableEngine {
        fn name(&self) -> String {
            "table".into()
        }
        fn analyse(&mut self, fen: &str, _: &SearchLimits, _: u32) -> Result<Analysis, EngineError> {
            Ok(self.0.get(fen).cloned().unwrap_or_default())
        }
    }

    #[test]
    fn verdict_bands() {
        assert_eq!(Verdict::from_loss(0.0, true), Verdict::Best);
        assert_eq!(Verdict::from_loss(0.01, false), Verdict::Excellent);
        assert_eq!(Verdict::from_loss(0.15, false), Verdict::Inaccuracy);
        assert_eq!(Verdict::from_loss(0.25, false), Verdict::Mistake);
        assert_eq!(Verdict::from_loss(0.6, false), Verdict::Blunder);
        assert!((move_accuracy(0.0) - 100.0).abs() < 0.01);
        assert!(move_accuracy(0.3) < 30.0);
    }

    fn scholars_table(game: &Game) -> HashMap<String, Analysis> {
        let pos = game.positions();
        let f = |i: usize| game::fen(&pos[i]);
        let mut table = HashMap::new();
        table.insert(f(0), analysis(vec![(Score::Cp(30), vec!["e2e4"])]));
        table.insert(f(1), analysis(vec![(Score::Cp(-30), vec!["e7e5"])]));
        table.insert(f(2), analysis(vec![(Score::Cp(30), vec!["g1f3"])]));
        table.insert(f(3), analysis(vec![(Score::Cp(20), vec!["b8c6"])]));
        table.insert(f(4), analysis(vec![(Score::Cp(-10), vec!["g1f3"])]));
        table.insert(
            f(5),
            analysis(vec![(Score::Cp(-20), vec!["g7g6", "h5f3"]), (Score::Mate(-1), vec!["g8f6", "h5f7"])]),
        );
        table.insert(f(6), analysis(vec![(Score::Mate(1), vec!["h5f7"])]));
        table
    }

    const SCHOLARS: &str = "1. e4 e5 2. Qh5 Nc6 3. Bc4 Nf6 4. Qxf7# 1-0";

    #[test]
    fn scholars_mate_review() {
        let game = Game::from_pgn(SCHOLARS).unwrap();
        let mut engine = TableEngine(scholars_table(&game));
        let review = review_game(&mut engine, &game, &ReviewOptions::default(), &mut |_, _| {}).unwrap();

        assert_eq!(review.moves.len(), 7);
        let blunder = &review.moves[5];
        assert_eq!(blunder.played.san, "Nf6");
        assert_eq!(blunder.verdict, Verdict::Blunder);
        assert_eq!(blunder.miss, Some(MissKind::AllowedMate));
        assert_eq!(blunder.best.as_ref().unwrap().san, "g6");
        assert_eq!(blunder.refutation, vec!["Qxf7#"]);
        assert_eq!(review.key_moments, vec![5]);
        assert_eq!(review.black.blunders, 1);

        let mate = &review.moves[6];
        assert_eq!(mate.verdict, Verdict::Best);
        assert!(mate.facts.iter().any(|f| matches!(f, Fact::ForcesMate { mate_in: 1, .. })));
        assert_eq!(review.evals_white.len(), 8);
        assert_eq!(review.evals_white[7], Score::Mate(1));
    }

    /// Records the depth of every search, answering from the table.
    struct Recorder(TableEngine, Vec<(String, Option<u32>)>);

    impl Engine for Recorder {
        fn name(&self) -> String {
            "recorder".into()
        }
        fn analyse(&mut self, fen: &str, l: &SearchLimits, m: u32) -> Result<Analysis, EngineError> {
            self.1.push((fen.to_owned(), l.depth));
            self.0.analyse(fen, l, m)
        }
    }

    #[test]
    fn live_review_judges_moves_as_they_happen() {
        let game = Game::from_pgn(SCHOLARS).unwrap();
        let mut engine = Recorder(TableEngine(scholars_table(&game)), Vec::new());
        let options = ReviewOptions { deepen: Some(SearchLimits::depth(22)), ..Default::default() };
        let mut live = LiveReview::new(game.start.clone(), options);

        // While playing: push each move, analyse whenever the engine is free.
        assert_eq!(live.analyse_next(&mut engine).unwrap(), Vec::<usize>::new()); // start position, no move yet
        for (i, &m) in game.moves.iter().enumerate() {
            assert!(live.push_move(m));
            let judged = live.analyse_next(&mut engine).unwrap();
            assert_eq!(judged, vec![i], "move {i} is judged as soon as its position is analysed");
        }
        assert_eq!(live.judgement(5).unwrap().verdict, Verdict::Blunder);
        assert_eq!(live.pending(), 0);
        assert!(!live.push_move(game.moves[0]), "illegal moves are refused");

        // At the end: only the key moment's two positions are searched again, deeper.
        let review = live.finish(&mut engine).unwrap();
        let deep: Vec<_> = engine.1.iter().filter(|(_, d)| *d == Some(22)).collect();
        assert_eq!(deep.len(), 2, "the positions before and after 3... Nf6: {deep:?}");
        assert_eq!(review.key_moments, vec![5]);
        assert_eq!(review.moves.len(), 7);
    }

    #[test]
    fn good_move_explains_failing_alternative() {
        // Black to move must stop Qxf7#; g6 is good, Nf6 allows mate.
        let game = Game::from_pgn("1. e4 e5 2. Qh5 Nc6 3. Bc4 g6 *").unwrap();
        let plies = game.plies();
        let ply = &plies[5];
        let before = analysis(vec![
            (Score::Cp(-20), vec!["g7g6", "h5f3"]),
            (Score::Mate(-1), vec!["g8f6", "h5f7"]),
        ]);
        let after = analysis(vec![(Score::Cp(20), vec!["h5f3", "g8f6"])]);
        let j = judge(ply, &before, &after);
        assert_eq!(j.verdict, Verdict::Best);
        assert!(j.miss.is_none());
        let alt = j.facts.iter().find_map(|f| match f {
            Fact::AlternativeFails { alternative, allows_mate_in, line, .. } => {
                Some((alternative.clone(), *allows_mate_in, line.clone()))
            }
            _ => None,
        });
        let (alt, mate, line) = alt.expect("alternative fact");
        assert_eq!(alt, "Nf6");
        assert_eq!(mate, Some(1));
        assert_eq!(line, vec!["Nf6", "Qxf7#"]);
        assert!(j.facts.iter().any(|f| matches!(f, Fact::OnlyMove { found: true, .. })));
    }
}
