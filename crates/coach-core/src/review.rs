//! Judging moves and reviewing whole games.
//!
//! [`judge_move`] answers the coach's core question for one move: was it good,
//! and why (or what did it miss, and what happens next)? [`review_game`] runs
//! the same judgement over every move of a game and picks the key moments.

use std::collections::HashMap;
use std::sync::Arc;

use serde::{Deserialize, Serialize};
use shakmaty::uci::UciMove;
use shakmaty::{Chess, Color, Move, Position};

use crate::engine::{Analysis, Engine, EngineError, EngineLine, Score, SearchLimits};
use crate::facts::{self, Concept, Fact, MoveContext, Phase};
use crate::game::{self, Game, GameHeaders, Ply, Side};
use crate::ideas::{self, MoveIdea};
use crate::human::{HumanModel, HumanView};
use crate::openings::Opening;
use crate::story::{self, LineStory};

/// Lines whose story isn't finished when the engine's line runs out are
/// searched on from their end at most this many times.
const LINE_EXTENSIONS: usize = 2;
/// At most this many extra searches per game to finish lines.
const MAX_EXTENSION_SEARCHES: usize = 60;
/// Below this loss in centipawns the engine's view stands: the move is fine
/// whatever the lines show (a sound sacrifice gets its material back later).
const CONCRETE_CP: i32 = 60;
/// Centipawns the engine must see per pawn between two lines that both win
/// material, for the gap to count.
const SEEN_CP: i32 = 40;
/// A pawn given up is sound when the engine sees less than this lost for
/// each pawn (a whole pawn: it gets something back for it) ...
const PAWN_CP: i32 = 100;
/// ... and the mover stands no worse than this after it: level, a pawn
/// down. A pawn that was simply dropped leaves them a pawn worse.
const LEVEL_CP: i32 = 35;
/// The same for a pawn offered on purpose, by the move itself: it was pushed
/// to where they take it at once. Gambits like the King's Gambit are here,
/// a little short of level against an engine and fine against people.
const GAMBIT_CP: i32 = 70;
/// ... in a game still to be decided. Further ahead than this the engine's
/// score hardly moves for a pawn, so the pawn counts as what it is.
const DECIDED_CP: i32 = 200;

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
    /// The reader's rating. With a [`HumanModel`] set on the review, each
    /// mistake also says how likely players at this level are to find the
    /// better move and to punish the one played.
    #[serde(default)]
    pub level: Option<u16>,
    /// The rating of the reader's opponent: another player, or the bot's
    /// strength. With `side` set, the opponent's moves are judged at this
    /// level, and the reader's mistakes by whether an opponent this strong
    /// would punish them (a strong bot punishes far more than a 700
    /// player). None: the same as `level`. Ignored when `side` is None.
    #[serde(default)]
    pub opponent_level: Option<u16>,
}

impl Default for ReviewOptions {
    fn default() -> Self {
        ReviewOptions {
            limits: SearchLimits::depth(14),
            multipv: 3,
            key_moments: 5,
            side: None,
            deepen: None,
            level: None,
            opponent_level: None,
        }
    }
}

/// How good a move was. In a review this is judged in beginner terms (see
/// [`concrete_verdict`]); [`Verdict::from_loss`] is the engine's view alone.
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
    /// Had a won game and let them force a draw: a perpetual check, a
    /// repetition or a stalemate.
    LetThemDraw,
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
            MissKind::LetThemDraw => "let them draw",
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
    /// The move played and the engine's best answers, followed until
    /// something concrete settles, counted from the mover's side.
    /// `refutation` is this line without its first move.
    #[serde(default)]
    pub played_story: Option<LineStory>,
    /// The engine's line from the position before the move, followed the
    /// same way. `best_line` is its moves.
    #[serde(default)]
    pub best_story: Option<LineStory>,
    /// What the move played gives away compared with the engine's line, in
    /// pawns of material (100 for a checkmate). 0 when nothing concrete
    /// separates them.
    #[serde(default)]
    pub stake: i32,
    /// The engine's loss in centipawns (mates count as 10000).
    #[serde(default)]
    pub cp_loss: i32,
    /// What actually happened next in the game, followed until it settled
    /// (SAN, starting with the opponent's reply).
    #[serde(default)]
    pub game_next: Vec<String>,
    /// For a move that gave something away: whether the opponent's actual
    /// reply in the game took advantage of it.
    #[serde(default)]
    pub punished_in_game: Option<bool>,
    /// How players at the reader's level would have played it.
    #[serde(default)]
    pub human: Option<HumanView>,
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
    judge_with(ply, before, after, &|_| None)
}

/// [`judge`], with more moves for lines that end before their story does:
/// `more` gets the position at the end of such a line and returns the
/// engine's line from there (UCI), if it has one.
pub fn judge_with(
    ply: &Ply,
    before: &Analysis,
    after: &Analysis,
    more: &dyn Fn(&Chess) -> Option<Vec<String>>,
) -> MoveJudgement {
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
    let cp_loss = if played_best { 0 } else { (centipawns(eval_before) - centipawns(eval_after)).max(0) };

    let fact_list = facts::find_facts(&MoveContext {
        before: &ply.before,
        played: ply.mv,
        after: &ply.after,
        last_move: ply.last,
        before_lines: &before.lines,
        after_lines: &after.lines,
    });

    let reply_pv: Vec<String> = after.best().map(|l| l.pv.clone()).unwrap_or_default();
    let mut played_line = vec![ply.uci()];
    played_line.extend(reply_pv.iter().cloned());
    let mut played_story = told(&ply.before, &played_line, mover, more);
    // The engine calls it a draw while the line says someone came out
    // ahead: follow the line on to the checks or the repetition that make
    // the extra material worth nothing.
    if suspects_draw(&played_story, eval_after)
        && let (Some(drawn), _) = chase_draw(&ply.before, &played_story, more)
    {
        played_story = drawn;
    }
    let best_story = told(&ply.before, best_line_uci, mover, more);
    // A best line that gives material back on purpose (a sacrifice the
    // engine likes) is worth what the engine says, not what it gives away.
    let best_value = if best_story.mated.is_none() && best_story.value() < 0 {
        (centipawns(eval_before) / 100).clamp(best_story.value(), 0)
    } else {
        best_story.value()
    };
    let mate_at_stake = (best_story.value() == 100 && played_story.value() < 100)
        || (played_story.value() == -100 && best_story.value() > -100);
    // The move pushed a pawn to where their answer takes it.
    let offers_pawn = ply.mv.role() == shakmaty::Role::Pawn
        && played_story
            .uci
            .get(1)
            .and_then(|u| facts::parse_uci(&ply.after, u))
            .is_some_and(|m| m.is_capture() && m.to() == ply.mv.to());
    let stake = if played_best {
        0
    } else if mate_at_stake {
        100
    } else if gives_pawns_soundly(&played_story, offers_pawn, best_value, cp_loss, eval_after) {
        0
    } else {
        material_stake(best_value, played_story.value(), cp_loss)
    };
    let verdict = concrete_verdict(loss, cp_loss, stake, played_best, &played_story, &best_story);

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
        best_line: best_story.san.clone(),
        refutation: played_story.san_from(1),
        eval_before,
        eval_after,
        win_chance_before: chance_before as f32,
        win_chance_after: chance_after as f32,
        win_chance_loss: loss as f32,
        accuracy: move_accuracy(loss) as f32,
        verdict,
        miss: verdict.is_error().then(|| {
            let from_facts = MissKind::from_facts(&fact_list);
            // A won game let go to a draw is the story, unless the move
            // also lets them checkmate.
            let threw_win = played_story.end.is_draw() && chance_before >= WON_CHANCE;
            if threw_win && from_facts != MissKind::AllowedMate { MissKind::LetThemDraw } else { from_facts }
        }),
        concept: facts::concept(&fact_list),
        facts: fact_list,
        phase: facts::phase(&ply.before),
        candidates: candidates(&ply.before, before, ply.last, more),
        played_idea: Some(ideas::move_idea(&ply.before, ply.mv, &reply_pv, ply.last)),
        played_story: Some(played_story),
        best_story: (!best_line_uci.is_empty()).then_some(best_story),
        stake,
        cp_loss,
        game_next: Vec::new(),
        punished_in_game: None,
        human: None,
    }
}

/// A line followed until it settles, searched on (through `more`) when the
/// engine's own line stops first.
fn told(start: &Chess, line: &[String], side: Color, more: &dyn Fn(&Chess) -> Option<Vec<String>>) -> LineStory {
    let mut line = line.to_vec();
    let mut s = story::settle_line(start, &line, side);
    for _ in 0..LINE_EXTENSIONS {
        if s.settled() || s.uci.len() >= story::MAX_LINE_PLIES {
            break;
        }
        let Some(end) = line_end(start, &s.uci) else { break };
        match more(&end) {
            Some(ext) if !ext.is_empty() => {
                line = s.uci.clone();
                line.extend(ext);
                s = story::settle_line(start, &line, side);
            }
            _ => break,
        }
    }
    s
}

/// How many more searches to spend following a line the engine calls a
/// draw, to reach the moves that make it one.
const DRAW_CHASES: usize = 3;

/// Winning chances at or above this count as a won game: letting it go to a
/// draw is the moment's story.
const WON_CHANCE: f64 = 0.75;

/// True when the engine scores the position after a move as a dead draw
/// while the line's material says someone won something: a perpetual check
/// or a repetition the engine's line stopped short of.
fn suspects_draw(story: &LineStory, eval_after: Score) -> bool {
    !story.end.is_draw() && story.mated.is_none() && story.material.abs() >= 2 && centipawns(eval_after).abs() <= 2
}

/// Follows a settled line on with the engine's lines from its end, up to
/// [`DRAW_CHASES`] times, looking for the draw. Returns the drawn story if
/// it turns up, and otherwise the position that still needs a search, if
/// any.
fn chase_draw(
    start: &Chess,
    story: &LineStory,
    more: &dyn Fn(&Chess) -> Option<Vec<String>>,
) -> (Option<LineStory>, Option<Chess>) {
    let mut full = story.uci.clone();
    for _ in 0..DRAW_CHASES {
        let Some(end) = line_end(start, &full) else { return (None, None) };
        if end.is_game_over() || full.len() >= story::MAX_LINE_PLIES {
            return (None, None);
        }
        match more(&end) {
            Some(ext) if !ext.is_empty() => {
                full.extend(ext);
                let s = story::settle_line(start, &full, story.side.into());
                if s.end.is_draw() {
                    return (Some(s), None);
                }
                full.truncate(story::MAX_LINE_PLIES);
            }
            Some(_) => return (None, None),
            None => return (None, Some(end)),
        }
    }
    (None, None)
}

/// The position after playing `line` (UCI) from `start`.
fn line_end(start: &Chess, line: &[String]) -> Option<Chess> {
    let mut pos = start.clone();
    for u in line {
        let m = facts::parse_uci(&pos, u)?;
        pos.play_unchecked(m);
    }
    Some(pos)
}

/// The end positions of a judgement's lines that stopped before their story
/// did: searching there lets [`judge_with`] finish them.
fn unfinished_ends(j: &MoveJudgement, more: &dyn Fn(&Chess) -> Option<Vec<String>>) -> Vec<Chess> {
    let Some(start) = game::parse_fen(&j.fen_before) else { return Vec::new() };
    let stories = j.played_story.iter().chain(&j.best_story);
    let mut ends: Vec<Chess> = stories
        .filter(|s| !s.settled() && s.uci.len() < story::MAX_LINE_PLIES)
        .filter_map(|s| line_end(&start, &s.uci))
        .filter(|p| !p.is_game_over())
        .collect();
    // A line the engine calls a draw: the next place to search on from.
    if let Some(played) = &j.played_story
        && suspects_draw(played, j.eval_after)
        && let (None, Some(end)) = chase_draw(&start, played, more)
    {
        ends.push(end);
    }
    ends
}

/// Centipawns from a score, with mates as ±10000 (nearer mates larger).
pub(crate) fn centipawns(s: Score) -> i32 {
    match s {
        Score::Cp(cp) => cp.clamp(-5000, 5000),
        Score::Mate(m) if m > 0 => 10000 - m,
        Score::Mate(m) => -10000 - m,
    }
}

/// What the better line gets minus what the played line gets, in pawns.
/// Nothing when both win material and the engine sees little between them:
/// then the gap is only in how the other side chose to lose it, a trade in
/// one line and none in the other.
fn material_stake(best: i32, played: i32, cp_loss: i32) -> i32 {
    let gap = (best - played).max(0);
    if played > 0 && cp_loss < SEEN_CP * gap { 0 } else { gap }
}

/// A pawn sacrifice that works: the line gives up a pawn or two (never the
/// exchange or a piece) where the better line only holds what it has, the
/// engine sees less than those pawns lost, and the mover still stands about
/// level or better in a game that isn't decided. The pawns are then not at
/// stake: they bought something. A pawn dropped for nothing costs the
/// engine's full pawn or leaves the mover worse, and still counts, and so
/// does one thrown away in a won or lost game.
fn gives_pawns_soundly(
    played: &LineStory,
    offered: bool,
    best_value: i32,
    cp_loss: i32,
    eval_after: Score,
) -> bool {
    let Some(given) = played.pawns_given() else { return false };
    let level = if offered { GAMBIT_CP } else { LEVEL_CP };
    best_value <= 0
        && cp_loss < PAWN_CP * given
        && matches!(eval_after, Score::Cp(cp) if (-level..=DECIDED_CP).contains(&cp))
}

/// The verdict in beginner terms: what the move gives away on the board,
/// followed until things settle, rather than how far the engine's winning
/// chances drop.
///
/// - Allowing a checkmate, missing a short one, or giving away a piece or
///   more (3+ pawns of material) is a blunder.
/// - Giving away the exchange (2) is a mistake, a pawn an inaccuracy.
/// - When nothing concrete separates the move from the engine's choice, the
///   engine's view counts but stops at "inaccuracy": a positional slip is
///   worth knowing about, not the lesson of the game at this level.
/// - When the engine sees almost no loss (under 60 centipawns), the move is
///   fine even if a line shows material going: that is a sacrifice that pays
///   off later. A pawn or two given up soundly ([`gives_pawns_soundly`]) comes
///   in with no stake, so the engine's view decides there as well.
///
/// Unlike winning chances, material keeps counting when a game is already
/// decided: hanging the queen while up a rook is still a blunder.
pub fn concrete_verdict(
    loss: f64,
    cp_loss: i32,
    stake: i32,
    played_best: bool,
    played: &LineStory,
    best: &LineStory,
) -> Verdict {
    let engine = Verdict::from_loss(loss, played_best);
    if played_best {
        return engine;
    }
    let allows_mate = played.value() == -100 && best.value() > -100;
    let misses_mate = best.value() == 100 && played.value() < 100;
    if allows_mate {
        return Verdict::Blunder;
    }
    if misses_mate {
        // A mate the player could see: the line to it is short.
        return if best.san.len() <= 5 { Verdict::Blunder } else { Verdict::Mistake.max(engine.min(Verdict::Blunder)) };
    }
    if cp_loss < CONCRETE_CP {
        return engine.min(Verdict::Good);
    }
    match stake {
        s if s >= 3 => Verdict::Blunder,
        2 => Verdict::Mistake,
        1 => Verdict::Inaccuracy.max(engine.min(Verdict::Mistake)),
        _ => engine.min(Verdict::Inaccuracy),
    }
}

fn candidates(
    pos: &Chess,
    analysis: &Analysis,
    previous: Option<Move>,
    more: &dyn Fn(&Chess) -> Option<Vec<String>>,
) -> Vec<Candidate> {
    analysis
        .lines
        .iter()
        .filter_map(|l| {
            let m = facts::parse_uci(pos, l.pv.first()?)?;
            Some(Candidate {
                san: facts::san_line(pos, &l.pv[..1], 1).into_iter().next()?,
                uci: UciMove::from_standard(m).to_string(),
                line: if l.rank == 1 {
                    told(pos, &l.pv, pos.turn(), more).san
                } else {
                    story::settle_line(pos, &l.pv, pos.turn()).san
                },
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
    // Search on from lines that stop mid-exchange, as a full review does,
    // so the verdict is the same as the review's for this move.
    let mut extra: HashMap<String, Vec<String>> = HashMap::new();
    let mut j = judge(&ply, &before_analysis, &after_analysis);
    for _ in 0..LINE_EXTENSIONS + DRAW_CHASES {
        let todo: Vec<Chess> =
            unfinished_ends(&j, &|p| extra.get(&position_key(p)).cloned())
                .into_iter()
                .filter(|p| !extra.contains_key(&position_key(p)))
                .collect();
        if todo.is_empty() {
            break;
        }
        for pos in todo {
            let a = analyse_with(engine, &pos, &options.limits, 1)?;
            extra.insert(position_key(&pos), a.best().map(|l| l.pv.clone()).unwrap_or_default());
        }
        j = judge_with(&ply, &before_analysis, &after_analysis, &|p| extra.get(&position_key(p)).cloned());
    }
    Ok(j)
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

/// The version of the judging that makes a review: verdicts, the lines'
/// stories, the facts and kinds of miss. Bump it whenever any of those
/// change, so saved reviews made the old way are made again when their
/// game is opened (docs/JUDGING.md).
///
/// 1: reviews from before reviews were marked (read as 0).
/// 2: a line that ends in a perpetual check, a repetition or a stalemate is
///    a draw, and a won game let go to one is a blunder.
/// 3: a pawn given up for enough in return isn't at stake, so a sound pawn
///    sacrifice is no mistake; quiet moves have ideas of their own.
pub const JUDGING_VERSION: u32 = 3;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct GameReview {
    /// The [`JUDGING_VERSION`] that made it; 0 for a review saved before
    /// reviews were marked.
    #[serde(default)]
    pub judging: u32,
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
    /// True when the review was made by this app's judging, not an older one.
    pub fn is_current(&self) -> bool {
        self.judging >= JUDGING_VERSION
    }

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
    /// Engine lines from the ends of lines that stopped too soon, by
    /// position (first four FEN fields).
    extra: HashMap<String, Vec<String>>,
    human: Option<Arc<HumanModel>>,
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
            extra: HashMap::new(),
            human: None,
        }
    }

    /// Use these Maia networks to say how players at
    /// [`ReviewOptions::level`] would have played each mistake.
    pub fn set_human(&mut self, model: Arc<HumanModel>) {
        self.human = Some(model);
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
                let extra = &self.extra;
                let more = |pos: &Chess| extra.get(&position_key(pos)).cloned();
                self.judgements[ply] = Some(judge_with(&p, before, after, &more));
                judged.push(ply);
            }
        }
        judged
    }

    fn key_moments(&self, moves: &[MoveJudgement]) -> Vec<usize> {
        let wanted = |m: &MoveJudgement| self.options.side.is_none_or(|s| s == m.mover);
        let mut errors: Vec<usize> =
            (0..moves.len()).filter(|&i| wanted(&moves[i]) && moves[i].verdict.is_error()).collect();
        // What was given away on the board first, then the engine's loss.
        errors.sort_by(|&a, &b| {
            (moves[b].stake, moves[b].cp_loss, moves[b].win_chance_loss.to_bits())
                .cmp(&(moves[a].stake, moves[a].cp_loss, moves[a].win_chance_loss.to_bits()))
        });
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

        self.finish_lines(engine)?;
        self.add_game_continuations();
        let current: Vec<MoveJudgement> = self.judgements.iter().flatten().cloned().collect();
        let key = self.key_moments(&current);
        self.add_human_views(&key);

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
            judging: JUDGING_VERSION,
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

impl LiveReview {
    /// Search on from the ends of lines that stopped before their story
    /// did (an exchange still going when the engine's line ran out), and
    /// judge those moves again with the longer lines.
    fn finish_lines(&mut self, engine: &mut dyn Engine) -> Result<(), EngineError> {
        let mut searches = 0;
        for _ in 0..LINE_EXTENSIONS + DRAW_CHASES {
            let mut todo: Vec<(String, Chess)> = Vec::new();
            for j in self.judgements.iter().flatten() {
                for end in unfinished_ends(j, &|p| self.extra.get(&position_key(p)).cloned()) {
                    let key = position_key(&end);
                    if !self.extra.contains_key(&key) && !todo.iter().any(|(k, _)| *k == key) {
                        todo.push((key, end));
                    }
                }
            }
            if todo.is_empty() || searches >= MAX_EXTENSION_SEARCHES {
                break;
            }
            for (key, pos) in todo.into_iter().take(MAX_EXTENSION_SEARCHES - searches) {
                let a = analyse_with(engine, &pos, &self.options.limits, 1)?;
                searches += 1;
                self.extra.insert(key, a.best().map(|l| l.pv.clone()).unwrap_or_default());
            }
            for ply in 0..self.moves.len() {
                self.rejudge_around(ply);
            }
        }
        Ok(())
    }

    /// What happened next in the game after each move, and whether a move
    /// that gave something away was punished.
    fn add_game_continuations(&mut self) {
        for ply in 0..self.moves.len() {
            let Some(j) = self.judgements[ply].as_mut() else { continue };
            let after = &self.positions[ply + 1];
            let rest: Vec<String> =
                self.moves[ply + 1..].iter().map(|m| UciMove::from_standard(*m).to_string()).collect();
            if rest.is_empty() {
                continue;
            }
            j.game_next = story::settle_line(after, &rest, after.turn()).san;
        }
        for ply in 0..self.moves.len() {
            let punished = self.punished_in_game(ply);
            if let Some(j) = self.judgements[ply].as_mut() {
                j.punished_in_game = punished;
            }
        }
    }

    /// Did the opponent actually cash in a move that gave something away?
    /// Follows the game for as long as the move's own line: yes once the
    /// mover is down what the line says they lose (or is mated), no as soon
    /// as the opponent makes a move that lets at least half of it go. Only
    /// for moves that give material away themselves, not missed chances.
    fn punished_in_game(&self, ply: usize) -> Option<bool> {
        let j = self.judgements[ply].as_ref()?;
        let played = j.played_story.as_ref()?;
        if j.stake <= 0 || played.value() >= 0 {
            return None;
        }
        let mover: Color = j.mover.into();
        let balance = |p: &Chess| facts::material(p, mover) - facts::material(p, !mover);
        let base = balance(&self.positions[ply]);
        let half = (j.stake + 1) / 2;
        let last = (ply + played.san.len() + 2).min(self.moves.len() - 1);
        let mut delta = balance(&self.positions[ply + 1]) - base;
        for k in ply + 1..=last {
            let pos = &self.positions[k + 1];
            if pos.is_checkmate() {
                return Some(pos.turn() == mover);
            }
            let theirs = (k - ply) % 2 == 1;
            if theirs && self.judgements[k].as_ref().is_some_and(|o| o.stake >= half) {
                return Some(false);
            }
            delta = balance(pos) - base;
            if !theirs && delta <= played.value() {
                return Some(true);
            }
        }
        if played.mated.is_some() {
            return Some(false);
        }
        Some(delta < played.value() + half)
    }

    /// With a human model and a level: how likely players at that level
    /// were to play each mistake, find the better move and punish it, and
    /// (for the key moments) what they would most likely play next.
    fn add_human_views(&mut self, key: &[usize]) {
        let (Some(model), Some(reader)) = (self.human.clone(), self.options.level) else { return };
        let side = self.options.side;
        let opponent = self.options.opponent_level.unwrap_or(reader);
        // The level each side plays at: the reader's, or their opponent's.
        let level_of = |s: Side| if side.is_some_and(|me| me != s) { opponent } else { reader };
        for ply in 0..self.moves.len() {
            let Some(j) = self.judgements[ply].as_ref() else { continue };
            let wanted = side.is_none_or(|s| s == j.mover);
            let is_key = key.contains(&ply);
            let missed_chance = j.best.is_some() && j.stake == 0 && j.best_story.as_ref().is_some_and(|b| b.value() > 0);
            if !(wanted && (j.verdict.is_error() || is_key || missed_chance)) {
                continue;
            }
            let mover: Color = j.mover.into();
            let mover_level = level_of(j.mover);
            let answer_level = level_of(j.mover.other());
            let (Some(pick), Some(answer)) = (model.pick(mover_level), model.pick(answer_level)) else { return };
            // Who plays each move of a continuation: the mover at their
            // level, the opponent at theirs.
            let likely = |h: &[Chess]| {
                let lvl = if h.last().is_some_and(|p| p.turn() == mover) { mover_level } else { answer_level };
                model.likely_move(h, lvl)
            };
            let before_history = &self.positions[..=ply];
            let after_history = &self.positions[..=ply + 1];
            let probs = model.move_probs(before_history, mover_level);
            let chance = |uci: &str| -> f32 {
                let pos = &self.positions[ply];
                facts::parse_uci(pos, uci)
                    .and_then(|m| probs.iter().find(|(p, _)| *p == m).map(|(_, c)| *c))
                    .unwrap_or(0.0)
            };
            // Above the networks, a share of each answer is the engine's:
            // it plays its own best move and punishes every mistake.
            let blend = |maia: f32, engine: f32, share: f32| maia * (1.0 - share) + engine * share;
            let played_is_best = j.best.is_none();
            let played_chance =
                blend(chance(&j.played.uci), if played_is_best { 1.0 } else { 0.0 }, pick.engine_share);
            let find_chance = j.best.as_ref().map(|b| blend(chance(&b.uci), 1.0, pick.engine_share));
            let after = &self.positions[ply + 1];
            let gives_away = j.played_story.as_ref().is_some_and(|p| p.value() < 0);
            let punish_chance = (j.stake > 0 && gives_away).then(|| {
                let best_value = j.stake + j.played_story.as_ref().map_or(0, LineStory::value);
                let mut probs = model.move_probs(after_history, answer_level);
                probs.sort_by(|a, b| b.1.total_cmp(&a.1));
                let mut total = 0.0f32;
                let mut seen = 0.0f32;
                for (reply, chance) in probs {
                    // The likely replies, most of the probability mass: does
                    // each one (followed the way players at these levels
                    // would go on) win back at least half of what was given?
                    if seen >= 0.95 || chance < 0.02 {
                        break;
                    }
                    seen += chance;
                    let hits = {
                        let mut history = after_history.to_vec();
                        let mut next = after.clone();
                        next.play_unchecked(reply);
                        history.push(next);
                        let rest = story::settle_with(&history, mover, &mut |h| likely(h));
                        // Counted from before the move, like the stake: a
                        // capture made by the move itself counts too.
                        let mut line = vec![j.played.uci.clone(), UciMove::from_standard(reply).to_string()];
                        line.extend(rest.uci);
                        let s = story::settle_line(&self.positions[ply], &line, mover);
                        s.value() <= best_value - (j.stake + 1) / 2
                    };
                    if hits {
                        total += chance;
                    }
                }
                blend(total.min(1.0), 1.0, answer.engine_share)
            });
            let likely_line = (is_key && !after.is_game_over()).then(|| {
                if answer.engine_share >= 0.5 {
                    // A strong opponent answers the way the engine does.
                    if let Some(p) = &j.played_story {
                        return p.clone().without_first_move();
                    }
                }
                let rest = story::settle_with(after_history, mover, &mut |h| likely(h));
                // The moves start after the move played; the material counts
                // from before it, so a capture made by the move is included.
                let mut line = vec![j.played.uci.clone()];
                line.extend(rest.uci);
                story::settle_line(&self.positions[ply], &line, mover).without_first_move()
            });
            // The better move against an opponent at their level: what it
            // would most likely come to, not only against perfect defence.
            let best_likely_line = j.best.as_ref().filter(|_| is_key).and_then(|best| {
                if answer.engine_share >= 0.5 {
                    return j.best_story.clone().map(LineStory::without_first_move);
                }
                let before = &self.positions[ply];
                let m = facts::parse_uci(before, &best.uci)?;
                let mut next = before.clone();
                next.play_unchecked(m);
                if next.is_game_over() {
                    return None;
                }
                let mut history = before_history.to_vec();
                history.push(next);
                let rest = story::settle_with(&history, mover, &mut |h| likely(h));
                let mut line = vec![best.uci.clone()];
                line.extend(rest.uci);
                Some(story::settle_line(before, &line, mover).without_first_move())
            });
            let opponent = (answer.level != pick.level).then_some(answer);
            let view =
                HumanView { pick, opponent, played_chance, find_chance, punish_chance, likely_line, best_likely_line };
            if let Some(j) = self.judgements[ply].as_mut() {
                j.human = Some(view);
            }
        }
    }
}

/// The analysis a [`LiveReview`] has done so far, to save with a game that
/// is put away and give back to a review of the same moves later
/// ([`LiveReview::restore_progress`]), so nothing is analysed twice.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct LiveProgress {
    /// One entry per position, the start first; None where not analysed yet.
    pub analyses: Vec<Option<Analysis>>,
    /// Lines searched on from the ends of lines that stopped too soon.
    #[serde(default)]
    pub extra: HashMap<String, Vec<String>>,
}

impl LiveProgress {
    /// Positions analysed.
    pub fn analysed(&self) -> usize {
        self.analyses.iter().filter(|a| a.is_some()).count()
    }
}

impl LiveReview {
    /// What has been analysed so far.
    pub fn progress(&self) -> LiveProgress {
        LiveProgress { analyses: self.analyses.clone(), extra: self.extra.clone() }
    }

    /// Put back analysis saved with [`LiveReview::progress`] for the same
    /// moves (a longer save is cut to the moves pushed so far), and judge
    /// every move both of whose positions are analysed.
    pub fn restore_progress(&mut self, saved: LiveProgress) {
        for (slot, a) in self.analyses.iter_mut().zip(saved.analyses) {
            if slot.is_none() {
                *slot = a;
            }
        }
        self.extra.extend(saved.extra);
        for ply in 0..self.moves.len() {
            self.rejudge_around(ply);
        }
    }
}

/// The first four FEN fields: what makes two positions the same.
fn position_key(pos: &Chess) -> String {
    game::fen(pos).split_whitespace().take(4).collect::<Vec<_>>().join(" ")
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
    use crate::story::LineEnd;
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

    fn story(material: i32, mated: Option<Side>, plies: usize) -> LineStory {
        LineStory {
            side: Side::Black,
            san: vec!["x".into(); plies],
            uci: vec![],
            end: LineEnd::MaterialChanged,
            material,
            won: vec![],
            lost: vec![],
            mated,
        }
    }

    #[test]
    fn material_decides_the_verdict_even_in_a_lost_game() {
        // Hanging the queen while already losing: winning chances barely
        // move, but the queen is gone. That's a blunder.
        let v = concrete_verdict(0.12, 330, 9, false, &story(-9, None, 2), &story(0, None, 2));
        assert_eq!(v, Verdict::Blunder);
        // Giving away the exchange is a mistake, a pawn at most a mistake.
        assert_eq!(concrete_verdict(0.3, 250, 2, false, &story(-2, None, 3), &story(0, None, 2)), Verdict::Mistake);
        assert_eq!(concrete_verdict(0.05, 90, 1, false, &story(-1, None, 3), &story(0, None, 2)), Verdict::Inaccuracy);
        // Nothing concrete and a small engine loss: fine.
        assert_eq!(concrete_verdict(0.02, 40, 0, false, &story(0, None, 6), &story(0, None, 6)), Verdict::Good);
        // Allowing mate is always a blunder; missing a long mate is not.
        assert_eq!(concrete_verdict(0.0, 0, 100, false, &story(0, Some(Side::Black), 4), &story(0, None, 2)), Verdict::Blunder);
        assert_eq!(concrete_verdict(0.06, 300, 99, false, &story(1, None, 4), &story(0, Some(Side::White), 25)), Verdict::Mistake);
    }

    /// The judgement of `ply` in a game, from fixed engine lines.
    fn judged(pgn: &str, ply: usize, before: (i32, &str), after: (i32, &str)) -> MoveJudgement {
        let game = Game::from_pgn(pgn).unwrap();
        let line = |(cp, pv): (i32, &str)| analysis(vec![(Score::Cp(cp), pv.split(' ').collect())]);
        judge(&game.plies()[ply], &line(before), &line(after))
    }

    #[test]
    fn a_sound_pawn_sacrifice_is_no_mistake() {
        // The King's Gambit: 87 centipawns to the engine, and a pawn down,
        // but White gets the middle for it.
        let best = "g1f3 b8c6 d2d4 e5d4 f3d4 g8f6";
        let j = judged("1. e4 e5 2. f4 *", 2, (25, best), (62, "e5f4 g1f3 g7g5 d2d4 d7d6 b1c3"));
        assert_eq!(j.played_story.as_ref().unwrap().pawns_given(), Some(1));
        assert_eq!((j.stake, j.verdict, j.miss), (0, Verdict::Good, None));
        // A pawn the move doesn't offer itself has to leave the game level.
        let queen = "[FEN \"rn1qkbnr/pp2pppp/2p1b3/3p4/2PP4/2N5/PP2PPPP/R1BQKBNR w KQkq - 2 4\"]\n\n4. f3 *";
        let j = judged(queen, 0, (91, "d1b3 d8b6 c4c5 b6b3 a2b3 b8d7"), (0, "d5c4 e2e4 b7b5 g1e2 g8f6 e2f4"));
        assert_eq!((j.stake, j.verdict), (0, Verdict::Good));
    }

    #[test]
    fn a_pawn_dropped_for_nothing_still_counts() {
        // Pushing a pawn where it is simply taken: a pawn and more lost.
        let best = "g1f3 b8c6 d2d4 e5d4 f3d4 g8f6";
        let j = judged("1. e4 e5 2. b4 *", 2, (25, best), (148, "f8b4 c2c3 b4a5 g1f3 b8c6 f1c4"));
        assert_eq!((j.stake, j.verdict), (1, Verdict::Inaccuracy));
        // Leaving e5 to be taken: the engine is a pawn down on it.
        let j = judged(
            "1. e4 e5 2. Nf3 Nf6 3. Nc3 Bc5 *",
            5,
            (-20, "b8c6 f1c4 f8c5 d2d3 a7a5 e1g1"),
            (116, "f3e5 e8g8 e5f3 d7d5 e4e5 f8e8"),
        );
        assert_eq!((j.stake, j.verdict), (1, Verdict::Inaccuracy));
        // Two pawns dropped in a won game: the score hardly moves, but they
        // are gone.
        let won = "[FEN \"1k5r/p3N3/3r4/7p/2p5/3P1PP1/P2K3P/R3R3 w - - 0 28\"]\n\n28. Kc3 *";
        let j = judged(won, 0, (704, "e1e4 b8c7 d3d4 h8e8 e7f5 d6d7"), (-617, "d6d3 c3c2 d3f3 e7f5 a7a6 a1b1"));
        assert_eq!((j.stake, j.verdict), (2, Verdict::Mistake));
    }

    #[test]
    fn only_pawns_count_as_a_pawn_sacrifice() {
        let gives = |won: &[facts::PieceKind], lost: &[facts::PieceKind], material: i32| {
            LineStory { won: won.to_vec(), lost: lost.to_vec(), ..story(material, None, 4) }.pawns_given()
        };
        use facts::PieceKind::*;
        assert_eq!(gives(&[], &[Pawn], -1), Some(1));
        // Knights traded on the way, a bishop for a knight too.
        assert_eq!(gives(&[Knight], &[Bishop, Pawn, Pawn], -2), Some(2));
        // The exchange, a piece for two pawns, and a win aren't.
        assert_eq!(gives(&[Knight], &[Rook], -2), None);
        assert_eq!(gives(&[Pawn, Pawn], &[Knight], -1), None);
        assert_eq!(gives(&[Pawn], &[], 1), None);
    }

    #[test]
    fn two_ways_to_win_a_queen_are_both_fine() {
        // Either rook wins the queen; one line trades it for the rook.
        let stake = material_stake(9, 4, 60);
        assert_eq!(stake, 0);
        assert_eq!(concrete_verdict(0.01, 60, stake, false, &story(4, None, 4), &story(9, None, 3)), Verdict::Excellent);
        // Winning a pawn with the queen there to take is still a miss, and
        // so is losing a piece the engine barely minds.
        assert_eq!(material_stake(9, 1, 600), 8);
        assert_eq!(material_stake(0, -3, 70), 3);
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
