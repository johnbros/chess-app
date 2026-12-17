//! The practice positions that ship with the app, and how one is picked for
//! the player.
//!
//! The positions come from real Lichess games (the open database, CC0),
//! scored at build time with [`crate::practice`] and the engine by
//! `coach practice-pack` (see `docs/PRACTICE.md`). The file is
//! `data/practice/positions.json`, built into the core so every platform has
//! it.
//!
//! Picking draws from the player's practice window (a little below to a
//! little above their level, moved by the difficulty they choose), favours
//! the areas their profile says need work, mixes the phases, and avoids
//! positions they've played lately ([`PracticeHistory`]).

use std::sync::OnceLock;

use serde::{Deserialize, Serialize};

use crate::facts::Phase;
use crate::game::Side;
use crate::practice::{Payoff, PracticePosition, Tier};
use crate::profile::Standing;
use crate::report::Focus;

/// The bundled positions, as JSON.
pub const BUNDLED_JSON: &str = include_str!("../../../data/practice/positions.json");

/// The bundled pack, read once.
pub fn bundled() -> &'static PracticePack {
    static PACK: OnceLock<PracticePack> = OnceLock::new();
    PACK.get_or_init(|| serde_json::from_str(BUNDLED_JSON).unwrap_or_default())
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct PracticePack {
    pub version: u32,
    /// Where the games came from, and their licence.
    pub source: String,
    /// How the positions were scored.
    pub engine: String,
    pub positions: Vec<PackPosition>,
}

/// What the best line does, without its details.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PayoffKind {
    Mate,
    Material,
    Convert,
    Positional,
}

impl From<Payoff> for PayoffKind {
    fn from(p: Payoff) -> Self {
        match p {
            Payoff::Mate { .. } => PayoffKind::Mate,
            Payoff::Material { .. } => PayoffKind::Material,
            Payoff::Convert => PayoffKind::Convert,
            Payoff::Positional => PayoffKind::Positional,
        }
    }
}

/// One practice position: a moment from a real game, the player to move.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PackPosition {
    /// The Lichess game id and the ply, such as "AbCd1234-31".
    pub id: String,
    /// The position, the player to move.
    pub fen: String,
    /// The position before the opponent's last move, and that move (SAN),
    /// to show what just happened.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lead_in_fen: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub lead_in: Vec<String>,
    pub side: Side,
    pub phase: Phase,
    /// The players' average rating in the game, rounded down to 200 (600
    /// means 600 to 799).
    pub band: u16,
    /// About where the position is a fair challenge: the game's level and
    /// how hard the position scored.
    pub rating: u16,
    /// How many of the player's moves to play.
    pub length: u8,
    pub tier: Tier,
    pub payoff: PayoffKind,
    /// The area of the profile it works on.
    pub area: Focus,
    /// The engine's move, and every move that keeps the advantage (SAN).
    pub best: String,
    pub good_moves: Vec<String>,
    /// The move actually played here in the game, when it lost a lot.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pitfall: Option<String>,
    /// The game on Lichess, at this position.
    pub source: String,
}

/// The area a practice position works on, as the profile files positions
/// (docs/SKILL.md): a won ending is converting, a real mistake made here is
/// blunder checking, other endings are endgames, a concrete win elsewhere is
/// tactics, and an edge to keep is openings in the opening and tactics
/// after it (keeping an edge means seeing the opponent's tricks).
pub fn pack_area(p: &PracticePosition, phase: Phase) -> Focus {
    match p.payoff {
        Payoff::Convert => Focus::Converting,
        _ if p.pitfall.is_some() => Focus::BlunderCheck,
        _ if phase == Phase::Endgame && p.chance >= 0.85 => Focus::Converting,
        _ if phase == Phase::Endgame => Focus::Endgames,
        Payoff::Mate { .. } | Payoff::Material { .. } => Focus::Tactics,
        Payoff::Positional if phase == Phase::Opening => Focus::OpeningPrinciples,
        Payoff::Positional => Focus::Tactics,
    }
}

/// Where a position from a game at `game_rating` is a fair challenge: the
/// game's level, moved up for a hard position and down for an easy one by
/// the scorer's difficulty points (which are uncalibrated, so they move it
/// at most 120 down or 180 up).
pub fn pack_rating(game_rating: u16, p: &PracticePosition) -> u16 {
    let shift = ((p.points - 2.0) * 60.0).clamp(-120.0, 180.0);
    let r = f32::from(game_rating) + shift;
    ((r / 10.0).round() * 10.0).clamp(400.0, 2400.0) as u16
}

// ---------- picking ----------

/// What the player asks for on the start card.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Difficulty {
    Easier,
    #[default]
    RightForYou,
    Harder,
}

/// The ratings practice positions are drawn from: the profile's practice
/// window ([`crate::profile::practice_window`]) for "right for you", moved
/// down or up 200 for easier or harder.
pub fn window(level: u16, difficulty: Difficulty) -> (u16, u16) {
    let (lo, hi) = (i32::from(level) - 100, i32::from(level) + 200);
    let shift = match difficulty {
        Difficulty::Easier => -200,
        Difficulty::RightForYou => 0,
        Difficulty::Harder => 200,
    };
    let clamp = |r: i32| r.clamp(400, 2600) as u16;
    (clamp(lo + shift), clamp(hi + shift))
}

/// How far above the player the bot plays in practice ("right for you"):
/// a little more than in a game, so practice pushes them up slowly (an 1100
/// player meets an 1150 bot).
pub const PRACTICE_ABOVE: i32 = 50;

/// The bot's level for a stretch: [`PRACTICE_ABOVE`] the player, moved by the
/// same nudges as the game bot's challenge (recent results against it, easing
/// after a run of losses), for "right for you"; 150 below the player for
/// easier; 150 above that for harder. The human-like bot plays 400 to
/// [`crate::bot::BOT_HIGHEST`] (2600).
pub fn bot_level(level: u16, challenge: u16, difficulty: Difficulty) -> u16 {
    // The challenge is the level plus the game bot's own step up, plus the
    // nudges; keep the nudges and use practice's step up.
    let nudges = i32::from(challenge) - i32::from(level) - crate::bot::base_stretch();
    let right = i32::from(level) + PRACTICE_ABOVE + nudges;
    let l = match difficulty {
        Difficulty::Easier => i32::from(level) - 150,
        Difficulty::RightForYou => right,
        Difficulty::Harder => right + 150,
    };
    l.clamp(400, i32::from(crate::bot::BOT_HIGHEST)) as u16
}

/// What the pick goes on: the player's level and where the bot sits for
/// them, their areas (weakest first, as the profile lists them) and the
/// difficulty they chose.
#[derive(Clone, Debug, PartialEq)]
pub struct PickPrefs {
    pub level: u16,
    pub challenge: u16,
    pub areas: Vec<(Focus, Standing)>,
    pub difficulty: Difficulty,
}

/// A position picked for the player, with the bot to play it against.
#[derive(Clone, Debug, PartialEq)]
pub struct Pick<'a> {
    pub position: &'a PackPosition,
    pub bot_level: u16,
    pub window: (u16, u16),
}

/// Positions played this recently are left out while others fit.
pub const NO_REPEAT: usize = 60;
/// How many finished stretches the history keeps.
pub const HISTORY_KEEP: usize = 300;

/// Pick a position for the player. `seed` makes the choice repeatable.
pub fn pick<'a>(
    positions: &'a [PackPosition],
    prefs: &PickPrefs,
    history: &PracticeHistory,
    seed: u64,
) -> Option<Pick<'a>> {
    let window = window(prefs.level, prefs.difficulty);
    let (lo, hi) = (f32::from(window.0), f32::from(window.1));
    let target = (lo + hi) / 2.0 + 25.0;
    let recent_phases: Vec<Phase> = history.done.iter().rev().take(6).map(|r| r.phase).collect();
    let area_weight = |a: Focus| -> f32 {
        match prefs.areas.iter().position(|(x, _)| *x == a) {
            Some(i) if prefs.areas[i].1 == Standing::NeedsWork => 2.5,
            Some(i) => 1.4 - 0.1 * i as f32,
            None => 1.0,
        }
    };
    let weigh = |p: &PackPosition| -> f32 {
        let r = f32::from(p.rating);
        let outside = if r < lo {
            lo - r
        } else if r > hi {
            r - hi
        } else {
            0.0
        };
        let mut w = (-outside / 80.0).exp() / (1.0 + (r - target).abs() / 250.0);
        w *= area_weight(p.area);
        w /= 1.0 + recent_phases.iter().filter(|&&ph| ph == p.phase).count() as f32 * 0.5;
        w
    };
    let last_seen = |id: &str| history.done.iter().rev().position(|r| r.id == id);
    let mut fresh: Vec<(&PackPosition, f32)> = Vec::new();
    let mut seen: Vec<(&PackPosition, f32)> = Vec::new();
    for p in positions {
        match last_seen(&p.id) {
            None => fresh.push((p, weigh(p))),
            Some(ago) if ago >= NO_REPEAT => fresh.push((p, weigh(p) * 0.3)),
            Some(ago) => seen.push((p, weigh(p) * (ago as f32 + 1.0) / NO_REPEAT as f32)),
        }
    }
    // Only well-fitting positions are drawn from: new ones first, else ones
    // played a while ago that still fit. Badly fitting ones only when nothing
    // fits (a tiny pack, or a level far from every position).
    let fits = |pool: &[(&PackPosition, f32)]| pool.iter().any(|(_, w)| *w > 0.05);
    let pool = if fits(&fresh) {
        fresh
    } else if fits(&seen) || fresh.is_empty() {
        seen
    } else {
        fresh
    };
    let best = pool.iter().map(|(_, w)| *w).fold(0.0f32, f32::max);
    let pool: Vec<(&PackPosition, f32)> = pool
        .into_iter()
        .filter(|(_, w)| *w >= best * 0.15)
        .collect();
    let total: f32 = pool.iter().map(|(_, w)| *w).sum();
    if pool.is_empty() || total <= 0.0 {
        return None;
    }
    let mut r = random(seed) * total;
    let mut chosen = pool[pool.len() - 1].0;
    for (p, w) in &pool {
        r -= w;
        if r <= 0.0 {
            chosen = p;
            break;
        }
    }
    Some(Pick {
        position: chosen,
        bot_level: bot_level(prefs.level, prefs.challenge, prefs.difficulty),
        window,
    })
}

/// A number in [0, 1) from a seed (splitmix64).
fn random(seed: u64) -> f32 {
    let mut z = seed.wrapping_add(0x9E37_79B9_7F4A_7C15);
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^= z >> 31;
    (z >> 40) as f32 / (1u64 << 24) as f32
}

// ---------- history ----------

/// The practice the player has done, newest last, so picks don't repeat and
/// the phases mix. The app keeps it as JSON next to the skill profile.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PracticeHistory {
    pub version: u32,
    #[serde(default)]
    pub done: Vec<PracticeRecord>,
}

impl Default for PracticeHistory {
    fn default() -> Self {
        PracticeHistory {
            version: 1,
            done: Vec::new(),
        }
    }
}

/// One finished stretch.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PracticeRecord {
    pub id: String,
    pub phase: Phase,
    pub area: Focus,
    #[serde(default)]
    pub difficulty: Difficulty,
    /// The player's moves, and how many were inaccuracies or worse, and
    /// blunders.
    pub moves: u8,
    pub errors: u8,
    pub blunders: u8,
}

impl PracticeHistory {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn from_json(json: &str) -> Result<Self, serde_json::Error> {
        let h: PracticeHistory = serde_json::from_str(json)?;
        if h.version != 1 {
            return Err(serde::de::Error::custom(format!(
                "practice history version {} is newer than this app",
                h.version
            )));
        }
        Ok(h)
    }

    pub fn to_json(&self) -> String {
        serde_json::to_string(self).unwrap_or_default()
    }

    /// Add a finished stretch; the oldest go once there are
    /// [`HISTORY_KEEP`].
    pub fn record(&mut self, record: PracticeRecord) {
        self.done.push(record);
        if self.done.len() > HISTORY_KEEP {
            let extra = self.done.len() - HISTORY_KEEP;
            self.done.drain(..extra);
        }
    }

    /// Stretches played with no inaccuracy or worse, among the last `n`.
    pub fn clean_recent(&self, n: usize) -> usize {
        self.done
            .iter()
            .rev()
            .take(n)
            .filter(|r| r.errors == 0)
            .count()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::facts::Phase;

    fn position(id: &str, rating: u16, phase: Phase, area: Focus) -> PackPosition {
        PackPosition {
            id: id.into(),
            fen: "6k1/5ppp/8/8/8/8/5PPP/R5K1 w - - 0 1".into(),
            lead_in_fen: None,
            lead_in: Vec::new(),
            side: Side::White,
            phase,
            band: rating / 200 * 200,
            rating,
            length: 3,
            tier: Tier::Medium,
            payoff: PayoffKind::Mate,
            area,
            best: "Ra8#".into(),
            good_moves: vec!["Ra8#".into()],
            pitfall: None,
            source: "https://lichess.org/x".into(),
        }
    }

    fn prefs(level: u16, difficulty: Difficulty) -> PickPrefs {
        PickPrefs {
            level,
            challenge: level + crate::bot::base_stretch() as u16,
            areas: vec![
                (Focus::Tactics, Standing::NeedsWork),
                (Focus::Endgames, Standing::AboutYourLevel),
            ],
            difficulty,
        }
    }

    #[test]
    fn the_bundled_pack_reads_and_covers_the_levels() {
        let pack = bundled();
        assert!(
            pack.positions.len() >= 200,
            "{} positions",
            pack.positions.len()
        );
        assert!(pack.source.contains("CC0"));
        for p in &pack.positions {
            assert!((3..=7).contains(&p.length), "{}", p.id);
            assert!(p.source.starts_with("https://lichess.org/"), "{}", p.id);
            let pos: shakmaty::Chess = p
                .fen
                .parse::<shakmaty::fen::Fen>()
                .unwrap()
                .into_position(shakmaty::CastlingMode::Standard)
                .unwrap();
            assert_eq!(
                Side::from(shakmaty::Position::turn(&pos)),
                p.side,
                "{}",
                p.id
            );
        }
        for level in [500, 750, 1000, 1300, 1600, 1900] {
            let (lo, hi) = window(level, Difficulty::RightForYou);
            let n = pack
                .positions
                .iter()
                .filter(|p| (lo..=hi).contains(&p.rating))
                .count();
            assert!(n >= 15, "only {n} positions for {level}");
        }
        for phase in [Phase::Opening, Phase::Middlegame, Phase::Endgame] {
            assert!(
                pack.positions.iter().any(|p| p.phase == phase),
                "no {phase:?} positions"
            );
        }
    }

    #[test]
    fn windows_and_bot_levels_follow_the_difficulty() {
        assert_eq!(window(750, Difficulty::RightForYou), (650, 950));
        assert_eq!(window(750, Difficulty::Easier), (450, 750));
        assert_eq!(window(750, Difficulty::Harder), (850, 1150));
        assert_eq!(window(450, Difficulty::Easier), (400, 450));
        let base = crate::bot::base_stretch() as u16;
        // Practice plays 50 above the player (the game bot's step up is
        // replaced), keeping the challenge's nudges.
        assert_eq!(bot_level(1100, 1100 + base, Difficulty::RightForYou), 1150);
        assert_eq!(bot_level(750, 750 + base, Difficulty::RightForYou), 800);
        assert_eq!(bot_level(750, 750 + base + 20, Difficulty::RightForYou), 820);
        assert_eq!(bot_level(750, 750 + base - 60, Difficulty::RightForYou), 740);
        assert_eq!(bot_level(750, 750 + base, Difficulty::Easier), 600);
        assert_eq!(bot_level(750, 750 + base, Difficulty::Harder), 950);
        assert_eq!(bot_level(1900, 1900 + base, Difficulty::Harder), 2100);
        assert_eq!(bot_level(2500, 2500 + base, Difficulty::Harder), 2600);
    }

    #[test]
    fn picks_inside_the_window_weak_areas_first() {
        let mut positions = Vec::new();
        for i in 0..40 {
            positions.push(position(
                &format!("t{i}"),
                800,
                Phase::Middlegame,
                Focus::Tactics,
            ));
            positions.push(position(
                &format!("e{i}"),
                820,
                Phase::Endgame,
                Focus::Endgames,
            ));
            positions.push(position(
                &format!("far{i}"),
                1800,
                Phase::Middlegame,
                Focus::Tactics,
            ));
        }
        let history = PracticeHistory::new();
        let mut tactics = 0;
        for seed in 0..200 {
            let p = pick(
                &positions,
                &prefs(750, Difficulty::RightForYou),
                &history,
                seed,
            )
            .unwrap();
            assert!(
                !p.position.id.starts_with("far"),
                "picked {} outside the window",
                p.position.id
            );
            assert_eq!(p.bot_level, 800);
            if p.position.area == Focus::Tactics {
                tactics += 1;
            }
        }
        assert!(
            tactics > 120,
            "tactics need work, so most picks are tactics: {tactics}"
        );
        // Harder moves the window up to where the far positions are.
        let p = pick(&positions, &prefs(1500, Difficulty::Harder), &history, 3).unwrap();
        assert!(p.position.id.starts_with("far"));
    }

    #[test]
    fn recent_positions_are_not_repeated_and_phases_mix() {
        let positions: Vec<PackPosition> = (0..10)
            .map(|i| {
                position(
                    &format!("p{i}"),
                    800,
                    if i < 5 {
                        Phase::Endgame
                    } else {
                        Phase::Middlegame
                    },
                    Focus::Tactics,
                )
            })
            .collect();
        let mut history = PracticeHistory::new();
        for seed in 0..10 {
            let p = pick(
                &positions,
                &prefs(750, Difficulty::RightForYou),
                &history,
                seed,
            )
            .unwrap()
            .position
            .clone();
            assert!(
                !history.done.iter().any(|r| r.id == p.id),
                "{} repeated",
                p.id
            );
            history.record(PracticeRecord {
                id: p.id,
                phase: p.phase,
                area: p.area,
                difficulty: Difficulty::RightForYou,
                moves: 3,
                errors: 0,
                blunders: 0,
            });
        }
        // All ten played: the next pick is still something, the longest ago.
        assert!(
            pick(
                &positions,
                &prefs(750, Difficulty::RightForYou),
                &history,
                1
            )
            .is_some()
        );
        let json = history.to_json();
        assert_eq!(PracticeHistory::from_json(&json).unwrap(), history);
        assert!(PracticeHistory::from_json("{\"version\": 9}").is_err());
        assert_eq!(history.clean_recent(5), 5);
    }

    #[test]
    fn played_positions_that_fit_beat_new_ones_that_do_not() {
        // Every position at the player's level was played lately; the only
        // new ones are far above them. A well-fitting one played a while
        // ago is a better rep than a position far out of reach.
        let mut positions: Vec<PackPosition> = (0..10)
            .map(|i| position(&format!("near{i}"), 800, Phase::Middlegame, Focus::Tactics))
            .collect();
        for i in 0..5 {
            positions.push(position(&format!("far{i}"), 2400, Phase::Middlegame, Focus::Tactics));
        }
        let mut history = PracticeHistory::new();
        for p in positions.iter().filter(|p| p.id.starts_with("near")) {
            history.record(PracticeRecord {
                id: p.id.clone(),
                phase: p.phase,
                area: p.area,
                difficulty: Difficulty::RightForYou,
                moves: 3,
                errors: 0,
                blunders: 0,
            });
        }
        for seed in 0..100 {
            let p = pick(&positions, &prefs(750, Difficulty::RightForYou), &history, seed).unwrap();
            assert!(
                p.position.id.starts_with("near"),
                "picked {} far from the player's level",
                p.position.id
            );
        }
        // With nothing near the player's level at all, the far ones still come.
        let far: Vec<PackPosition> =
            positions.iter().filter(|p| p.id.starts_with("far")).cloned().collect();
        assert!(pick(&far, &prefs(750, Difficulty::RightForYou), &history, 1).is_some());
    }

    #[test]
    fn history_keeps_the_newest() {
        let mut h = PracticeHistory::new();
        for i in 0..(HISTORY_KEEP + 5) {
            h.record(PracticeRecord {
                id: format!("p{i}"),
                phase: Phase::Middlegame,
                area: Focus::Tactics,
                difficulty: Difficulty::Easier,
                moves: 3,
                errors: 1,
                blunders: 0,
            });
        }
        assert_eq!(h.done.len(), HISTORY_KEEP);
        assert_eq!(h.done[0].id, "p5");
    }
}
