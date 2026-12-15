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

/// Remembers analyses by position, so the same position always gets the
/// same answer. Stockfish with several threads (or a warm hash) can disagree
/// with itself from one search to the next; without this, a move judged in a
/// review could get another verdict when the player tries it again.
///
/// A cached analysis is reused when it searched at least as deep as asked and
/// has at least as many lines. Deeper results replace shallower ones.
pub struct CachedEngine<E> {
    inner: E,
    entries: std::collections::HashMap<String, (u32, Analysis)>,
    capacity: usize,
}

impl<E: Engine> CachedEngine<E> {
    pub fn new(inner: E) -> Self {
        Self::with_capacity(inner, 4096)
    }

    pub fn with_capacity(inner: E, capacity: usize) -> Self {
        CachedEngine {
            inner,
            entries: Default::default(),
            capacity: capacity.max(1),
        }
    }

    pub fn inner(&self) -> &E {
        &self.inner
    }

    pub fn inner_mut(&mut self) -> &mut E {
        &mut self.inner
    }

    /// Forget every remembered analysis.
    pub fn clear(&mut self) {
        self.entries.clear();
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// The first four FEN fields: the same position with other move
    /// counters is the same position.
    fn key(fen: &str) -> String {
        fen.split_whitespace().take(4).collect::<Vec<_>>().join(" ")
    }

    fn searched_depth(a: &Analysis) -> u32 {
        a.lines.first().map_or(0, |l| l.depth)
    }
}

impl<E: Engine> Engine for CachedEngine<E> {
    fn name(&self) -> String {
        self.inner.name()
    }

    fn analyse(
        &mut self,
        fen: &str,
        limits: &SearchLimits,
        multipv: u32,
    ) -> Result<Analysis, EngineError> {
        // Only depth-limited searches give the same answer every time; node
        // and time budgets go straight to the engine.
        if limits.nodes.is_some() || limits.movetime.is_some() || limits.depth.is_none() {
            return self.inner.analyse(fen, limits, multipv);
        }
        let depth = limits.depth.unwrap_or(0);
        let key = Self::key(fen);
        let multipv = multipv.max(1);
        if let Some((lines, cached)) = self.entries.get(&key)
            && *lines >= multipv
            && Self::searched_depth(cached) >= depth
        {
            let mut a = cached.clone();
            a.lines.truncate(multipv as usize);
            return Ok(a);
        }
        let a = self.inner.analyse(fen, limits, multipv)?;
        // A search that was stopped early is not worth remembering.
        let complete = Self::searched_depth(&a) >= depth;
        if complete && !a.lines.is_empty() {
            // Keep the deeper search, or the one with more lines when the
            // old one is too narrow to answer this kind of request.
            let better = self.entries.get(&key).is_none_or(|(old_lines, old)| {
                Self::searched_depth(&a) >= Self::searched_depth(old) || multipv > *old_lines
            });
            if better {
                if self.entries.len() >= self.capacity && !self.entries.contains_key(&key) {
                    self.entries.clear();
                }
                self.entries.insert(key, (multipv, a.clone()));
            }
        }
        Ok(a)
    }

    /// Clears the engine's hash, but keeps the remembered analyses: they are
    /// facts about positions, not about one game.
    fn new_game(&mut self) -> Result<(), EngineError> {
        self.inner.new_game()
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

    /// Gives a different score on every call, like a multi-threaded search.
    struct Flaky(i32, u32);

    impl Engine for Flaky {
        fn name(&self) -> String {
            "flaky".into()
        }
        fn analyse(
            &mut self,
            _fen: &str,
            limits: &SearchLimits,
            multipv: u32,
        ) -> Result<Analysis, EngineError> {
            self.0 += 1;
            self.1 += 1;
            let depth = limits.depth.unwrap_or(10);
            Ok(Analysis {
                lines: (1..=multipv)
                    .map(|rank| EngineLine {
                        rank,
                        depth,
                        score: Score::Cp(self.0),
                        pv: vec!["e2e4".into()],
                        wdl: None,
                    })
                    .collect(),
            })
        }
    }

    #[test]
    fn cache_gives_one_answer_per_position() {
        let mut e = CachedEngine::new(Flaky(0, 0));
        let fen = "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1";
        let a = e.analyse(fen, &SearchLimits::depth(12), 3).unwrap();
        // Same position, other move counters, fewer lines: same answer.
        let b = e
            .analyse(
                "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 5 9",
                &SearchLimits::depth(10),
                2,
            )
            .unwrap();
        assert_eq!(b.lines[0].score, a.lines[0].score);
        assert_eq!(b.lines.len(), 2);
        assert_eq!(e.inner().1, 1);
        // Deeper or more lines: search again, and remember the deeper one.
        let c = e.analyse(fen, &SearchLimits::depth(20), 3).unwrap();
        assert_ne!(c.lines[0].score, a.lines[0].score);
        let d = e.analyse(fen, &SearchLimits::depth(14), 3).unwrap();
        assert_eq!(d, c);
        e.analyse(fen, &SearchLimits::depth(20), 5).unwrap();
        assert_eq!(e.inner().1, 3);
        e.new_game().unwrap();
        assert_eq!(e.len(), 1);
    }

    #[test]
    fn display() {
        assert_eq!(Score::Cp(125).display(), "+1.25");
        assert_eq!(Score::Cp(-40).display(), "-0.40");
        assert_eq!(Score::Mate(-2).display(), "#-2");
    }
}
