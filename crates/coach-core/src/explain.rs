//! The explainer interface.
//!
//! Every explanation starts from one structured [`ExplainRequest`]: the
//! position, the move, the engine's lines and the computed facts. Any
//! explainer can answer it: the [`TemplateExplainer`] here, Apple's on-device
//! model in the iOS/Mac app, or a fine-tuned small model later. The request
//! serializes to JSON, so the same shape is the FFI payload, the prompt input
//! and a training example.
//!
//! Rule for every explainer: say only what the request supports. Facts are
//! computed; the explainer chooses words.

use serde::{Deserialize, Serialize};
use shakmaty::fen::Fen;
use shakmaty::{CastlingMode, Chess, Color, Position, Role};

use crate::engine::Score;
use crate::facts::{Concept, Fact, PieceKind, PieceOn, Phase};
use crate::game::Side;
use crate::human::{HumanView, chance_words};
use crate::ideas::{MoveIdea, VerbForm};
use crate::story::{LineEnd, LineStory, outcome_words};
use crate::review::{Candidate, MissKind, MoveJudgement, MoveRef, Verdict};
use crate::words::{self, Form};

/// Bumped whenever the request shape changes in a way explainers must know.
/// 2: moment kind, the reader's side, move ideas, engine candidates and the
/// lines in plain words.
/// 3: lines followed until they settle, what they come to in material,
/// and how players at the reader's level play the moment.
/// 4: how much to spell out ([`Detail`], from the reader's level), and the
/// opponent's level when it differs from the reader's.
/// 5: the better move followed with the replies a player at the reader's
/// level would most likely make, and where the material stands after each
/// capture.
/// 6: a good move gets no other line, and a mistake's words are about why
/// it falls short; the better move's moves are played through on the board.
pub const EXPLAIN_SCHEMA_VERSION: u32 = 6;

/// How much an explanation spells out, from the reader's level.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Detail {
    /// Newer players (under 1000): walk through the moves one by one, and
    /// give the habit that would have caught it.
    Full,
    /// The usual: what happened and why, with the habit tip.
    #[default]
    Standard,
    /// Stronger players (1600 and up): the point and the better idea, no
    /// habit tip.
    Brief,
}

impl Detail {
    pub fn for_level(level: Option<u16>) -> Detail {
        match level {
            Some(l) if l < 1000 => Detail::Full,
            Some(l) if l >= 1600 => Detail::Brief,
            _ => Detail::Standard,
        }
    }
}

/// The kind of moment being explained, which picks the explanation's shape.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MomentKind {
    /// A big drop in winning chances.
    Blunder,
    Mistake,
    /// A small drop: playable, but something was better.
    Slip,
    /// The only good move, and it was played.
    GreatFind,
    /// A good move with another about as good but a different plan.
    CloseChoice,
    #[default]
    GoodMove,
}

impl MomentKind {
    fn of(j: &MoveJudgement, close: bool) -> MomentKind {
        match j.verdict {
            Verdict::Blunder => MomentKind::Blunder,
            Verdict::Mistake => MomentKind::Mistake,
            Verdict::Inaccuracy => MomentKind::Slip,
            _ if j.facts.iter().any(|f| matches!(f, Fact::OnlyMove { found: true, .. })) => MomentKind::GreatFind,
            _ if close => MomentKind::CloseChoice,
            _ => MomentKind::GoodMove,
        }
    }
}

/// What the player wants explained.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ExplainFocus {
    /// "What did I miss, and what happens next?" (an inaccuracy, mistake or blunder)
    Miss,
    /// "Why is this move good?"
    GoodMove,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ExplainRequest {
    pub schema_version: u32,
    pub focus: ExplainFocus,
    /// Position before the move.
    pub fen: String,
    pub mover: Side,
    pub move_number: u32,
    pub played: MoveRef,
    pub best: Option<MoveRef>,
    pub best_line: Vec<String>,
    pub refutation: Vec<String>,
    /// Mover's point of view.
    pub eval_before: Score,
    pub eval_after: Score,
    pub win_chance_before: f32,
    pub win_chance_after: f32,
    pub verdict: Verdict,
    pub miss: Option<MissKind>,
    pub facts: Vec<Fact>,
    pub concept: Concept,
    pub phase: Phase,
    /// The player's rating, so explainers can pitch the words right.
    pub player_level: Option<u16>,
    /// How much to spell out, from `player_level`.
    #[serde(default)]
    pub detail: Detail,
    /// Write moves in chess notation ("Nxb6"). Off by default: the words
    /// describe moves plainly and the board shows them.
    #[serde(default)]
    pub notation: bool,
    #[serde(default)]
    pub kind: MomentKind,
    /// The side the reader played. None: talk to whoever made the move as
    /// "you". When it is the other side, the move is the opponent's and is
    /// told as "they".
    #[serde(default)]
    pub player: Option<Side>,
    /// What the move played is for.
    #[serde(default)]
    pub played_idea: Option<MoveIdea>,
    /// What the better move is for, when there was one.
    #[serde(default)]
    pub best_idea: Option<MoveIdea>,
    /// The engine's top moves before the move, best first, each with its
    /// line, winning chances and idea: the plans there were.
    #[serde(default)]
    pub candidates: Vec<Candidate>,
    /// The move played and what follows, one plain sentence per move, from
    /// the reader's side: "You move your knight.", "They take it with ...".
    #[serde(default)]
    pub played_line_words: Vec<String>,
    /// The better line, the same way. Empty when the move played was best.
    #[serde(default)]
    pub best_line_words: Vec<String>,
    /// The move played and what follows, until something concrete settles,
    /// with what it comes to in material (mover's side).
    #[serde(default)]
    pub played_story: Option<LineStory>,
    /// The engine's line, the same way.
    #[serde(default)]
    pub best_story: Option<LineStory>,
    /// What the move gave away compared with the engine's line, in pawns
    /// (100 for a checkmate).
    #[serde(default)]
    pub stake: i32,
    /// How players at the reader's level play this moment, when known.
    #[serde(default)]
    pub human: Option<HumanView>,
    /// What happened next in the game (SAN), and whether a move that gave
    /// something away was punished there.
    #[serde(default)]
    pub game_next: Vec<String>,
    #[serde(default)]
    pub punished_in_game: Option<bool>,
}

impl ExplainRequest {
    pub fn from_judgement(j: &MoveJudgement, player_level: Option<u16>) -> ExplainRequest {
        ExplainRequest {
            schema_version: EXPLAIN_SCHEMA_VERSION,
            focus: if j.verdict.is_error() { ExplainFocus::Miss } else { ExplainFocus::GoodMove },
            fen: j.fen_before.clone(),
            mover: j.mover,
            move_number: j.move_number,
            played: j.played.clone(),
            best: j.best.clone(),
            best_line: j.best_line.clone(),
            refutation: j.refutation.clone(),
            eval_before: j.eval_before,
            eval_after: j.eval_after,
            win_chance_before: j.win_chance_before,
            win_chance_after: j.win_chance_after,
            verdict: j.verdict,
            miss: j.miss,
            facts: j.facts.clone(),
            concept: j.concept,
            phase: j.phase,
            player_level,
            detail: Detail::for_level(player_level),
            notation: false,
            kind: MomentKind::GoodMove,
            player: None,
            played_idea: j.played_idea.clone(),
            best_idea: j
                .best
                .as_ref()
                .and_then(|b| j.candidates.iter().find(|c| c.uci == b.uci))
                .and_then(|c| c.idea.clone()),
            candidates: j.candidates.clone(),
            played_line_words: Vec::new(),
            best_line_words: Vec::new(),
            played_story: j.played_story.clone(),
            best_story: j.best_story.clone(),
            stake: j.stake,
            human: j.human.clone(),
            game_next: j.game_next.clone(),
            punished_in_game: j.punished_in_game,
        }
        .with_kind(j)
        .for_player(None)
    }

    fn with_kind(mut self, j: &MoveJudgement) -> ExplainRequest {
        let close = close_choice(&self).is_some();
        self.kind = MomentKind::of(j, close);
        self
    }

    /// Tell the moment to the player who played `player` (None: whoever
    /// moved). Rewrites the lines in words from that side.
    pub fn for_player(mut self, player: Option<Side>) -> ExplainRequest {
        self.player = player;
        if let Ok(fen) = self.fen.parse::<Fen>()
            && let Ok(pos) = fen.into_position::<Chess>(CastlingMode::Standard)
        {
            let reader = player.map_or(pos.turn(), Color::from);
            let mut played = vec![self.played.uci.clone()];
            played.extend(self.refutation.iter().cloned());
            self.played_line_words = words::describe_line(&pos, &played, reader);
            self.best_line_words =
                if self.best.is_some() { words::describe_line(&pos, &self.best_line, reader) } else { Vec::new() };
        }
        self
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Explanation {
    pub text: String,
    /// A habit to take away ("Before each move, look at every check they
    /// could give"), for moments where one would have helped.
    #[serde(default)]
    pub tip: Option<String>,
    /// Which explainer wrote it, e.g. "template".
    pub explainer: String,
}

#[derive(Debug, thiserror::Error)]
pub enum ExplainError {
    #[error("explainer unavailable: {0}")]
    Unavailable(String),
    #[error("explainer failed: {0}")]
    Failed(String),
}

/// Anything that turns a request into words.
pub trait Explainer {
    fn id(&self) -> &str;
    fn explain(&self, request: &ExplainRequest) -> Result<Explanation, ExplainError>;
}

/// Plain-language explanations built from the facts with fixed templates.
/// Always available, fully offline, and the fallback for every other explainer.
#[derive(Clone, Copy, Debug, Default)]
pub struct TemplateExplainer;

impl Explainer for TemplateExplainer {
    fn id(&self) -> &str {
        "template"
    }

    fn explain(&self, r: &ExplainRequest) -> Result<Explanation, ExplainError> {
        let text = match (r.focus, r.notation) {
            (ExplainFocus::Miss, false) => plain_miss(r),
            (ExplainFocus::GoodMove, false) => plain_good(r),
            (ExplainFocus::Miss, true) => explain_miss(r),
            (ExplainFocus::GoodMove, true) => explain_good(r),
        };
        let text = match r.detail {
            Detail::Full if r.focus == ExplainFocus::Miss && !r.notation => walk_through(r, text),
            _ => text,
        };
        let tip = if r.detail == Detail::Brief { None } else { tip(r) };
        Ok(Explanation { text, tip, explainer: self.id().to_owned() })
    }
}

// ---------- plain words (the default) ----------
//
// For players who don't read notation: no move names, no symbols, no
// numbers from the engine. Moves are described in words ("take their bishop
// with your knight") and the app shows them on the board. "You" is the
// reader: the mover by default, or the side in `player`, in which case the
// opponent's moves are told as "they".

/// Pronouns for the reader. Templates write `{you}`, `{your}`, `{they}`,
/// `{their}`, `{them}` (and capitalized forms) as if the reader moved;
/// `{you_obj}` is "you" as an object ("lets them checkmate you").
struct Voice {
    mine: bool,
}

impl Voice {
    fn of(r: &ExplainRequest) -> Voice {
        Voice { mine: r.player.is_none_or(|p| p == r.mover) }
    }

    fn fill(&self, template: &str) -> String {
        let (you, your, they, their, them, for_them) = if self.mine {
            ("you", "your", "they", "their", "them", "")
        } else {
            ("they", "their", "you", "your", "you", " for them")
        };
        let mut out = template.to_owned();
        for (key, word) in [
            ("you", you),
            ("your", your),
            ("they", they),
            ("their", their),
            ("them", them),
        ] {
            out = out.replace(&format!("{{{}}}", words::capitalize(key)), &words::capitalize(word));
            out = out.replace(&format!("{{{key}}}"), word);
        }
        out.replace("{for_them}", for_them).replace("{you_obj}", if self.mine { "you" } else { "them" })
    }
}

/// The position before the move and the reader's colour.
fn plain_context(r: &ExplainRequest) -> Option<(Chess, Color)> {
    let pos: Chess = r.fen.parse::<Fen>().ok()?.into_position(CastlingMode::Standard).ok()?;
    let reader = match r.player {
        Some(p) => p.into(),
        None => pos.turn(),
    };
    Some((pos, reader))
}

/// "take their bishop with your knight", or None if the move can't be read.
fn move_words(pos: &Chess, reader: Color, mv: &str, form: Form) -> Option<String> {
    let m = words::parse_any(pos, mv)?;
    Some(words::describe_move(pos, m, reader, None, form))
}

/// For newer players: the first moves of what happens after a move that
/// gave something away, one by one, unless the text already walks through
/// them. Misses of their own chances are about the better move, so they get
/// none (the steps would read as the tactic's).
fn walk_through(r: &ExplainRequest, text: String) -> String {
    use crate::review::MissKind;
    if !matches!(
        r.miss,
        Some(MissKind::AllowedMate | MissKind::HungPiece | MissKind::IgnoredThreat | MissKind::AllowedTactic)
    ) {
        return text;
    }
    // The text may already send them to the board to play the line through.
    let steps: Vec<&String> = r.played_line_words.iter().take(3).collect();
    let lower = text.to_lowercase();
    if steps.len() < 2
        || lower.contains("play the moves on the board")
        || lower.contains(&steps[1].trim_end_matches(['.', '!']).to_lowercase())
    {
        return text;
    }
    let said: Vec<&str> = steps.iter().map(|s| s.as_str()).collect();
    format!("{text} Step by step: {}", said.join(" "))
}

fn plain_miss(r: &ExplainRequest) -> String {
    let mut text = plain_miss_core(r);
    if let Some(rest) = better_line_walk(r) {
        text = format!("{text} {rest}");
    }
    match human_sentence(r, &Voice::of(r)) {
        Some(h) => format!("{text} {h}"),
        None => text,
    }
}

/// For a better move that wins something: what it comes to by the end, in
/// a sentence. The moves themselves are played through on the board, each
/// with its own words ([`narrate_line`]). Not for brief explanations.
fn better_line_walk(r: &ExplainRequest) -> Option<String> {
    use crate::review::MissKind;
    // Only when the moment is about what the better move wins: a move that
    // gave something away already walks through what happened instead.
    if r.detail == Detail::Brief
        || r.notation
        || !better(r)
        || !matches!(
            r.miss,
            Some(MissKind::MissedTactic | MissKind::MissedMate | MissKind::Positional | MissKind::LetThemDraw) | None
        )
    {
        return None;
    }
    let story = human_best_line(r).or(r.best_story.as_ref())?;
    // Short enough to read: a long line is left to the board.
    if story.value() <= 0 || story.uci.len() > MAX_WALK_AFTER {
        return None;
    }
    // Only what it comes to: the board plays the moves through, each with
    // its own words, when the player asks to see it.
    let e = end_words(story, &Voice::of(r))?;
    let mut c = e.chars();
    let first = c.next()?;
    let lower = if e.starts_with("You ") || e.starts_with("They ") {
        format!("{}{}", first.to_lowercase(), c.as_str())
    } else {
        e.clone()
    };
    Some(format!("Played out, {lower}"))
}

/// A move written in notation ("Rxg2+", "exd5", "Nf6", "e2e4", "O-O"), as
/// opposed to a plain square name ("g2"), which is fine in plain words.
pub(crate) fn is_move_notation(t: &str) -> bool {
    if t.starts_with("O-O") || t.starts_with("0-0") {
        return true;
    }
    let b = t.as_bytes();
    let squares = b.windows(2).filter(|w| (b'a'..=b'h').contains(&w[0]) && (b'1'..=b'8').contains(&w[1])).count();
    if squares == 0 || t.len() > 7 || (t.len() == 2 && squares == 1) {
        return false;
    }
    let piece = matches!(b[0], b'K' | b'Q' | b'R' | b'B' | b'N');
    piece || t.contains('x') || t.ends_with('+') || t.ends_with('#') || t.contains('=') || squares == 2
}

/// The most sentences and words [`check_model`] lets through.
const MAX_SENTENCES: usize = 4;
const MAX_BRIEF_SENTENCES: usize = 3;
const MAX_WORDS: usize = 75;
/// Sentences that say what is won or lost: one for the move played, one
/// for the better move.
const MAX_MATERIAL_CLAIMS: usize = 2;

/// For a won game let go to a draw, three sentences from the reader's side:
/// that the win is gone, what the move stopped guarding and the reply that
/// goes after it (when there is one), and how the draw comes. None unless
/// the move played ends in a draw.
struct DrawStory {
    lead: String,
    guard: Option<String>,
    how: String,
    /// "your queen guarding your pawn on g2", when the better move moves
    /// another piece and so keeps that guard.
    kept: Option<String>,
}

fn draw_story(r: &ExplainRequest, v: &Voice) -> Option<DrawStory> {
    let story = r.played_story.as_ref().filter(|s| s.end.is_draw())?;
    let how = match story.end {
        LineEnd::PerpetualCheck => "Then {they} can give check after check that {you} can't get away from, so the game is a draw.",
        LineEnd::Stalemate => "Then it ends in stalemate, so the game is a draw.",
        _ => "Then the same moves keep repeating, so the game is a draw.",
    };
    let mut kept = None;
    let guard = (|| {
        let (pos, reader) = plain_context(r)?;
        let mv = words::parse_any(&pos, &r.played.uci)?;
        let mut after = pos.clone();
        after.play_unchecked(mv);
        let reply = story.uci.get(1).and_then(|u| words::parse_any(&after, u))?;
        let g = crate::facts::left_guard(&pos, mv, reply)?;
        let what = match g.guarded {
            Some(p) => format!("{{your}} {} on {}", p.name(), g.square),
            None => g.square.to_string(),
        };
        let answer = words::describe_move(&after, reply, reader, Some(mv), Form::Infinitive);
        let best_from = r.best.as_ref().and_then(|b| words::parse_any(&pos, &b.uci)).and_then(|b| b.from());
        if best_from.is_some() && best_from != mv.from() {
            kept = Some(v.fill(&format!("{{your}} {} guarding {what}", g.piece.name())));
        }
        Some(v.fill(&format!(
            "{{Your}} {} was guarding {what}. Once it moves, {{they}} can {answer}.",
            g.piece.name()
        )))
    })();
    Some(DrawStory {
        lead: v.fill("{You} were winning, but this lets {them} escape with a draw."),
        guard,
        how: v.fill(how),
        kept,
    })
}

/// The most moves after the better move that the templates walk through.
const MAX_WALK_AFTER: usize = 5;

fn plain_miss_core(r: &ExplainRequest) -> String {
    let ctx = plain_context(r);
    let v = Voice::of(r);
    let mut out: Vec<String> = Vec::new();

    let mate = || {
        r.facts.iter().find_map(|f| match f {
            Fact::AllowsMate { mate_in, .. } => Some(match mate_in {
                0 | 1 => v.fill("This lets {them} checkmate {you_obj}."),
                n => v.fill(&format!("This lets {{them}} force checkmate in {n} moves.")),
            }),
            _ => None,
        })
    };
    let hanging = || {
        r.facts.iter().find_map(|f| match f {
            Fact::HangingPiece { piece, just_moved, already_attacked, defended, captured_by, .. } => {
                let p = piece.piece.name();
                let first = if *already_attacked {
                    format!("{{They}} were already attacking {{your}} {p}, and this move doesn't save it.")
                } else if *just_moved {
                    format!("{{Your}} {p} goes to a square where {{they}} can take it.")
                } else {
                    format!("This leaves {{your}} {p} where {{they}} can take it.")
                };
                let second = if *defended {
                    format!(
                        " {{You}} can take back, but {{your}} {p} is worth more than {{their}} {}, so {{you}} lose out.",
                        captured_by.name()
                    )
                } else {
                    " Nothing protects it.".to_owned()
                };
                Some(v.fill(&(first + &second)))
            }
            _ => None,
        })
    };
    let fork = || {
        r.facts.iter().find_map(|f| match f {
            Fact::AllowsFork { attacker, targets, .. } => Some(v.fill(&format!(
                "This lets {{their}} {} attack {{your}} {} at the same time, and {{you}} can't save {}.",
                attacker.piece.name(),
                list(targets.iter().map(|t| t.piece.name().to_owned()).collect()),
                if targets.len() == 2 { "both" } else { "them all" }
            ))),
            _ => None,
        })
    };
    let loses = || {
        // The line followed until it settles says what is really lost.
        if let Some(p) = r.played_story.as_ref().filter(|p| p.mated.is_none() && p.value() < 0) {
            return Some(v.fill(&format!(
                "Play the moves on the board: a few moves later {{you}}'ve lost {}.",
                material(-p.value())
            )));
        }
        r.facts.iter().find_map(|f| match f {
            Fact::LosesMaterial { pawns, .. } => Some(v.fill(&format!(
                "Play the moves on the board: a few moves later {{you}}'ve lost {}.",
                material(*pawns)
            ))),
            _ => None,
        })
    };
    let positional = || {
        let (b, a) = (band(r.win_chance_before), band(r.win_chance_after));
        // The reason, when their answer shows one: what the move lets them do.
        let lets = lets_them(r, &v).map(|l| format!(" {l}")).unwrap_or_default();
        if b == a {
            v.fill(&format!(
                "Nothing is lost, and {{your}} position is still {a}, but this wasn't the strongest move.{lets}"
            ))
        } else {
            v.fill(&format!("Nothing is lost right away, but {{your}} position goes from {b} to {a}.{lets}"))
        }
    };

    // Whether the lead sentence already says what the better move does.
    let mut lead_names_best = false;
    let lead = match r.miss {
        Some(MissKind::AllowedMate) => mate(),
        Some(MissKind::HungPiece) | Some(MissKind::IgnoredThreat) => hanging().or_else(loses),
        Some(MissKind::AllowedTactic) => fork().or_else(loses),
        Some(MissKind::MissedMate) => r.facts.iter().find_map(|f| match f {
            Fact::MissedMate { mate_in, .. } => {
                lead_names_best = true;
                Some(match mate_in {
                    0 | 1 => v.fill("{You} had checkmate in one move here."),
                    n => v.fill(&format!("{{You}} had a way to force checkmate in {n} moves.")),
                })
            }
            _ => None,
        }),
        Some(MissKind::MissedTactic) => {
            let fork = r.facts.iter().find_map(|f| match f {
                Fact::MissedFork { attacker, targets, .. } => Some(v.fill(&format!(
                    "{{Your}} {} could have attacked {{their}} {} at the same time.",
                    attacker.piece.name(),
                    list(targets.iter().map(|t| t.piece.name().to_owned()).collect())
                ))),
                _ => None,
            });
            let won = r.facts.iter().find_map(|f| match f {
                Fact::MissedMaterial { recapture: true, won, .. } => Some(v.fill(&format!(
                    "{{They}} had just taken something, and {{you}} could have taken back {{their}} {}.",
                    won.first().map_or("piece", |p| p.name())
                ))),
                Fact::MissedMaterial { pawns, .. } => {
                    Some(v.fill(&format!("{{You}} could have won {}.", material(*pawns))))
                }
                _ => None,
            });
            let only = r.facts.iter().find_map(|f| match f {
                Fact::OnlyMove { found: false, .. } => {
                    Some(v.fill("Only one move held {your} position together here, and it was a hard one to see."))
                }
                _ => None,
            });
            lead_names_best = fork.is_some() || won.is_some();
            match (fork, won) {
                (Some(f), Some(w)) => Some(format!("{f} {w}")),
                (f, w) => f.or(w).or(only),
            }
        }
        Some(MissKind::LetThemDraw) => draw_story(r, &v).map(|d| match d.guard {
            Some(g) => format!("{} {g} {}", d.lead, d.how),
            None => format!("{} {}", d.lead, d.how),
        }),
        Some(MissKind::Positional) | None => None,
    };
    out.push(lead.or_else(loses).unwrap_or_else(positional));

    // The better move: by its idea when that adds something the lead didn't
    // say, otherwise as the move itself.
    let best_words = match (&r.best, &ctx) {
        (Some(best), Some((pos, reader))) => move_words(pos, *reader, &best.uci, Form::Infinitive),
        _ => None,
    };
    let best_idea = r.best_idea.as_ref().filter(|i| !i.is_vague() && !lead_names_best);
    // When the lead already says what was there to win, the idea can still
    // say how the better move starts ("go after their queen").
    let how = r
        .best_idea
        .as_ref()
        .filter(|i| lead_names_best && !i.is_vague() && !matches!(i, MoveIdea::WinPiece { .. } | MoveIdea::Checkmate));
    if let Some(idea) = how {
        out.push(v.fill(&format!("The way{{for_them}} to start was to {}.", idea.phrase(v.mine, VerbForm::Base))));
        return out.join(" ");
    }
    match (best_idea, best_words) {
        (Some(MoveIdea::StopMate), Some(words)) => out.push(v.fill(&format!(
            "A better move{{for_them}} was to {words}, which stops {{their}} checkmate threat."
        ))),
        (Some(idea), _) => {
            out.push(v.fill(&format!("A better move{{for_them}} was to {}.", idea.phrase(v.mine, VerbForm::Base))));
        }
        (None, Some(words)) if matches!(r.miss, Some(MissKind::MissedMate)) => {
            out.push(format!("It starts with this: {words}."));
        }
        // Nothing to say of the move itself: say what it avoids, when the
        // move played loses something and this one doesn't.
        (None, Some(words)) if keeps_material(r) => {
            out.push(v.fill(&format!("A better move{{for_them}} was to {words}, and then nothing is lost.")))
        }
        (None, Some(words)) => out.push(v.fill(&format!("A better move{{for_them}} was to {words}."))),
        (None, None) if r.best.is_some() => out.push("There was a better move here.".to_owned()),
        _ => {}
    }
    // A won game let go: the better move keeps the guard the move gave up.
    if matches!(r.miss, Some(MissKind::LetThemDraw))
        && let Some(kept) = draw_story(r, &v).and_then(|d| d.kept)
        && let Some(last) = out.last_mut()
        && last.starts_with("A better move")
        && let Some(stem) = last.strip_suffix('.')
    {
        *last = format!("{stem}, which keeps {kept}.");
    }
    out.join(" ")
}

/// For a good move that lets them win a pawn right away: that it is worth
/// it, and what the reader gets for the pawn when the board shows it. None
/// when no pawn is given up, or the game is decided anyway.
fn pawn_for_something(r: &ExplainRequest, v: &Voice) -> Option<String> {
    if r.verdict.is_error() || !(0.40..0.80).contains(&r.win_chance_after) {
        return None;
    }
    let story = r.played_story.as_ref()?;
    let given = story.pawns_given()?;
    if r.best_story.as_ref().is_some_and(|b| r.best.is_some() && b.value() < 0) {
        return None;
    }
    let (start, _) = plain_context(r)?;
    let me = start.turn();
    // Getting out of check isn't a choice to give a pawn.
    if start.is_check() {
        return None;
    }
    let mut pos = start;
    let mut landed = None;
    for (k, u) in story.uci.iter().enumerate() {
        let m = words::parse_any(&pos, u)?;
        // Their first answer takes it: otherwise the pawn goes in some later
        // fight that this move isn't about.
        if k == 1 && !m.capture().is_some_and(|c| c == Role::Pawn) {
            return None;
        }
        // The best move that leaves some other pawn to be taken may just be
        // the least bad one.
        if k == 0 {
            landed = Some(m.to());
        } else if k == 1 && r.verdict == Verdict::Best && landed != Some(m.to()) {
            return None;
        }
        pos.play_unchecked(m);
    }
    // They only win back a pawn the reader was ahead by: nothing is given up.
    let count = |c: Color| {
        let side = pos.board().by_color(c);
        side.into_iter().filter_map(|sq| pos.board().role_at(sq)).map(crate::facts::value).sum::<i32>()
    };
    if count(me) >= count(!me) {
        return None;
    }
    let pawns = material(given);
    let (was, is) = (band(r.win_chance_before), band(r.win_chance_after));
    match pawn_return(&pos, me) {
        Some(gets) => Some(v.fill(&format!("{{They}} can win {pawns} after this, but it's worth it: {gets}."))),
        None if was == is && r.win_chance_after > 0.45 => {
            Some(v.fill(&format!("{{They}} can win {pawns} after this, but {{your}} position stays {is}.")))
        }
        None => None,
    }
}

/// What the side `me` has to show for a pawn it is down, read off the
/// board: more pieces out, an open line to their king, the middle, or a
/// pawn on the run.
fn pawn_return(pos: &Chess, me: Color) -> Option<&'static str> {
    use shakmaty::{File, Rank, Square};
    let board = pos.board();
    let opening = pos.fullmoves().get() <= 15;
    let home = |c: Color| if c == Color::White { Rank::First } else { Rank::Eighth };
    let out = |c: Color| {
        ((board.knights() | board.bishops()) & board.by_color(c)).into_iter().filter(|sq| sq.rank() != home(c)).count()
    };
    if opening && out(me) >= out(!me) + 2 {
        return Some("{you} have more pieces out and ready to play");
    }
    if let Some(king) = board.king_of(!me)
        && king.rank() == home(!me)
        && matches!(king.file(), File::D | File::E)
        && !board.pawns().into_iter().any(|p| p.file() == king.file())
        && (board.by_color(me) & (board.queens() | board.rooks())).any()
    {
        return Some("{their} king is still in the middle, on a line with no pawns to hide behind");
    }
    let middle = |c: Color| {
        [Square::D4, Square::E4, Square::D5, Square::E5]
            .into_iter()
            .filter(|&sq| board.piece_at(sq) == Some(c.pawn()))
            .count()
    };
    if opening && middle(me) > middle(!me) {
        return Some("{your} pawns hold the middle of the board");
    }
    None
}

/// The move played ends up losing material and the better one, followed the
/// same way, doesn't.
fn keeps_material(r: &ExplainRequest) -> bool {
    r.played_story.as_ref().is_some_and(|s| s.settled() && s.value() < 0)
        && r.best_story.as_ref().is_some_and(|s| s.settled() && s.value() >= 0 && s.lost.is_empty())
}

/// For a mistake that loses nothing at once: what their best answer does
/// ("It lets them go after your queen with their knight."), when the better
/// move wouldn't have allowed the same. None when their answer has no clear
/// point.
fn lets_them(r: &ExplainRequest, v: &Voice) -> Option<String> {
    let (pos, _) = plain_context(r)?;
    let [played, _] = shown_lines(r)?;
    let reply = played.get(1)?;
    let idea = reply.idea.as_ref().filter(|i| makes_trouble(i))?;
    let best = r.best.as_ref().and_then(|b| words::parse_any(&pos, &b.uci))?;
    let mut after_best = pos.clone();
    after_best.play_unchecked(best);
    let same = |m: &&shakmaty::Move| m.from() == reply.mv.from() && m.to() == reply.mv.to() && m.promotion() == reply.mv.promotion();
    let still = after_best
        .legal_moves()
        .iter()
        .find(same)
        .is_some_and(|&m| crate::ideas::move_idea(&after_best, m, &[], Some(best)).kind() == idea.kind());
    if still {
        return None;
    }
    Some(v.fill(&format!("It lets {{them}} {}.", idea.phrase(!v.mine, VerbForm::Base))))
}

/// An answer that explains why a move that loses nothing fell short: it
/// goes after something, or gets them something they were after.
fn makes_trouble(i: &MoveIdea) -> bool {
    matches!(
        i,
        MoveIdea::Attack { .. }
            | MoveIdea::Uncover { .. }
            | MoveIdea::Pin { .. }
            | MoveIdea::ThreatenMate { .. }
            | MoveIdea::PushFreePawn
            | MoveIdea::Castle
    )
}

fn plain_good(r: &ExplainRequest) -> String {
    let ctx = plain_context(r);
    let v = Voice::of(r);
    let mut out: Vec<String> = Vec::new();
    let mates_now = r.facts.iter().any(|f| matches!(f, Fact::ForcesMate { mate_in: 0 | 1, .. }));

    for f in &r.facts {
        match f {
            Fact::ForcesMate { mate_in: 0 | 1, .. } => out.push("Checkmate!".to_owned()),
            Fact::ForcesMate { mate_in, .. } => out.push(format!("This forces checkmate in {mate_in} moves.")),
            Fact::WinsMaterial { pawns, .. } if out.is_empty() => out.push(format!("This wins {}.", material(*pawns))),
            Fact::OnlyMove { found: true, .. } if !mates_now => {
                out.push(v.fill("Great find: this was the only move that held {your} position together."));
            }
            _ => {}
        }
    }
    if out.is_empty() {
        let quality = match r.verdict {
            Verdict::Best => "The best move here.",
            Verdict::Excellent => "Excellent move.",
            _ => "Good move.",
        };
        let standing = band(r.win_chance_after);
        let idea = r.played_idea.as_ref().filter(|i| !i.is_vague());
        let gambit = pawn_for_something(r, &v);
        match (r.kind, close_choice(r), idea) {
            _ if gambit.is_some() => {
                out.push(match idea {
                    Some(i) => format!("{quality} It {}.", i.phrase(v.mine, VerbForm::Third)),
                    None => quality.to_owned(),
                });
                out.extend(gambit);
            }
            (MomentKind::CloseChoice, Some(alt), _) => {
                let alt_idea = alt.idea.as_ref().expect("close choices have an idea");
                let mine = match idea {
                    Some(i) => format!("{quality} It {}.", i.phrase(v.mine, VerbForm::Third)),
                    None => quality.to_owned(),
                };
                out.push(mine);
                out.push(v.fill(&format!(
                    "Another good plan was to {}. Both keep {{your}} position {standing}, so this is a choice of plan, not right or wrong.",
                    alt_idea.phrase(v.mine, VerbForm::Base)
                )));
            }
            (_, _, Some(i)) => out.push(v.fill(&format!(
                "{quality} It {}, and {{your}} position stays {standing}.",
                i.phrase(v.mine, VerbForm::Third)
            ))),
            _ => out.push(v.fill(&format!("{quality} {{Your}} position stays {standing}."))),
        }
    }

    // Why the most tempting other move falls short.
    if let Some(Fact::AlternativeFails { alternative, loses_pawns, allows_mate_in, .. }) = r
        .facts
        .iter()
        .filter(|f| matches!(f, Fact::AlternativeFails { .. }))
        .max_by(|a, b| alt_drop(a).total_cmp(&alt_drop(b)))
        && let Some((pos, reader)) = &ctx
        && let Some(alt) = move_words(pos, *reader, alternative, Form::Gerund)
    {
        let consequence = if allows_mate_in.is_some() {
            v.fill("let {them} checkmate {you_obj}")
        } else if *loses_pawns > 0 {
            v.fill(&format!("lose {}", material(*loses_pawns)))
        } else {
            v.fill("leave {you_obj} worse off")
        };
        let alt = alt.trim_end_matches(", with check");
        out.push(format!("{} instead would {consequence}.", words::capitalize(alt)));
    }
    out.join(" ")
}

/// A habit to take away, for the moments a habit would have changed.
fn tip(r: &ExplainRequest) -> Option<String> {
    let mine = Voice::of(r).mine;
    let fork = r.facts.iter().any(|f| matches!(f, Fact::AllowsFork { .. }));
    let recapture = r.facts.iter().any(|f| matches!(f, Fact::MissedMaterial { recapture: true, .. }));
    let text = match (r.kind, r.miss, mine) {
        (MomentKind::CloseChoice, _, false) => return None,
        (MomentKind::CloseChoice, _, true) => {
            "When two moves are about as good, pick the plan you understand and keep following it."
        }
        (MomentKind::GreatFind | MomentKind::GoodMove, _, _) => return None,
        (_, Some(MissKind::AllowedMate), true) => "Before each move, look at every check they could give after it.",
        (_, Some(MissKind::HungPiece), true) => "Before you let go of a piece, ask: can they take it, and what protects it?",
        (_, Some(MissKind::IgnoredThreat), true) => {
            "After each of their moves, ask what it attacks before you make your own plan."
        }
        (_, Some(MissKind::AllowedTactic), true) if fork => {
            "Before each move, look for a square where one of their pieces could attack two of yours at once."
        }
        (_, Some(MissKind::AllowedTactic), true) => {
            "Before each move, look at the checks and captures they would have after it."
        }
        (_, Some(MissKind::MissedMate), true) => "Every turn, look at all your checks first. That's where checkmates hide.",
        (_, Some(MissKind::LetThemDraw), true) => {
            "When you're winning, check what each piece is guarding before you move it, and look at every check they could give."
        }
        (_, Some(MissKind::MissedTactic), true) if recapture => {
            "When they take something, first check whether you can take back."
        }
        (_, Some(MissKind::MissedTactic), true) => "Every turn, look for checks, captures and attacks before quiet moves.",
        (_, Some(MissKind::Positional) | None, true) if matches!(r.best_idea, Some(MoveIdea::WinPiece { .. })) => {
            "Every turn, look for checks, captures and attacks before quiet moves."
        }
        (_, Some(MissKind::Positional) | None, true) if r.phase == Phase::Opening => {
            "In the opening, bring out your knights and bishops and put a pawn in the middle before anything else."
        }
        (_, Some(MissKind::Positional) | None, true) => {
            "When nothing is under attack, find your least useful piece and give it a better square."
        }
        (_, Some(MissKind::LetThemDraw), false) => {
            "When you're losing, look for checks that never stop: a draw is a lot better than a loss."
        }
        (_, Some(MissKind::MissedMate | MissKind::MissedTactic), false) => {
            "They had a chance here. Look at the checks and captures they had, so you spot the danger next time."
        }
        (_, Some(MissKind::Positional) | None, false) => return None,
        (_, _, false) => "Each turn, check whether their last move left something you can take or a check you can give.",
    };
    Some(text.to_owned())
}

/// For a good move: an engine candidate about as good as the move played,
/// with a different idea. Only moves the engine rates within a small margin
/// count, so "both are fine" is true.
pub fn close_choice(r: &ExplainRequest) -> Option<&Candidate> {
    if r.verdict.is_error()
        || r.facts.iter().any(|f| matches!(f, Fact::OnlyMove { .. } | Fact::ForcesMate { .. } | Fact::WinsMaterial { .. }))
    {
        return None;
    }
    // Offering a trade and making it are the same plan.
    let played_kind = r.played_idea.as_ref().map(|i| if matches!(i, MoveIdea::OfferTrade { .. }) { "trade" } else { i.kind() });
    r.candidates.iter().find(|c| {
        c.uci != r.played.uci
            && c.win_chance >= r.win_chance_after - CLOSE_CHOICE_MARGIN
            && c.idea.as_ref().is_some_and(|i| !i.is_vague() && !i.is_quiet() && Some(i.kind()) != played_kind)
    })
}

/// How close in winning chances two moves must be to count as equally good.
const CLOSE_CHOICE_MARGIN: f32 = 0.05;

// ---------- language models ----------
//
// A model explainer (Apple's on-device model, or a pretrained open model on
// other platforms) gets the same instructions and prompt from here, so every
// platform explains the same way. The model writes the explanation itself
// from the full move sequences, the idea of each move and the engine's facts,
// all put into plain words here so nothing has to be worked out. The
// template draft is not shown to it: it is the fallback when no model is
// there or the model's answer fails [`check_plain`].

/// What a language model is given for one explanation.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ModelPrompt {
    /// The system instructions.
    pub instructions: String,
    /// The user turn: the moment, both lines move by move, the ideas and the
    /// engine's facts, in words.
    pub prompt: String,
    /// The template explanation: the fallback when the model is missing or
    /// its answer fails [`check_plain`], and where the tip comes from.
    pub draft: Explanation,
}

const MODEL_INSTRUCTIONS: &str = "You are a friendly chess coach talking to a player who is still learning. \
You get one move from a game: what kind of move it was, what happens move by move after it, \
what happens after the better move when there was one, what each move is for, how each line ends up, \
and some facts about the position. \
Explain the move in two or three short, warm sentences, the way a coach would at the board. \
Lead with the reason: the idea that decides it, in plain words \
(for example: trade rooks first, so their rook can't take yours for free). \
When there was a better move, say why the move played falls short and what it costs, \
then name the better move and why it works. \
When no better move is given, the move was a good one: say what it does and why it works, \
and never bring up a different move. \
Don't walk through the moves one by one: the player steps through them on the board, each explained there. \
Say what is won or lost only as the \"How it ends up\" lines say, once for each line. \
Show why with the moves themselves: never mention an engine, a computer or analysis, \
and never say something is true because it was shown or checked. \
Don't guess what the player was thinking, hoping or trying to do; say what the move does on the board. \
Use only the moves, pieces, threats and ideas given: don't add any, and don't say anything the moves and facts don't support. \
Don't give a general tip; the app shows one separately.";

/// Who "you" is, said once more after who made the move.
const WHOSE_MOVES: &str = " \"You\" always means the player. Each move in the lines says whose it is: \
a move marked \"Their move\" was made by the player's opponent, so say \"they\" for it, never \"you\".";

pub(crate) const MODEL_PLAIN_RULES: &str = "Write in plain words: no move notation (like Nf6 or exd5) and no move symbols \
(like ?! or !!). Naming a square is fine when it helps (\"your queen was guarding g2\"). Say \"your knight takes their \
bishop\", not \"Nxb5\", and give no numbers for scores, percentages or pawns.";

const MODEL_NOTATION_RULES: &str = "The player reads chess notation, so you may name moves in the notation given.";

/// The instructions and prompt for a model explainer.
pub fn model_prompt(r: &ExplainRequest) -> ModelPrompt {
    let draft = TemplateExplainer.explain(r).unwrap_or_else(|e| Explanation {
        text: e.to_string(),
        tip: None,
        explainer: "template".into(),
    });
    let v = Voice::of(r);
    let who = match (v.mine, r.verdict.is_error()) {
        (true, _) => "The player made this move: talk to them as \"you\".",
        (false, true) => {
            "Their opponent made this move: talk to the player as \"you\" and call the opponent \"they\"."
        }
        // A good move by the opponent, asked about by the player: why it
        // works, and what it leaves them to deal with.
        (false, false) => {
            "Their opponent made this move, and it was a good one: talk to the player as \"you\" and call the opponent \"they\". \
Explain why their move is good and what it means for the player, using the moves given: what it goes after, \
or what the player has to deal with next."
        }
    };
    let level = r
        .player_level
        .map(|l| format!(" The player is rated about {l}; pitch the words for that level."))
        .unwrap_or_default();
    let rules = if r.notation { MODEL_NOTATION_RULES } else { MODEL_PLAIN_RULES };
    let detail = match r.detail {
        Detail::Full => " They are new to the game: say in plain words what any chess idea means (like a fork or a pin).",
        Detail::Standard => "",
        Detail::Brief => " They are experienced: keep it to two sentences, the point and the better idea, and skip the basics.",
    };
    let instructions = format!("{MODEL_INSTRUCTIONS}\n\n{rules}\n\n{who}{level}{detail}{WHOSE_MOVES}");

    let mut p = format!("{}\n", kind_words(r, &v));
    // Material, not the engine's winning chances: "winning" means little
    // to a beginner, a knight up means something.
    if let Some(standing) = standing_words(r, &v) {
        p.push_str(&standing);
        p.push('\n');
    }
    // A won game let go: the reason, spelled out, so it leads the words.
    if let Some(d) = draw_story(r, &v) {
        p.push_str("\nWhat decides it:\n");
        p.push_str(&format!("- {}\n", d.lead));
        if let Some(g) = d.guard {
            p.push_str(&format!("- {g}\n"));
        }
        p.push_str(&format!("- {}\n", d.how));
        if let Some(kept) = d.kept {
            p.push_str(&format!("- The better move keeps {kept}.\n"));
        }
    }

    let lines = |title: &str, words: &[String], san: &[String], p: &mut String| {
        if !words.is_empty() {
            p.push_str(&format!("\n{title}\n"));
            for (i, w) in words.iter().enumerate() {
                p.push_str(&format!("{}. {w}\n", i + 1));
            }
            if r.notation && !san.is_empty() {
                p.push_str(&format!("In notation: {}\n", san.join(" ")));
            }
        }
    };
    // Only a mistake gets the better move's line: for a good move the player
    // only sees their own move on the board, so the words stay on it.
    let top = "the better move";
    let played_san: Vec<String> = std::iter::once(r.played.san.clone()).chain(r.refutation.iter().cloned()).collect();
    let (played_story, best_story) = match (plain_context(r), shown_lines(r)) {
        (Some((_, reader)), Some([played, best])) => {
            (line_story(&played, reader, r.verdict.is_error()), line_story(&best, reader, false))
        },
        _ => (r.played_line_words.clone(), if better(r) { r.best_line_words.clone() } else { Vec::new() }),
    };
    // Against an opponent at their level, when we know how one would answer.
    let human_best = human_best_line(r);
    let best_end = human_best.or(r.best_story.as_ref());
    let best_wins = best_end.is_some_and(|s| s.value() > 0);
    let ends = |story: Option<&LineStory>, p: &mut String| {
        if let Some(e) = story.and_then(|s| end_words(s, &v)) {
            p.push_str(&format!("How it ends up: {e}\n"));
        }
    };
    lines("What happens after the move played:", &played_story, &played_san, &mut p);
    if !played_story.is_empty() {
        if r.played_story.as_ref().and_then(|s| end_words(s, &v)).is_some() {
            ends(r.played_story.as_ref(), &mut p);
        } else if better(r) && best_wins {
            // Say it plainly, so the contrast with the better move is clear.
            p.push_str("How it ends up: Nothing is won or lost.\n");
        }
    }
    let best_san: Vec<String> = match (human_best, &r.best) {
        (Some(l), Some(b)) => std::iter::once(b.san.clone()).chain(l.san.iter().cloned()).collect(),
        _ => r.best_line.clone(),
    };
    let best_title = if human_best.is_some() {
        format!("What happens after {top}, with the replies a player at about this level would most likely make:")
    } else {
        format!("What happens after {top}:")
    };
    lines(&best_title, &best_story, &best_san, &mut p);
    if !best_story.is_empty() {
        ends(best_end, &mut p);
        // Only when the likely replies give away more than the strongest
        // ones: the gain they can't avoid is worth knowing.
        if let (Some(h), Some(e)) = (human_best, r.best_story.as_ref())
            && h.value() > e.value()
            && e.value() > 0
            && let Some(words) = end_words(e, &v)
        {
            p.push_str(&format!("If they found the strongest replies instead: {words}\n"));
        }
    }
    let human = human_lines(r, &v);
    if !human.is_empty() {
        match r.human.as_ref().and_then(|h| h.opponent.as_ref()) {
            Some(o) => p.push_str(&format!(
                "\nHow players at about this level play it (their opponents' replies judged at about {}):\n",
                o.level
            )),
            None => p.push_str("\nHow players at about this level play it:\n"),
        }
        for h in human {
            p.push_str(&format!("- {h}\n"));
        }
    }

    let mut ideas = String::new();
    // Vague ideas ("move your knight to a better square") would only mislead.
    if let Some(i) = r.played_idea.as_ref().filter(|i| !i.is_vague()) {
        ideas.push_str(&format!("The move played: it {}.\n", i.phrase(v.mine, VerbForm::Third)));
    }
    if let Some(i) = r.best_idea.as_ref().filter(|i| better(r) && !i.is_vague()) {
        ideas.push_str(&format!("{}: it {}.\n", words::capitalize(top), i.phrase(v.mine, VerbForm::Third)));
    }
    if !ideas.is_empty() {
        p.push_str(&format!("\nWhat the moves are for:\n{ideas}"));
    }

    let played_ends = r.played_story.as_ref().and_then(|s| end_words(s, &v)).is_some();
    let best_ends = !best_story.is_empty() && best_end.and_then(|s| end_words(s, &v)).is_some();
    let mut facts = fact_words(r, &v, played_ends, best_ends);
    facts.extend(pawn_for_something(r, &v));
    if !facts.is_empty() {
        p.push_str("\nFacts about the position:\n");
        for f in facts {
            p.push_str(&format!("- {f}\n"));
        }
    }
    ModelPrompt { instructions, prompt: p, draft }
}

/// How the material stood before the move, from the reader's side.
fn standing_words(r: &ExplainRequest, v: &Voice) -> Option<String> {
    let (pos, _) = plain_context(r)?;
    let mover = pos.turn();
    let diff = crate::facts::material(&pos, mover) - crate::facts::material(&pos, !mover);
    Some(v.fill(&match diff {
        0 => "Before the move, material was even.".to_owned(),
        d if d > 0 => format!("Before the move, {{you}} were up {}.", material(d)),
        d => format!("Before the move, {{you}} were down {}.", material(-d)),
    }))
}

/// What a line comes to, as a sentence from the reader's side, or None for
/// a quiet line where nothing is won or lost.
fn end_words(s: &LineStory, v: &Voice) -> Option<String> {
    if s.mated.is_none() && s.won.is_empty() && s.lost.is_empty() {
        return None;
    }
    let words = outcome_words(s);
    let mut text = v.fill(&words);
    if !s.settled() {
        text.push_str(" so far, and the fight goes on");
    }
    Some(format!("{}.", words::capitalize(&text)))
}

/// Who would answer the move, as the subject of "... spot how to take
/// advantage": the reader's opponents at their level, stronger or weaker
/// ones (a game against the bot), or the reader when the move is the
/// opponent's.
fn punisher_words(r: &ExplainRequest, v: &Voice) -> &'static str {
    let Some(h) = &r.human else { return "Opponents at about this level" };
    if !v.mine {
        return "Players at about your level";
    }
    let Some(o) = &h.opponent else { return "Opponents at about this level" };
    let reader = r.player_level.unwrap_or(h.pick.level);
    if o.engine_share >= 0.5 {
        "Strong opponents, like a strong bot,"
    } else if o.level >= reader + 150 {
        "Stronger opponents"
    } else if o.level + 150 <= reader {
        "Newer players"
    } else {
        "Opponents at about this level"
    }
}

/// Sentences on how players at the reader's level handle this moment, and
/// what happened in the game, from the reader's side.
fn human_lines(r: &ExplainRequest, v: &Voice) -> Vec<String> {
    let mut out = Vec::new();
    if let Some(h) = &r.human {
        if let Some(p) = h.punish_chance.filter(|_| r.stake > 0) {
            out.push(v.fill(&format!(
                "{} {} spot how to take advantage of this move.",
                punisher_words(r, v),
                chance_words(p)
            )));
        }
        if let Some(p) = h.find_chance.filter(|_| r.best.is_some() && r.verdict.is_error()) {
            out.push(format!("Players at about this level {} find the better move here.", chance_words(p)));
        }
        if let (Some(line), Some((pos, reader))) = (&h.likely_line, plain_context(r)) {
            let mut after = pos.clone();
            if let Some(m) = words::parse_any(&pos, &r.played.uci) {
                after.play_unchecked(m);
                let said = words::describe_line(&after, &line.uci, reader);
                if !said.is_empty() {
                    // The replies come from the opponent's level when it differs.
                    let who = if h.opponent.is_some() {
                        lower_first(punisher_words(r, v))
                    } else {
                        "players at about this level".to_owned()
                    };
                    let mut text = format!("What {who} would most likely play next: {}", said.join(" "));
                    if let Some(e) = end_words(line, v) {
                        text.push_str(&format!(" {e}"));
                    }
                    out.push(text);
                }
            }
        }
    }
    match r.punished_in_game {
        Some(true) => out.push(v.fill("In the game, {they} took advantage of it right away.")),
        Some(false) => out.push(v.fill("In the game, {they} didn't take advantage of it.")),
        None => {}
    }
    out
}

/// One sentence for the templates: how often players at the reader's level
/// punish the move (or find the better one), and whether it was punished in
/// the game.
fn human_sentence(r: &ExplainRequest, v: &Voice) -> Option<String> {
    let punish = r.human.as_ref().and_then(|h| h.punish_chance).filter(|_| r.stake > 0);
    let find = r
        .human
        .as_ref()
        .and_then(|h| h.find_chance)
        .filter(|_| matches!(r.miss, Some(MissKind::MissedTactic | MissKind::MissedMate)));
    match (punish, r.punished_in_game, find) {
        (Some(p), Some(false), _) => Some(v.fill(&format!(
            "{{They}} missed it in the game, {} {} {} spot it.",
            if p >= 0.4 { "but" } else { "and" },
            lower_first(punisher_words(r, v)),
            chance_words(p)
        ))),
        (Some(p), Some(true), _) => Some(v.fill(&format!(
            "{{They}} spotted it in the game, and {} {} do.",
            lower_first(punisher_words(r, v)),
            chance_words(p)
        ))),
        (Some(p), None, _) => {
            Some(format!("{} {} spot how to take advantage of it.", punisher_words(r, v), chance_words(p)))
        }
        (None, _, Some(p)) => Some(format!("Players at about this level {} find this.", chance_words(p))),
        _ => None,
    }
}

fn lower_first(s: &str) -> String {
    let mut c = s.chars();
    match c.next() {
        Some(f) => f.to_lowercase().collect::<String>() + c.as_str(),
        None => String::new(),
    }
}

/// What kind of moment this is, in a sentence.
fn kind_words(r: &ExplainRequest, v: &Voice) -> String {
    let what = match r.kind {
        MomentKind::Blunder => "a blunder: a big mistake that changes the game",
        MomentKind::Mistake => "a mistake",
        MomentKind::Slip => "a small slip: playable, but there was something better",
        MomentKind::GreatFind => "a great find: the only good move here",
        MomentKind::CloseChoice => "a good move, and another move was about as good with a different plan",
        MomentKind::GoodMove if r.verdict == Verdict::Best => "the best move here",
        MomentKind::GoodMove => "a good move",
    };
    v.fill(&format!("{{Your}} move was {what}."))
}

/// Whether the engine's first choice differs from the move played.
/// A better move is only ever shown for a mistake: a good move gets no
/// other line, so the words stay on the move the player can see.
fn better(r: &ExplainRequest) -> bool {
    r.verdict.is_error() && r.best.as_ref().is_some_and(|b| b.uci != r.played.uci)
}

/// One move of a line shown to a model: the position before it, the move,
/// the move before it and what it is for.
struct Step {
    pos: Chess,
    mv: shakmaty::Move,
    previous: Option<shakmaty::Move>,
    idea: Option<MoveIdea>,
}

/// Each move of `line` (UCI or SAN) played from `start`, its idea judged
/// with the rest of the line. `first` is the idea of the first move when the
/// request already knows it (it saw the move before, so it can tell taking
/// back from winning a piece).
fn walk_line(start: &Chess, line: &[String], first: Option<&MoveIdea>) -> Vec<Step> {
    let mut pos = start.clone();
    let mut previous = None;
    let mut out = Vec::new();
    for (k, mv) in line.iter().enumerate() {
        let Some(m) = words::parse_any(&pos, mv) else { break };
        let idea = match (k, first) {
            (0, Some(i)) => Some(i.clone()),
            _ => crate::ideas::idea_of(&pos, mv, &line[k + 1..], previous),
        };
        out.push(Step { pos: pos.clone(), mv: m, previous, idea });
        pos.play_unchecked(m);
        previous = Some(m);
    }
    out
}

/// How the better move would most likely go against an opponent at the
/// reader's level, when the review worked it out.
fn human_best_line(r: &ExplainRequest) -> Option<&LineStory> {
    r.human.as_ref().and_then(|h| h.best_likely_line.as_ref()).filter(|l| better(r) && !l.uci.is_empty())
}

/// The better move and what follows it, as shown: the likely replies at the
/// reader's level when known, otherwise the engine's line. UCI or SAN.
pub fn best_shown_line(r: &ExplainRequest) -> Vec<String> {
    match (human_best_line(r), &r.best) {
        (Some(l), Some(best)) => std::iter::once(best.uci.clone()).chain(l.uci.iter().cloned()).collect(),
        _ => r.best_line.clone(),
    }
}

/// The two lines a model is shown: the move played and what follows, and
/// the better move (empty when the move played was the best).
fn shown_lines(r: &ExplainRequest) -> Option<[Vec<Step>; 2]> {
    let (start, _) = plain_context(r)?;
    let mut played = vec![r.played.uci.clone()];
    played.extend(r.refutation.iter().cloned());
    let played = walk_line(&start, &played, r.played_idea.as_ref());
    let best = if better(r) { walk_line(&start, &best_shown_line(r), r.best_idea.as_ref()) } else { Vec::new() };
    Some([played, best])
}

/// A line move by move for the model: whose move it is, what it does and
/// its idea when that says more than the move itself. No running count of
/// material: the "How it ends up" line says it once, so the words can't
/// contradict themselves.
fn line_story(steps: &[Step], reader: Color, quiet_answer: bool) -> Vec<String> {
    steps
        .iter()
        .enumerate()
        .map(|(k, s)| {
            let said = words::describe_move(&s.pos, s.mv, reader, s.previous, Form::Narrate);
            let mine = s.pos.turn() == reader;
            let said = match s.idea.as_ref() {
                Some(i)
                    if !i.is_vague()
                        // The first move's quiet idea is given with what the
                        // moves are for; later ones would only crowd the
                        // line, but their answer to a mistake is the reason.
                        && (!i.is_quiet() || (quiet_answer && k == 1 && makes_trouble(i)))
                        && !(matches!(i, MoveIdea::TakeBack { .. }) && said.contains(" back"))
                        && !(matches!(i, MoveIdea::Check { .. }) && said.contains("Check!"))
                        && !(matches!(i, MoveIdea::Checkmate) && said.contains("Checkmate!")) =>
                {
                    format!("{said} The idea: to {}.", i.phrase(mine, VerbForm::Base))
                }
                _ => said,
            };
            // Each move says whose it is, so "you" only ever means the player.
            format!("{} {said}", if mine { "Your move:" } else { "Their move:" })
        })
        .collect()
}

/// The words for each move of a line, as the board shows them a move at a
/// time: the move and its point ([`words::describe_step`]), and after each
/// capture where the material stands ("That leaves you a bishop up.").
pub fn narrate_line(start: &Chess, moves: &[shakmaty::Move], you: Color) -> Vec<String> {
    let mut pos = start.clone();
    let mut previous = None;
    let mut tally = Tally::default();
    let mut out = Vec::with_capacity(moves.len());
    for (k, &m) in moves.iter().enumerate() {
        let mut said = words::describe_step(&pos, m, you, previous);
        if tally.add(m, pos.turn() == you) {
            let more = moves[k + 1..].iter().any(|n| n.is_capture() || n.is_promotion());
            said.push(' ');
            said.push_str(&tally.words(more));
        }
        out.push(said);
        pos.play_unchecked(m);
        previous = Some(m);
    }
    out
}

/// The pieces won and lost so far along a line, from the reader's side.
#[derive(Default)]
struct Tally {
    won: Vec<PieceKind>,
    lost: Vec<PieceKind>,
}

impl Tally {
    /// Counts a move; true when it changed the material (a capture or a
    /// promotion).
    fn add(&mut self, m: shakmaty::Move, mine: bool) -> bool {
        let mut changed = false;
        if let Some(c) = m.capture() {
            if mine { self.won.push(c.into()) } else { self.lost.push(c.into()) }
            changed = true;
        }
        if m.is_promotion() {
            changed = true;
        }
        changed
    }

    /// "That leaves you a queen up for now." / "That makes the material
    /// even again." / ... `more`: captures still to come in the line, so
    /// it's only "for now".
    fn words(&self, more: bool) -> String {
        let mut won = self.won.clone();
        let mut lost = Vec::new();
        for &p in &self.lost {
            match won.iter().position(|&q| q == p) {
                Some(i) => {
                    won.remove(i);
                }
                None => lost.push(p),
            }
        }
        let now = if more { " for now" } else { "" };
        let names = crate::story::piece_names;
        let value = |ps: &[PieceKind]| ps.iter().map(|&p| crate::facts::kind_value(p)).sum::<i32>();
        // "bishop" for "your bishop", "two pawns" stays as said.
        let bare = |ps: &[PieceKind]| {
            let n = names(ps);
            n.strip_prefix("a ").or_else(|| n.strip_prefix("an ")).map(str::to_owned).unwrap_or(n)
        };
        match (won.is_empty(), lost.is_empty()) {
            (true, true) => "That makes the material even again.".to_owned(),
            (false, true) => format!("That leaves you {} up{now}.", names(&won)),
            (true, false) => format!("That leaves you {} down{now}.", names(&lost)),
            // A bishop for a knight: say it as the trade it is.
            (false, false) if value(&won) == value(&lost) => {
                format!("You've traded your {} for their {}, so the material is even{now}.", bare(&lost), bare(&won))
            }
            (false, false) => format!("So far you've won {} and lost {}.", names(&won), names(&lost)),
        }
    }
}

/// The engine's facts as plain sentences, told from the reader's side.
/// `played_ends` / `best_ends`: the prompt already says what the line after
/// the move played / the better move comes to, with the pieces named, so the
/// facts that only count material in pawns are left out.
fn fact_words(r: &ExplainRequest, v: &Voice, played_ends: bool, best_ends: bool) -> Vec<String> {
    let ctx = plain_context(r);
    let in_words = |mv: &str| ctx.as_ref().and_then(|(pos, reader)| move_words(pos, *reader, mv, Form::Infinitive));
    let names = |ps: &[PieceOn]| list(ps.iter().map(|t| t.piece.name().to_owned()).collect());
    let mates_now = r.facts.iter().any(|f| matches!(f, Fact::ForcesMate { mate_in: 0 | 1, .. }));
    let gambit = pawn_for_something(r, v).is_some();
    let worst_alt = r
        .facts
        .iter()
        .filter(|f| matches!(f, Fact::AlternativeFails { .. }))
        .max_by(|a, b| alt_drop(a).total_cmp(&alt_drop(b)));
    r.facts
        .iter()
        .filter_map(|f| {
            let s = match f {
                Fact::AllowsMate { mate_in: 0 | 1, .. } => "After this move {they} can checkmate {you_obj} right away.".to_owned(),
                Fact::AllowsMate { mate_in, .. } => {
                    format!("After this move {{they}} can force checkmate in {mate_in} moves.")
                }
                Fact::MissedMate { mate_in: 0 | 1, .. } => "{You} had checkmate in one move.".to_owned(),
                Fact::MissedMate { mate_in, .. } => format!("{{You}} had a way to force checkmate in {mate_in} moves."),
                Fact::ForcesMate { mate_in: 0 | 1, .. } => "This move is checkmate.".to_owned(),
                Fact::ForcesMate { mate_in, .. } => format!("This move forces checkmate in {mate_in} moves."),
                // A pawn given up for something is told as that instead.
                Fact::HangingPiece { .. } if gambit => return None,
                Fact::HangingPiece { piece, just_moved, already_attacked, defended, captured_by, .. } => {
                    let p = piece.piece.name();
                    let c = captured_by.name();
                    let first = if *already_attacked {
                        format!("{{Their}} {c} was already attacking {{your}} {p}, and this move leaves it there.")
                    } else if *just_moved {
                        format!("{{Your}} {p} moves where {{their}} {c} can take it.")
                    } else {
                        format!("This leaves {{your}} {p} where {{their}} {c} can take it.")
                    };
                    let second = if *defended {
                        format!(" {{You}} can take back, but {{your}} {p} is worth more than {{their}} {c}.")
                    } else {
                        " Nothing protects it.".to_owned()
                    };
                    first + &second
                }
                Fact::AllowsFork { attacker, targets, .. } => format!(
                    "{{Their}} {} can then attack {{your}} {} at the same time.",
                    attacker.piece.name(),
                    names(targets)
                ),
                Fact::MissedFork { attacker, targets, .. } => format!(
                    "{{Your}} {} could have attacked {{their}} {} at the same time.",
                    attacker.piece.name(),
                    names(targets)
                ),
                Fact::LosesMaterial { .. } | Fact::WinsMaterial { .. } if played_ends => return None,
                Fact::MissedMaterial { recapture: false, .. } if best_ends => return None,
                Fact::LosesMaterial { pawns, .. } => {
                    format!("Following the moves after this one, {{you}} lose {}.", material(*pawns))
                }
                Fact::MissedMaterial { recapture: true, won, .. } => format!(
                    "{{They}} had just taken something, and the better move takes back {{their}} {}.",
                    won.first().map_or("piece", |p| p.name())
                ),
                Fact::MissedMaterial { pawns, .. } => format!("The better move wins {}.", material(*pawns)),
                Fact::WinsMaterial { pawns, .. } => {
                    format!("Following the moves after this one, {{you}} win {}.", material(*pawns))
                }
                Fact::OnlyMove { found: true, .. } if mates_now => return None,
                Fact::OnlyMove { found: true, .. } => {
                    "This was the only move that held {your} position together.".to_owned()
                }
                Fact::OnlyMove { found: false, .. } => {
                    "Only one move held {your} position together here, and this wasn't it.".to_owned()
                }
                Fact::AlternativeFails { alternative, loses_pawns, allows_mate_in, .. } => {
                    // Only the alternative that goes worst, as the templates do.
                    if !worst_alt.is_some_and(|w| std::ptr::eq(w, f)) {
                        return None;
                    }
                    let alt = in_words(alternative)?;
                    let why = match (allows_mate_in, loses_pawns) {
                        (Some(0 | 1), _) => "it lets {them} checkmate {you_obj}".to_owned(),
                        (Some(n), _) => format!("it lets {{them}} force checkmate in {n} moves"),
                        (None, n) if *n > 0 => format!("it loses {}", material(*n)),
                        _ => "it is clearly worse".to_owned(),
                    };
                    format!("A tempting other move was to {alt}, but {why}.")
                }
            };
            Some(v.fill(&s))
        })
        .collect()
}

/// [`check_plain`] and, for a model's answer, its length: two or three
/// sentences leading with the reason, with the moves left to the board, and
/// what is won or lost said once for each line, so it can't contradict
/// itself. The template drafts are the fallback and may run longer.
pub fn check_model(r: &ExplainRequest, text: &str) -> Vec<String> {
    let mut problems = check_plain(r, text);
    let words_in = text.split_whitespace().count();
    // Short: the reason and what it comes to, with the moves left to the
    // board. Room for a sentence more than asked, as models run long.
    let sentences = text
        .split_inclusive(['.', '!', '?'])
        .filter(|s| s.chars().filter(|c| c.is_alphabetic()).count() > 2)
        .count();
    let most = if r.detail == Detail::Brief { MAX_BRIEF_SENTENCES } else { MAX_SENTENCES };
    if sentences > most || words_in > MAX_WORDS {
        problems.push(format!("too long: {sentences} sentences, {} words", words_in));
    }
    // What is won or lost is said once for each line, so it can't
    // contradict itself.
    let claims = text
        .split_inclusive(['.', '!', '?'])
        .filter(|s| {
            let l = s.to_lowercase();
            let says = ["win ", "wins ", "won ", "winning ", "lose ", "loses ", "lost ", "losing ", " up", " down"]
                .iter()
                .any(|w| l.contains(w));
            let piece = ["pawn", "knight", "bishop", "rook", "queen"].iter().any(|p| l.contains(p))
                || l.contains("piece")
                || l.contains("material");
            says && piece
        })
        .count();
    if claims > MAX_MATERIAL_CLAIMS {
        problems.push(format!("says what is won or lost {claims} times"));
    }
    // The opponent's move told as the player's own: "you" is always the
    // player, so their move is "they".
    if !Voice::of(r).mine {
        let lower = text.to_lowercase();
        for phrase in ["you made", "you played", "your move", "you moved", "you chose"] {
            if lower.contains(phrase) {
                problems.push(format!("tells their move as the player's: {phrase}"));
            }
        }
    }

    problems
}

/// A model's answer, sorted: what it gets wrong about the position (a
/// checkmate, piece or number the moves don't back, a good move called a
/// mistake, the opponent's move told as the player's), which is worth
/// asking again about, and how it reads (notation, too long, citing the
/// engine), which isn't worth throwing a right answer away for.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AnswerCheck {
    pub wrong: Vec<String>,
    pub style: Vec<String>,
}

/// [`check_model`], sorted into [`AnswerCheck`].
pub fn check_model_answer(r: &ExplainRequest, text: &str) -> AnswerCheck {
    let mut out = AnswerCheck::default();
    for p in check_model(r, text) {
        let wrong = p.starts_with("talks about checkmate")
            || p.starts_with("names a ")
            || p.starts_with("number not in the facts")
            || p.starts_with("calls a good move a mistake")
            || p.starts_with("tells their move as the player's");
        if wrong { out.wrong.push(p) } else { out.style.push(p) }
    }
    out
}

/// Problems with a plain-words explanation of `r`: notation, engine numbers,
/// or pieces and checkmates the request doesn't support. Empty means it
/// passes. Model explainers run their answer through this and fall back to
/// the draft when anything is found. Requests with `notation` set skip the
/// notation checks.
pub fn check_plain(r: &ExplainRequest, text: &str) -> Vec<String> {
    let mut problems = Vec::new();
    let lower = text.to_lowercase();
    let tokens: Vec<&str> = text
        .split(|c: char| c.is_whitespace() || ",.;:()\"'!?".contains(c))
        .filter(|t| !t.is_empty())
        .collect();

    if !r.notation {
        for t in &tokens {
            if is_move_notation(t) {
                problems.push(format!("chess notation: {t}"));
            }
        }
        for sym in ["?!", "!?", "??", "!!", "%", "#"] {
            if text.contains(sym) {
                problems.push(format!("symbol: {sym}"));
            }
        }
    }

    // The moves are the reason: no "the engine showed", and no guessing at
    // what the player had in mind.
    let words_in: Vec<String> = lower
        .split(|c: char| !c.is_alphanumeric() && c != '\'')
        .filter(|w| !w.is_empty())
        .map(str::to_owned)
        .collect();
    let has_phrase = |phrase: &str| {
        let want: Vec<&str> = phrase.split(' ').collect();
        words_in.windows(want.len()).any(|w| w.iter().zip(&want).all(|(a, b)| a == b))
    };
    for word in ["engine", "engines", "engine's", "computer", "stockfish", "analysis"] {
        if has_phrase(word) {
            problems.push(format!("cites the analysis instead of the moves: {word}"));
        }
    }
    for phrase in [
        "you thought",
        "thinking",
        "you hoped",
        "hoping",
        "you wanted",
        "you were trying",
        "you tried to",
        "you meant",
        "you planned",
        "your plan was",
    ] {
        if has_phrase(phrase) {
            problems.push(format!("guesses what the player had in mind: {phrase}"));
        }
    }

    // A move that wasn't a mistake has no better move to point to.
    if !r.verdict.is_error() {
        for phrase in [
            "better move",
            "a better",
            "was better",
            "be better",
            "been better",
            "would have been",
            "should have",
            "mistake",
            "blunder",
        ] {
            if has_phrase(phrase) {
                problems.push(format!("calls a good move a mistake: {phrase}"));
            }
        }
    }

    // Numbers: only mate counts and material amounts the facts give.
    let mut allowed: Vec<u32> = Vec::new();
    for f in &r.facts {
        match f {
            Fact::AllowsMate { mate_in, .. } | Fact::MissedMate { mate_in, .. } | Fact::ForcesMate { mate_in, .. } => {
                allowed.push(*mate_in)
            }
            Fact::AlternativeFails { allows_mate_in: Some(n), loses_pawns, .. } => {
                allowed.extend([*n, *loses_pawns as u32])
            }
            Fact::AlternativeFails { loses_pawns, .. } => allowed.push(*loses_pawns as u32),
            Fact::LosesMaterial { pawns, .. } | Fact::MissedMaterial { pawns, .. } | Fact::WinsMaterial { pawns, .. } => {
                allowed.push(*pawns as u32)
            }
            _ => {}
        }
    }
    for t in &tokens {
        if let Ok(n) = t.parse::<u32>()
            && !allowed.contains(&n)
            && !r.notation
        {
            problems.push(format!("number not in the facts: {n}"));
        }
    }

    // The ideas of every move in the lines a model is shown.
    let shown: Vec<MoveIdea> = shown_lines(r)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|s| s.idea)
        .collect();

    // Checkmate only when the request has one.
    let mate_known = r.facts.iter().any(|f| {
        matches!(
            f,
            Fact::AllowsMate { .. }
                | Fact::MissedMate { .. }
                | Fact::ForcesMate { .. }
                | Fact::AlternativeFails { allows_mate_in: Some(_), .. }
        )
    }) || all_ideas(r).chain(&shown).any(|i| matches!(i, MoveIdea::Checkmate | MoveIdea::StopMate | MoveIdea::ThreatenMate { .. }))
        || [r.played_story.as_ref(), r.best_story.as_ref(), human_best_line(r)]
            .into_iter()
            .flatten()
            .any(|s| s.mated.is_some())
        || r.candidates.iter().any(|c| c.line.iter().any(|m| m.ends_with('#')))
        || r.refutation.iter().chain(&r.best_line).any(|m| m.ends_with('#'));
    if !mate_known && tokens.iter().any(|t| matches!(t.to_lowercase().as_str(), "checkmate" | "checkmates" | "mate" | "mates")) {
        problems.push("talks about checkmate, but no line or fact has one".into());
    }

    // Pieces: only ones that move, are taken or are named in the facts.
    let involved = involved_pieces(r, &shown);
    for kind in [PieceKind::Pawn, PieceKind::Knight, PieceKind::Bishop, PieceKind::Rook, PieceKind::Queen] {
        let name = kind.name();
        let named = lower
            .split(|c: char| !c.is_alphabetic())
            .any(|w| w == name || w.strip_suffix('s') == Some(name) || w.strip_suffix("'s") == Some(name));
        if named && !involved.contains(&kind) {
            problems.push(format!("names a {name}, which none of the moves or facts involve"));
        }
    }
    problems
}

/// The ideas of the move played, the better move and the candidates.
fn all_ideas(r: &ExplainRequest) -> impl Iterator<Item = &MoveIdea> {
    r.played_idea.iter().chain(&r.best_idea).chain(r.candidates.iter().filter_map(|c| c.idea.as_ref()))
}

/// Every piece kind the request's moves and facts involve.
fn involved_pieces(r: &ExplainRequest, shown: &[MoveIdea]) -> Vec<PieceKind> {
    let mut out: Vec<PieceKind> = vec![PieceKind::King];
    let mut add = |k: PieceKind| {
        if !out.contains(&k) {
            out.push(k)
        }
    };
    if let Ok(fen) = r.fen.parse::<Fen>()
        && let Ok(start) = fen.into_position::<Chess>(CastlingMode::Standard)
    {
        let mut played = vec![r.played.uci.clone()];
        played.extend(r.refutation.iter().cloned());
        let best_shown = best_shown_line(r);
        let mut lines: Vec<&[String]> = vec![&played, &r.best_line, &best_shown];
        lines.extend(r.candidates.iter().map(|c| c.line.as_slice()));
        for line in lines {
            let mut pos = start.clone();
            for mv in line {
                let Some(m) = words::parse_any(&pos, mv) else { break };
                // Pieces that guard or attack the square a move lands on are
                // part of its story too ("your queen was guarding g2").
                let board = pos.board();
                for at in board.attacks_to(m.to(), Color::White, board.occupied())
                    | board.attacks_to(m.to(), Color::Black, board.occupied())
                {
                    if let Some(role) = board.role_at(at) {
                        add(role.into());
                    }
                }
                add(m.role().into());
                if let Some(c) = m.capture() {
                    add(c.into());
                }
                if let Some(p) = m.promotion() {
                    add(p.into());
                }
                if m.is_castle() {
                    add(Role::Rook.into());
                }
                pos.play_unchecked(m);
            }
        }
    }
    for f in &r.facts {
        match f {
            Fact::HangingPiece { piece, captured_by, .. } => {
                add(piece.piece);
                add(*captured_by);
            }
            Fact::AllowsFork { attacker, targets, .. } | Fact::MissedFork { attacker, targets, .. } => {
                add(attacker.piece);
                targets.iter().for_each(|t| add(t.piece));
            }
            Fact::LosesMaterial { lost: ps, pawns, .. }
            | Fact::MissedMaterial { won: ps, pawns, .. }
            | Fact::WinsMaterial { won: ps, pawns, .. } => {
                ps.iter().for_each(|p| add(*p));
                material_names(*pawns).into_iter().for_each(&mut add);
            }
            Fact::AlternativeFails { loses_pawns, .. } => {
                material_names(*loses_pawns).into_iter().for_each(&mut add);
            }
            _ => {}
        }
    }
    // The model is told the idea of each move in the lines it is shown, so the
    // pieces those ideas name count too.
    for idea in all_ideas(r).chain(shown) {
        idea.pieces().into_iter().for_each(&mut add);
        if matches!(idea, MoveIdea::PushFreePawn | MoveIdea::Promote { .. }) {
            add(PieceKind::Queen);
        }
    }
    out
}

// ---------- with notation ----------

fn explain_miss(r: &ExplainRequest) -> String {
    let played = &r.played.san;
    let v = Voice::of(r);
    let mut out: Vec<String> = Vec::new();
    let mut best_mentioned = false;

    let lead = match r.miss {
        Some(MissKind::AllowedMate) => r.facts.iter().find_map(|f| match f {
            Fact::AllowsMate { mate_in, first_move } => Some(format!(
                "{played} lets {{them}} force checkmate{}, starting with {first_move}.",
                mate_phrase(*mate_in)
            )),
            _ => None,
        }),
        Some(MissKind::HungPiece) | Some(MissKind::IgnoredThreat) => r.facts.iter().find_map(|f| match f {
            Fact::HangingPiece { piece, just_moved, already_attacked, defended, captured_by, reply } => {
                let what = piece_on(piece);
                let first = if *already_attacked {
                    format!(
                        "{{They}} were already threatening {{your}} {what}, and {played} doesn't deal with it: {reply} takes it."
                    )
                } else if *just_moved {
                    format!("{played} puts {{your}} {} where {reply} can take it.", piece.piece.name())
                } else {
                    format!("After {played}, {{your}} {what} can be taken with {reply}.")
                };
                let second = if *defended {
                    format!(
                        " It's defended, but giving up {{your}} {} for {{their}} {} still loses material.",
                        piece.piece.name(),
                        captured_by.name()
                    )
                } else {
                    " Nothing defends it.".to_owned()
                };
                Some(first + &second)
            }
            _ => None,
        }),
        Some(MissKind::AllowedTactic) => {
            let fork = r.facts.iter().find_map(|f| match f {
                Fact::AllowsFork { attacker, targets, reply } => Some(format!(
                    "{played} allows {reply}, and {{their}} {} attacks {{your}} {} at the same time.",
                    attacker.piece.name(),
                    list(targets.iter().map(|t| t.piece.name().to_owned()).collect())
                )),
                _ => None,
            });
            fork.or_else(|| {
                r.facts.iter().find_map(|f| match f {
                    Fact::LosesMaterial { pawns, line, .. } => Some(format!(
                        "After {played}, play goes {} and {{you}} lose {}.",
                        line.get(1..).unwrap_or_default().join(" "),
                        material(*pawns)
                    )),
                    _ => None,
                })
            })
        }
        Some(MissKind::MissedMate) => r.facts.iter().find_map(|f| match f {
            Fact::MissedMate { mate_in, line } => {
                best_mentioned = true;
                Some(format!("{{You}} had checkmate{}: {}.", mate_phrase(*mate_in), line.join(" ")))
            }
            _ => None,
        }),
        Some(MissKind::MissedTactic) => {
            let fork = r.facts.iter().find_map(|f| match f {
                Fact::MissedFork { attacker, targets, best_move } => Some(format!(
                    "{best_move} was there: {{your}} {} would attack {{their}} {} at once.",
                    attacker.piece.name(),
                    list(targets.iter().map(|t| t.piece.name().to_owned()).collect())
                )),
                _ => None,
            });
            let won = r.facts.iter().find_map(|f| match f {
                Fact::MissedMaterial { recapture: true, won, line, .. } => Some(format!(
                    "{{You}} could take back the {} with {}.",
                    won.first().map_or("piece", |p| p.name()),
                    line.first().cloned().unwrap_or_default()
                )),
                Fact::MissedMaterial { pawns, line, .. } => Some(format!(
                    "{} wins {}: {}.",
                    line.first().cloned().unwrap_or_default(),
                    material(*pawns),
                    line.join(" ")
                )),
                _ => None,
            });
            let only = r.facts.iter().find_map(|f| match f {
                Fact::OnlyMove { best_move, found: false, .. } => {
                    Some(format!("This was a moment to be precise: only {best_move} kept {{your}} position together."))
                }
                _ => None,
            });
            best_mentioned = fork.is_some() || won.is_some() || only.is_some();
            match (fork, won) {
                (Some(f), Some(w)) => Some(format!("{f} {w}")),
                (f, w) => f.or(w).or(only),
            }
        }
        Some(MissKind::LetThemDraw) => draw_story(r, &Voice::of(r)).map(|d| {
            let mut text = format!(
                "{{You}} were winning, but {played} lets {{them}} escape with a draw: {}.",
                r.refutation.join(" ")
            );
            if let Some(g) = d.guard {
                text.push(' ');
                text.push_str(&g);
            }
            text
        }),
        Some(MissKind::Positional) | None => {
            let (b, a) = (band(r.win_chance_before), band(r.win_chance_after));
            let lets = lets_them(r, &v).map(|l| format!(" {l}")).unwrap_or_default();
            Some(if b == a {
                format!("{played} doesn't lose anything, and {{your}} position is still {a}, but it wasn't the strongest move.{lets}")
            } else {
                format!("{played} doesn't lose anything right away, but {{your}} position goes from {b} to {a}.{lets}")
            })
        }
    };
    out.extend(lead);

    if let Some(best) = &r.best
        && !best_mentioned {
            // What the better move does, then how it might go.
            let does = r
                .best_idea
                .as_ref()
                .filter(|i| !i.is_vague())
                .map(|i| format!(": it {}", i.phrase(v.mine, VerbForm::Third)))
                .unwrap_or_default();
            let next = r.best_line.iter().skip(1).take(3).count();
            match (next, does.is_empty()) {
                (0, _) => out.push(format!("{} was better{does}.", best.san)),
                (n, true) => {
                    out.push(format!("{} was better, for example {}.", best.san, r.best_line[..=n].join(" ")))
                }
                (n, false) => {
                    out.push(format!("{} was better{does}. For example {}.", best.san, r.best_line[..=n].join(" ")))
                }
            }
        }
    Voice::of(r).fill(&out.join(" "))
}

fn explain_good(r: &ExplainRequest) -> String {
    let played = &r.played.san;
    let v = Voice::of(r);
    let mut out: Vec<String> = Vec::new();

    for f in &r.facts {
        match f {
            Fact::ForcesMate { mate_in: 0 | 1, .. } => out.push(format!("{played} is checkmate.")),
            Fact::ForcesMate { mate_in, line } => {
                out.push(format!("{played} forces checkmate{}: {}.", mate_phrase(*mate_in), line.join(" ")));
            }
            Fact::WinsMaterial { pawns, line, .. } if out.is_empty() => {
                out.push(format!("{played} wins {}: {}.", material(*pawns), line.join(" ")));
            }
            Fact::OnlyMove { found: true, .. } if !r.facts.iter().any(|f| matches!(f, Fact::ForcesMate { mate_in: 0 | 1, .. })) => {
                out.push(format!("Good find: {played} was the only move that kept {{your}} position."));
            }
            _ => {}
        }
    }
    if out.is_empty() {
        let quality = match r.verdict {
            Verdict::Best => "the best move here",
            Verdict::Excellent => "an excellent move",
            _ => "a good move",
        };
        let does = r
            .played_idea
            .as_ref()
            .filter(|i| !i.is_vague())
            .map(|i| format!(": it {}", i.phrase(v.mine, VerbForm::Third)))
            .unwrap_or_default();
        match pawn_for_something(r, &v) {
            Some(gambit) => out.push(format!("{played} is {quality}{does}. {gambit}")),
            None if does.is_empty() => {
                out.push(format!("{played} is {quality}, and {{your}} position stays {}.", band(r.win_chance_after)))
            }
            None => out.push(format!(
                "{played} is {quality}{does}. {{Your}} position stays {}.",
                band(r.win_chance_after)
            )),
        }
    }

    // Why the other candidates fall short: the most instructive one.
    if let Some(Fact::AlternativeFails { alternative, line, loses_pawns, allows_mate_in, .. }) = r
        .facts
        .iter()
        .filter(|f| matches!(f, Fact::AlternativeFails { .. }))
        .max_by(|a, b| alt_drop(a).total_cmp(&alt_drop(b)))
    {
        let consequence = if let Some(n) = allows_mate_in {
            format!("{{they}} can checkmate{}", mate_phrase(*n))
        } else if *loses_pawns > 0 {
            format!("{{you}} lose {}", material(*loses_pawns))
        } else {
            "{your} position gets worse".to_owned()
        };
        out.push(format!("{alternative} would be a mistake: after {}, {consequence}.", line.join(" ")));
    }
    Voice::of(r).fill(&out.join(" "))
}

fn alt_drop(f: &Fact) -> f32 {
    match f {
        Fact::AlternativeFails { win_chance_drop, .. } => *win_chance_drop,
        _ => 0.0,
    }
}

fn piece_on(p: &PieceOn) -> String {
    format!("{} on {}", p.piece.name(), p.square)
}

fn mate_phrase(n: u32) -> String {
    match n {
        0 | 1 => String::new(),
        n => format!(" in {n}"),
    }
}

/// The pieces [`material`] names for an amount ("two pawns", "more than a
/// rook's worth"), which are words for it and not pieces on the board.
pub(crate) fn material_names(pawns: i32) -> Vec<PieceKind> {
    let words = material(pawns);
    [PieceKind::Pawn, PieceKind::Rook, PieceKind::Queen].into_iter().filter(|k| words.contains(k.name())).collect()
}

/// "a pawn", "a piece", "a rook", ... for a material amount in pawns.
pub fn material(pawns: i32) -> String {
    match pawns {
        1 => "a pawn".into(),
        2 => "two pawns".into(),
        3 => "a piece".into(),
        4 => "a piece and a pawn".into(),
        5 => "a rook's worth of material".into(),
        6 => "two pieces' worth of material".into(),
        9 => "a queen's worth of material".into(),
        7 => "more than a rook's worth of material".into(),
        n if n >= 8 => "a lot of material".into(),
        n => format!("{n} pawns' worth of material"),
    }
}

/// Plain words for winning chances, from the mover's point of view.
pub fn band(win_chance: f32) -> &'static str {
    match win_chance {
        c if c >= 0.85 => "winning",
        c if c >= 0.65 => "clearly better",
        c if c >= 0.55 => "slightly better",
        c if c > 0.45 => "about equal",
        c if c > 0.35 => "slightly worse",
        c if c > 0.15 => "clearly worse",
        _ => "losing",
    }
}

fn list(items: Vec<String>) -> String {
    match items.len() {
        0 => String::new(),
        1 => items[0].clone(),
        2 => format!("{} and {}", items[0], items[1]),
        n => format!("{} and {}", items[..n - 1].join(", "), items[n - 1]),
    }
}

#[allow(dead_code)]
fn piece_name(p: PieceKind) -> &'static str {
    p.name()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game::Game;
    use crate::review::{analysis, judge};

    fn judged(pgn: &str, ply: usize, before: crate::engine::Analysis, after: crate::engine::Analysis) -> MoveJudgement {
        let game = Game::from_pgn(pgn).unwrap();
        judge(&game.plies()[ply], &before, &after)
    }

    /// From a game John played, move 26, queen takes on a7: up a rook and
    /// more, the queen leaves b7, where it guarded g2, and the rook
    /// sacrifice on g2 gives them checks that never end.
    fn threw_away_win() -> MoveJudgement {
        judged(
            "[FEN \"5kr1/pQ5p/4pp2/2p2n2/2P4q/P1B5/P4PPP/R4RK1 w - - 0 26\"]\n\n26. Qxa7 *",
            0,
            analysis(vec![(Score::Cp(959), vec!["f1d1", "g8g2", "b7g2", "h4g5", "g2g5", "f6g5"])]),
            // After it, the engine's line: the checks repeat.
            analysis(vec![(
                Score::Cp(0),
                vec!["g8g2", "g1g2", "h4g4", "g2h1", "g4f3", "h1g1", "f3g4", "g1h1", "g4f3"],
            )]),
        )
    }

    #[test]
    fn a_won_game_let_go_to_a_draw_is_a_blunder_and_says_why() {
        let j = threw_away_win();
        assert_eq!(j.played_story.as_ref().unwrap().end, LineEnd::PerpetualCheck);
        assert_eq!(j.verdict, Verdict::Blunder, "a won game turned into a draw is no slip");
        assert_eq!(j.miss, Some(MissKind::LetThemDraw));

        let req = ExplainRequest::from_judgement(&j, Some(750));
        let text = TemplateExplainer.explain(&req).unwrap();
        assert!(text.text.starts_with("You were winning, but this lets them escape with a draw."), "{}", text.text);
        assert!(text.text.contains("Your queen was guarding your pawn on g2."), "{}", text.text);
        assert!(text.text.contains("check after check"), "{}", text.text);
        assert!(text.text.contains("which keeps your queen guarding your pawn on g2"), "{}", text.text);
        assert!(!text.text.contains("Nothing is lost"), "{}", text.text);
        assert!(text.tip.as_deref().unwrap().contains("guarding"), "{:?}", text.tip);

        let mp = model_prompt(&req);
        assert!(mp.prompt.starts_with("Your move was a blunder"), "{}", mp.prompt);
        assert!(mp.prompt.contains("What decides it:"), "{}", mp.prompt);
        assert!(mp.prompt.contains("the checks never stop, so the game is a draw"), "{}", mp.prompt);
        assert!(!mp.prompt.contains("small slip"), "{}", mp.prompt);

        // A good answer naming the square, the endless checks and the draw
        // isn't thrown out.
        let good = "You were winning, but taking that pawn pulled your queen away from guarding g2. \
            They give up their rook on g2 with check, and then their queen checks your king again and again, so it's a draw. \
            Moving your rook instead keeps that guard, and you stay winning.";
        assert!(check_model(&req, good).is_empty(), "{:?}", check_model(&req, good));
        // Move notation still counts as notation.
        assert!(check_model(&req, "After Rxg2+ the checks never stop.").iter().any(|p| p.contains("notation")));
    }

    #[test]
    fn explains_allowed_mate() {
        let j = judged(
            "1. e4 e5 2. Qh5 Nc6 3. Bc4 Nf6 *",
            5,
            analysis(vec![(Score::Cp(-20), vec!["g7g6", "h5f3"])]),
            analysis(vec![(Score::Mate(1), vec!["h5f7"])]),
        );
        let mut req = ExplainRequest::from_judgement(&j, Some(800));
        assert_eq!(req.focus, ExplainFocus::Miss);
        // A newer player gets the moves walked through.
        assert_eq!(req.detail, Detail::Full);
        let text = TemplateExplainer.explain(&req).unwrap().text;
        assert_eq!(
            text,
            "This lets them checkmate you. A better move was to push your pawn, which stops their checkmate threat. \
             Step by step: You move your knight. They take your pawn with their queen. Checkmate!"
        );
        req.detail = Detail::Standard;
        let text = TemplateExplainer.explain(&req).unwrap().text;
        assert_eq!(text, "This lets them checkmate you. A better move was to push your pawn, which stops their checkmate threat.");
        // A stronger player gets no habit tip.
        assert!(TemplateExplainer.explain(&req).unwrap().tip.is_some());
        req.detail = Detail::Brief;
        assert!(TemplateExplainer.explain(&req).unwrap().tip.is_none());
        req.notation = true;
        let text = TemplateExplainer.explain(&req).unwrap().text;
        assert_eq!(text, "Nf6 lets them force checkmate, starting with Qxf7#. g6 was better: it stops their checkmate threat. For example g6 Qf3.");
        // Told to White, whose opponent made the move.
        req.player = Some(Side::White);
        let text = TemplateExplainer.explain(&req).unwrap().text;
        assert_eq!(text, "Nf6 lets you force checkmate, starting with Qxf7#. g6 was better: it stops your checkmate threat. For example g6 Qf3.");
    }

    #[test]
    fn a_quiet_better_move_is_explained_by_what_it_does() {
        // From a real game, move 26: the bishop move loses nothing, and the
        // better one was a rook to the open line. It used to read "A better
        // move was to move your rook."
        let j = judged(
            "[FEN \"6k1/p4p1p/3b4/2pB4/P1Pp1P2/6P1/r6P/3R2K1 w - - 1 26\"]\n\n26. Bc6 *",
            0,
            analysis(vec![(Score::Cp(10), vec!["d1b1", "d4d3", "b1b7", "a2a1", "g1f2", "d3d2"])]),
            analysis(vec![(Score::Cp(130), vec!["d6c7", "h2h4", "c7a5", "h4h5", "h7h6"])]),
        );
        assert_eq!(j.verdict, Verdict::Inaccuracy, "{} {}", j.cp_loss, j.stake);
        let mut req = ExplainRequest::from_judgement(&j, Some(750));
        assert_eq!(req.best_idea, Some(MoveIdea::OpenFile { half: false }));
        let text = TemplateExplainer.explain(&req).unwrap().text;
        assert!(
            text.contains("A better move was to put your rook on an open file, with no pawns in its way."),
            "{text}"
        );
        assert!(check_plain(&req, &text).is_empty(), "{:?}", check_plain(&req, &text));
        let mp = model_prompt(&req).prompt;
        assert!(mp.contains("The better move: it puts your rook on an open file"), "{mp}");
        // Said once, not again in the line.
        assert_eq!(mp.matches("open file").count(), 1, "{mp}");
        req.notation = true;
        let text = TemplateExplainer.explain(&req).unwrap().text;
        assert!(text.contains("Rb1 was better: it puts your rook on an open file"), "{text}");
    }

    #[test]
    fn a_slip_says_what_their_answer_does() {
        let j = judged(
            "[FEN \"r4rk1/pp3ppp/3p4/8/8/5N2/PP3PPP/R4RK1 w - - 0 18\"]\n\n18. Nd4 *",
            0,
            analysis(vec![(Score::Cp(90), vec!["f1d1", "a8d8", "d1d3", "d6d5", "a1d1", "f8e8"])]),
            analysis(vec![(Score::Cp(40), vec!["f8e8", "a1d1", "e8e4", "d4b5", "a7a6", "b5d6"])]),
        );
        let req = ExplainRequest::from_judgement(&j, Some(750));
        let text = TemplateExplainer.explain(&req).unwrap().text;
        // Their answer goes after nothing, so nothing is made up.
        assert!(!text.contains("It lets them"), "{text}");
        // This time a pawn chases the knight at once.
        let j = judged(
            "[FEN \"r4rk1/pp3ppp/3p4/8/8/5N2/PP3PPP/R4RK1 w - - 0 18\"]\n\n18. Ng5 *",
            0,
            analysis(vec![(Score::Cp(90), vec!["f1d1", "a8d8", "d1d3", "d6d5", "a1d1", "f8e8"])]),
            analysis(vec![(Score::Cp(40), vec!["h7h6", "g5e4", "d6d5", "e4c5", "b7b6", "c5b3"])]),
        );
        let req = ExplainRequest::from_judgement(&j, Some(750));
        let text = TemplateExplainer.explain(&req).unwrap().text;
        assert!(text.contains("It lets them go after your knight with their pawn."), "{text}");
        assert!(check_plain(&req, &text).is_empty(), "{:?}", check_plain(&req, &text));
    }

    #[test]
    fn a_sound_pawn_sacrifice_is_told_as_one() {
        let j = judged(
            "1. e4 e5 2. f4 *",
            2,
            analysis(vec![(Score::Cp(25), vec!["g1f3", "b8c6", "d2d4", "e5d4", "f3d4", "g8f6"])]),
            analysis(vec![(Score::Cp(62), vec!["e5f4", "g1f3", "g7g5", "d2d4", "d7d6", "b1c3"])]),
        );
        let mut req = ExplainRequest::from_judgement(&j, Some(750));
        assert_eq!(req.focus, ExplainFocus::GoodMove);
        let text = TemplateExplainer.explain(&req).unwrap().text;
        assert_eq!(
            text,
            "Good move. It puts pressure on their pawn on e5 with your pawn. \
             They can win a pawn after this, but it's worth it: your pawns hold the middle of the board."
        );
        assert!(check_plain(&req, &text).is_empty(), "{:?}", check_plain(&req, &text));
        let mp = model_prompt(&req).prompt;
        assert!(mp.contains("it's worth it: your pawns hold the middle"), "{mp}");
        assert!(!mp.contains("Nothing protects it"), "{mp}");
        // Told to Black, whose opponent played it.
        req.player = Some(Side::Black);
        let text = TemplateExplainer.explain(&req).unwrap().text;
        assert!(text.contains("You can win a pawn after this, but it's worth it: their pawns hold"), "{text}");
    }

    #[test]
    fn a_pawn_that_only_goes_back_is_no_sacrifice() {
        // White took on d5 first: when Black takes back, they are level.
        let j = judged(
            "1. e4 d5 2. exd5 Nf6 3. d4 *",
            4,
            analysis(vec![(Score::Cp(60), vec!["d2d4", "f6d5", "g1f3", "g7g6", "c2c4", "d5b6"])]),
            analysis(vec![(Score::Cp(-60), vec!["f6d5", "g1f3", "g7g6", "c2c4", "d5b6", "b1c3"])]),
        );
        let req = ExplainRequest::from_judgement(&j, Some(750));
        assert_eq!(req.played_story.as_ref().unwrap().pawns_given(), Some(1));
        let text = TemplateExplainer.explain(&req).unwrap().text;
        assert!(!text.contains("win a pawn"), "{text}");
        assert!(!model_prompt(&req).prompt.contains("worth it"));
    }

    #[test]
    fn notation_words_say_the_same_standing_once() {
        // Still losing after the move: no "from losing to losing".
        let j = judged(
            "1. e4 e5 2. Nf3 a6 *",
            3,
            analysis(vec![(Score::Cp(-900), vec!["b8c6", "f1c4"])]),
            analysis(vec![(Score::Cp(1100), vec!["f3e5"])]),
        );
        let mut req = ExplainRequest::from_judgement(&j, None);
        req.focus = ExplainFocus::Miss;
        req.miss = Some(MissKind::Positional);
        req.notation = true;
        let text = TemplateExplainer.explain(&req).unwrap().text;
        assert!(text.starts_with("a6 doesn't lose anything, and your position is still losing"), "{text}");
        req.player = Some(Side::White);
        let text = TemplateExplainer.explain(&req).unwrap().text;
        assert!(text.contains("their position is still losing"), "{text}");
    }

    #[test]
    fn explains_good_move_with_failing_alternative() {
        let j = judged(
            "1. e4 e5 2. Qh5 Nc6 3. Bc4 g6 *",
            5,
            analysis(vec![(Score::Cp(-20), vec!["g7g6", "h5f3"]), (Score::Mate(-1), vec!["g8f6", "h5f7"])]),
            analysis(vec![(Score::Cp(20), vec!["h5f3", "g8f6"])]),
        );
        let mut req = ExplainRequest::from_judgement(&j, None);
        let text = TemplateExplainer.explain(&req).unwrap().text;
        assert_eq!(
            text,
            "Great find: this was the only move that held your position together. Moving your knight instead would let them checkmate you."
        );
        req.notation = true;
        let text = TemplateExplainer.explain(&req).unwrap().text;
        assert_eq!(
            text,
            "Good find: g6 was the only move that kept your position. Nf6 would be a mistake: after Nf6 Qxf7#, they can checkmate."
        );
        req.player = Some(Side::White);
        let text = TemplateExplainer.explain(&req).unwrap().text;
        assert_eq!(
            text,
            "Good find: g6 was the only move that kept their position. Nf6 would be a mistake: after Nf6 Qxf7#, you can checkmate."
        );
    }

    #[test]
    fn plain_words_have_no_notation_or_numbers() {
        // Any judged move: the plain words never show notation, engine
        // symbols or percentages.
        let j = judged(
            "1. e4 e5 2. Nf3 d6 3. Nh4 g5 *",
            5,
            analysis(vec![(Score::Cp(-30), vec!["g8f6", "b1c3"])]),
            analysis(vec![(Score::Cp(300), vec!["g5h4", "d2d4"])]),
        );
        let req = ExplainRequest::from_judgement(&j, None);
        let text = TemplateExplainer.explain(&req).unwrap().text;
        for bad in ["%", "?", "Nf6", "g5", "Nh4", "+", "#"] {
            assert!(!text.contains(bad), "{bad:?} in {text:?}");
        }
        assert!(text.contains("A better move was to"), "{text}");
    }

    #[test]
    fn old_requests_without_the_notation_field_still_parse() {
        let j = judged(
            "1. e4 e5 2. Qh5 Nc6 3. Bc4 Nf6 *",
            5,
            analysis(vec![(Score::Cp(-20), vec!["g7g6", "h5f3"])]),
            analysis(vec![(Score::Mate(1), vec!["h5f7"])]),
        );
        let req = ExplainRequest::from_judgement(&j, None);
        let mut json: serde_json::Value = serde_json::to_value(&req).unwrap();
        json.as_object_mut().unwrap().remove("notation");
        let back: ExplainRequest = serde_json::from_value(json).unwrap();
        assert!(!back.notation);
    }

    #[test]
    fn request_round_trips_through_json() {
        let j = judged(
            "1. e4 e5 2. Qh5 Nc6 3. Bc4 Nf6 *",
            5,
            analysis(vec![(Score::Cp(-20), vec!["g7g6", "h5f3"])]),
            analysis(vec![(Score::Mate(1), vec!["h5f7"])]),
        );
        let req = ExplainRequest::from_judgement(&j, Some(800));
        let json = serde_json::to_string(&req).unwrap();
        assert!(json.contains("\"type\":\"allows_mate\""));
        let back: ExplainRequest = serde_json::from_str(&json).unwrap();
        assert_eq!(back, req);
    }

    fn allowed_mate() -> MoveJudgement {
        judged(
            "1. e4 e5 2. Qh5 Nc6 3. Bc4 Nf6 *",
            5,
            analysis(vec![(Score::Cp(-20), vec!["g7g6", "h5f3"])]),
            analysis(vec![(Score::Mate(1), vec!["h5f7"])]),
        )
    }

    #[test]
    fn talks_about_the_opponent_as_they() {
        // Black blundered, and the reader played White.
        let req = ExplainRequest::from_judgement(&allowed_mate(), None).for_player(Some(Side::White));
        let e = TemplateExplainer.explain(&req).unwrap();
        assert_eq!(
            e.text,
            "This lets you checkmate them. A better move for them was to push their pawn, which stops your checkmate threat."
        );
        assert!(e.tip.is_some_and(|t| !t.contains("Before you let go")));
        assert!(check_plain(&req, &e.text).is_empty());
        // Their own move: "you".
        let mine = ExplainRequest::from_judgement(&allowed_mate(), None).for_player(Some(Side::Black));
        let e = TemplateExplainer.explain(&mine).unwrap();
        assert!(e.text.starts_with("This lets them checkmate you."), "{}", e.text);
        assert_eq!(e.tip.as_deref(), Some("Before each move, look at every check they could give after it."));
    }

    #[test]
    fn near_equal_moves_are_explained_as_plans() {
        // 3. Bc4 when d4 was about as good: a choice of plan, not an error.
        let j = judged(
            "1. e4 e5 2. Nf3 Nc6 3. Bc4 *",
            4,
            analysis(vec![
                (Score::Cp(40), vec!["d2d4", "e5d4", "f3d4"]),
                (Score::Cp(35), vec!["f1c4", "f8c5"]),
                (Score::Cp(30), vec!["f1b5", "a7a6"]),
            ]),
            analysis(vec![(Score::Cp(-35), vec!["f8c5", "c2c3"])]),
        );
        let req = ExplainRequest::from_judgement(&j, Some(700));
        assert_eq!(req.kind, MomentKind::CloseChoice);
        let e = TemplateExplainer.explain(&req).unwrap();
        assert!(e.text.contains("It brings your bishop into the game."), "{}", e.text);
        assert!(e.text.contains("Another good plan was to push a pawn into the middle of the board."), "{}", e.text);
        assert!(e.text.contains("a choice of plan, not right or wrong"), "{}", e.text);
        assert!(e.tip.is_some());
        assert!(check_plain(&req, &e.text).is_empty(), "{:?}", check_plain(&req, &e.text));
    }

    #[test]
    fn checker_flags_notation_numbers_and_made_up_pieces() {
        let req = ExplainRequest::from_judgement(&allowed_mate(), None);
        let draft = TemplateExplainer.explain(&req).unwrap().text;
        assert!(check_plain(&req, &draft).is_empty());
        let bad = "After Nf6 your rook is lost and you are 87% worse!? Qxf7# follows.";
        let problems = check_plain(&req, bad);
        assert!(problems.iter().any(|p| p.contains("Nf6")), "{problems:?}");
        assert!(problems.iter().any(|p| p.contains('%')), "{problems:?}");
        assert!(problems.iter().any(|p| p.contains("rook")), "{problems:?}");
    }

    #[test]
    fn model_prompt_gives_the_moves_not_the_draft() {
        let req = ExplainRequest::from_judgement(&allowed_mate(), Some(700)).for_player(Some(Side::Black));
        let mp = model_prompt(&req);
        // The draft is only the fallback; the model writes from the moves.
        assert_eq!(mp.draft, TemplateExplainer.explain(&req).unwrap());
        assert!(!mp.prompt.contains(&mp.draft.text), "{}", mp.prompt);
        assert!(!req.played_line_words.is_empty() && !req.best_line_words.is_empty());
        for w in req.played_line_words.iter().chain(&req.best_line_words) {
            assert!(mp.prompt.contains(w.as_str()), "{w} missing from:\n{}", mp.prompt);
        }
        assert!(mp.prompt.contains("Your move was a blunder"), "{}", mp.prompt);
        assert!(mp.prompt.contains("can checkmate you"), "{}", mp.prompt);
        // Plain words: no notation reaches the model.
        assert!(!mp.prompt.contains(&req.played.san), "{}", mp.prompt);
        assert!(!mp.prompt.contains('{'), "{}", mp.prompt);
        assert!(mp.instructions.contains("700"), "{}", mp.instructions);
        assert!(mp.instructions.contains("Lead with the reason"), "{}", mp.instructions);
        // The line after the move shows why it fails, idea by idea.
        assert!(mp.prompt.contains("Checkmate!"), "{}", mp.prompt);
        assert!(mp.prompt.contains("The idea: to go after"), "{}", mp.prompt);
        prompt_passes_the_checker(&req);

        // Told from the other side, the same facts are the opponent's.
        let theirs = model_prompt(&req.clone().for_player(Some(Side::White)));
        assert!(theirs.prompt.contains("Their move was a blunder"), "{}", theirs.prompt);
        assert!(theirs.prompt.contains("can checkmate them"), "{}", theirs.prompt);
    }

    #[test]
    fn an_opponents_good_move_is_explained_as_theirs_and_good() {
        // 3. Bc4 by White, asked about by the player who had Black: not a
        // mistake, so the words are "they" and why it is good.
        let j = judged(
            "1. e4 e5 2. Nf3 Nc6 3. Bc4 *",
            4,
            analysis(vec![
                (Score::Cp(40), vec!["d2d4", "e5d4", "f3d4"]),
                (Score::Cp(35), vec!["f1c4", "f8c5"]),
                (Score::Cp(30), vec!["f1b5", "a7a6"]),
            ]),
            analysis(vec![(Score::Cp(-35), vec!["f8c5", "c2c3"])]),
        );
        let req = ExplainRequest::from_judgement(&j, Some(700)).for_player(Some(Side::Black));
        assert!(!req.verdict.is_error());
        let mp = model_prompt(&req);
        assert!(
            mp.prompt.starts_with("Their move was a good move"),
            "{}",
            mp.prompt
        );
        assert!(
            mp.instructions.contains("it was a good one"),
            "{}",
            mp.instructions
        );
        assert!(
            mp.instructions.contains("what it means for the player"),
            "{}",
            mp.instructions
        );
        assert!(
            mp.prompt.contains("They move their bishop"),
            "{}",
            mp.prompt
        );
        prompt_passes_the_checker(&req);
        let e = TemplateExplainer.explain(&req).unwrap();
        assert!(e.text.contains("their bishop"), "{}", e.text);
        assert!(!e.text.contains("your bishop"), "{}", e.text);
        assert!(
            check_plain(&req, &e.text).is_empty(),
            "{:?}",
            check_plain(&req, &e.text)
        );
        // Their own good move keeps the usual words.
        let mine = model_prompt(&req.clone().for_player(Some(Side::White)));
        assert!(
            mine.instructions.contains("The player made this move"),
            "{}",
            mine.instructions
        );
        assert!(
            !mine.instructions.contains("it was a good one"),
            "{}",
            mine.instructions
        );
    }

    /// A model that only repeats the prompt must pass the checker.
    fn prompt_passes_the_checker(req: &ExplainRequest) -> String {
        let mp = model_prompt(req);
        for line in mp.prompt.lines() {
            let said = line.trim_start_matches(|c: char| c.is_ascii_digit() || c == '.' || c == '-').trim();
            assert!(check_plain(req, said).is_empty(), "{said}: {:?}\n{}", check_plain(req, said), mp.prompt);
        }
        mp.prompt
    }

    /// John's first game on the phone: 6. Nf3 instead of taking the queen
    /// with the pawn. The queen trade that follows nets a bishop.
    fn queen_trade_moment() -> ExplainRequest {
        let j = judged(
            "1. e4 e5 2. f4 d6 3. fxe5 dxe5 4. d3 Qh4+ 5. g3 Bg4 6. Nf3 *",
            10,
            analysis(vec![(Score::Cp(795), vec!["g3h4", "g4d1", "e1d1", "b8c6"])]),
            analysis(vec![(Score::Cp(16), vec!["h4f6", "b1c3"])]),
        );
        let mut req = ExplainRequest::from_judgement(&j, Some(750));
        req.player = Some(Side::White);
        req
    }

    #[test]
    fn model_prompt_walks_the_better_line_without_citing_the_engine() {
        let req = queen_trade_moment();
        let mp = model_prompt(&req);
        let p = prompt_passes_the_checker(&req);
        // Nothing in what the model reads says "the engine".
        assert!(!p.to_lowercase().contains("engine"), "{p}");
        // The instructions ask for the sequence and forbid citing analysis or
        // guessing the player's thoughts.
        assert!(
            mp.instructions.contains("why the move played falls short"),
            "{}",
            mp.instructions
        );
        assert!(
            mp.instructions.contains("never mention an engine"),
            "{}",
            mp.instructions
        );
        assert!(
            mp.instructions
                .contains("Don't guess what the player was thinking"),
            "{}",
            mp.instructions
        );
        // The material is said once, at the end, naming the piece won: no
        // running count along the line for the words to contradict.
        assert!(p.contains("You take their queen with your pawn."), "{p}");
        assert!(p.contains("They take your queen with their bishop."), "{p}");
        assert!(!p.contains("for now"), "{p}");
        assert!(!p.contains("material even again"), "{p}");
        assert!(
            p.contains("How it ends up: You win a bishop, after trading queens."),
            "{p}"
        );
        // The move played: nothing is won, so the contrast is plain.
        assert!(p.contains("How it ends up: Nothing is won or lost."), "{p}");
        // "Wins a piece" in pawns is left out: the line names the bishop.
        assert!(!p.contains("wins a piece"), "{p}");
    }

    #[test]
    fn template_says_what_the_better_line_comes_to() {
        // What it comes to, not every move: the board plays the line
        // through, each move with its own words.
        let req = queen_trade_moment();
        let text = TemplateExplainer.explain(&req).unwrap().text;
        assert!(
            text.contains(
                "A better move was to take their queen with your pawn. Played out, you win a bishop, after trading queens."
            ),
            "{text}"
        );
        assert!(!text.contains("Here's how"), "{text}");
        assert!(
            check_plain(&req, &text).is_empty(),
            "{:?}",
            check_plain(&req, &text)
        );
        // Experienced players get the point only.
        let mut brief = req.clone();
        brief.detail = Detail::Brief;
        assert!(
            !TemplateExplainer
                .explain(&brief)
                .unwrap()
                .text
                .contains("Played out")
        );
    }

    #[test]
    fn the_better_line_follows_replies_at_the_players_level() {
        use crate::human::{Band, HumanPick, HumanView};
        let mut req = queen_trade_moment();
        let start: Chess = req
            .fen
            .parse::<Fen>()
            .unwrap()
            .into_position(CastlingMode::Standard)
            .unwrap();
        let line: Vec<String> = ["g3h4", "g4d1", "e1d1"]
            .iter()
            .map(|s| s.to_string())
            .collect();
        let likely = crate::story::settle_line(&start, &line, Color::White).without_first_move();
        req.human = Some(HumanView {
            pick: HumanPick {
                level: 750,
                model_rating: 1100,
                temperature: 1.0,
                approximate: true,
                band: Band::BelowMaia,
                engine_share: 0.0,
            },
            opponent: None,
            played_chance: 0.15,
            find_chance: Some(0.17),
            punish_chance: None,
            likely_line: None,
            best_likely_line: Some(likely),
        });
        let p = prompt_passes_the_checker(&req);
        assert!(
            p.contains("What happens after the better move, with the replies a player at about this level would most likely make:"),
            "{p}"
        );
        assert!(p.contains("How it ends up: You win a bishop"), "{p}");
        assert_eq!(best_shown_line(&req), vec!["g3h4", "g4d1", "e1d1"]);
        // Same outcome as the strongest defence: nothing more to say.
        assert!(!p.contains("strongest replies"), "{p}");
    }

    #[test]
    fn checker_flags_citing_the_engine_and_guessing_thoughts() {
        let req = queen_trade_moment();
        let said = "The better move would have been to take their queen, which the engine showed wins a piece.";
        assert!(
            check_plain(&req, said).iter().any(|p| p.contains("engine")),
            "{:?}",
            check_plain(&req, said)
        );
        let said = "You moved your knight to protect your queen, thinking it kept things safe.";
        assert!(check_plain(&req, said).iter().any(|p| p.contains("thinking")), "{:?}", check_plain(&req, said));
        let said = "Take their queen with your pawn. They take your queen with their bishop, and you take back with your king, so you come out a bishop ahead.";
        assert!(check_plain(&req, said).is_empty(), "{:?}", check_plain(&req, said));
    }

    #[test]
    fn a_best_move_gets_no_better_move() {
        // 4... Qxd5, taking back: the best move. Words that point to a
        // better one contradict the verdict and fail the check.
        let j = judged(
            "1. e4 d5 2. exd5 Qxd5 *",
            3,
            analysis(vec![(Score::Cp(0), vec!["d8d5", "b1c3"])]),
            analysis(vec![(Score::Cp(0), vec!["b1c3", "d5a5"])]),
        );
        let req = ExplainRequest::from_judgement(&j, Some(750)).for_player(Some(Side::Black));
        assert_eq!(req.verdict, Verdict::Best);
        let said = "The better move would have been to protect your pawn first.";
        assert!(
            check_plain(&req, said).iter().any(|p| p.contains("calls a good move a mistake")),
            "{:?}",
            check_plain(&req, said)
        );
        let mp = model_prompt(&req);
        assert!(mp.instructions.contains("never bring up a different move"), "{}", mp.instructions);
        // Whose move each one is, so "you" is only ever the player.
        assert!(mp.prompt.contains("Your move: You take"), "{}", mp.prompt);
        assert!(mp.prompt.contains("Their move: They "), "{}", mp.prompt);
        assert!(mp.instructions.contains("never \"you\""), "{}", mp.instructions);
        // The template's own words pass.
        prompt_passes_the_checker(&req);
        let draft = TemplateExplainer.explain(&req).unwrap().text;
        assert!(check_plain(&req, &draft).is_empty(), "{draft}: {:?}", check_plain(&req, &draft));
    }

    #[test]
    fn checker_flags_long_words_and_material_said_over_and_over() {
        let req = queen_trade_moment();
        let long = "You move your knight, which means you lose your queen and end up behind. \
            The better move was to take their queen with your pawn, which means you win their queen for now. \
            First you take their queen with your pawn. Then they take your queen with their bishop. \
            You take back with your king. In the end you win a bishop and lose a queen, but it is balanced.";
        let problems = check_model(&req, long);
        assert!(problems.iter().any(|p| p.starts_with("too long")), "{problems:?}");
        assert!(problems.iter().any(|p| p.starts_with("says what is won or lost")), "{problems:?}");
        let short = "Taking their queen with your pawn first wins a bishop once the queens come off. \
            Your knight move lets them save their queen, so nothing is won.";
        assert!(check_model(&req, short).is_empty(), "{:?}", check_model(&req, short));

        // Told to the player who had the other side, the move is theirs.
        let other = if req.mover == Side::White { Side::Black } else { Side::White };
        let theirs = req.clone().for_player(Some(other));
        let wrong = "You made a good move with your knight, but they could take a queen.";
        assert!(
            check_model(&theirs, wrong).iter().any(|p| p.starts_with("tells their move as the player's")),
            "{:?}",
            check_model(&theirs, wrong)
        );
        assert!(!check_model(&req, wrong).iter().any(|p| p.starts_with("tells their move")));
    }

    #[test]
    fn a_trade_is_said_as_a_trade() {
        let t = Tally { won: vec![PieceKind::Knight], lost: vec![PieceKind::Bishop] };
        assert_eq!(t.words(false), "You've traded your bishop for their knight, so the material is even.");
        let t = Tally { won: vec![PieceKind::Rook], lost: vec![PieceKind::Bishop] };
        assert_eq!(t.words(true), "So far you've won a rook and lost a bishop.");
    }

    #[test]
    fn a_good_move_gets_no_other_line() {
        // 2... Nf6, a good move but not the strongest: the model is shown
        // only the move played, never another line the board doesn't show.
        let j = judged(
            "1. e4 d5 2. exd5 Nf6 *",
            3,
            analysis(vec![(Score::Cp(0), vec!["d8d5", "b1c3"])]),
            analysis(vec![(Score::Cp(20), vec!["d2d4", "f6d5"])]),
        );
        let req = ExplainRequest::from_judgement(&j, Some(750)).for_player(Some(Side::Black));
        assert!(!req.verdict.is_error(), "{:?}", req.verdict);
        assert!(req.best.as_ref().is_some_and(|b| b.uci != req.played.uci));
        let mp = model_prompt(&req);
        assert!(!mp.prompt.contains("better move"), "{}", mp.prompt);
        assert!(!mp.prompt.contains("about as good"), "{}", mp.prompt);
        assert!(mp.prompt.contains("What happens after the move played:"), "{}", mp.prompt);
    }

    #[test]
    fn model_prompt_tells_taking_back_from_winning() {
        // Taking back is not winning a piece, in the move played...
        let j = judged(
            "1. e4 d5 2. exd5 Qxd5 *",
            3,
            analysis(vec![(Score::Cp(0), vec!["d8d5", "b1c3"])]),
            analysis(vec![(Score::Cp(0), vec!["b1c3", "d5a5"])]),
        );
        let p = prompt_passes_the_checker(&ExplainRequest::from_judgement(&j, None));
        assert!(p.contains("The idea: to take back their pawn."), "{p}");
        assert!(!p.contains("to win their pawn"), "{p}");
        // ...and in the better line.
        let j = judged(
            "1. e4 d5 2. exd5 a6 *",
            3,
            analysis(vec![(Score::Cp(0), vec!["d8d5", "b1c3"])]),
            analysis(vec![(Score::Cp(150), vec!["c2c4", "b7b5"])]),
        );
        let req = ExplainRequest::from_judgement(&j, None);
        assert!(req.verdict.is_error());
        let p = prompt_passes_the_checker(&req);
        assert!(p.contains("What happens after the better move:"), "{p}");
        assert!(!p.contains("to win their pawn"), "{p}");
    }

    #[test]
    fn model_prompt_ideas_inside_the_lines_pass_the_checker() {
        // The reply stops a checkmate threat: the checker must allow the word.
        let j = judged(
            "1. e4 e5 2. Bc4 Nc6 3. Qh5 *",
            4,
            analysis(vec![(Score::Cp(30), vec!["d1h5", "g7g6"])]),
            analysis(vec![(Score::Cp(-30), vec!["g7g6", "h5f3"])]),
        );
        let p = prompt_passes_the_checker(&ExplainRequest::from_judgement(&j, None));
        assert!(p.contains("checkmate threat"), "{p}");
        // A good move: the engine's line is its first choice, not a correction.
        assert!(!p.contains("better move"), "{p}");

        // A free pawn in the line names a queen.
        let j = judged(
            "[FEN \"7k/7p/8/8/8/8/P7/K7 w - - 0 40\"]\n\n40. Kb2 *",
            0,
            analysis(vec![(Score::Cp(0), vec!["a1b2", "h7h5"])]),
            analysis(vec![(Score::Cp(0), vec!["h7h5", "a2a4"])]),
        );
        let p = prompt_passes_the_checker(&ExplainRequest::from_judgement(&j, None));
        assert!(p.contains("becoming a queen"), "{p}");
    }

    #[test]
    fn checker_accepts_the_templates_own_drafts() {
        // A good move that protects a piece that never moves in any line.
        let j = judged(
            "[FEN \"1r4k1/8/8/1B6/8/2P5/8/4K3 w - - 0 30\"]\n\n30. c4 *",
            0,
            analysis(vec![(Score::Cp(150), vec!["c3c4", "g8f7"])]),
            analysis(vec![(Score::Cp(-150), vec!["g8f7", "e1d2"])]),
        );
        let req = ExplainRequest::from_judgement(&j, None);
        let draft = TemplateExplainer.explain(&req).unwrap().text;
        assert!(draft.contains("bishop"), "{draft}");
        assert!(check_plain(&req, &draft).is_empty(), "{draft}: {:?}", check_plain(&req, &draft));

        // A good move that stops a checkmate threat, with no mating line.
        let j = judged(
            "1. e4 e5 2. Qh5 Nc6 3. Bc4 g6 *",
            5,
            analysis(vec![(Score::Cp(-20), vec!["g7g6", "h5f3"])]),
            analysis(vec![(Score::Cp(20), vec!["h5f3", "g8f6"])]),
        );
        let req = ExplainRequest::from_judgement(&j, None);
        let draft = TemplateExplainer.explain(&req).unwrap().text;
        assert!(check_plain(&req, &draft).is_empty(), "{draft}: {:?}", check_plain(&req, &draft));
    }
}
