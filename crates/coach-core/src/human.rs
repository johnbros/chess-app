//! What players at a given rating would really play.
//!
//! Stockfish answers "what is the best move?". A coach for players rated
//! 400 to 1600 also needs "what would someone at your level play?": a
//! blunder that most opponents at 700 never notice teaches something
//! different from one that everybody punishes. [`HumanModel`] holds one or
//! more Maia networks (see [`crate::maia`]) and answers for any rating:
//! the nearest network, made a little more random for ratings below the
//! lowest one (Maia-1's lowest is 1100), which is an approximation and is
//! marked as such.

use std::path::Path;

use serde::{Deserialize, Serialize};
use shakmaty::{Chess, Move, Position};

use crate::maia::{MaiaError, MaiaNet};
use crate::story::LineStory;

/// How much flatter the move choice gets per 100 rating points below the
/// lowest network. 700 against an 1100 network gives temperature 1.5.
const TEMPERATURE_PER_100: f32 = 0.125;
const MAX_TEMPERATURE: f32 = 2.0;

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
    /// True when the level is below every network, so the answer is the
    /// lowest network made more random: a guess, not a trained model.
    pub approximate: bool,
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

    /// The network and temperature used for `level`.
    pub fn pick(&self, level: u16) -> Option<HumanPick> {
        let lowest = self.nets.first()?.0;
        let nearest = self.nets.iter().min_by_key(|(r, _)| r.abs_diff(level))?.0;
        if level < lowest {
            let t = 1.0 + f32::from(lowest - level) / 100.0 * TEMPERATURE_PER_100;
            Some(HumanPick { level, model_rating: lowest, temperature: t.min(MAX_TEMPERATURE), approximate: true })
        } else {
            Some(HumanPick { level, model_rating: nearest, temperature: 1.0, approximate: false })
        }
    }

    /// How likely a player at `level` is to play each legal move in the last
    /// position of `history` (oldest first), most likely first.
    pub fn move_probs(&self, history: &[Chess], level: u16) -> Vec<(Move, f32)> {
        let Some(pick) = self.pick(level) else { return Vec::new() };
        let net = &self.nets.iter().find(|(r, _)| *r == pick.model_rating).expect("picked").1;
        net.move_probs_with_temperature(history, pick.temperature)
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
    #[serde(flatten)]
    pub pick: HumanPick,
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
