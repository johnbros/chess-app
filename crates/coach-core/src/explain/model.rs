//! What a language model is given to word an explanation, and how its answer
//! is read.
//!
//! A model explainer (Apple's on-device model, or a pretrained open model on
//! other platforms) gets the same prompt from here, so every platform
//! explains the same way. On-device models are small, and a small model
//! copies what it is shown: long instructions, headings and move lists come
//! back word for word. So the choosing is done here. [`notes`] picks the one
//! to three things that explain the move, as plain sentences a coach could
//! say, and the model only puts them in its own words. A model that copies
//! the notes outright still gives a short, right explanation.
//!
//! [`check_model_answer`] reads the answer. One that runs long, copies the
//! instructions or says something the moves don't back is asked for again
//! with less to go on ([`AnswerCheck::ask_again`]), and [`best_of_answers`]
//! saves what it can when every try has a problem.

use serde::{Deserialize, Serialize};
use shakmaty::{Chess, Color, Move, Position};

use super::*;
use crate::story::{Net, piece_names};

/// What a language model is given for one explanation.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ModelPrompt {
    /// The system instructions.
    pub instructions: String,
    /// The user turn: what to say, and the notes to say it from.
    pub prompt: String,
    /// The template explanation: the fallback when the model is missing or
    /// none of its answers can be used, and where the tip comes from.
    pub draft: Explanation,
}

/// No examples in any wording rule: a small model repeats them as if they
/// were about the move.
pub(crate) const MODEL_PLAIN_RULES: &str = "Say moves in everyday words, with no chess notation and no symbols.";

const MODEL_NOTATION_RULES: &str = "The player reads chess notation, so you may name a move the way it is given to you.";

/// The most sentences and words a model's answer may have. The notes are
/// never longer than this ([`notes`]).
const MAX_SENTENCES: usize = 3;
const MAX_WORDS: usize = 60;
/// Sentences that say what is won or lost: one for the move played, one
/// for the better move.
const MAX_MATERIAL_CLAIMS: usize = 2;

/// The instructions and prompt for a model explainer.
pub fn model_prompt(r: &ExplainRequest) -> ModelPrompt {
    let draft = TemplateExplainer.explain(r).unwrap_or_else(|e| Explanation {
        text: e.to_string(),
        tip: None,
        explainer: "template".into(),
    });
    let notes = notes(r);
    let length = if notes.len() < 2 { "one or two short sentences" } else { "two or three short sentences" };
    ModelPrompt { instructions: instructions(r), prompt: format!("{}\n\n{}", ask(length), notes.join("\n")), draft }
}

fn instructions(r: &ExplainRequest) -> String {
    let who = match r.detail {
        Detail::Full => "a beginner",
        Detail::Standard => "someone who is still learning",
        Detail::Brief => "an experienced player",
    };
    let rules = if r.notation { MODEL_NOTATION_RULES } else { MODEL_PLAIN_RULES };
    format!(
        "You are a friendly chess coach talking to {who}. \
You are told what happened on the board. Say it in your own words, briefly, like a person at the board would. \
Start with what happened, and don't add other moves, pieces or advice. \
Always call the player \"you\" and their opponent \"they\". {rules}"
    )
}

/// The question. It doesn't say how good the move was: the app shows that
/// above the words, and a model told so opens with it instead of the reason.
fn ask(length: &str) -> String {
    format!("Tell the player this, in {length} of your own.")
}

// ---------- the notes ----------

/// The few things that explain the move, most important first, each a plain
/// sentence from the reader's side. For a mistake: what it allows or misses,
/// what that costs, and the better move. For a good move: what it does and
/// what it brings. Never empty, and never more than three.
pub fn notes(r: &ExplainRequest) -> Vec<String> {
    let Some(b) = Board::of(r) else {
        return vec![Voice::of(r).fill("{You} made a move here.")];
    };
    let mut out = if r.verdict.is_error() { b.miss() } else { b.good() };
    out.truncate(MAX_SENTENCES);
    out.iter().map(|n| b.v.fill(n)).collect()
}

/// The request with its position read, for writing the notes. Notes are
/// written as if the reader moved, with the [`Voice`] placeholders.
struct Board<'a> {
    r: &'a ExplainRequest,
    v: Voice,
    reader: Color,
    start: Chess,
    played: Move,
}

impl<'a> Board<'a> {
    fn of(r: &'a ExplainRequest) -> Option<Board<'a>> {
        let (start, reader) = plain_context(r)?;
        let played = words::parse_any(&start, &r.played.uci)?;
        Some(Board { r, v: Voice::of(r), reader, start, played })
    }

    /// `m` in words, with where a quiet move goes ("move your rook to b1")
    /// and without the ", with check" that a sentence may not have room for.
    fn say(&self, pos: &Chess, m: Move, form: Form) -> String {
        let said = words::describe_move(pos, m, self.reader, None, form);
        let said = said.trim_end_matches(", which is checkmate").trim_end_matches(", with check");
        if m.is_capture() || m.is_castle() || m.is_promotion() { said.to_owned() } else { format!("{said} to {}", m.to()) }
    }

    /// The move's notation in brackets, for players who read it.
    fn san(&self, m: &MoveRef) -> String {
        if self.r.notation { format!(" ({})", m.san) } else { String::new() }
    }

    fn played(&self, form: Form) -> String {
        format!("{}{}", self.say(&self.start, self.played, form), self.san(&self.r.played))
    }

    fn best(&self) -> Option<(Move, &'a MoveRef)> {
        let best = self.r.best.as_ref().filter(|_| better(self.r))?;
        Some((words::parse_any(&self.start, &best.uci)?, best))
    }

    fn best_words(&self, form: Form) -> Option<String> {
        let (m, best) = self.best()?;
        Some(format!("{}{}", self.say(&self.start, m, form), self.san(best)))
    }

    /// What an idea does, naming the move when the idea alone doesn't say
    /// which piece moves: "push your pawn, which lets your bishop out".
    fn idea(&self, m: Move, idea: &MoveIdea, form: Form) -> String {
        let verb = if form == Form::Gerund { VerbForm::Gerund } else { VerbForm::Base };
        let said = idea.phrase(self.v.mine, verb);
        let mover = PieceKind::from(m.role()).name();
        // An idea with a "which" of its own can't take another.
        if m.is_castle() || said.contains("which") || said.split(|c: char| !c.is_alphabetic()).any(|w| w.trim_end_matches('s') == mover) {
            return said;
        }
        format!("{}, which {}", self.say(&self.start, m, form), idea.phrase(self.v.mine, VerbForm::Third))
    }

    /// What the line after the move played comes to for the reader.
    fn played_net(&self) -> Option<Gain> {
        let story = self.r.played_story.as_ref()?;
        Gain::of(story, self.v.mine, self.takes_queen(&story.uci))
    }

    /// The first two moves of `line` (UCI or SAN) take a queen.
    fn takes_queen(&self, line: &[String]) -> bool {
        let mut pos = self.start.clone();
        line.iter().take(2).any(|mv| {
            let Some(m) = words::parse_any(&pos, mv) else { return false };
            pos.play_unchecked(m);
            m.capture() == Some(Role::Queen)
        })
    }

    /// What the better move comes to for the reader.
    fn best_net(&self) -> Option<Gain> {
        self.best()?;
        let story = human_best_line(self.r).or(self.r.best_story.as_ref())?;
        Gain::of(story, self.v.mine, self.takes_queen(&best_shown_line(self.r)))
    }

    // ----- mistakes -----

    fn miss(&self) -> Vec<String> {
        let r = self.r;
        // (what went wrong, whether it already says what was better)
        let (mut out, names_best) = match r.miss {
            Some(MissKind::AllowedMate) => (self.allowed_mate(), false),
            Some(MissKind::HungPiece | MissKind::IgnoredThreat) => (self.hung_piece(), false),
            Some(MissKind::AllowedTactic) => (self.allowed_tactic(), false),
            Some(MissKind::MissedMate) => (self.missed_mate(), true),
            Some(MissKind::MissedTactic) => self.missed_tactic(),
            Some(MissKind::LetThemDraw) => return self.let_them_draw(),
            Some(MissKind::Positional) | None => (Vec::new(), false),
        };
        if out.is_empty() {
            out = if self.r.played_story.as_ref().is_some_and(|s| s.value() < 0) {
                self.allowed_tactic()
            } else if let Some(better) = self.better_move().filter(|_| self.quiet_slip()) {
                return vec![better, "{Your} move loses nothing, it just does less.".to_owned()];
            } else {
                vec![self.nothing_lost()]
            };
        }
        if !names_best {
            out.truncate(MAX_SENTENCES - 1);
            out.extend(self.better_move());
        }
        out
    }

    fn allowed_mate(&self) -> Vec<String> {
        let Some(n) = self.r.facts.iter().find_map(|f| match f {
            Fact::AllowsMate { mate_in, .. } => Some(*mate_in),
            _ => None,
        }) else {
            return Vec::new();
        };
        let reply = self.r.played_story.as_ref().and_then(|s| {
            let after = self.after_played();
            let m = words::parse_any(&after, s.uci.get(1)?)?;
            Some((after, m))
        });
        vec![match (n, reply) {
            (0 | 1, Some((pos, m))) => {
                format!("Now {{they}} can {}, and that's checkmate.", self.say(&pos, m, Form::Infinitive))
            }
            (0 | 1, None) => "Now {they} can checkmate {you_obj} right away.".to_owned(),
            (n, Some((pos, m))) => {
                format!("Now {{they}} can force checkmate in {n} moves, starting by {}.", self.say(&pos, m, Form::Gerund))
            }
            (n, None) => format!("Now {{they}} can force checkmate in {n} moves."),
        }]
    }

    fn after_played(&self) -> Chess {
        let mut after = self.start.clone();
        after.play_unchecked(self.played);
        after
    }

    fn hung_piece(&self) -> Vec<String> {
        let Some(Fact::HangingPiece { piece, just_moved, already_attacked, defended, captured_by, .. }) =
            self.r.facts.iter().find(|f| matches!(f, Fact::HangingPiece { .. }))
        else {
            return Vec::new();
        };
        let (p, by) = (piece.piece.name(), captured_by.name());
        let first = if *already_attacked {
            format!("{{Their}} {by} was already attacking {{your}} {p}, and this move doesn't save it.")
        } else if *just_moved && self.played.is_capture() {
            format!("{{You}} {}, but {{their}} {by} can take that {p}", self.played(Form::Past))
        } else if *just_moved {
            format!("{{Your}} {p} moved to {}{}, where {{their}} {by} can take it", piece.square, self.san(&self.r.played))
        } else {
            format!("This leaves {{your}} {p} on {} where {{their}} {by} can take it", piece.square)
        };
        let mut out = vec![if *already_attacked {
            first
        } else if *defended {
            format!("{first}, and it's worth more than {{their}} {by} even if {{you}} take back.")
        } else {
            format!("{first} and nothing protects it.")
        }];
        out.extend(self.played_net().and_then(|n| n.after(&[piece.piece], true)));
        out
    }

    fn allowed_tactic(&self) -> Vec<String> {
        let fork = self.r.facts.iter().find_map(|f| match f {
            Fact::AllowsFork { attacker, targets, .. } => Some((
                format!(
                    "Now {{their}} {} can attack {{your}} {} at the same time, and {{you}} can't save {}.",
                    attacker.piece.name(),
                    targets_words(targets),
                    if targets.len() == 2 { "both" } else { "them all" }
                ),
                targets.iter().map(|t| t.piece).collect(),
                false,
            )),
            _ => None,
        });
        let (first, named, taken) = fork.or_else(|| self.their_answer()).unwrap_or_default();
        let later = first.starts_with("A few moves later");
        let mut out = Vec::new();
        if !first.is_empty() {
            out.push(first);
        }
        match self.played_net() {
            Some(net) if later => out.extend(net.after(&named, taken).map(|_| net.said())),
            Some(net) => out.extend(net.after(&named, taken)),
            None => out.extend(self.r.facts.iter().find_map(|f| match f {
                Fact::LosesMaterial { pawns, .. } => Some(format!("{{You}} lose {}.", material(*pawns))),
                _ => None,
            })),
        }
        out
    }

    /// How they take advantage: the reply when it takes something or has a
    /// clear point, or else the capture it leads to. With the pieces it
    /// names, and whether they are taken there and then.
    fn their_answer(&self) -> Option<(String, Vec<PieceKind>, bool)> {
        let [line, _] = shown_lines(self.r)?;
        let reply = line.get(1)?;
        if let Some(c) = reply.mv.capture() {
            let said = format!("Now {{they}} can {}.", self.say(&reply.pos, reply.mv, Form::Infinitive));
            return Some((said, vec![c.into()], true));
        }
        if let Some(i) = reply.idea.as_ref().filter(|i| makes_trouble(i) || matches!(i, MoveIdea::Check { .. })) {
            let said = format!("Now {{they}} can {}.", i.phrase(!self.v.mine, VerbForm::Base));
            let named = if matches!(i, MoveIdea::Check { .. }) { Vec::new() } else { i.pieces() };
            return Some((said, named, false));
        }
        let them = !self.start.turn();
        let taken = line.iter().skip(2).find(|s| s.pos.turn() == them && s.mv.is_capture())?;
        let said = format!("A few moves later {{they}} can {}.", self.say(&taken.pos, taken.mv, Form::Infinitive));
        Some((said, taken.mv.capture().map(PieceKind::from).into_iter().collect(), true))
    }

    fn missed_mate(&self) -> Vec<String> {
        let n = self.r.facts.iter().find_map(|f| match f {
            Fact::MissedMate { mate_in, .. } => Some(*mate_in),
            _ => None,
        });
        match (n, self.best_words(Form::Infinitive), self.best_words(Form::Gerund)) {
            (Some(0 | 1), Some(best), _) => vec![format!("{{You}} had the chance to {best}, and that's checkmate.")],
            (Some(n), _, Some(best)) => {
                vec![format!("{{You}} had the chance to force checkmate in {n} moves, starting by {best}.")]
            }
            _ => Vec::new(),
        }
    }

    /// What was there to win, and whether that already names the better
    /// move.
    fn missed_tactic(&self) -> (Vec<String>, bool) {
        let fork = self.r.facts.iter().find_map(|f| match f {
            Fact::MissedFork { attacker, targets, .. } => Some(format!(
                "{{Your}} {} had the chance to attack {{their}} {} at the same time.",
                attacker.piece.name(),
                targets_words(targets)
            )),
            _ => None,
        });
        let best = self.best_net().filter(|n| n.reader_gains == self.v.mine).map(|n| n.would());
        let wins = best.is_some();
        let chance = self.best().map(|(m, b)| {
            let said = match self.r.best_idea.as_ref().filter(|i| gives_reason(i) && !m.is_capture()) {
                Some(i) => format!("{}{}", self.idea(m, i, Form::Infinitive), self.san(b)),
                None => self.best_words(Form::Infinitive).unwrap_or_default(),
            };
            format!("{{You}} had the chance to {said}.")
        });
        if fork.is_none() && best.is_none() {
            let only = self.r.facts.iter().any(|f| matches!(f, Fact::OnlyMove { found: false, .. }));
            let only = only.then(|| "Only one move held {your} position together here, and it was hard to see.".to_owned());
            return (only.into_iter().collect(), false);
        }
        let mut out: Vec<String> = fork.or(chance).into_iter().chain(best).collect();
        // What the move played comes to instead, so the difference is clear.
        match (self.played_net(), &self.r.played_story) {
            (Some(net), _) if net.reader_gains != self.v.mine => out.push(net.said()),
            (None, Some(s)) if wins && s.value() == 0 && !s.end.is_draw() => {
                out.push(format!("{} instead wins nothing.", words::capitalize(&self.played(Form::Gerund))));
            }
            _ => {}
        }
        (out, true)
    }

    fn let_them_draw(&self) -> Vec<String> {
        let Some(d) = draw_story(self.r, &self.v) else { return vec![self.nothing_lost()] };
        // The template's two sentences as one.
        let guard = d.guard.map(|g| g.replace(". Once it moves, ", ", and once it moves ").replace(", with check.", "."));
        let mut out: Vec<String> = guard.into_iter().collect();
        let end = self.r.played_story.as_ref().map(|s| s.end);
        out.push(match end {
            Some(LineEnd::PerpetualCheck) => {
                "{They} can keep giving check forever, so a game {you} were winning ends in a draw.".to_owned()
            }
            Some(LineEnd::Stalemate) => "It ends in stalemate, so a game {you} were winning is only a draw.".to_owned(),
            _ => "The same moves then repeat, so a game {you} were winning ends in a draw.".to_owned(),
        });
        match (d.kept, self.best_words(Form::Gerund)) {
            (Some(kept), Some(best)) => out.push(format!("{} would have kept {kept}.", words::capitalize(&best))),
            _ => out.extend(self.better_move()),
        }
        out
    }

    /// A mistake that loses nothing at once: what their answer does, or
    /// where the position went.
    fn nothing_lost(&self) -> String {
        let (was, is) = (band(self.r.win_chance_before), band(self.r.win_chance_after));
        match lets_them(self.r, &self.v) {
            Some(l) => format!("This loses nothing right away, but {}", lower_first(&l)),
            None if was == is => "This loses nothing, but there was a stronger move.".to_owned(),
            None => format!("This loses nothing right away, but {{your}} position goes from {was} to {is}."),
        }
    }

    /// A small mistake with nothing to say of it but that something else was
    /// better: the position stays much the same, and their answer has no
    /// clear point.
    fn quiet_slip(&self) -> bool {
        band(self.r.win_chance_before) == band(self.r.win_chance_after) && lets_them(self.r, &self.v).is_none()
    }

    fn better_move(&self) -> Option<String> {
        let (m, best) = self.best()?;
        let idea = self.r.best_idea.as_ref().filter(|i| gives_reason(i));
        let said = match idea {
            // "take their bishop with your knight" says more than "win their
            // bishop".
            Some(i) if !m.is_capture() => format!("{}{}", self.idea(m, i, Form::Infinitive), self.san(best)),
            _ => self.best_words(Form::Infinitive)?,
        };
        // When the mistake gave something away, that is the point, not what
        // the better move wins far down its line.
        let quiet = matches!(self.r.miss, Some(MissKind::Positional) | None);
        let after = match self.best_net().filter(|n| quiet && n.reader_gains == self.v.mine) {
            // "take their knight, winning a knight" says it twice.
            Some(n) if m.capture().is_some_and(|c| n.pieces() == words::with_article(PieceKind::from(c).name())) => String::new(),
            Some(n) => format!(", winning {}", n.pieces()),
            None if idea.is_none() && keeps_material(self.r) => ", and then nothing is lost".to_owned(),
            None => String::new(),
        };
        Some(format!("{{You}}'d have done better to {said}{after}."))
    }

    // ----- good moves -----

    fn good(&self) -> Vec<String> {
        let r = self.r;
        let mate = r.facts.iter().find_map(|f| match f {
            Fact::ForcesMate { mate_in, .. } => Some(*mate_in),
            _ => None,
        });
        if self.after_played().is_checkmate() {
            return vec![format!("{{You}} {}, and that's checkmate.", self.played(Form::Past))];
        }
        let mut out = vec![self.what_it_does()];
        if let Some(n) = mate {
            out.push(format!("{{You}} can force checkmate in {n} moves from here."));
            return out;
        }
        if let Some(g) = pawn_for_something(r, &self.v) {
            out.push(g);
        } else if let Some(net) = self.played_net().filter(|n| n.reader_gains == self.v.mine) {
            // "This wins their knight. You can win a knight." says it twice.
            let one = match r.played_idea {
                Some(MoveIdea::WinPiece { piece, .. }) => net.pieces() == words::with_article(piece.name()),
                _ => false,
            };
            if !one {
                out.push(net.said());
            }
        }
        if r.facts.iter().any(|f| matches!(f, Fact::OnlyMove { found: true, .. })) {
            out.push("It was the only move that held {your} position together.".to_owned());
        }
        if out.len() < 2 {
            let chance = |c: f32| if self.v.mine { c } else { 1.0 - c };
            let (before, chance) = (chance(r.win_chance_before), chance(r.win_chance_after));
            out.push(match band(chance) {
                b @ "about equal" => format!("The game stays {b}."),
                b if b == band(before) => format!("You're still {b}."),
                b => format!("That leaves you {b}."),
            });
        }
        out
    }

    fn what_it_does(&self) -> String {
        let san = self.san(&self.r.played);
        let Some(idea) = self.r.played_idea.as_ref().filter(|i| !i.is_vague()) else {
            return format!("{{You}} {}.", self.played(Form::Past));
        };
        let third = idea.phrase(self.v.mine, VerbForm::Third);
        if matches!(idea, MoveIdea::Castle) {
            return format!("Castling{san} gets {{your}} king safe.");
        }
        let mover = PieceKind::from(self.played.role()).name();
        let names_mover = third.split(|c: char| !c.is_alphabetic()).any(|w| w.trim_end_matches('s') == mover);
        if names_mover || self.played.is_capture() {
            return if san.is_empty() { format!("This {third}.") } else { format!("This move{san} {third}.") };
        }
        let and = if third.contains("which") { "and that" } else { "which" };
        format!("{{You}} {}, {and} {third}.", self.played(Form::Past))
    }
}

/// Whether an idea says why this move and not another. Any move gets out of
/// check, so that is no reason for the better one.
fn gives_reason(i: &MoveIdea) -> bool {
    !i.is_vague() && !matches!(i, MoveIdea::GetOutOfCheck)
}

/// "queen and rook", "rook and two pawns": the pieces a fork hits, after
/// "your".
fn targets_words(targets: &[PieceOn]) -> String {
    let all = piece_names(&targets.iter().map(|t| t.piece).collect::<Vec<_>>());
    all.split(' ').filter(|w| !matches!(*w, "a" | "an")).collect::<Vec<_>>().join(" ")
}

/// What a line comes to for the reader, with even trades left out.
struct Gain {
    /// Who comes out ahead, and by how much in pawns.
    reader_gains: bool,
    pawns: i32,
    /// The pieces the side that comes out ahead takes and gives.
    main: Vec<PieceKind>,
    other: Vec<PieceKind>,
    /// The line starts by trading queens, which the words must say, or "win a
    /// bishop" wouldn't fit "take their queen". A trade further on is left
    /// out: it changes nothing.
    queens_traded: bool,
}

impl Gain {
    /// None when nothing is won or lost, or the line ends the game.
    fn of(s: &LineStory, mine: bool, takes_queen: bool) -> Option<Gain> {
        let value = s.value();
        if value == 0 || s.mated.is_some() {
            return None;
        }
        let Net { won, lost, traded } = Net::of(s);
        let (main, other) = if value > 0 { (won, lost) } else { (lost, won) };
        // A gain with no piece to name (a promotion) is left to the ideas.
        if main.is_empty() {
            return None;
        }
        Some(Gain {
            reader_gains: (value > 0) == mine,
            pawns: value.abs(),
            main,
            other,
            queens_traded: takes_queen && traded.contains(&PieceKind::Queen),
        })
    }

    /// "a rook for a pawn".
    fn pieces(&self) -> String {
        let mut out = piece_names(&self.main);
        if !self.other.is_empty() {
            out.push_str(&format!(" for {}", piece_names(&self.other)));
        }
        if self.queens_traded {
            out.push_str(" once the queens are traded");
        }
        out
    }

    /// A queen for a rook and a knight: naming the queen would sound like
    /// far more than the pawn it comes to.
    fn is_small_swap(&self) -> bool {
        self.pawns == 1 && !self.other.is_empty()
    }

    /// For the move played: "You can win a rook for a pawn."
    fn said(&self) -> String {
        match (self.reader_gains, self.is_small_swap()) {
            (true, true) => "You can come out slightly ahead.".to_owned(),
            (false, true) => "That can leave you slightly behind.".to_owned(),
            (true, false) => format!("You can win {}.", self.pieces()),
            (false, false) => format!("That can cost you {}.", self.pieces()),
        }
    }

    /// [`Gain::said`] after a sentence that already named `named`: nothing
    /// when that sentence took just that piece (`taken`), and "a few moves
    /// later" when it is about a bigger piece than the one named.
    fn after(&self, named: &[PieceKind], taken: bool) -> Option<String> {
        if taken && self.main == named && self.other.is_empty() {
            return None;
        }
        let top = self.main.iter().max_by_key(|&&p| crate::facts::kind_value(p))?;
        if named.contains(top) || self.is_small_swap() {
            return Some(self.said());
        }
        Some(format!("A few moves later {}", lower_first(&self.said())))
    }

    /// For the better move: "That would have won a bishop."
    fn would(&self) -> String {
        match (self.reader_gains, self.is_small_swap()) {
            (true, true) => "That would have left you slightly ahead.".to_owned(),
            (false, true) => "That would have left you slightly behind.".to_owned(),
            (true, false) => format!("That would have won {}.", self.pieces()),
            (false, false) => format!("That would have cost you {}.", self.pieces()),
        }
    }
}

// ---------- reading the answer ----------

/// A model's answer, tidied and read.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AnswerCheck {
    /// The answer as one paragraph, with the model's quotes and line breaks
    /// taken out. Show this, not the raw answer.
    pub text: String,
    /// What it gets wrong about the position: a checkmate, piece or number
    /// the moves don't back, a loss that never happens, a good move called a
    /// mistake, the opponent's move told as the player's.
    pub wrong: Vec<String>,
    /// How it reads: too long, copied from the prompt, notation, citing the
    /// engine.
    pub style: Vec<String>,
    /// What to ask next, in a fresh conversation, when there is a problem:
    /// fewer notes, and what to do differently in plain words. A small model
    /// asked to fix a long answer it can still see mostly repeats it. None
    /// when the answer can be shown.
    pub ask_again: Option<String>,
}

/// Reads a model's answer: [`check_model`], sorted, with what to ask next.
pub fn check_model_answer(r: &ExplainRequest, text: &str) -> AnswerCheck {
    let text = one_paragraph(text);
    let (mut wrong, mut style) = (Vec::new(), Vec::new());
    for p in check_model(r, &text) {
        if is_wrong(&p) { wrong.push(p) } else { style.push(p) }
    }
    let clean = wrong.is_empty() && style.is_empty();
    let ask_again = (!clean).then(|| ask_again(r, &wrong, &style));
    AnswerCheck { text, wrong, style, ask_again }
}

fn is_wrong(problem: &str) -> bool {
    [
        "empty",
        "talks about checkmate",
        "names a ",
        "number not in the facts",
        "calls a good move a mistake",
        "tells their move as the player's",
        "says the player",
    ]
    .iter()
    .any(|p| problem.starts_with(p))
}

fn ask_again(r: &ExplainRequest, wrong: &[String], style: &[String]) -> String {
    let mut few = notes(r);
    // The reason and, for a mistake, the better move.
    if few.len() > 2 {
        few.remove(1);
    }
    let length = if few.len() < 2 { "one or two short sentences" } else { "two short sentences" };
    let mut out = format!("{}\n\n{}", ask(length), few.join("\n"));
    let mut also: Vec<String> = Vec::new();
    for p in wrong.iter().chain(style) {
        let hint = if let Some(piece) = p.strip_prefix("names a ").and_then(|p| p.split(',').next()) {
            format!("Don't mention a {piece}.")
        } else if p.starts_with("talks about checkmate") {
            "Nobody gets checkmated here.".to_owned()
        } else if p.starts_with("calls a good move a mistake") {
            "The move was good, so only say what it does.".to_owned()
        } else if p.starts_with("tells their move as the player's") {
            "The opponent made this move, not the player.".to_owned()
        } else if p.starts_with("chess notation") || p.starts_with("symbol") {
            "Use everyday words for the moves.".to_owned()
        } else {
            continue;
        };
        if !also.contains(&hint) {
            also.push(hint);
        }
    }
    if !also.is_empty() {
        out.push_str(&format!("\n\n{}", also.join(" ")));
    }
    out
}

/// What to show when every answer had a problem: the opening sentences of
/// the first answer that are fine by themselves, so a right answer that ran
/// on isn't lost. None when no answer starts well; show the template then.
pub fn best_of_answers(r: &ExplainRequest, answers: &[String]) -> Option<String> {
    answers.iter().find_map(|a| {
        let text = one_paragraph(a);
        let all = sentences(&text);
        (1..=all.len().min(MAX_SENTENCES)).rev().find_map(|n| {
            let kept = all[..n].concat().trim().to_owned();
            // A few words aren't an explanation.
            let enough = kept.split_whitespace().count() >= 8;
            (enough && check_model(r, &kept).is_empty()).then_some(kept)
        })
    })
}

/// The answer on one line, without quotes around it.
fn one_paragraph(text: &str) -> String {
    let joined = text.split_whitespace().collect::<Vec<_>>().join(" ");
    let bare = joined.trim_matches(['"', '\u{201c}', '\u{201d}']);
    // A quote that opens or closes inside the text stays as it was.
    if bare.contains(['"', '\u{201c}', '\u{201d}']) { joined } else { bare.trim().to_owned() }
}

fn sentences(text: &str) -> Vec<&str> {
    text.split_inclusive(['.', '!', '?']).collect()
}

/// Lowercase words, apostrophes straightened.
fn words_of(text: &str) -> Vec<String> {
    text.to_lowercase()
        .replace('\u{2019}', "'")
        .split(|c: char| !c.is_alphanumeric() && c != '\'')
        .filter(|w| !w.is_empty())
        .map(str::to_owned)
        .collect()
}

/// Everything [`check_plain`] checks and, for a model's answer: that it is
/// two or three sentences, that it is its own words and not the prompt's,
/// that what is won or lost is said once for each line and is something the
/// lines have. The template drafts are the fallback and may run longer.
pub fn check_model(r: &ExplainRequest, text: &str) -> Vec<String> {
    let mut problems = check_plain(r, text);
    if text.trim().is_empty() {
        problems.push("empty answer".into());
    }
    let words_in = text.split_whitespace().count();
    let real = sentences(text).iter().filter(|s| s.chars().filter(|c| c.is_alphabetic()).count() > 2).count();
    if real > MAX_SENTENCES || words_in > MAX_WORDS {
        problems.push(format!("too long: {real} sentences, {words_in} words"));
    }
    problems.extend(copied(r, text));
    // What is won or lost is said once for each line, so it can't
    // contradict itself.
    let claims = sentences(text)
        .iter()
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
    problems.extend(untrue_losses(r, text));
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

/// Words that belong to a prompt or a report, not to someone talking about
/// a move. The first few came back from an earlier, longer prompt.
const REPORT_WORDS: [&str; 13] = [
    "the idea that decides",
    "what decides it",
    "the move played",
    "falls short",
    "how it ends up",
    "after the better move",
    "step by step",
    "the player",
    "the player's",
    "in summary",
    "short sentences",
    "own words",
    "as a coach",
];

/// How many words in a row shared with the instructions count as copied.
const COPIED_RUN: usize = 6;

/// Signs that the answer repeats the prompt or is laid out as a report:
/// headings ("After the better move: ..."), report words, or a run of words
/// from the instructions. The notes may be repeated: they are what to say.
fn copied(r: &ExplainRequest, text: &str) -> Vec<String> {
    let mut out = Vec::new();
    let said = words_of(text);
    let has = |phrase: &str| {
        let want: Vec<&str> = phrase.split(' ').collect();
        said.windows(want.len()).any(|w| w.iter().zip(&want).all(|(a, b)| a == b))
    };
    for phrase in REPORT_WORDS {
        if has(phrase) {
            out.push(format!("copies the prompt: {phrase}"));
        }
    }
    for s in sentences(text) {
        if let Some((head, _)) = s.split_once(':')
            && head.split_whitespace().count() <= 5
        {
            out.push(format!("laid out with a heading: {}", head.trim()));
        }
    }
    let given = words_of(&format!("{} {}", instructions(r), ask("two or three short sentences")));
    if given.windows(COPIED_RUN).any(|run| said.windows(COPIED_RUN).any(|w| w == run)) {
        out.push("copies the prompt: a line of the instructions".into());
    }
    out
}

/// "costing you a rook" when no line takes a rook from the player, and the
/// same for a piece they are said to win. Only plain claims with the piece
/// right after them count, and any line that takes such a piece allows it.
fn untrue_losses(r: &ExplainRequest, text: &str) -> Vec<String> {
    let Some((lost, won)) = taken_in_lines(r) else { return Vec::new() };
    let mut out = Vec::new();
    for s in sentences(text) {
        let w = words_of(s);
        // "without losing your rook", "so you don't lose it".
        if w.iter().any(|w| w.ends_with("n't") || matches!(w.as_str(), "not" | "without" | "never" | "instead" | "avoid" | "avoids" | "before" | "nothing")) {
            continue;
        }
        for i in 0..w.len() {
            let at = |k: usize| w.get(i + k).map(String::as_str).unwrap_or("");
            let (taken, verb, after) = match (at(0), at(1)) {
                ("cost" | "costs" | "costing", "you") => (&lost, "loses", 2),
                ("you", "lose" | "lost") => (&lost, "loses", 2),
                ("you", "win" | "won") => (&won, "wins", 2),
                ("wins" | "winning", "you") => (&won, "wins", 2),
                _ => continue,
            };
            let piece = (after..after + 2).find_map(|k| {
                [PieceKind::Knight, PieceKind::Bishop, PieceKind::Rook, PieceKind::Queen]
                    .into_iter()
                    .find(|p| p.name() == at(k))
            });
            if let Some(p) = piece.filter(|p| !taken.contains(p)) {
                out.push(format!("says the player {verb} a {}, which no line has", p.name()));
            }
        }
    }
    out
}

/// The pieces the reader loses and wins anywhere in the lines and facts.
fn taken_in_lines(r: &ExplainRequest) -> Option<(Vec<PieceKind>, Vec<PieceKind>)> {
    let (start, reader) = plain_context(r)?;
    let (mut lost, mut won) = (Vec::new(), Vec::new());
    let mut played = vec![r.played.uci.clone()];
    played.extend(r.refutation.iter().cloned());
    let mut lines = vec![played, r.best_line.clone(), best_shown_line(r)];
    lines.extend(r.candidates.iter().map(|c| c.line.clone()));
    lines.extend(r.played_story.iter().map(|s| s.uci.clone()));
    for line in lines {
        let mut pos = start.clone();
        for mv in &line {
            let Some(m) = words::parse_any(&pos, mv) else { break };
            if let Some(c) = m.capture() {
                if pos.turn() == reader { won.push(c.into()) } else { lost.push(c.into()) }
            }
            pos.play_unchecked(m);
        }
    }
    // A fork threatens pieces that the line may let go in another way.
    let mover_is_reader = Voice::of(r).mine;
    for f in &r.facts {
        match f {
            Fact::AllowsFork { targets, .. } | Fact::MissedFork { targets, .. } => {
                let theirs = matches!(f, Fact::MissedFork { .. });
                let side = if theirs == mover_is_reader { &mut won } else { &mut lost };
                side.extend(targets.iter().map(|t| t.piece));
            }
            Fact::HangingPiece { piece, .. } => {
                if mover_is_reader { lost.push(piece.piece) } else { won.push(piece.piece) }
            }
            _ => {}
        }
    }
    Some((lost, won))
}

#[cfg(test)]
mod tests {
    use super::super::tests::{allowed_mate, judged, queen_trade_moment, threw_away_win};
    use super::*;
    use crate::engine::Score;
    use crate::review::analysis;

    /// What the phone showed for a rook given away for a pawn, told to the
    /// other player (Dec 25). The headings, the opening and the move lists
    /// all came from the prompt it was given then.
    const PHONE: &str = "The idea that decides it is to take back your pawn, so they can\u{2019}t get it for free. \
        That move lets them grab your pawn with their rook, and now your rook can\u{2019}t take theirs because nothing \
        is protecting it. You step in to take back with your rook, stopping the threat.\n\n\
        After the move played: they take your pawn with their rook. you take back with your rook. they move their \
        bishop. you move your rook. they take your queen with their queen. you take back with your rook. How it ends \
        up: they lose a rook for a pawn, after trading queens.\n\n\
        After the better move: they move their rook. you move your bishop. they move their bishop. you move your \
        queen. they move their bishop. you move your queen. How it ends up: you keep your queen safe and gain control \
        of the open file. The move played falls short because it lets them build a strong attack with no protection \
        for their rook, costing you a rook. The better move puts their rook on an open file, with no pawns in its way, \
        keeping your pieces stronger. Their rook moves where your rook can take it. Nothing protects it.";

    /// A position like the one on the phone: Black's rook takes a pawn that
    /// White's rook guards, and the reader has White.
    fn rook_for_a_pawn() -> ExplainRequest {
        let j = judged(
            "[FEN \"r1bqr1k1/pp3ppp/2p5/8/4P3/2P5/PP3PPP/R1BQR1K1 b - - 0 15\"]\n\n15... Rxe4 *",
            0,
            analysis(vec![(Score::Cp(-20), vec!["c8e6", "d1d8", "a8d8", "c1e3", "b7b6", "f2f3"])]),
            analysis(vec![(Score::Cp(850), vec!["e1e4", "c8f5", "e4e1", "d8d1", "e1d1", "h7h6"])]),
        );
        assert_eq!(j.miss, Some(MissKind::HungPiece));
        ExplainRequest::from_judgement(&j, Some(750)).for_player(Some(Side::White))
    }

    /// The notes on one line, as a model that copies them would answer, and
    /// checked as its answer would be.
    fn said(r: &ExplainRequest) -> String {
        let text = notes(r).join(" ");
        let check = check_model_answer(r, &text);
        assert_eq!(check.ask_again, None, "{text}: {check:?}");
        assert_eq!(check.text, text);
        assert!(!text.contains(['{', '}']), "{text}");
        text
    }

    #[test]
    fn the_phones_answer_is_never_shown() {
        let r = rook_for_a_pawn();
        let check = check_model_answer(&r, PHONE);
        assert!(check.style.iter().any(|p| p.starts_with("too long")), "{check:?}");
        assert!(check.style.iter().any(|p| p.contains("the idea that decides")), "{check:?}");
        assert!(check.style.iter().any(|p| p.contains("heading: After the move played")), "{check:?}");
        // It says who loses the rook both ways; the player never does.
        assert!(check.wrong.iter().any(|p| p == "says the player loses a rook, which no line has"), "{check:?}");
        let again = check.ask_again.unwrap();
        assert!(again.contains("two short sentences"), "{again}");
        // Not even its opening can be saved.
        assert_eq!(best_of_answers(&r, &[PHONE.to_owned()]), None);
    }

    #[test]
    fn a_rook_given_away_is_told_in_three_plain_sentences() {
        let r = rook_for_a_pawn();
        assert_eq!(
            said(&r),
            "They took your pawn with their rook, but your rook can take that rook and nothing protects it. \
             You can win a rook for a pawn. \
             They'd have done better to put pressure on your pawn on a2 with their bishop."
        );
        let mp = model_prompt(&r);
        assert!(mp.prompt.starts_with("Tell the player this, in two or three short sentences of your own.\n\nThey took"), "{}", mp.prompt);
        // The same moment, told to the player who gave the rook away.
        let mine = said(&r.clone().for_player(Some(Side::Black)));
        assert!(mine.starts_with("You took their pawn with your rook, but their rook can take that rook"), "{mine}");
        assert!(mine.contains("That can cost you a rook for a pawn."), "{mine}");
    }

    #[test]
    fn the_prompt_is_short_and_has_nothing_to_copy() {
        for r in [rook_for_a_pawn(), queen_trade_moment(), ExplainRequest::from_judgement(&allowed_mate(), Some(750))] {
            let mp = model_prompt(&r);
            let all = format!("{}\n{}", mp.instructions, mp.prompt);
            assert!(all.split_whitespace().count() < 170, "{all}");
            // No headings, numbered moves or bullets.
            assert!(!mp.prompt.contains(':'), "{}", mp.prompt);
            assert!(!mp.prompt.lines().any(|l| l.starts_with(['-', '1'])), "{}", mp.prompt);
            // No examples: they came back as if they were about the move.
            assert!(!mp.instructions.contains("for example") && !mp.instructions.contains("like \""), "{}", mp.instructions);
            assert!(!mp.instructions.to_lowercase().contains("engine"), "{}", mp.instructions);
            // The draft is only the fallback.
            assert_eq!(mp.draft, TemplateExplainer.explain(&r).unwrap());
            assert!(!mp.prompt.contains(&mp.draft.text), "{}", mp.prompt);
        }
    }

    #[test]
    fn copying_the_instructions_is_caught_but_the_notes_may_be_repeated() {
        let r = rook_for_a_pawn();
        let mp = model_prompt(&r);
        for bad in [
            mp.instructions.as_str(),
            "Tell the player this, in two or three short sentences.",
            "Better move: their bishop puts pressure on your pawn.",
            "The move played gives you a rook for a pawn.",
        ] {
            let c = check_model_answer(&r, bad);
            assert!(c.style.iter().any(|p| p.starts_with("copies") || p.starts_with("laid out")), "{bad}: {c:?}");
        }
        said(&r);
    }

    #[test]
    fn a_model_may_word_it_its_own_way() {
        let r = rook_for_a_pawn();
        for good in [
            "Their rook grabbed your pawn, but your own rook was guarding it, so you can just take the rook. You're giving up a pawn and getting a whole rook!",
            "\"That rook is free! It took your pawn on e4, and your rook takes it right back.\"",
            "They gave you a rook for just a pawn.\nTake it with your rook, since nothing protects it.",
            "Your rook can take theirs, and you don't lose your rook, because nothing protects e4.",
        ] {
            let c = check_model_answer(&r, good);
            assert_eq!(c.ask_again, None, "{good}: {c:?}");
            assert!(!c.text.contains(['"', '\n']), "{}", c.text);
        }
    }

    #[test]
    fn asking_again_says_less_and_names_the_problem_plainly() {
        let r = rook_for_a_pawn();
        let c = check_model_answer(&r, "Your knight takes the rook, up a piece, so Nxe4 is strong.");
        assert_eq!((c.wrong.len(), c.style.len()), (1, 1), "{c:?}");
        let again = c.ask_again.unwrap();
        assert!(again.len() < model_prompt(&r).prompt.len() + 60, "{again}");
        assert!(again.contains("They took your pawn with their rook"), "{again}");
        assert!(again.contains("They'd have done better"), "{again}");
        assert!(!again.contains("You can win a rook for a pawn"), "{again}");
        assert!(again.ends_with("Don't mention a knight. Use everyday words for the moves."), "{again}");
        // The checker's own words stay out of it.
        assert!(!again.contains("no line") && !again.contains("facts"), "{again}");
        // The opponent's move told as the player's.
        let c = check_model_answer(&r, "You made a big mistake by taking the pawn with the rook.");
        assert!(c.ask_again.unwrap().contains("The opponent made this move, not the player."));
        let c = check_model_answer(&queen_trade_moment(), "You missed a checkmate.");
        assert!(c.ask_again.unwrap().ends_with("Nobody gets checkmated here."));
        // An empty answer is asked for again too.
        assert!(check_model_answer(&r, " \n").ask_again.is_some());
    }

    #[test]
    fn a_right_answer_that_runs_on_keeps_its_opening() {
        let r = rook_for_a_pawn();
        let opening = "Their rook took your pawn, but your rook can take it back for free. You win a rook for a pawn.";
        let long = format!("{opening} After the better move: they move their bishop. you trade queens. they take back.");
        assert!(check_model_answer(&r, &long).ask_again.is_some());
        assert_eq!(best_of_answers(&r, &[PHONE.to_owned(), long]).as_deref(), Some(opening));
        // A word or two isn't an explanation.
        assert_eq!(best_of_answers(&r, &["Big mistake. Their knight is lost.".to_owned()]), None);
        assert_eq!(best_of_answers(&r, &[]), None);
    }

    #[test]
    fn a_won_game_let_go_says_what_was_guarded_and_how_the_draw_comes() {
        let r = ExplainRequest::from_judgement(&threw_away_win(), Some(750));
        let text = said(&r);
        assert!(text.starts_with("Your queen was guarding your pawn on g2, and once it moves they can take your pawn with their rook."), "{text}");
        assert!(text.contains("They can keep giving check forever, so a game you were winning ends in a draw."), "{text}");
        assert!(text.ends_with("would have kept your queen guarding your pawn on g2."), "{text}");
    }

    #[test]
    fn a_missed_win_names_the_move_and_what_it_wins() {
        let r = queen_trade_moment();
        assert_eq!(
            said(&r),
            "You had the chance to take their queen with your pawn. \
             That would have won a bishop once the queens are traded. \
             Moving your knight to f3 instead wins nothing."
        );
        // For players who read notation, the moves by name as well.
        let mut read = r.clone();
        read.notation = true;
        let text = said(&read);
        assert!(text.contains("with your pawn (gxh4)."), "{text}");
        assert!(model_prompt(&read).instructions.contains("reads chess notation"));
    }

    #[test]
    fn an_allowed_checkmate_names_their_move() {
        let r = ExplainRequest::from_judgement(&allowed_mate(), Some(700)).for_player(Some(Side::Black));
        assert_eq!(
            said(&r),
            "Now they can take your pawn with their queen, and that's checkmate. \
             You'd have done better to push your pawn to g6, which stops their checkmate threat."
        );
        let theirs = said(&r.for_player(Some(Side::White)));
        assert!(theirs.starts_with("Now you can take their pawn with your queen, and that's checkmate."), "{theirs}");
        assert!(theirs.contains("They'd have done better to push their pawn"), "{theirs}");
    }

    #[test]
    fn a_quiet_better_move_is_the_reason() {
        let j = judged(
            "[FEN \"6k1/p4p1p/3b4/2pB4/P1Pp1P2/6P1/r6P/3R2K1 w - - 1 26\"]\n\n26. Bc6 *",
            0,
            analysis(vec![(Score::Cp(10), vec!["d1b1", "d4d3", "b1b7", "a2a1", "g1f2", "d3d2"])]),
            analysis(vec![(Score::Cp(130), vec!["d6c7", "h2h4", "c7a5", "h4h5", "h7h6"])]),
        );
        let text = said(&ExplainRequest::from_judgement(&j, Some(750)));
        assert!(text.contains("You'd have done better to put your rook on an open file, with no pawns in its way."), "{text}");
    }

    #[test]
    fn a_good_move_is_told_as_good_with_no_other_move() {
        // 3. Bc4, when d4 was about as good.
        let j = judged(
            "1. e4 e5 2. Nf3 Nc6 3. Bc4 *",
            4,
            analysis(vec![(Score::Cp(40), vec!["d2d4", "e5d4", "f3d4"]), (Score::Cp(35), vec!["f1c4", "f8c5"])]),
            analysis(vec![(Score::Cp(-35), vec!["f8c5", "c2c3"])]),
        );
        let r = ExplainRequest::from_judgement(&j, Some(700)).for_player(Some(Side::Black));
        assert_eq!(said(&r), "This brings their bishop into the game. The game stays about equal.");
        assert_eq!(said(&r.for_player(Some(Side::White))), "This brings your bishop into the game. The game stays about equal.");

        // Taking back is not winning a pawn.
        let j = judged(
            "1. e4 d5 2. exd5 Qxd5 *",
            3,
            analysis(vec![(Score::Cp(0), vec!["d8d5", "b1c3"])]),
            analysis(vec![(Score::Cp(0), vec!["b1c3", "d5a5"])]),
        );
        let text = said(&ExplainRequest::from_judgement(&j, None));
        assert!(text.starts_with("This takes back their pawn."), "{text}");
        // A pawn given up for something.
        let j = judged(
            "1. e4 e5 2. f4 *",
            2,
            analysis(vec![(Score::Cp(25), vec!["g1f3", "b8c6", "d2d4", "e5d4", "f3d4", "g8f6"])]),
            analysis(vec![(Score::Cp(62), vec!["e5f4", "g1f3", "g7g5", "d2d4", "d7d6", "b1c3"])]),
        );
        let text = said(&ExplainRequest::from_judgement(&j, Some(750)));
        assert!(text.contains("it's worth it: your pawns hold the middle"), "{text}");
    }

    #[test]
    fn what_is_won_or_lost_is_said_once_for_each_line() {
        let r = queen_trade_moment();
        let long = "You move your knight, which means you lose your queen and end up behind. \
            The better move was to take their queen with your pawn, which means you win their queen for now. \
            In the end you win a bishop and lose a queen, but it is balanced.";
        let problems = check_model(&r, long);
        assert!(problems.iter().any(|p| p.starts_with("says what is won or lost")), "{problems:?}");
        let short = "Taking their queen with your pawn first wins a bishop once the queens come off. \
            Your knight move lets them save their queen, so nothing is won.";
        assert!(check_model(&r, short).is_empty(), "{:?}", check_model(&r, short));
    }
}
