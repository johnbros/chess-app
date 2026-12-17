//! What players at a given rating would really play.
//!
//! Stockfish answers "what is the best move?". A coach for players rated
//! 400 to 1600 also needs "what would someone at your level play?": a
//! blunder that most opponents at 700 never notice teaches something
//! different from one that everybody punishes. [`HumanModel`] holds one or
//! more Maia networks (see [`crate::maia`]) and answers for any rating, in
//! three bands (see [`Band`] and docs/SKILL.md):
//!
//! - below the lowest network (Maia-1's lowest is 1100): that network made
//!   a little more random. An approximation, marked as such.
//! - inside the networks' range (1100 to 1900): the nearest network.
//! - above the highest network: strong players play close to the engine's
//!   best, so the top network is blended with the engine, all the way to
//!   the engine alone at [`ENGINE_LEVEL`].

use std::path::Path;

use serde::{Deserialize, Serialize};
use shakmaty::{Chess, Move, Position};

use crate::maia::{MaiaError, MaiaNet};
use crate::story::LineStory;

/// How much flatter the move choice gets per 100 rating points below the
/// lowest network. 700 against an 1100 network gives temperature 1.5.
const TEMPERATURE_PER_100: f32 = 0.125;
const MAX_TEMPERATURE: f32 = 2.0;

/// From this rating up, the realistic opponent is the engine itself: a
/// strong player or a strong bot finds what the engine finds.
pub const ENGINE_LEVEL: u16 = 2600;

/// Which kind of model answers for a rating.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Band {
    /// Below the lowest network: that network made more random. A guess,
    /// not a trained model.
    BelowMaia,
    /// A network trained on games of players at about this rating.
    #[default]
    Maia,
    /// Above the highest network: the top network blended with the engine
    /// (see [`HumanPick::engine_share`]).
    AboveMaia,
}

impl Band {
    pub fn name(self) -> &'static str {
        match self {
            Band::BelowMaia => "below Maia (estimated)",
            Band::Maia => "Maia",
            Band::AboveMaia => "above Maia (blended with the engine)",
        }
    }
}

/// Maia networks by rating.
#[derive(Default)]
pub struct HumanModel {
    nets: Vec<(u16, MaiaNet)>,
}

/// Which network answers for a level, and how.
#[derive(Copy, Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct HumanPick {
    /// The rating asked about.
    pub level: u16,
    /// The network's rating.
    pub model_rating: u16,
    /// Softmax temperature applied (1.0 = the network as trained).
    pub temperature: f32,
    /// True when no network was trained at this level (below or above
    /// them all), so the answer is an approximation.
    pub approximate: bool,
    #[serde(default)]
    pub band: Band,
    /// Above the networks: how much of the answer is the engine's (0 to 1).
    /// 0 inside and below the networks' range, 1 from [`ENGINE_LEVEL`] up.
    #[serde(default)]
    pub engine_share: f32,
}

impl HumanModel {
    pub fn new() -> HumanModel {
        HumanModel::default()
    }

    pub fn add(&mut self, rating: u16, net: MaiaNet) {
        self.nets.push((rating, net));
        self.nets.sort_by_key(|(r, _)| *r);
    }

    /// Load every `maia-NNNN.pb.gz` (or `.pb`) in a folder.
    pub fn load_dir(dir: &Path) -> Result<HumanModel, MaiaError> {
        let mut model = HumanModel::new();
        let entries = std::fs::read_dir(dir)?;
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            let Some(rating) = name
                .strip_prefix("maia-")
                .and_then(|r| r.strip_suffix(".pb.gz").or_else(|| r.strip_suffix(".pb")))
                .and_then(|r| r.parse::<u16>().ok())
            else {
                continue;
            };
            model.add(rating, MaiaNet::load(&entry.path())?);
        }
        Ok(model)
    }

    pub fn is_empty(&self) -> bool {
        self.nets.is_empty()
    }

    pub fn ratings(&self) -> Vec<u16> {
        self.nets.iter().map(|(r, _)| *r).collect()
    }

    /// The lowest and highest network ratings.
    pub fn range(&self) -> Option<(u16, u16)> {
        Some((self.nets.first()?.0, self.nets.last()?.0))
    }

    /// The network and temperature used for `level`.
    pub fn pick(&self, level: u16) -> Option<HumanPick> {
        let (lowest, highest) = self.range()?;
        let nearest = self.nets.iter().min_by_key(|(r, _)| r.abs_diff(level))?.0;
        if level < lowest {
            let t = 1.0 + f32::from(lowest - level) / 100.0 * TEMPERATURE_PER_100;
            Some(HumanPick {
                level,
                model_rating: lowest,
                temperature: t.min(MAX_TEMPERATURE),
                approximate: true,
                band: Band::BelowMaia,
                engine_share: 0.0,
            })
        } else if level > highest {
            let span = f32::from(ENGINE_LEVEL.saturating_sub(highest).max(1));
            let share = (f32::from(level - highest) / span).min(1.0);
            Some(HumanPick {
                level,
                model_rating: highest,
                temperature: 1.0,
                approximate: true,
                band: Band::AboveMaia,
                engine_share: share,
            })
        } else {
            Some(HumanPick {
                level,
                model_rating: nearest,
                temperature: 1.0,
                approximate: false,
                band: Band::Maia,
                engine_share: 0.0,
            })
        }
    }

    fn net(&self, rating: u16) -> &MaiaNet {
        &self.nets.iter().find(|(r, _)| *r == rating).expect("loaded").1
    }

    /// How likely a player at `level` is to play each legal move in the last
    /// position of `history` (oldest first), most likely first. Above the
    /// networks this is the top network alone: blend with the engine's
    /// choice using [`HumanPick::engine_share`] where the engine is known.
    pub fn move_probs(&self, history: &[Chess], level: u16) -> Vec<(Move, f32)> {
        let Some(pick) = self.pick(level) else { return Vec::new() };
        self.net(pick.model_rating).move_probs_with_temperature(history, pick.temperature)
    }

    /// The natural log of the chance that a player at each of `levels` plays
    /// `played` in the last position of `history`: what the skill profile
    /// estimates a rating from. Each network runs once. Between two
    /// networks the log chance is interpolated; below the lowest it is that
    /// network made more random (as in [`HumanModel::pick`]); above the
    /// highest it is the highest network's, since the networks can't tell
    /// stronger players apart.
    pub fn log_chances(&self, history: &[Chess], played: Move, levels: &[u16]) -> Vec<f32> {
        if self.nets.is_empty() {
            return vec![0.0; levels.len()];
        }
        // Floor: a move the network gives almost nothing still happens.
        const FLOOR: f32 = 1e-4;
        let logits: Vec<Vec<(Move, f32)>> = self.nets.iter().map(|(_, n)| n.move_logits(history)).collect();
        let log_chance = |logits: &[(Move, f32)], t: f32| -> f32 {
            let top = logits.iter().map(|(_, l)| *l).fold(f32::NEG_INFINITY, f32::max);
            if !top.is_finite() {
                return FLOOR.ln();
            }
            let sum: f32 = logits.iter().map(|(_, l)| ((l - top) / t).exp()).sum();
            let mine = logits.iter().find(|(m, _)| *m == played).map_or(f32::NEG_INFINITY, |(_, l)| (l - top) / t);
            (mine.exp() / sum).max(FLOOR).ln()
        };
        let at_nets: Vec<f32> = logits.iter().map(|l| log_chance(l, 1.0)).collect();
        let ratings: Vec<u16> = self.ratings();
        levels
            .iter()
            .map(|&level| {
                let (lowest, highest) = (ratings[0], ratings[ratings.len() - 1]);
                if level < lowest {
                    let pick = self.pick(level).expect("nets");
                    log_chance(&logits[0], pick.temperature)
                } else if level >= highest {
                    at_nets[at_nets.len() - 1]
                } else {
                    let i = ratings.iter().rposition(|&r| r <= level).expect("in range");
                    let (r0, r1) = (f32::from(ratings[i]), f32::from(ratings[i + 1]));
                    let f = (f32::from(level) - r0) / (r1 - r0);
                    at_nets[i] * (1.0 - f) + at_nets[i + 1] * f
                }
            })
            .collect()
    }

    /// The single most likely move.
    pub fn likely_move(&self, history: &[Chess], level: u16) -> Option<Move> {
        self.move_probs(history, level).first().map(|(m, _)| *m)
    }
}

/// The human side of one move: how likely real players at the reader's
/// level were to play it, find the better move, and punish it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct HumanView {
    /// The level of the player who made the move.
    #[serde(flatten)]
    pub pick: HumanPick,
    /// The level of the player who would answer it (the opponent), when it
    /// differs from the mover's: "would they punish it" is judged at this
    /// level. None: the same level as `pick`.
    #[serde(default)]
    pub opponent: Option<HumanPick>,
    /// Chance a player at this level plays the move that was played.
    pub played_chance: f32,
    /// Chance a player at this level finds the engine's choice. None when
    /// the move played was that choice.
    pub find_chance: Option<f32>,
    /// When the move played loses something: the chance that an opponent at
    /// this level answers with a move that takes advantage of it.
    pub punish_chance: Option<f32>,
    /// What players at this level would most likely play next, both sides,
    /// until things settle, from the mover's side. Only for key moments.
    pub likely_line: Option<LineStory>,
    /// How the better move would most likely play out against an opponent
    /// at their level: their likely replies and the mover's, until things
    /// settle, from the mover's side. The moves start after the better move;
    /// the material counts from before it. Only for key moments with a
    /// better move.
    #[serde(default)]
    pub best_likely_line: Option<LineStory>,
}

/// Words for a chance, as a coach would say them: "almost always",
/// "about half the time", "rarely".
pub fn chance_words(p: f32) -> &'static str {
    match p {
        p if p >= 0.85 => "almost always",
        p if p >= 0.6 => "usually",
        p if p >= 0.4 => "about half the time",
        p if p >= 0.2 => "sometimes",
        p if p >= 0.07 => "rarely",
        _ => "almost never",
    }
}

/// Whether `reply` takes advantage of a mistake the engine refutes with
/// `refutation` (UCI): the same move, or a capture on the same square when
/// the refutation is a capture (taking the hanging piece with another
/// piece still takes it).
pub fn punishes(pos: &Chess, reply: Move, refutation: Option<Move>) -> bool {
    let Some(r) = refutation else { return false };
    if reply == r {
        return true;
    }
    if r.is_capture() && reply.is_capture() && reply.to() == r.to() {
        return true;
    }
    // Mate in one by another route is just as good.
    if r.is_capture() || r.is_promotion() {
        return false;
    }
    let mut after = pos.clone();
    after.play_unchecked(reply);
    let mut ref_after = pos.clone();
    ref_after.play_unchecked(r);
    after.is_checkmate() && ref_after.is_checkmate()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn words_for_chances() {
        assert_eq!(chance_words(0.95), "almost always");
        assert_eq!(chance_words(0.5), "about half the time");
        assert_eq!(chance_words(0.1), "rarely");
        assert_eq!(chance_words(0.01), "almost never");
    }

    #[test]
    fn picks_without_networks() {
        assert!(HumanModel::new().pick(800).is_none());
    }

    #[test]
    fn bands_below_inside_and_above() {
        let Some(model) = crate::maia::tests::test_model(&[1100, 1900]) else { return };
        let below = model.pick(700).unwrap();
        assert_eq!((below.band, below.model_rating, below.approximate), (Band::BelowMaia, 1100, true));
        assert!((below.temperature - 1.5).abs() < 1e-6);
        let inside = model.pick(1600).unwrap();
        assert_eq!((inside.band, inside.model_rating, inside.engine_share), (Band::Maia, 1900, 0.0));
        let above = model.pick(2250).unwrap();
        assert_eq!((above.band, above.model_rating), (Band::AboveMaia, 1900));
        assert!((above.engine_share - 0.5).abs() < 1e-6);
        assert_eq!(model.pick(3000).unwrap().engine_share, 1.0);
    }

    #[test]
    fn log_chances_interpolate_between_networks() {
        let Some(model) = crate::maia::tests::test_model(&[1100, 1900]) else { return };
        let history = vec![Chess::default()];
        let e4 = crate::facts::parse_uci(&history[0], "e2e4").unwrap();
        let l = model.log_chances(&history, e4, &[700, 1100, 1500, 1900, 2400]);
        let p1100 = model.move_probs(&history, 1100).iter().find(|(m, _)| *m == e4).unwrap().1;
        let p1900 = model.move_probs(&history, 1900).iter().find(|(m, _)| *m == e4).unwrap().1;
        assert!((l[1] - p1100.ln()).abs() < 1e-3);
        assert!((l[3] - p1900.ln()).abs() < 1e-3);
        assert!((l[2] - (l[1] + l[3]) / 2.0).abs() < 1e-4);
        assert_eq!(l[4], l[3], "flat above the top network");
        assert!(l[0] < l[1], "1.e4 is the favourite, and less sure below the networks");
    }

    #[test]
    fn taking_with_another_piece_still_punishes() {
        use crate::facts::parse_uci;
        use shakmaty::CastlingMode;
        use shakmaty::fen::Fen;
        // 1.e4 e5 2.Nf3 Qg5?: Nxg5 is the punishment; d4 is not.
        let pos: Chess = "rnb1kbnr/pppp1ppp/8/4p1q1/4P3/5N2/PPPP1PPP/RNBQKB1R w KQkq - 2 3"
            .parse::<Fen>()
            .unwrap()
            .into_position(CastlingMode::Standard)
            .unwrap();
        let r = parse_uci(&pos, "f3g5");
        assert!(punishes(&pos, parse_uci(&pos, "f3g5").unwrap(), r));
        assert!(!punishes(&pos, parse_uci(&pos, "d2d4").unwrap(), r));
        let bxg5 = parse_uci(&pos, "c1g5");
        assert!(bxg5.is_none(), "c1 bishop is blocked");
    }
}
