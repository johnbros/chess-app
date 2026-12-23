//! Patterns across many games: the numbers that decide which lessons to
//! suggest first.
//!
//! The product doc says personal stats only order suggestions, they never
//! replace the full curriculum. So everything here is plain counting over
//! reviewed games: how the openings go (pieces out, castling, early queen
//! trips, material after move 15), which move decided each game, what kinds of
//! misses happen in which phase, how endgames start (material up, even or
//! down) and how quickly won positions get finished.

use serde::{Deserialize, Serialize};
use shakmaty::{Chess, Color, Position, Role, Square};

use crate::facts::{Phase, material, phase};
use crate::game::{Game, Side};
use crate::review::{GameReview, MissKind, Verdict};

/// How the opening went for one side, from the moves alone (no engine).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct OpeningHabits {
    /// Knights and bishops moved off their starting squares within the
    /// side's first 10 moves (0 to 4).
    pub minor_pieces_developed: u8,
    /// Move number the side castled on, if it castled at all.
    pub castled_on: Option<u32>,
    /// Queen moves among the side's first 10 moves.
    pub queen_moves: u8,
    /// Pawn moves among the side's first 10 moves.
    pub pawn_moves: u8,
    /// Material balance in pawns from this side's view after move 15, if the
    /// game got that far. Negative means down material.
    pub material_after_15: Option<i32>,
    /// The side played all of its first 10 moves. Development and castling
    /// only say something about games that got that far.
    pub complete: bool,
}

/// How many of a side's first moves count as "the opening" for habits.
pub const OPENING_MOVES: u32 = 10;
/// The move after which the material balance is read.
pub const MATERIAL_CHECK_MOVE: u32 = 15;

/// Opening habits for `side`. Only meaningful from the normal starting
/// position, so games that start from a set-up position give `None`.
pub fn opening_habits(game: &Game, side: Side) -> Option<OpeningHabits> {
    if game.start != Chess::default() {
        return None;
    }
    let color = Color::from(side);
    let homes: [Square; 4] = match color {
        Color::White => [Square::B1, Square::G1, Square::C1, Square::F1],
        Color::Black => [Square::B8, Square::G8, Square::C8, Square::F8],
    };
    let mut developed = [false; 4];
    let mut habits = OpeningHabits {
        minor_pieces_developed: 0,
        castled_on: None,
        queen_moves: 0,
        pawn_moves: 0,
        material_after_15: None,
        complete: false,
    };
    let mut material_read = false;
    for ply in game.plies() {
        let number = ply.move_number();
        // Read material once both sides have played move 15.
        if !material_read && number > MATERIAL_CHECK_MOVE {
            habits.material_after_15 = Some(material_balance(&ply.before, color));
            material_read = true;
        }
        if ply.mover() != color {
            continue;
        }
        if ply.mv.is_castle() && habits.castled_on.is_none() {
            habits.castled_on = Some(number);
        }
        if number >= OPENING_MOVES {
            habits.complete = true;
        }
        if number > OPENING_MOVES {
            continue;
        }
        match ply.mv.role() {
            Role::Queen => habits.queen_moves += 1,
            Role::Pawn => habits.pawn_moves += 1,
            Role::Knight | Role::Bishop => {
                if let Some(i) = ply.mv.from().and_then(|from| homes.iter().position(|&h| h == from)) {
                    developed[i] = true;
                }
            }
            _ => {}
        }
    }
    habits.minor_pieces_developed = developed.iter().filter(|&&d| d).count() as u8;
    Some(habits)
}

/// Material in pawns (P=1, N=B=3, R=5, Q=9) for `color` minus the opponent's.
pub fn material_balance(pos: &Chess, color: Color) -> i32 {
    material(pos, color) - material(pos, !color)
}

/// How a game ended, from the reviewed side's point of view.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Outcome {
    Win,
    Loss,
    Draw,
    /// No result header and no clear final evaluation.
    Unknown,
}

/// The move after which the winner was clearly better for the rest of the game.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct DecisiveMoment {
    /// Index into the game's moves.
    pub ply: usize,
    /// "23... Qd7".
    pub label: String,
    pub move_number: u32,
    /// Who played the move. Usually the loser's error, sometimes the winner's
    /// strong move.
    pub mover: Side,
    pub verdict: Verdict,
    pub miss: Option<MissKind>,
    pub phase: Phase,
    /// Winner's chances (0 to 1) before and after the move.
    pub winner_chance_before: f32,
    pub winner_chance_after: f32,
}

/// Winning chance the winner keeps from the decisive move to the end.
pub const DECIDED_AT: f64 = 0.70;
/// Winning chance that counts as "won position" for conversion.
pub const WON_AT: f64 = 0.90;

/// The endgame as it started.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct EndgameStart {
    pub move_number: u32,
    /// Material balance in pawns from the reviewed side's view.
    pub material: i32,
    /// Reviewed side's winning chance when the endgame started.
    pub chance: f32,
}

/// How a won position was finished. Only for games the reviewed side won.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Conversion {
    /// First move number at which the position was clearly won (and stayed won).
    pub won_from_move: u32,
    /// The side's own moves from then to the end of the game.
    pub moves_to_finish: u32,
    pub ended_in_mate: bool,
    /// The first time the engine saw a forced mate for the side (before the
    /// final move): the move number and how many moves the mate needed.
    pub first_mate: Option<(u32, u32)>,
    /// Moves the side actually took from that point to checkmate.
    pub mate_moves_taken: Option<u32>,
}

impl Conversion {
    /// Moves spent beyond the fastest mate the engine saw.
    pub fn extra_mate_moves(&self) -> Option<u32> {
        let (_, fastest) = self.first_mate?;
        Some(self.mate_moves_taken?.saturating_sub(fastest))
    }
}

/// Everything the report takes from one reviewed game, for one side.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct GameInsights {
    pub side: Side,
    pub white: Option<String>,
    pub black: Option<String>,
    pub date: Option<String>,
    pub outcome: Outcome,
    pub moves: usize,
    pub accuracy: f32,
    pub opening: Option<OpeningHabits>,
    pub decisive: Option<DecisiveMoment>,
    /// The side's own errors (inaccuracies and worse): kind, phase, verdict.
    pub misses: Vec<(MissKind, Phase, Verdict)>,
    pub endgame: Option<EndgameStart>,
    pub conversion: Option<Conversion>,
    /// The side had a won position in hand (at least [`WON_AT`] after one of
    /// its own moves), whatever happened next.
    #[serde(default)]
    pub had_win: bool,
}

/// Pull the report's facts for `side` out of one game and its review.
pub fn game_insights(game: &Game, review: &GameReview, side: Side) -> GameInsights {
    let color = Color::from(side);
    let positions = game.positions();
    let white_chance: Vec<f64> = review.evals_white.iter().map(|s| s.win_chance()).collect();
    let chance_for = |winner: Side, i: usize| match winner {
        Side::White => white_chance[i],
        Side::Black => 1.0 - white_chance[i],
    };

    let winner = winner_of(review);
    let outcome = match winner {
        Some(Ok(w)) if w == side => Outcome::Win,
        Some(Ok(_)) => Outcome::Loss,
        Some(Err(())) => Outcome::Draw,
        None => Outcome::Unknown,
    };

    // The decisive move: the last time the winner's chance was below the
    // threshold, the move right after it.
    let decisive = match winner {
        Some(Ok(w)) if !white_chance.is_empty() => {
            let last_below = (0..white_chance.len()).rev().find(|&i| chance_for(w, i) < DECIDED_AT);
            // If the winner was never below the line (a set-up position), there's no single move.
            last_below.and_then(|i| {
                let m = review.moves.get(i)?;
                Some(DecisiveMoment {
                    ply: i,
                    label: m.label(),
                    move_number: m.move_number,
                    mover: m.mover,
                    verdict: m.verdict,
                    miss: m.miss,
                    phase: m.phase,
                    winner_chance_before: chance_for(w, i) as f32,
                    winner_chance_after: chance_for(w, i + 1) as f32,
                })
            })
        }
        _ => None,
    };

    let misses = review
        .moves
        .iter()
        .filter(|m| m.mover == side && m.verdict.is_error())
        .map(|m| (m.miss.unwrap_or(MissKind::Positional), m.phase, m.verdict))
        .collect();

    let endgame = positions.iter().enumerate().find(|(_, p)| phase(p) == Phase::Endgame).map(|(i, p)| EndgameStart {
        move_number: p.fullmoves().get(),
        material: material_balance(p, color),
        chance: white_chance.get(i).map_or(0.5, |_| chance_for(side, i)) as f32,
    });

    let conversion = (outcome == Outcome::Win && !white_chance.is_empty()).then(|| {
        let last = white_chance.len() - 1;
        let won_from = (0..=last).rev().find(|&i| chance_for(side, i) < WON_AT).map_or(0, |i| i + 1).min(last);
        let own_moves = |from: usize| positions[from..last].iter().filter(|p| p.turn() == color).count() as u32;
        let ended_in_mate = positions[last].is_checkmate();
        // Ignore the final position, whose #1 only marks the finished mate.
        let first_mate = (0..last).find_map(|i| {
            let s = review.evals_white[i];
            let s = if side == Side::White { s } else { s.flip() };
            match s {
                crate::engine::Score::Mate(n) if n > 0 => Some((i, n as u32)),
                _ => None,
            }
        });
        Conversion {
            won_from_move: positions[won_from].fullmoves().get(),
            moves_to_finish: own_moves(won_from),
            ended_in_mate,
            first_mate: first_mate.map(|(i, n)| (positions[i].fullmoves().get(), n)),
            mate_moves_taken: first_mate.filter(|_| ended_in_mate).map(|(i, _)| own_moves(i)),
        }
    });

    let had_win = review
        .moves
        .iter()
        .any(|m| m.mover == side && white_chance.len() > m.ply + 1 && chance_for(side, m.ply + 1) >= WON_AT);

    GameInsights {
        side,
        white: review.headers.white.clone(),
        black: review.headers.black.clone(),
        date: review.headers.date.clone(),
        outcome,
        moves: review.moves.len(),
        accuracy: review.summary(side).accuracy,
        opening: opening_habits(game, side),
        decisive,
        misses,
        endgame,
        conversion,
        had_win,
    }
}

/// Who won: `Ok(side)`, `Err(())` for a draw, `None` when unknown. Uses the
/// result header, or a decisive final evaluation when there is none.
fn winner_of(review: &GameReview) -> Option<Result<Side, ()>> {
    match review.headers.result.as_deref() {
        Some("1-0") => return Some(Ok(Side::White)),
        Some("0-1") => return Some(Ok(Side::Black)),
        Some("1/2-1/2") => return Some(Err(())),
        _ => {}
    }
    let last = review.evals_white.last()?.win_chance();
    if last >= 0.95 {
        Some(Ok(Side::White))
    } else if last <= 0.05 {
        Some(Ok(Side::Black))
    } else {
        None
    }
}

/// Lesson areas the report can point to first.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Focus {
    /// Before each move, check what the opponent can do back.
    BlunderCheck,
    /// Develop, castle, don't give away pawns in the first moves.
    OpeningPrinciples,
    /// Spot your own tactics: forks, free material, mates.
    Tactics,
    /// Finish won positions faster.
    Converting,
    /// Endgames that start level or worse.
    Endgames,
}

impl Focus {
    pub fn name(self) -> &'static str {
        match self {
            Focus::BlunderCheck => "blunder check",
            Focus::OpeningPrinciples => "opening principles",
            Focus::Tactics => "spotting your own tactics",
            Focus::Converting => "finishing won games",
            Focus::Endgames => "endgames",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct MissTally {
    pub kind: MissKind,
    pub opening: usize,
    pub middlegame: usize,
    pub endgame: usize,
    pub blunders: usize,
}

impl MissTally {
    pub fn total(&self) -> usize {
        self.opening + self.middlegame + self.endgame
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct OpeningSummary {
    pub games: usize,
    /// Games where the player made all of their first 10 moves; development,
    /// castling and queen moves are averaged over these only.
    pub full_games: usize,
    pub avg_minor_pieces_developed: f32,
    /// Share of games castled by move 10.
    pub castled_by_10: f32,
    pub avg_queen_moves: f32,
    /// Games that reached move 16, which the material numbers cover.
    pub games_past_15: usize,
    pub avg_material_after_15: f32,
    /// Games already down 2 or more pawns' worth after move 15.
    pub down_after_15: usize,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct DecidedSummary {
    pub games: usize,
    pub avg_move: f32,
    /// Games decided by one of the player's own errors.
    pub by_own_error: usize,
    pub in_opening: usize,
    pub in_middlegame: usize,
    pub in_endgame: usize,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct EndgameBucket {
    pub games: usize,
    pub wins: usize,
    pub draws: usize,
    pub losses: usize,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct EndgameSummary {
    /// Up 2 or more pawns' worth going in.
    pub up: EndgameBucket,
    pub even: EndgameBucket,
    pub down: EndgameBucket,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ConversionSummary {
    pub wins: usize,
    pub avg_moves_to_finish: f32,
    /// Wins that ended in mate after the engine saw a forced mate.
    pub mates_measured: usize,
    pub avg_extra_mate_moves: f32,
}

/// The report over many games for one player.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PlayerReport {
    pub player: Option<String>,
    pub games: usize,
    pub wins: usize,
    pub draws: usize,
    pub losses: usize,
    pub accuracy: f32,
    /// Misses by kind, most frequent first.
    pub misses: Vec<MissTally>,
    pub opening: OpeningSummary,
    pub decided: DecidedSummary,
    pub endgames: EndgameSummary,
    pub conversion: ConversionSummary,
    /// Areas to suggest first, most pressing first. An ordering hint only.
    pub focus: Vec<Focus>,
    pub per_game: Vec<GameInsights>,
}

/// Material lead (in pawns) that counts as "up" going into an endgame.
pub const UP_MATERIAL: i32 = 2;

pub fn player_report(player: Option<String>, games: Vec<GameInsights>) -> PlayerReport {
    let n = games.len();
    let count = |o: Outcome| games.iter().filter(|g| g.outcome == o).count();
    let mean = |v: &[f32]| {
        if v.is_empty() { 0.0 } else { v.iter().sum::<f32>() / v.len() as f32 }
    };

    let mut misses: Vec<MissTally> = Vec::new();
    for g in &games {
        for &(kind, phase, verdict) in &g.misses {
            let i = match misses.iter().position(|t| t.kind == kind) {
                Some(i) => i,
                None => {
                    misses.push(MissTally { kind, opening: 0, middlegame: 0, endgame: 0, blunders: 0 });
                    misses.len() - 1
                }
            };
            let t = &mut misses[i];
            match phase {
                Phase::Opening => t.opening += 1,
                Phase::Middlegame => t.middlegame += 1,
                Phase::Endgame => t.endgame += 1,
            }
            if verdict == Verdict::Blunder {
                t.blunders += 1;
            }
        }
    }
    misses.sort_by(|a, b| b.total().cmp(&a.total()).then(b.blunders.cmp(&a.blunders)));

    let openings: Vec<&OpeningHabits> = games.iter().filter_map(|g| g.opening.as_ref()).collect();
    let material: Vec<i32> = openings.iter().filter_map(|o| o.material_after_15).collect();
    let full: Vec<&&OpeningHabits> = openings.iter().filter(|o| o.complete).collect();
    let opening = OpeningSummary {
        games: openings.len(),
        full_games: full.len(),
        avg_minor_pieces_developed: mean(&full.iter().map(|o| f32::from(o.minor_pieces_developed)).collect::<Vec<_>>()),
        castled_by_10: if full.is_empty() {
            0.0
        } else {
            full.iter().filter(|o| o.castled_on.is_some_and(|m| m <= OPENING_MOVES)).count() as f32 / full.len() as f32
        },
        avg_queen_moves: mean(&full.iter().map(|o| f32::from(o.queen_moves)).collect::<Vec<_>>()),
        games_past_15: material.len(),
        avg_material_after_15: mean(&material.iter().map(|&m| m as f32).collect::<Vec<_>>()),
        down_after_15: material.iter().filter(|&&m| m <= -UP_MATERIAL).count(),
    };

    let decisive: Vec<(&GameInsights, &DecisiveMoment)> =
        games.iter().filter_map(|g| g.decisive.as_ref().map(|d| (g, d))).collect();
    let phase_count = |p: Phase| decisive.iter().filter(|(_, d)| d.phase == p).count();
    let decided = DecidedSummary {
        games: decisive.len(),
        avg_move: mean(&decisive.iter().map(|(_, d)| d.move_number as f32).collect::<Vec<_>>()),
        by_own_error: decisive.iter().filter(|(g, d)| d.mover == g.side && d.verdict.is_error()).count(),
        in_opening: phase_count(Phase::Opening),
        in_middlegame: phase_count(Phase::Middlegame),
        in_endgame: phase_count(Phase::Endgame),
    };

    let mut endgames = EndgameSummary::default();
    for g in &games {
        let Some(e) = &g.endgame else { continue };
        let bucket = if e.material >= UP_MATERIAL {
            &mut endgames.up
        } else if e.material <= -UP_MATERIAL {
            &mut endgames.down
        } else {
            &mut endgames.even
        };
        bucket.games += 1;
        match g.outcome {
            Outcome::Win => bucket.wins += 1,
            Outcome::Draw => bucket.draws += 1,
            Outcome::Loss => bucket.losses += 1,
            Outcome::Unknown => {}
        }
    }

    let conversions: Vec<&Conversion> = games.iter().filter_map(|g| g.conversion.as_ref()).collect();
    let extras: Vec<f32> = conversions.iter().filter_map(|c| c.extra_mate_moves()).map(|e| e as f32).collect();
    let conversion = ConversionSummary {
        wins: conversions.len(),
        avg_moves_to_finish: mean(&conversions.iter().map(|c| c.moves_to_finish as f32).collect::<Vec<_>>()),
        mates_measured: extras.len(),
        avg_extra_mate_moves: mean(&extras),
    };

    let focus = suggest_focus(&misses, &opening, &endgames, &conversion, n);

    PlayerReport {
        player,
        games: n,
        wins: count(Outcome::Win),
        draws: count(Outcome::Draw),
        losses: count(Outcome::Loss),
        accuracy: mean(&games.iter().map(|g| g.accuracy).collect::<Vec<_>>()),
        misses,
        opening,
        decided,
        endgames,
        conversion,
        focus,
        per_game: games,
    }
}

/// Order the lesson areas by how often each shows up as a problem. Every
/// area is always listed; the order is the suggestion.
fn suggest_focus(
    misses: &[MissTally],
    opening: &OpeningSummary,
    endgames: &EndgameSummary,
    conversion: &ConversionSummary,
    games: usize,
) -> Vec<Focus> {
    let games = games.max(1) as f32;
    let tally = |kinds: &[MissKind]| -> f32 {
        misses.iter().filter(|t| kinds.contains(&t.kind)).map(|t| t.total() as f32 + t.blunders as f32).sum::<f32>()
            / games
    };
    let opening_errors: f32 = misses.iter().map(|t| t.opening as f32).sum::<f32>() / games;
    let habits = if opening.full_games == 0 {
        0.0
    } else {
        (4.0 - opening.avg_minor_pieces_developed) * 0.5 + (1.0 - opening.castled_by_10)
    };
    let down =
        if opening.games_past_15 == 0 { 0.0 } else { opening.down_after_15 as f32 / opening.games_past_15 as f32 };
    let opening_score = habits + down + opening_errors * 0.5;
    let converting = if conversion.mates_measured == 0 { 0.0 } else { conversion.avg_extra_mate_moves / 3.0 };
    let shaky = endgames.even.losses + endgames.up.losses + endgames.up.draws;
    let mut scored = [
        (
            Focus::BlunderCheck,
            tally(&[MissKind::HungPiece, MissKind::IgnoredThreat, MissKind::AllowedTactic, MissKind::AllowedMate]),
        ),
        (Focus::OpeningPrinciples, opening_score),
        (Focus::Tactics, tally(&[MissKind::MissedTactic, MissKind::MissedMate])),
        (Focus::Converting, converting),
        (Focus::Endgames, shaky as f32 / games),
    ];
    // Stable sort keeps the order above for ties.
    scored.sort_by(|a, b| b.1.partial_cmp(&a.1).unwrap_or(std::cmp::Ordering::Equal));
    scored.into_iter().map(|(f, _)| f).collect()
}

// ---------- what keeps costing the player, in plain words ----------

/// A pattern across the player's games worth telling them about.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FindingKind {
    /// Pieces left where they could be taken.
    LeftPieces,
    /// A piece was already attacked and the move did nothing about it.
    MissedThreats,
    /// Forks and other tricks allowed.
    Tricks,
    /// A checkmate that could have been stopped.
    GotMated,
    /// A chance to win material passed by.
    MissedWins,
    /// A checkmate passed by.
    MissedMates,
    /// Won positions that weren't won in the end.
    LostWins,
    /// Won games that took much longer to finish than they needed.
    SlowFinish,
    /// Pieces and king left at home in the opening.
    SlowStart,
}

impl FindingKind {
    /// The kind of finding a mistake of this kind counts toward. A slip with
    /// nothing concrete to it isn't one the player could act on.
    pub fn of(miss: MissKind) -> Option<FindingKind> {
        Some(match miss {
            MissKind::HungPiece => FindingKind::LeftPieces,
            MissKind::IgnoredThreat => FindingKind::MissedThreats,
            MissKind::AllowedTactic => FindingKind::Tricks,
            MissKind::AllowedMate => FindingKind::GotMated,
            MissKind::MissedTactic => FindingKind::MissedWins,
            MissKind::MissedMate => FindingKind::MissedMates,
            MissKind::LetThemDraw => FindingKind::LostWins,
            MissKind::Positional => return None,
        })
    }

    /// The area of the profile it works on.
    pub fn area(self) -> Focus {
        match self {
            FindingKind::LeftPieces | FindingKind::MissedThreats | FindingKind::Tricks | FindingKind::GotMated => {
                Focus::BlunderCheck
            }
            FindingKind::MissedWins | FindingKind::MissedMates => Focus::Tactics,
            FindingKind::LostWins | FindingKind::SlowFinish => Focus::Converting,
            FindingKind::SlowStart => Focus::OpeningPrinciples,
        }
    }

    fn title(self) -> &'static str {
        match self {
            FindingKind::LeftPieces => "Leaving pieces where they can be taken",
            FindingKind::MissedThreats => "Missing what they're about to take",
            FindingKind::Tricks => "Walking into tricks",
            FindingKind::GotMated => "Allowing a checkmate",
            FindingKind::MissedWins => "Missing chances to win something",
            FindingKind::MissedMates => "Missing checkmates",
            FindingKind::LostWins => "Letting won games slip",
            FindingKind::SlowFinish => "Taking long to finish won games",
            FindingKind::SlowStart => "Slow starts",
        }
    }

    fn tip(self) -> &'static str {
        match self {
            FindingKind::LeftPieces => "Before you let go of a piece, check that nothing can take it where it lands.",
            FindingKind::MissedThreats => "After each of their moves, ask what it attacks before you think about your own plan.",
            FindingKind::Tricks => "Look at their checks and captures after your move. Most tricks start with one.",
            FindingKind::GotMated => "When their pieces gather near your king, look for their checks first.",
            FindingKind::MissedWins => "Look at every check and capture you have before you settle on a quiet move.",
            FindingKind::MissedMates => "When their king is short of squares, try every check in your head first.",
            FindingKind::LostWins => "When you're well ahead, trade pieces and keep yours safe. You don't need anything clever.",
            FindingKind::SlowFinish => "Use your king and your biggest piece together to shrink the space their king has.",
            FindingKind::SlowStart => "Get your knights and bishops out and castle before you go looking for a fight.",
        }
    }
}

/// One pattern: what it is, how often, and what it cost.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Finding {
    pub kind: FindingKind,
    /// "Leaving pieces where they can be taken".
    pub title: String,
    /// "12 times in your last 20 games, mostly in the middlegame. That decided
    /// 4 of your 9 losses."
    pub detail: String,
    /// One thing to do about it.
    pub tip: String,
    /// How often it happened, and in how many of the games.
    pub count: u32,
    pub games: u32,
    /// What orders the findings: the games it decided weigh most.
    pub cost: f32,
}

/// Games needed before the patterns mean anything.
pub const FINDINGS_MIN_GAMES: usize = 3;

/// "once", "twice", "5 times".
fn times(n: usize) -> String {
    match n {
        1 => "Once".into(),
        2 => "Twice".into(),
        n => format!("{n} times"),
    }
}

/// What keeps costing the player over `games`, the costliest first. Only
/// mistakes and blunders count, not small slips, and only what happened at
/// least twice: once isn't a habit. Empty with fewer than
/// [`FINDINGS_MIN_GAMES`] games.
pub fn findings(games: &[&GameInsights]) -> Vec<Finding> {
    let n = games.len();
    if n < FINDINGS_MIN_GAMES {
        return Vec::new();
    }
    let mut out = Vec::new();
    let mut add = |kind: FindingKind, detail: String, count: usize, in_games: usize, cost: f32| {
        out.push(Finding {
            kind,
            title: kind.title().into(),
            detail,
            tip: kind.tip().into(),
            count: count as u32,
            games: in_games as u32,
            cost,
        });
    };
    let losses = games.iter().filter(|g| g.outcome == Outcome::Loss).count();

    for kind in [
        FindingKind::LeftPieces,
        FindingKind::MissedThreats,
        FindingKind::Tricks,
        FindingKind::GotMated,
        FindingKind::MissedWins,
        FindingKind::MissedMates,
    ] {
        let of_kind = |g: &GameInsights| -> Vec<(Phase, Verdict)> {
            g.misses
                .iter()
                .filter(|(k, _, v)| FindingKind::of(*k) == Some(kind) && *v >= Verdict::Mistake)
                .map(|&(_, p, v)| (p, v))
                .collect()
        };
        let all: Vec<(Phase, Verdict)> = games.iter().flat_map(|g| of_kind(g)).collect();
        if all.len() < 2 {
            continue;
        }
        let in_games = games.iter().filter(|g| !of_kind(g).is_empty()).count();
        let decided = games
            .iter()
            .filter(|g| g.outcome == Outcome::Loss)
            .filter_map(|g| g.decisive.as_ref().map(|d| (g, d)))
            .filter(|(g, d)| {
                d.mover == g.side && d.verdict >= Verdict::Mistake && d.miss.and_then(FindingKind::of) == Some(kind)
            })
            .count();
        let mostly = [(Phase::Opening, "opening"), (Phase::Middlegame, "middlegame"), (Phase::Endgame, "endgame")]
            .into_iter()
            .find(|(p, _)| all.len() >= 3 && all.iter().filter(|(x, _)| x == p).count() * 10 >= all.len() * 6)
            .map_or(String::new(), |(_, name)| format!(", mostly in the {name}"));
        // One lost ending can allow a mate move after move, so that is told
        // in games: "24 times" would read as 24 checkmates.
        let mut detail = if kind == FindingKind::GotMated {
            if in_games < 2 {
                continue;
            }
            format!("In {in_games} of your last {n} games{mostly}.")
        } else {
            format!("{} in your last {n} games{mostly}.", times(all.len()))
        };
        if decided > 0 {
            detail.push_str(&if losses == 1 {
                " That decided the game you lost.".to_owned()
            } else {
                format!(" That decided {decided} of your {losses} losses.")
            });
        }
        // How many games it shows up in says more than one bad game with a
        // run of them.
        let cost = 3.0 * decided as f32 + in_games as f32 + 0.25 * (all.len() - in_games) as f32;
        add(kind, detail, all.len(), in_games, cost);
    }

    let had: Vec<&&GameInsights> = games.iter().filter(|g| g.had_win && g.outcome != Outcome::Unknown).collect();
    let kept = had.iter().filter(|g| g.outcome == Outcome::Win).count();
    let slipped = had.len() - kept;
    if slipped >= 2 {
        let won = match kept {
            0 => "won none of them".to_owned(),
            k => format!("won {k} of them"),
        };
        let detail = format!("You were winning {} of your last {n} games and {won}.", had.len());
        add(FindingKind::LostWins, detail, slipped, slipped, 3.0 * slipped as f32);
    }

    let extra: Vec<u32> =
        games.iter().filter_map(|g| g.conversion.as_ref()).filter_map(|c| c.extra_mate_moves()).collect();
    if extra.len() >= 2 {
        let avg = extra.iter().sum::<u32>() as f32 / extra.len() as f32;
        if avg >= 4.0 {
            let detail = format!(
                "Once there was a checkmate to find, you took about {} moves longer than you needed, in {} wins.",
                avg.round() as u32,
                extra.len()
            );
            let slow = extra.iter().filter(|&&e| e >= 4).count();
            add(FindingKind::SlowFinish, detail, slow, slow, extra.len() as f32 * avg.min(15.0) / 6.0);
        }
    }

    let full: Vec<&OpeningHabits> = games.iter().filter_map(|g| g.opening.as_ref()).filter(|o| o.complete).collect();
    if full.len() >= FINDINGS_MIN_GAMES {
        let castled = full.iter().filter(|o| o.castled_on.is_some_and(|m| m <= OPENING_MOVES)).count();
        let out_by_10 =
            full.iter().map(|o| f32::from(o.minor_pieces_developed)).sum::<f32>() / full.len() as f32;
        let share = castled as f32 / full.len() as f32;
        let late = (0.6 - share).max(0.0) + (3.0 - out_by_10).max(0.0) * 0.4;
        if share < 0.5 || out_by_10 < 2.5 {
            let castling = match castled {
                0 => format!("never castled by then in {} games", full.len()),
                c => format!("castled by then in {c} of {} games", full.len()),
            };
            let detail = format!(
                "By move {OPENING_MOVES} you have about {} of your 4 knights and bishops out, and you've {castling}.",
                out_by_10.round() as u32
            );
            let slow = full.len() - castled;
            add(FindingKind::SlowStart, detail, slow, slow, full.len() as f32 * late);
        }
    }

    out.sort_by(|a, b| b.cost.partial_cmp(&a.cost).unwrap_or(std::cmp::Ordering::Equal));
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::{Analysis, Engine, EngineError, Score, SearchLimits};
    use crate::game;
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

    #[test]
    fn opening_habits_count_development_castling_and_queen_trips() {
        let g = Game::from_pgn(
            "1. e4 e5 2. Nf3 Nc6 3. Bc4 Qf6 4. O-O Qg6 5. d3 Qf6 6. Nc3 h6 7. Be3 a6 8. a3 b6 \
             9. h3 Bb7 10. Qd2 Nd4 11. Nxd4 exd4 *",
        )
        .unwrap();
        let w = opening_habits(&g, Side::White).unwrap();
        assert_eq!(w.minor_pieces_developed, 4);
        assert_eq!(w.castled_on, Some(4));
        assert_eq!(w.queen_moves, 1);
        assert_eq!(w.pawn_moves, 4); // e4 d3 a3 h3
        let b = opening_habits(&g, Side::Black).unwrap();
        assert_eq!(b.minor_pieces_developed, 2); // Nc6 and Bb7
        assert_eq!(b.castled_on, None);
        assert_eq!(b.queen_moves, 3);
        // The game stopped before move 15.
        assert_eq!(w.material_after_15, None);
        assert!(w.complete && b.complete);
    }

    #[test]
    fn material_balance_counts_from_one_side() {
        let p: Chess = "4k3/8/8/8/8/8/4P3/R3K3 w - - 0 1"
            .parse::<shakmaty::fen::Fen>()
            .unwrap()
            .into_position(shakmaty::CastlingMode::Standard)
            .unwrap();
        assert_eq!(material_balance(&p, Color::White), 6);
        assert_eq!(material_balance(&p, Color::Black), -6);
    }

    fn scholars() -> (Game, GameReview) {
        let g = Game::from_pgn("[Result \"1-0\"]\n\n1. e4 e5 2. Qh5 Nc6 3. Bc4 Nf6 4. Qxf7# 1-0").unwrap();
        let pos = g.positions();
        let f = |i: usize| game::fen(&pos[i]);
        let mut t = HashMap::new();
        t.insert(f(0), analysis(vec![(Score::Cp(30), vec!["e2e4"])]));
        t.insert(f(1), analysis(vec![(Score::Cp(-30), vec!["e7e5"])]));
        t.insert(f(2), analysis(vec![(Score::Cp(30), vec!["g1f3"])]));
        t.insert(f(3), analysis(vec![(Score::Cp(20), vec!["b8c6"])]));
        t.insert(f(4), analysis(vec![(Score::Cp(-10), vec!["g1f3"])]));
        t.insert(f(5), analysis(vec![(Score::Cp(-20), vec!["g7g6", "h5f3"]), (Score::Mate(-1), vec!["g8f6", "h5f7"])]));
        t.insert(f(6), analysis(vec![(Score::Mate(1), vec!["h5f7"])]));
        let r = review_game(&mut TableEngine(t), &g, &ReviewOptions::default(), &mut |_, _| {}).unwrap();
        (g, r)
    }

    #[test]
    fn decisive_move_and_conversion() {
        let (g, r) = scholars();
        let black = game_insights(&g, &r, Side::Black);
        assert_eq!(black.outcome, Outcome::Loss);
        let d = black.decisive.as_ref().unwrap();
        assert_eq!(d.label, "3... Nf6");
        assert_eq!(d.mover, Side::Black);
        assert_eq!(d.verdict, Verdict::Blunder);
        assert_eq!(black.misses, vec![(MissKind::AllowedMate, Phase::Opening, Verdict::Blunder)]);
        assert!(black.conversion.is_none());

        let white = game_insights(&g, &r, Side::White);
        assert_eq!(white.outcome, Outcome::Win);
        let c = white.conversion.as_ref().unwrap();
        assert!(c.ended_in_mate);
        assert_eq!(c.first_mate, Some((4, 1)));
        assert_eq!(c.mate_moves_taken, Some(1));
        assert_eq!(c.extra_mate_moves(), Some(0));
        assert_eq!(c.moves_to_finish, 1);
    }

    #[test]
    fn report_tallies_and_orders_focus() {
        let (g, r) = scholars();
        let black = game_insights(&g, &r, Side::Black);
        let report = player_report(Some("Me".into()), vec![black.clone(), black]);
        assert_eq!(report.games, 2);
        assert_eq!(report.losses, 2);
        assert_eq!(report.misses.len(), 1);
        assert_eq!(report.misses[0].opening, 2);
        assert_eq!(report.misses[0].blunders, 2);
        assert_eq!(report.decided.by_own_error, 2);
        assert_eq!(report.decided.in_opening, 2);
        assert_eq!(report.focus[0], Focus::BlunderCheck);
        assert_eq!(report.focus.len(), 5);
    }

    #[test]
    fn findings_say_what_costs_games_in_plain_words() {
        let (g, r) = scholars();
        let black = game_insights(&g, &r, Side::Black);
        assert!(findings(&[&black, &black]).is_empty(), "two games are too few");
        let f = findings(&[&black, &black, &black]);
        assert_eq!(f[0].kind, FindingKind::GotMated);
        assert_eq!((f[0].count, f[0].games), (3, 3));
        assert_eq!(
            f[0].detail,
            "In 3 of your last 3 games, mostly in the opening. That decided 3 of your 3 losses."
        );
        // A small slip that tipped a game isn't one of the times counted.
        let mut tipped = black.clone();
        tipped.decisive.as_mut().unwrap().verdict = Verdict::Inaccuracy;
        assert!(!findings(&[&tipped, &tipped, &tipped])[0].detail.contains("decided"));
        // Small slips and what happened once aren't habits.
        let mut calm = black.clone();
        calm.misses = vec![(MissKind::HungPiece, Phase::Middlegame, Verdict::Inaccuracy)];
        calm.decisive = None;
        let mut once = calm.clone();
        once.misses = vec![(MissKind::HungPiece, Phase::Middlegame, Verdict::Blunder)];
        assert!(findings(&[&calm, &calm, &once]).is_empty());
        // Won positions that got away, and slow finishes.
        let mut slipped = calm.clone();
        slipped.had_win = true;
        let mut won = slipped.clone();
        won.outcome = Outcome::Win;
        won.conversion = Some(Conversion {
            won_from_move: 20,
            moves_to_finish: 20,
            ended_in_mate: true,
            first_mate: Some((30, 3)),
            mate_moves_taken: Some(12),
        });
        let f = findings(&[&slipped, &slipped, &won, &won]);
        assert_eq!(f.iter().map(|f| f.kind).collect::<Vec<_>>(), [FindingKind::LostWins, FindingKind::SlowFinish]);
        assert_eq!(f[0].detail, "You were winning 4 of your last 4 games and won 2 of them.");
        assert!(f[1].detail.contains("about 9 moves longer"), "{}", f[1].detail);
    }

    #[test]
    fn a_won_position_counts_once_its_in_hand() {
        let (g, r) = scholars();
        assert!(game_insights(&g, &r, Side::White).had_win);
        assert!(!game_insights(&g, &r, Side::Black).had_win);
    }

    #[test]
    fn many_games_in_one_pgn() {
        let pgn = "[White \"A\"]\n\n1. e4 e5 *\n\n[White \"B\"]\n\n1. d4 Ke3 *\n\n[White \"C\"]\n\n1. c4 *\n";
        let games = Game::all_from_pgn(pgn);
        assert_eq!(games.len(), 3);
        assert!(games[0].is_ok());
        assert!(games[1].is_err(), "the bad game is reported");
        assert_eq!(games[2].as_ref().unwrap().headers.white.as_deref(), Some("C"));
    }
}
