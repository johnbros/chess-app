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
use shakmaty::{CastlingMode, Chess, Color, Move, Position};

use crate::engine::Score;
use crate::facts::{Concept, Fact, PieceKind, PieceOn, Phase};
use crate::game::Side;
use crate::review::{MissKind, MoveJudgement, MoveRef, Verdict};
use crate::words::{self, Form};

/// Bumped whenever the request shape changes in a way explainers must know.
pub const EXPLAIN_SCHEMA_VERSION: u32 = 1;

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
    /// Write moves in chess notation ("Nxb6"). Off by default: the words
    /// describe moves plainly and the board shows them.
    #[serde(default)]
    pub notation: bool,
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
            notation: false,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Explanation {
    pub text: String,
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
        Ok(Explanation { text, explainer: self.id().to_owned() })
    }
}

// ---------- plain words (the default) ----------
//
// For players who don't read notation: no move names, no symbols, no
// numbers from the engine. Moves are described in words ("take their bishop
// with your knight") and the app shows them on the board.

/// The position before the move, the mover's colour and the move itself.
fn plain_context(r: &ExplainRequest) -> Option<(Chess, Color, Option<Move>)> {
    let pos: Chess = r.fen.parse::<Fen>().ok()?.into_position(CastlingMode::Standard).ok()?;
    let you = pos.turn();
    let played = words::parse_any(&pos, &r.played.uci).or_else(|| words::parse_any(&pos, &r.played.san));
    Some((pos, you, played))
}

/// "take their bishop with your knight", or None if the move can't be read.
fn move_words(pos: &Chess, you: Color, mv: &str, form: Form) -> Option<String> {
    let m = words::parse_any(pos, mv)?;
    Some(words::describe_move(pos, m, you, None, form))
}

fn plain_miss(r: &ExplainRequest) -> String {
    let ctx = plain_context(r);
    let mut out: Vec<String> = Vec::new();
    let mut best_mentioned = false;

    let mate = || {
        r.facts.iter().find_map(|f| match f {
            Fact::AllowsMate { mate_in, .. } => Some(match mate_in {
                0 | 1 => "This lets them checkmate you.".to_owned(),
                n => format!("This lets them force checkmate in {n} moves."),
            }),
            _ => None,
        })
    };
    let hanging = || {
        r.facts.iter().find_map(|f| match f {
            Fact::HangingPiece { piece, just_moved, already_attacked, defended, captured_by, .. } => {
                let p = piece.piece.name();
                let first = if *already_attacked {
                    format!("They were already attacking your {p}, and this move doesn't save it.")
                } else if *just_moved {
                    format!("Your {p} goes to a square where they can take it.")
                } else {
                    format!("This leaves your {p} where they can take it.")
                };
                let second = if *defended {
                    format!(
                        " You can take back, but your {p} is worth more than their {}, so you lose out.",
                        captured_by.name()
                    )
                } else {
                    " Nothing protects it.".to_owned()
                };
                Some(first + &second)
            }
            _ => None,
        })
    };
    let fork = || {
        r.facts.iter().find_map(|f| match f {
            Fact::AllowsFork { attacker, targets, .. } => Some(format!(
                "This lets their {} attack your {} at the same time, and you can't save {}.",
                attacker.piece.name(),
                list(targets.iter().map(|t| t.piece.name().to_owned()).collect()),
                if targets.len() == 2 { "both" } else { "them all" }
            )),
            _ => None,
        })
    };
    let loses = || {
        r.facts.iter().find_map(|f| match f {
            Fact::LosesMaterial { pawns, .. } => {
                Some(format!("Play the moves on the board: a few moves later you've lost {}.", material(*pawns)))
            }
            _ => None,
        })
    };
    let positional = || {
        let (b, a) = (band(r.win_chance_before), band(r.win_chance_after));
        if b == a {
            format!("Nothing is lost, and your position is still {a}, but this wasn't the strongest move.")
        } else {
            format!("Nothing is lost right away, but your position goes from {b} to {a}.")
        }
    };

    let lead = match r.miss {
        Some(MissKind::AllowedMate) => mate(),
        Some(MissKind::HungPiece) | Some(MissKind::IgnoredThreat) => hanging().or_else(loses),
        Some(MissKind::AllowedTactic) => fork().or_else(loses),
        Some(MissKind::MissedMate) => r.facts.iter().find_map(|f| match f {
            Fact::MissedMate { mate_in, .. } => Some(match mate_in {
                0 | 1 => "You had checkmate in one move here.".to_owned(),
                n => format!("You had a way to force checkmate in {n} moves."),
            }),
            _ => None,
        }),
        Some(MissKind::MissedTactic) => {
            let fork = r.facts.iter().find_map(|f| match f {
                Fact::MissedFork { attacker, targets, .. } => Some(format!(
                    "Your {} could have attacked their {} at the same time.",
                    attacker.piece.name(),
                    list(targets.iter().map(|t| t.piece.name().to_owned()).collect())
                )),
                _ => None,
            });
            let won = r.facts.iter().find_map(|f| match f {
                Fact::MissedMaterial { recapture: true, won, .. } => Some(format!(
                    "They had just taken something, and you could have taken back their {}.",
                    won.first().map_or("piece", |p| p.name())
                )),
                Fact::MissedMaterial { pawns, .. } => Some(format!("You could have won {}.", material(*pawns))),
                _ => None,
            });
            let only = r.facts.iter().find_map(|f| match f {
                Fact::OnlyMove { found: false, .. } => {
                    Some("Only one move held your position together here, and it was a hard one to see.".to_owned())
                }
                _ => None,
            });
            match (fork, won) {
                (Some(f), Some(w)) => Some(format!("{f} {w}")),
                (f, w) => f.or(w).or(only),
            }
        }
        Some(MissKind::Positional) | None => None,
    };
    out.push(lead.or_else(loses).unwrap_or_else(positional));

    if let (Some(best), Some((pos, you, _))) = (&r.best, &ctx)
        && let Some(words) = move_words(pos, *you, &best.uci, Form::Infinitive)
    {
        let missed_mate = matches!(r.miss, Some(MissKind::MissedMate));
        out.push(if missed_mate {
            format!("It starts with this: {words}.")
        } else {
            format!("A better move was to {words}.")
        });
        best_mentioned = true;
    }
    if !best_mentioned && r.best.is_some() {
        out.push("There was a better move here.".to_owned());
    }
    out.join(" ")
}

fn plain_good(r: &ExplainRequest) -> String {
    let ctx = plain_context(r);
    let mut out: Vec<String> = Vec::new();
    let mates_now = r.facts.iter().any(|f| matches!(f, Fact::ForcesMate { mate_in: 0 | 1, .. }));

    for f in &r.facts {
        match f {
            Fact::ForcesMate { mate_in: 0 | 1, .. } => out.push("Checkmate!".to_owned()),
            Fact::ForcesMate { mate_in, .. } => out.push(format!("This forces checkmate in {mate_in} moves.")),
            Fact::WinsMaterial { pawns, .. } if out.is_empty() => out.push(format!("This wins {}.", material(*pawns))),
            Fact::OnlyMove { found: true, .. } if !mates_now => {
                out.push("Great find: this was the only move that held your position together.".to_owned());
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
        out.push(format!("{quality} Your position stays {}.", band(r.win_chance_after)));
    }

    // Why the most tempting other move falls short.
    if let Some(Fact::AlternativeFails { alternative, loses_pawns, allows_mate_in, .. }) = r
        .facts
        .iter()
        .filter(|f| matches!(f, Fact::AlternativeFails { .. }))
        .max_by(|a, b| alt_drop(a).total_cmp(&alt_drop(b)))
        && let Some((pos, you, _)) = &ctx
        && let Some(alt) = move_words(pos, *you, alternative, Form::Gerund)
    {
        let consequence = if allows_mate_in.is_some() {
            "let them checkmate you".to_owned()
        } else if *loses_pawns > 0 {
            format!("lose {}", material(*loses_pawns))
        } else {
            "leave you worse off".to_owned()
        };
        out.push(format!("{} instead would {consequence}.", words::capitalize(&alt)));
    }
    out.join(" ")
}

// ---------- with notation ----------

fn explain_miss(r: &ExplainRequest) -> String {
    let played = &r.played.san;
    let mut out: Vec<String> = Vec::new();
    let mut best_mentioned = false;

    let lead = match r.miss {
        Some(MissKind::AllowedMate) => r.facts.iter().find_map(|f| match f {
            Fact::AllowsMate { mate_in, first_move } => Some(format!(
                "{played} lets your opponent force checkmate{}, starting with {first_move}.",
                mate_phrase(*mate_in)
            )),
            _ => None,
        }),
        Some(MissKind::HungPiece) | Some(MissKind::IgnoredThreat) => r.facts.iter().find_map(|f| match f {
            Fact::HangingPiece { piece, just_moved, already_attacked, defended, captured_by, reply } => {
                let what = piece_on(piece);
                let first = if *already_attacked {
                    format!(
                        "Your opponent was already threatening your {what}, and {played} doesn't deal with it: {reply} takes it."
                    )
                } else if *just_moved {
                    format!("{played} puts your {} where {reply} can take it.", piece.piece.name())
                } else {
                    format!("After {played}, your {what} can be taken with {reply}.")
                };
                let second = if *defended {
                    format!(
                        " It's defended, but giving up your {} for their {} still loses material.",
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
                    "{played} allows {reply}, and their {} attacks your {} at the same time.",
                    attacker.piece.name(),
                    list(targets.iter().map(|t| t.piece.name().to_owned()).collect())
                )),
                _ => None,
            });
            fork.or_else(|| {
                r.facts.iter().find_map(|f| match f {
                    Fact::LosesMaterial { pawns, line, .. } => Some(format!(
                        "After {played}, play goes {} and you lose {}.",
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
                Some(format!("You had checkmate{}: {}.", mate_phrase(*mate_in), line.join(" ")))
            }
            _ => None,
        }),
        Some(MissKind::MissedTactic) => {
            let fork = r.facts.iter().find_map(|f| match f {
                Fact::MissedFork { attacker, targets, best_move } => Some(format!(
                    "{best_move} was there: your {} would attack their {} at once.",
                    attacker.piece.name(),
                    list(targets.iter().map(|t| t.piece.name().to_owned()).collect())
                )),
                _ => None,
            });
            let won = r.facts.iter().find_map(|f| match f {
                Fact::MissedMaterial { recapture: true, won, line, .. } => Some(format!(
                    "You could take back the {} with {}.",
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
                    Some(format!("This was a moment to be precise: only {best_move} kept your position together."))
                }
                _ => None,
            });
            best_mentioned = fork.is_some() || won.is_some() || only.is_some();
            match (fork, won) {
                (Some(f), Some(w)) => Some(format!("{f} {w}")),
                (f, w) => f.or(w).or(only),
            }
        }
        Some(MissKind::Positional) | None => Some(format!(
            "{played} doesn't lose anything right away, but your position goes from {} to {}.",
            band(r.win_chance_before),
            band(r.win_chance_after)
        )),
    };
    out.extend(lead);

    if let Some(best) = &r.best
        && !best_mentioned {
            let idea = r.best_line.iter().skip(1).take(3).cloned().collect::<Vec<_>>();
            if idea.is_empty() {
                out.push(format!("{} was better.", best.san));
            } else {
                out.push(format!("{} was better, for example {}.", best.san, r.best_line[..=idea.len()].join(" ")));
            }
        }
    out.join(" ")
}

fn explain_good(r: &ExplainRequest) -> String {
    let played = &r.played.san;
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
                out.push(format!("Good find: {played} was the only move that kept your position."));
            }
            _ => {}
        }
    }
    if out.is_empty() {
        let quality = match r.verdict {
            Verdict::Best => "the engine's top choice",
            Verdict::Excellent => "an excellent move",
            _ => "a good move",
        };
        out.push(format!("{played} is {quality}, and your position stays {}.", band(r.win_chance_after)));
    }

    // Why the other candidates fall short: the most instructive one.
    if let Some(Fact::AlternativeFails { alternative, line, loses_pawns, allows_mate_in, .. }) = r
        .facts
        .iter()
        .filter(|f| matches!(f, Fact::AlternativeFails { .. }))
        .max_by(|a, b| alt_drop(a).total_cmp(&alt_drop(b)))
    {
        let consequence = if let Some(n) = allows_mate_in {
            format!("your opponent mates{}", mate_phrase(*n))
        } else if *loses_pawns > 0 {
            format!("you lose {}", material(*loses_pawns))
        } else {
            "your position gets worse".to_owned()
        };
        out.push(format!("{alternative} would be a mistake: after {}, {consequence}.", line.join(" ")));
    }
    out.join(" ")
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
        let text = TemplateExplainer.explain(&req).unwrap().text;
        assert_eq!(text, "This lets them checkmate you. A better move was to push your pawn.");
        req.notation = true;
        let text = TemplateExplainer.explain(&req).unwrap().text;
        assert_eq!(text, "Nf6 lets your opponent force checkmate, starting with Qxf7#. g6 was better, for example g6 Qf3.");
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
            "Good find: g6 was the only move that kept your position. Nf6 would be a mistake: after Nf6 Qxf7#, your opponent mates."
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
}
