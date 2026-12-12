//! The engine boundary.
//!
//! The core never talks to Stockfish directly: it asks an [`Engine`] to
//! analyse a position and gets back plain data. The in-process Stockfish
//! (`coach-stockfish`), an external UCI engine (`coach-uci`) and test fakes all
//! implement the same trait.

use std::time::Duration;

use serde::{Deserialize, Serialize};

/// An engine evaluation, always from the point of view of the side to move
/// in the position it belongs to.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", content = "value", rename_all = "snake_case")]
pub enum Score {
    /// Centipawns. Positive is good for the side to move.
    Cp(i32),
    /// Moves to mate. Positive: the side to move mates. Negative: the side to
    /// move gets mated. `Mate(0)` means the side to move is already mated.
    Mate(i32),
}

impl Score {
    /// The same evaluation seen from the other side.
    pub fn flip(self) -> Score {
        match self {
            Score::Cp(cp) => Score::Cp(-cp),
            Score::Mate(m) => Score::Mate(-m),
        }
    }

    /// Expected score for the side to move, from 0.0 (lost) to 1.0 (won).
    ///
    /// Uses the logistic curve Lichess uses to turn centipawns into winning
    /// chances, which is calibrated on human games. Mates count as fully won
    /// or lost.
    pub fn win_chance(self) -> f64 {
        match self {
            Score::Cp(cp) => {
                let cp = f64::from(cp.clamp(-1000, 1000));
                1.0 / (1.0 + (-0.003_682_08 * cp).exp())
            }
            Score::Mate(m) if m > 0 => 1.0,
            Score::Mate(_) => 0.0,
        }
    }

    /// Short human form, e.g. `+1.25`, `-0.40`, `#3`, `#-2`.
    pub fn display(self) -> String {
        match self {
            Score::Cp(cp) => format!("{:+.2}", f64::from(cp) / 100.0),
            Score::Mate(m) => format!("#{m}"),
        }
    }
}

/// Limits for one search. At least one should be set.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SearchLimits {
    pub depth: Option<u32>,
    pub nodes: Option<u64>,
    pub movetime: Option<Duration>,
}

impl SearchLimits {
    pub fn depth(depth: u32) -> Self {
        SearchLimits { depth: Some(depth), ..Default::default() }
    }

    pub fn movetime(time: Duration) -> Self {
        SearchLimits { movetime: Some(time), ..Default::default() }
    }

    pub fn is_empty(&self) -> bool {
        self.depth.is_none() && self.nodes.is_none() && self.movetime.is_none()
    }
}

/// One principal variation.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct EngineLine {
    /// 1 for the best line, 2 for the second best, and so on.
    pub rank: u32,
    pub depth: u32,
    pub score: Score,
    /// Moves in UCI notation, starting with the move this line recommends.
    pub pv: Vec<String>,
    /// Win/draw/loss per mille for the side to move, when the engine reports it.
    pub wdl: Option<[u16; 3]>,
}

/// The engine's view of one position.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Analysis {
    /// Best line first.
    pub lines: Vec<EngineLine>,
}

impl Analysis {
    pub fn best(&self) -> Option<&EngineLine> {
        self.lines.first()
    }
}

#[derive(Debug, thiserror::Error)]
pub enum EngineError {
    #[error("engine is not ready: {0}")]
    NotReady(String),
    #[error("engine rejected the position: {0}")]
    BadPosition(String),
    #[error("engine failed: {0}")]
    Failed(String),
}

/// Anything that can analyse a chess position.
pub trait Engine {
    /// A short name for reports, e.g. "Stockfish 19".
    fn name(&self) -> String;

    /// Analyse the position given as a FEN, returning up to `multipv` lines,
    /// best first. A position with no legal moves returns no lines.
    fn analyse(
        &mut self,
        fen: &str,
        limits: &SearchLimits,
        multipv: u32,
    ) -> Result<Analysis, EngineError>;

    /// Forget hash and history, e.g. before a new game.
    fn new_game(&mut self) -> Result<(), EngineError> {
        Ok(())
    }
}

impl<E: Engine + ?Sized> Engine for Box<E> {
    fn name(&self) -> String {
        (**self).name()
    }
    fn analyse(
        &mut self,
        fen: &str,
        limits: &SearchLimits,
        multipv: u32,
    ) -> Result<Analysis, EngineError> {
        (**self).analyse(fen, limits, multipv)
    }
    fn new_game(&mut self) -> Result<(), EngineError> {
        (**self).new_game()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn win_chance_is_symmetric_and_bounded() {
        assert!((Score::Cp(0).win_chance() - 0.5).abs() < 1e-9);
        let a = Score::Cp(150).win_chance();
        let b = Score::Cp(-150).win_chance();
        assert!((a + b - 1.0).abs() < 1e-9);
        assert!(a > 0.6 && a < 0.7);
        assert_eq!(Score::Mate(3).win_chance(), 1.0);
        assert_eq!(Score::Mate(-1).win_chance(), 0.0);
    }

    #[test]
    fn display() {
        assert_eq!(Score::Cp(125).display(), "+1.25");
        assert_eq!(Score::Cp(-40).display(), "-0.40");
        assert_eq!(Score::Mate(-2).display(), "#-2");
    }
}
