//! A stretch: a few moves played out against the bot from a position, then
//! reviewed.
//!
//! Practice uses it with no goal ("your move"), ending once something
//! consequential happens (see [`StretchSetup::until_settled`]), and a
//! lesson's `play_out` step with the lesson's goal and bot. The player
//! moves, the bot ([`HumanBot`]) answers, and a [`LiveReview`] from the start
//! position judges the moves as they come (analyse it while the player
//! thinks). After the player's last move, or a mate or a draw, [`Stretch::finish`]
//! reviews the player's moves and says in plain words how it went, with the
//! key moment explained.

use std::sync::Arc;

use serde::{Deserialize, Serialize};
use shakmaty::san::SanPlus;
use shakmaty::{CastlingMode, Chess, Color, Move, Position};

use crate::bot::{BotMove, HumanBot, Teaching};
use crate::engine::{Engine, EngineError, SearchLimits};
use crate::explain::{ExplainRequest, Explainer, Explanation, TemplateExplainer};
use crate::facts::{Fact, parse_uci};
use crate::game::{Game, GameHeaders, Side, fen};
use crate::human::HumanModel;
use crate::lesson::Goal;
use crate::practice::PAYOFF_MATERIAL;
use crate::review::{GameReview, LiveReview, MissKind, MoveJudgement, ReviewOptions, Verdict};
use crate::swings::{self, Swing};

/// Most player moves a stretch can ask for.
pub const MAX_MOVES: u8 = 20;

/// Most player moves a stretch that ends when it settles can run to, so a
/// position where nothing ever happens still ends.
pub const SETTLE_CAP: u8 = 10;

/// How to start a stretch.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct StretchSetup {
    /// The start position, before `lead_in`.
    pub fen: String,
    /// Moves played before the player's turn (usually the opponent's last
    /// move), SAN or UCI. The player takes the side to move after them.
    #[serde(default)]
    pub lead_in: Vec<String>,
    /// How many of the player's moves to play. With `until_settled`, only
    /// the first guess.
    pub moves: u8,
    /// End when something consequential happens instead of after a fixed
    /// number of moves (practice). After each of the bot's moves the stretch
    /// looks at the engine's best line from there: once material has
    /// changed hands for good (two pawns or more, either way) and nothing is
    /// left hanging, it ends; otherwise the length is worked out again from
    /// where that line pays off, up to [`SETTLE_CAP`]. The player isn't told
    /// the length, since it can change every move.
    #[serde(default)]
    pub until_settled: bool,
    /// The bot's level (400 to [`crate::bot::BOT_HIGHEST`], 2600).
    pub bot_level: u16,
    /// A lesson's goal; practice has none.
    #[serde(default)]
    pub goal: Option<Goal>,
    /// Makes the bot's choices repeatable.
    #[serde(default)]
    pub seed: u64,
    /// What the bot's slips should leave chances in.
    #[serde(default)]
    pub teaching: Teaching,
    /// How the moves are judged. `level` is the player's level; `side` and
    /// `opponent_level` are set by the stretch.
    pub options: ReviewOptions,
}

#[derive(Debug, thiserror::Error)]
pub enum StretchError {
    #[error("{0}")]
    BadPosition(String),
    #[error("{0}")]
    IllegalMove(String),
    #[error("it's the bot's turn")]
    NotYourTurn,
    #[error("it's the player's turn")]
    NotBotsTurn,
    #[error("this stretch is over")]
    Over,
    #[error("{0}")]
    NoBot(String),
    #[error(transparent)]
    Engine(#[from] EngineError),
}

/// How a stretch ended.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum StretchEnd {
    /// The player made all their moves.
    MovesPlayed,
    /// Something consequential happened (material won or lost for good) and
    /// the position calmed down.
    Settled,
    Checkmate {
        winner: Side,
    },
    Stalemate,
    /// Not enough material left to mate.
    Draw,
    /// Finished before the moves were played (the player stopped).
    Stopped,
}

/// One stretch in progress. Keep one per stretch.
#[derive(Clone)]
pub struct Stretch {
    player: Color,
    target: u8,
    goal: Option<Goal>,
    start: Chess,
    /// Every position from the start of the lead-in, for the bot (Maia reads
    /// the last few).
    history: Vec<Chess>,
    /// Moves from `start`.
    moves: Vec<Move>,
    lead_in_moves: usize,
    bot: HumanBot,
    model: Arc<HumanModel>,
    bot_moves: Vec<BotMove>,
    live: LiveReview,
    until_settled: bool,
    settled: bool,
    limits: SearchLimits,
}

/// A move in UCI or SAN, if legal.
pub fn parse_move(pos: &Chess, mv: &str) -> Option<Move> {
    let mv = mv.trim();
    parse_uci(pos, mv).or_else(|| {
        mv.parse::<SanPlus>()
            .ok()
            .and_then(|s| s.san.to_move(pos).ok())
    })
}

fn parse_fen(text: &str) -> Result<Chess, StretchError> {
    text.trim()
        .parse::<shakmaty::fen::Fen>()
        .map_err(|e| StretchError::BadPosition(format!("{text}: {e}")))?
        .into_position(CastlingMode::Standard)
        .map_err(|e| StretchError::BadPosition(format!("{text}: {e}")))
}

impl Stretch {
    pub fn new(setup: &StretchSetup, model: Arc<HumanModel>) -> Result<Stretch, StretchError> {
        let mut pos = parse_fen(&setup.fen)?;
        let mut history = vec![pos.clone()];
        for m in &setup.lead_in {
            let mv = parse_move(&pos, m).ok_or_else(|| {
                StretchError::IllegalMove(format!("lead-in move {m} is not legal in {}", fen(&pos)))
            })?;
            pos.play_unchecked(mv);
            history.push(pos.clone());
        }
        if pos.is_game_over() {
            return Err(StretchError::BadPosition(format!(
                "the game is already over in {}",
                fen(&pos)
            )));
        }
        let level = setup.bot_level.clamp(400, crate::bot::BOT_HIGHEST);
        let bot = HumanBot::new(level, &model, setup.seed)
            .ok_or_else(|| StretchError::NoBot("no Maia networks are loaded for the bot".into()))?
            .with_teaching(setup.teaching.clone());
        let player = pos.turn();
        let target = if setup.until_settled {
            setup.moves.clamp(1, SETTLE_CAP)
        } else {
            setup.moves.clamp(1, MAX_MOVES)
        };
        let mut options = setup.options.clone();
        options.side = Some(player.into());
        options.opponent_level = Some(level);
        options.key_moments = options.key_moments.max(1);
        let mut live = LiveReview::new(pos.clone(), options);
        live.set_human(model.clone());
        Ok(Stretch {
            player,
            target,
            goal: setup.goal,
            start: pos,
            lead_in_moves: setup.lead_in.len(),
            history,
            moves: Vec::new(),
            bot,
            model,
            bot_moves: Vec::new(),
            live,
            until_settled: setup.until_settled,
            settled: false,
            limits: setup.options.limits.clone(),
        })
    }

    /// The position the player starts from (after the lead-in).
    pub fn start(&self) -> &Chess {
        &self.start
    }

    /// The side the player has.
    pub fn player(&self) -> Side {
        self.player.into()
    }

    pub fn position(&self) -> &Chess {
        self.history.last().expect("at least the start")
    }

    /// Moves played since the start, both sides.
    pub fn moves(&self) -> &[Move] {
        &self.moves
    }

    pub fn bot_moves(&self) -> &[BotMove] {
        &self.bot_moves
    }

    pub fn bot_level(&self) -> u16 {
        self.bot.level
    }

    /// The player's moves so far, and how many the stretch asks for (for a
    /// stretch that ends when it settles, the current guess).
    pub fn player_moves(&self) -> u8 {
        self.moves.len().div_ceil(2) as u8
    }

    pub fn target(&self) -> u8 {
        self.target
    }

    pub fn goal(&self) -> Option<Goal> {
        self.goal
    }

    /// Whose turn it is: true for the player's.
    pub fn players_turn(&self) -> bool {
        self.position().turn() == self.player
    }

    /// How the stretch ended, or None while it goes on.
    pub fn end(&self) -> Option<StretchEnd> {
        let pos = self.position();
        if pos.is_checkmate() {
            return Some(StretchEnd::Checkmate {
                winner: pos.turn().other().into(),
            });
        }
        if pos.is_stalemate() {
            return Some(StretchEnd::Stalemate);
        }
        if pos.is_insufficient_material() {
            return Some(StretchEnd::Draw);
        }
        if self.settled {
            return Some(StretchEnd::Settled);
        }
        (self.player_moves() >= self.target && !self.players_turn())
            .then_some(StretchEnd::MovesPlayed)
    }

    /// Play the player's move (UCI or SAN).
    pub fn play(&mut self, mv: &str) -> Result<Move, StretchError> {
        if self.end().is_some() {
            return Err(StretchError::Over);
        }
        if !self.players_turn() {
            return Err(StretchError::NotYourTurn);
        }
        let pos = self.position().clone();
        let m = parse_move(&pos, mv).ok_or_else(|| {
            StretchError::IllegalMove(format!("{mv} is not a legal move in {}", fen(&pos)))
        })?;
        self.push(m);
        Ok(m)
    }

    fn push(&mut self, m: Move) {
        let mut next = self.position().clone();
        next.play_unchecked(m);
        self.history.push(next);
        self.moves.push(m);
        self.live.push_move(m);
    }

    /// The bot's reply. Call once per bot turn: it moves the stretch on.
    pub fn bot_move(&mut self, engine: &mut dyn Engine) -> Result<BotMove, StretchError> {
        if self.end().is_some() {
            return Err(StretchError::Over);
        }
        if self.players_turn() {
            return Err(StretchError::NotBotsTurn);
        }
        let last = self.moves.last().copied();
        let chosen = self.bot.choose(&self.history, last, engine, &self.model)?;
        let pos = self.position().clone();
        let m = parse_move(&pos, &chosen.uci).ok_or_else(|| {
            StretchError::IllegalMove(format!("the bot chose {} in {}", chosen.uci, fen(&pos)))
        })?;
        self.push(m);
        self.bot_moves.push(chosen.clone());
        if self.until_settled && !self.position().is_game_over() {
            self.reassess(engine)?;
        }
        Ok(chosen)
    }

    /// For a stretch that ends when it settles, after the bot's move: has
    /// something consequential happened, and if not, how long should it
    /// run from here?
    fn reassess(&mut self, engine: &mut dyn Engine) -> Result<(), StretchError> {
        let pos = self.position().clone();
        let analysis = engine.analyse(&fen(&pos), &self.limits, 1)?;
        let Some(best) = analysis.best() else {
            return Ok(());
        };
        let balance = |p: &Chess| crate::report::material_balance(p, self.player);
        let changed = balance(&pos) - balance(&self.start);
        let first = best.pv.first().and_then(|u| parse_uci(&pos, u));
        let calm = !pos.is_check() && first.is_none_or(|m| !m.is_capture());
        if calm && changed.abs() >= PAYOFF_MATERIAL {
            self.settled = true;
            return Ok(());
        }
        let done = self.player_moves();
        let next = match settles_in(&pos, &best.pv, best.score) {
            // The player's moves until the line settles, and one more to
            // see it through (the bot's answer shows whether it holds).
            Some(plies) => done + (plies.div_ceil(2) as u8) + 1,
            // Nothing concrete coming: keep the guess so far.
            None => self.target,
        };
        // The bot only answers before the target, so `done` is below the
        // cap here and there is always room for one more move.
        self.target = next.clamp(done + 1, SETTLE_CAP);
        Ok(())
    }

    /// Analyse one more position for the review, while the player thinks.
    /// Returns the positions still waiting.
    pub fn analyse_next(&mut self, engine: &mut dyn Engine) -> Result<usize, StretchError> {
        self.live.analyse_next(engine)?;
        Ok(self.live.pending())
    }

    pub fn pending(&self) -> usize {
        self.live.pending()
    }

    /// Review the stretch: the player's moves judged, the key one explained,
    /// and how it went in plain words. Can be called before the end (the
    /// player stopped early); the stretch itself is unchanged.
    pub fn finish(&self, engine: &mut dyn Engine) -> Result<StretchReport, StretchError> {
        let mut review = self.live.clone().finish(engine)?;
        swings::only_what_happened(&mut review);
        let ended = self.end().unwrap_or(StretchEnd::Stopped);
        Ok(report(self, review, ended))
    }

    /// The stretch so far as a game from its start (no headers), for the
    /// skill profile ([`crate::profile::practice_evidence`]).
    pub fn game(&self) -> Game {
        Game { headers: GameHeaders::default(), start: self.start.clone(), moves: self.moves.clone() }
    }

    /// Lead-in moves played before the start.
    pub fn lead_in_moves(&self) -> usize {
        self.lead_in_moves
    }
}

/// One of the player's moves, judged.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct StretchMove {
    pub judgement: MoveJudgement,
    /// A few plain words on it: "The best move.", "Leaves a piece where it
    /// can be taken."
    pub note: String,
    /// The move explained in plain words by the templates. Every move gets
    /// one, not only the key move; an app with a model explainer writes its
    /// own from the same request and keeps this as the fallback.
    #[serde(default)]
    pub explanation: Option<Explanation>,
    /// The bot's answer (SAN), if it had one.
    pub reply: Option<String>,
    /// For a mistake the bot didn't punish, a sentence saying so: "They
    /// missed the draw, so you got away with this one."
    #[serde(default)]
    pub let_off: Option<String>,
}

/// How a stretch went.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct StretchReport {
    /// The position the player started from.
    pub start_fen: String,
    pub player: Side,
    pub ended: StretchEnd,
    pub moves: Vec<StretchMove>,
    /// The move to look at first (index into `moves`): the worst mistake,
    /// or a great find, or the first move when all were fine.
    pub key: Option<usize>,
    /// The key move explained, from the templates (the same as its move's
    /// `explanation`).
    pub explanation: Option<Explanation>,
    /// One line on how it went: "One big mistake to learn from".
    pub headline: String,
    /// A sentence or two more: where it started and ended, the goal.
    pub summary: String,
    /// The player's winning chances at the start and the end (0 to 1).
    pub chance_before: f32,
    pub chance_after: f32,
    /// Material the player gained (negative: lost), in pawns.
    pub material: i32,
    pub goal: Option<Goal>,
    pub goal_met: Option<bool>,
    pub errors: u8,
    pub blunders: u8,
    /// The moves, from either side, that changed who was ahead, in order.
    /// Empty when nothing turned.
    #[serde(default)]
    pub swings: Vec<Swing>,
    /// The whole review, the bot's moves too.
    pub review: GameReview,
}

/// "winning", "a bit better", ... for a winning chance (0 to 1). The same
/// words as the apps' standings.
pub fn standing(chance: f32) -> &'static str {
    match chance {
        c if c >= 0.9 => "winning",
        c if c >= 0.7 => "clearly better",
        c if c >= 0.57 => "a bit better",
        c if c >= 0.43 => "about equal",
        c if c >= 0.3 => "a bit worse",
        c if c >= 0.1 => "clearly worse",
        _ => "losing",
    }
}

/// One of the player's moves explained by the templates, told to them.
fn explain_move(j: &MoveJudgement, level: Option<u16>, player: Side) -> Option<Explanation> {
    let request = ExplainRequest::from_judgement(j, level).for_player(Some(player));
    TemplateExplainer.explain(&request).ok()
}

/// Plies until the line from `pos` settles: a checkmate, or the first calm
/// point (not in check, no capture next) where material has moved by
/// [`PAYOFF_MATERIAL`] or more either way. None for a quiet line.
fn settles_in(pos: &Chess, pv: &[String], score: crate::engine::Score) -> Option<u32> {
    let side = pos.turn();
    let balance = |p: &Chess| crate::report::material_balance(p, side);
    let base = balance(pos);
    let mut moves = Vec::new();
    let mut p = pos.clone();
    for uci in pv {
        let Some(m) = parse_uci(&p, uci) else { break };
        p.play_unchecked(m);
        moves.push(m);
    }
    let mut p = pos.clone();
    for (i, &m) in moves.iter().enumerate() {
        p.play_unchecked(m);
        let plies = i as u32 + 1;
        if p.is_checkmate() {
            return Some(plies);
        }
        let quiet_next = moves.get(i + 1).is_none_or(|n| !n.is_capture()) && !p.is_check();
        if quiet_next && (balance(&p) - base).abs() >= PAYOFF_MATERIAL {
            return Some(plies);
        }
    }
    match score {
        crate::engine::Score::Mate(n) => Some((2 * n.unsigned_abs()).saturating_sub(1)),
        _ => None,
    }
}

/// A few plain words on a judged move.
pub fn move_note(j: &MoveJudgement) -> String {
    if !j.verdict.is_error() {
        if j.facts
            .iter()
            .any(|f| matches!(f, Fact::OnlyMove { found: true, .. }))
        {
            return "The only move that holds.".into();
        }
        return match j.verdict {
            Verdict::Best => "The best move.",
            Verdict::Excellent => "An excellent move.",
            _ => "A good move.",
        }
        .into();
    }
    match j.miss {
        Some(MissKind::AllowedMate) => "Lets them force checkmate.",
        Some(MissKind::HungPiece) => "Leaves a piece where it can be taken.",
        Some(MissKind::IgnoredThreat) => "Leaves their threat unanswered.",
        Some(MissKind::AllowedTactic) => "Walks into a trick.",
        Some(MissKind::MissedMate) => "Misses a checkmate.",
        Some(MissKind::MissedTactic) => "Misses a chance to win something.",
        Some(MissKind::LetThemDraw) => "Lets them escape with a draw.",
        Some(MissKind::Positional) | None => "A stronger move was there.",
    }
    .into()
}

fn severity(j: &MoveJudgement) -> (i32, i32, u32) {
    (j.stake, j.cp_loss, j.win_chance_loss.to_bits())
}

fn count(n: u8, one: &str, many: &str) -> String {
    match n {
        1 => format!("One {one}"),
        n => format!("{n} {many}"),
    }
}

fn report(s: &Stretch, mut review: GameReview, ended: StretchEnd) -> StretchReport {
    let player: Side = s.player.into();
    let level = review.options.level;
    let let_off: Vec<Option<String>> = (0..review.moves.len()).map(|i| swings::let_off_words(&review, i)).collect();
    let mut swings = swings::swings(&review, player);
    // The results say it on a line of its own, so the explanation needn't.
    for j in review.moves.iter_mut().filter(|j| j.mover == player && j.punished_in_game == Some(false)) {
        j.punished_in_game = None;
    }
    let mine: Vec<&MoveJudgement> = review.moves.iter().filter(|j| j.mover == player).collect();
    let moves: Vec<StretchMove> = mine
        .iter()
        .map(|j| StretchMove {
            judgement: (*j).clone(),
            note: move_note(j),
            explanation: explain_move(j, level, player),
            reply: review.moves.get(j.ply + 1).map(|r| r.played.san.clone()),
            let_off: let_off[j.ply].clone(),
        })
        .collect();
    let errors = mine.iter().filter(|j| j.verdict.is_error()).count() as u8;
    let blunders = mine
        .iter()
        .filter(|j| j.verdict == Verdict::Blunder)
        .count() as u8;
    let mistakes = mine
        .iter()
        .filter(|j| j.verdict == Verdict::Mistake)
        .count() as u8;

    let worst = (0..mine.len())
        .filter(|&i| mine[i].verdict.is_error())
        .max_by_key(|&i| severity(mine[i]));
    let great = (0..mine.len()).find(|&i| {
        mine[i]
            .facts
            .iter()
            .any(|f| matches!(f, Fact::OnlyMove { found: true, .. }))
    });
    let key = worst.or(great).or((!mine.is_empty()).then_some(0));
    let explanation = key.and_then(|i| moves[i].explanation.clone());

    let chance_before = mine.first().map_or(0.5, |j| j.win_chance_before);
    let chance_after = match ended {
        StretchEnd::Checkmate { winner } => {
            if winner == player {
                1.0
            } else {
                0.0
            }
        }
        StretchEnd::Stalemate | StretchEnd::Draw => 0.5,
        _ => {
            // The last position, from the player's side.
            let white = review.evals_white.last().map_or(0.5, |s| s.win_chance()) as f32;
            if player == Side::White {
                white
            } else {
                1.0 - white
            }
        }
    };
    let balance = |p: &Chess| crate::report::material_balance(p, s.player);
    let material = balance(s.position()) - balance(&s.start);

    let goal_met = s.goal.map(|g| match g {
        Goal::Checkmate => ended == StretchEnd::Checkmate { winner: player },
        Goal::WinMaterial => {
            ended == StretchEnd::Checkmate { winner: player }
                || (material >= PAYOFF_MATERIAL && chance_after >= 0.6)
        }
        Goal::Convert => chance_after >= 0.85,
        Goal::KeepAdvantage => chance_after >= 0.6,
        Goal::Draw => chance_after >= 0.4,
    });

    let n = mine.len();
    let headline = match ended {
        StretchEnd::Checkmate { winner } if winner == player => {
            format!(
                "Checkmate! You finished it in {} move{}.",
                n,
                if n == 1 { "" } else { "s" }
            )
        }
        StretchEnd::Checkmate { .. } => "Checkmated. Let's see where it went wrong.".into(),
        _ if errors == 0 => match goal_met {
            Some(true) | None => "Clean: every move held up.".into(),
            Some(false) => "No mistakes, but the goal is still there.".into(),
        },
        _ if blunders > 0 => format!(
            "{} to learn from",
            count(blunders, "big mistake", "big mistakes")
        ),
        _ if mistakes > 0 => format!("{} to learn from", count(mistakes, "mistake", "mistakes")),
        _ => format!(
            "Good, with {}",
            count(errors, "slip", "slips").to_lowercase()
        ),
    };

    let mut summary = format!(
        "You started {} and finished {}.",
        standing(chance_before),
        match ended {
            StretchEnd::Checkmate { winner } if winner == player => "with checkmate",
            StretchEnd::Checkmate { .. } => "checkmated",
            StretchEnd::Stalemate => "in stalemate, a draw",
            StretchEnd::Draw => "with too little left to mate, a draw",
            _ => standing(chance_after),
        }
    );
    if !matches!(ended, StretchEnd::Checkmate { .. }) {
        if material >= 3 {
            summary.push_str(" You won material along the way.");
        } else if material >= 1 {
            summary.push_str(" You picked up a pawn or two.");
        } else if material <= -3 && errors > 0 {
            // With no slip it's a sacrifice, or a trade stopped halfway.
            summary.push_str(" You lost material along the way.");
        }
    }
    if let (Some(goal), Some(met)) = (s.goal, goal_met) {
        let (aim, done) = match goal {
            Goal::Checkmate => ("checkmate", "You found the mate."),
            Goal::WinMaterial => ("win material", "You won material, as the goal asked."),
            Goal::Convert => ("keep the win", "You kept it winning."),
            Goal::KeepAdvantage => ("keep your edge", "You kept your edge."),
            Goal::Draw => ("hold the draw", "You held it."),
        };
        if met {
            summary.push(' ');
            summary.push_str(done);
        } else {
            summary.push_str(&format!(" The goal was to {aim}; not this time."));
        }
    }

    // The bot's slips are explained to the player too; their own moves
    // already are, above.
    for w in swings.iter_mut().filter(|w| !w.mine) {
        w.explanation = explain_move(&review.moves[w.ply], level, player);
    }

    StretchReport {
        start_fen: fen(&s.start),
        player,
        ended,
        moves,
        key,
        explanation,
        headline,
        summary,
        chance_before,
        chance_after,
        material,
        goal: s.goal,
        goal_met,
        errors,
        blunders,
        swings,
        review,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::{Analysis, EngineLine, Score, SearchLimits};

    /// An engine that likes the first legal move in some fixed order and
    /// scores by material, so stretches run without Stockfish.
    struct Fake;

    impl Engine for Fake {
        fn name(&self) -> String {
            "fake".into()
        }

        fn analyse(
            &mut self,
            fen: &str,
            _: &SearchLimits,
            multipv: u32,
        ) -> Result<Analysis, EngineError> {
            let pos = parse_fen(fen).map_err(|e| EngineError::BadPosition(e.to_string()))?;
            let mut lines: Vec<EngineLine> = pos
                .legal_moves()
                .into_iter()
                .map(|m| {
                    let mut after = pos.clone();
                    after.play_unchecked(m);
                    let score = if after.is_checkmate() {
                        Score::Mate(1)
                    } else {
                        Score::Cp(-100 * crate::report::material_balance(&after, after.turn()))
                    };
                    EngineLine {
                        rank: 0,
                        depth: 1,
                        score,
                        pv: vec![shakmaty::uci::UciMove::from_standard(m).to_string()],
                        wdl: None,
                    }
                })
                .collect();
            lines.sort_by_key(|l| std::cmp::Reverse((l.score.win_chance() * 1e6) as i64));
            lines.truncate(multipv as usize);
            for (i, l) in lines.iter_mut().enumerate() {
                l.rank = i as u32 + 1;
            }
            Ok(Analysis { lines })
        }
    }

    fn model() -> Option<Arc<HumanModel>> {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../nets");
        for d in [dir.clone(), dir.join("nets")] {
            if let Ok(m) = HumanModel::load_dir(&d)
                && !m.is_empty()
            {
                return Some(Arc::new(m));
            }
        }
        None
    }

    fn setup(fen: &str, lead_in: &[&str], moves: u8, goal: Option<Goal>) -> StretchSetup {
        StretchSetup {
            fen: fen.into(),
            lead_in: lead_in.iter().map(|s| s.to_string()).collect(),
            moves,
            until_settled: false,
            bot_level: 800,
            goal,
            seed: 7,
            teaching: Teaching::default(),
            options: ReviewOptions {
                limits: SearchLimits::depth(1),
                level: Some(750),
                ..Default::default()
            },
        }
    }

    #[test]
    fn a_stretch_plays_the_moves_then_reviews_them() {
        let Some(model) = model() else {
            eprintln!("skipped: no Maia networks in nets/");
            return;
        };
        // After 1. e4 e5 2. Nf3 (the lead-in), Black to move.
        let s = setup(
            "rnbqkbnr/pppp1ppp/8/4p3/4P3/8/PPPP1PPP/RNBQKBNR w KQkq - 0 2",
            &["Nf3"],
            2,
            None,
        );
        let mut st = Stretch::new(&s, model).unwrap();
        assert_eq!(st.player(), Side::Black);
        assert!(st.players_turn());
        assert!(matches!(
            st.bot_move(&mut Fake),
            Err(StretchError::NotBotsTurn)
        ));
        assert!(matches!(st.play("Ke6"), Err(StretchError::IllegalMove(_))));
        st.play("Nc6").unwrap();
        assert!(matches!(st.play("d6"), Err(StretchError::NotYourTurn)));
        st.bot_move(&mut Fake).unwrap();
        assert_eq!(st.player_moves(), 1);
        while st.analyse_next(&mut Fake).unwrap() > 0 {}
        st.play("Nf6").unwrap();
        assert_eq!(st.end(), Some(StretchEnd::MovesPlayed));
        assert!(matches!(st.play("d6"), Err(StretchError::Over)));
        let r = st.finish(&mut Fake).unwrap();
        assert_eq!(r.player, Side::Black);
        assert_eq!(r.moves.len(), 2);
        assert_eq!(r.moves[0].judgement.played.san, "Nc6");
        assert!(r.moves[0].reply.is_some());
        assert!(r.moves[1].reply.is_none());
        assert!(r.key.is_some());
        assert!(r.explanation.is_some());
        // Every move is explained, not only the key one, and told to the
        // player as "you".
        for m in &r.moves {
            let e = m.explanation.as_ref().expect("every move explained");
            assert!(!e.text.is_empty());
        }
        assert_eq!(r.explanation, r.moves[r.key.unwrap()].explanation);
        assert!(!r.headline.is_empty());
        assert!(r.summary.starts_with("You started "));
        assert_eq!(r.goal_met, None);
        // The player's moves count toward the skill profile, the bot's don't.
        let ev = crate::profile::practice_evidence(&st, &r.review.moves, &st.model);
        assert_eq!(ev.side, Side::Black);
        assert_eq!(ev.overall().map(|a| a.moves), Some(2));
        assert!(ev.result.is_none());
    }

    #[test]
    fn practice_ends_once_material_changes_hands_for_good() {
        let Some(model) = model() else {
            eprintln!("skipped: no Maia networks in nets/");
            return;
        };
        // White's rook takes the queen; nothing can take it back.
        let mut s = setup("4k3/8/8/3q4/8/8/8/3RK3 w - - 0 1", &[], 5, None);
        s.until_settled = true;
        let mut st = Stretch::new(&s, model.clone()).unwrap();
        assert_eq!(st.target(), 5);
        st.play("Rxd5").unwrap();
        assert_eq!(st.end(), None, "the bot answers first");
        st.bot_move(&mut Fake).unwrap();
        assert_eq!(st.end(), Some(StretchEnd::Settled));
        assert!(matches!(st.play("Kd2"), Err(StretchError::Over)));
        let r = st.finish(&mut Fake).unwrap();
        assert_eq!(r.ended, StretchEnd::Settled);
        assert_eq!(r.moves.len(), 1);
        assert!(r.summary.contains("won material"), "{}", r.summary);

        // A quiet position doesn't settle: it keeps going past the first
        // guess while the line shows something coming, and never past the
        // cap.
        let mut s = setup("4k3/pppp4/8/8/8/8/PPPP4/4K3 w - - 0 1", &[], 1, None);
        s.until_settled = true;
        let mut st = Stretch::new(&s, model).unwrap();
        let mut played = 0;
        while st.end().is_none() {
            if st.players_turn() {
                let m = st.position().legal_moves()[0];
                st.play(&shakmaty::uci::UciMove::from_standard(m).to_string()).unwrap();
                played += 1;
            } else {
                st.bot_move(&mut Fake).unwrap();
                assert!(st.target() > st.player_moves() || st.end().is_some());
            }
        }
        assert!(played <= SETTLE_CAP as usize);
    }

    #[test]
    fn a_mate_ends_it_and_meets_the_goal() {
        let Some(model) = model() else {
            eprintln!("skipped: no Maia networks in nets/");
            return;
        };
        let s = setup(
            "6k1/5ppp/8/8/8/8/5PPP/R5K1 w - - 0 1",
            &[],
            3,
            Some(Goal::Checkmate),
        );
        let mut st = Stretch::new(&s, model).unwrap();
        st.play("a1a8").unwrap();
        assert_eq!(
            st.end(),
            Some(StretchEnd::Checkmate {
                winner: Side::White
            })
        );
        let r = st.finish(&mut Fake).unwrap();
        assert_eq!(r.goal_met, Some(true));
        assert!(r.headline.starts_with("Checkmate!"), "{}", r.headline);
        assert_eq!(r.moves.len(), 1);
        assert_eq!(r.chance_after, 1.0);
    }

    #[test]
    fn bad_setups_are_refused() {
        let Some(model) = model() else {
            eprintln!("skipped: no Maia networks in nets/");
            return;
        };
        let bad = setup("not a fen", &[], 3, None);
        assert!(matches!(
            Stretch::new(&bad, model.clone()),
            Err(StretchError::BadPosition(_))
        ));
        let bad = setup("6k1/5ppp/8/8/8/8/5PPP/R5K1 w - - 0 1", &["Qh5"], 3, None);
        assert!(matches!(
            Stretch::new(&bad, model),
            Err(StretchError::IllegalMove(_))
        ));
    }

    #[test]
    fn words() {
        assert_eq!(standing(0.95), "winning");
        assert_eq!(standing(0.5), "about equal");
        assert_eq!(standing(0.05), "losing");
        assert_eq!(count(1, "slip", "slips"), "One slip");
        assert_eq!(count(3, "slip", "slips"), "3 slips");
    }
}
