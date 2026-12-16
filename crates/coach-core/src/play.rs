//! A game against the bot: the moves, how it ended, and what to save so it
//! can be carried on after the app is closed. The bot and the review that
//! runs underneath are kept beside it (the apps hold them in their own
//! locks so a long search never blocks the board); [`SavedPlay`] puts all
//! three together for the game store. See `docs/PLAY.md`.

use serde::{Deserialize, Serialize};
use shakmaty::uci::UciMove;
use shakmaty::{Chess, Move, Position};

use crate::bot::HumanBot;
use crate::facts;
use crate::game::{self, Side};
use crate::review::{LiveProgress, ReviewOptions};

/// How a game ended.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EndReason {
    Checkmate,
    Resigned,
    /// Ran out of time (imported games only: games here have no clock).
    Timeout,
    Stalemate,
    /// The same position three times.
    Repetition,
    /// Fifty moves each without a capture or a pawn move.
    FiftyMoves,
    /// Neither side has enough pieces left to checkmate.
    InsufficientMaterial,
    /// The players agreed a draw.
    Agreed,
    /// A player left the game.
    Abandoned,
    Other,
}

impl EndReason {
    /// The reasons that end a game drawn.
    pub fn is_draw(self) -> bool {
        matches!(
            self,
            EndReason::Stalemate
                | EndReason::Repetition
                | EndReason::FiftyMoves
                | EndReason::InsufficientMaterial
                | EndReason::Agreed
        )
    }
}

/// A finished game: why it ended and who won (None for a draw).
#[derive(Copy, Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct GameOver {
    pub reason: EndReason,
    pub winner: Option<Side>,
}

impl GameOver {
    /// The PGN result: "1-0", "0-1" or "1/2-1/2".
    pub fn result(&self) -> &'static str {
        match self.winner {
            Some(Side::White) => "1-0",
            Some(Side::Black) => "0-1",
            None => "1/2-1/2",
        }
    }
}

/// Whether the game is over in the last of `positions` (the whole game, the
/// start first): checkmate, stalemate, not enough pieces to mate, the
/// fifty-move rule, or the same position a third time. Draws by repetition
/// and the fifty-move rule are taken at once, as Lichess and chess.com do.
pub fn detect_end(positions: &[Chess]) -> Option<GameOver> {
    let pos = positions.last()?;
    if pos.is_checkmate() {
        return Some(GameOver {
            reason: EndReason::Checkmate,
            winner: Some(Side::from(pos.turn()).other()),
        });
    }
    let draw = |reason| {
        Some(GameOver {
            reason,
            winner: None,
        })
    };
    if pos.is_stalemate() {
        return draw(EndReason::Stalemate);
    }
    if pos.is_insufficient_material() {
        return draw(EndReason::InsufficientMaterial);
    }
    if pos.halfmoves() >= 100 {
        return draw(EndReason::FiftyMoves);
    }
    let key = position_key(pos);
    // A repeat is only possible since the last capture or pawn move.
    let back = pos.halfmoves() as usize + 1;
    let seen = positions
        .iter()
        .rev()
        .take(back)
        .filter(|p| position_key(p) == key)
        .count();
    if seen >= 3 {
        return draw(EndReason::Repetition);
    }
    None
}

/// What makes two positions the same for repetition: the pieces, the side
/// to move, castling rights and a capture en passant that can be made.
fn position_key(pos: &Chess) -> String {
    game::fen(pos)
        .split_whitespace()
        .take(4)
        .collect::<Vec<_>>()
        .join(" ")
}

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum PlayError {
    #[error("the game is over")]
    GameOver,
    #[error("it isn't {0}'s turn")]
    NotYourTurn(&'static str),
    #[error("{0} is not a legal move here")]
    IllegalMove(String),
    #[error("not a saved game: {0}")]
    BadSave(String),
}

/// The moves of a game against the bot and how it ended.
#[derive(Clone, Debug)]
pub struct PlaySession {
    /// The side the person plays.
    pub player: Side,
    /// The bot's level when the game started.
    pub bot_level: u16,
    positions: Vec<Chess>,
    moves: Vec<Move>,
    over: Option<GameOver>,
    hints: Vec<HintUse>,
}

/// A hint the player asked for: before which of their moves, and whether
/// they asked for the deeper hint too. Asking again before the same move
/// doesn't count twice.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct HintUse {
    /// The move it was for: its index in the game's moves (half-moves
    /// played before it).
    pub ply: u32,
    #[serde(default)]
    pub deeper: bool,
}

impl PlaySession {
    pub fn new(start: Chess, player: Side, bot_level: u16) -> PlaySession {
        let mut s = PlaySession {
            player,
            bot_level,
            positions: vec![start],
            moves: Vec::new(),
            over: None,
            hints: Vec::new(),
        };
        s.over = detect_end(&s.positions);
        s
    }

    pub fn start(&self) -> &Chess {
        &self.positions[0]
    }

    pub fn position(&self) -> &Chess {
        self.positions.last().expect("at least the start position")
    }

    /// Every position, the start first.
    pub fn positions(&self) -> &[Chess] {
        &self.positions
    }

    pub fn moves(&self) -> &[Move] {
        &self.moves
    }

    pub fn moves_uci(&self) -> Vec<String> {
        self.moves
            .iter()
            .map(|m| UciMove::from_standard(*m).to_string())
            .collect()
    }

    pub fn over(&self) -> Option<GameOver> {
        self.over
    }

    pub fn side_to_move(&self) -> Side {
        self.position().turn().into()
    }

    /// True when the game is on and it's the bot's move.
    pub fn bot_to_move(&self) -> bool {
        self.over.is_none() && self.side_to_move() != self.player
    }

    /// Play the next move for whoever's turn it is: `mover` must be that
    /// side. `mv` is UCI or SAN. Returns the move played.
    pub fn play(&mut self, mover: Side, mv: &str) -> Result<Move, PlayError> {
        if self.over.is_some() {
            return Err(PlayError::GameOver);
        }
        if self.side_to_move() != mover {
            return Err(PlayError::NotYourTurn(mover.name()));
        }
        let pos = self.position();
        let m = parse_move(pos, mv).ok_or_else(|| PlayError::IllegalMove(mv.trim().to_owned()))?;
        let mut next = pos.clone();
        next.play_unchecked(m);
        self.positions.push(next);
        self.moves.push(m);
        self.over = detect_end(&self.positions);
        Ok(m)
    }

    /// Notes a hint for the move the player is about to make (`deeper`:
    /// the second, deeper hint). Returns false when it isn't their turn.
    /// One per move however often they ask: the count is of moves they had
    /// help with.
    pub fn note_hint(&mut self, deeper: bool) -> bool {
        if self.over.is_some() || self.side_to_move() != self.player {
            return false;
        }
        let ply = self.moves.len() as u32;
        match self.hints.iter_mut().find(|h| h.ply == ply) {
            Some(h) => h.deeper |= deeper,
            None => self.hints.push(HintUse { ply, deeper }),
        }
        true
    }

    /// The hints asked for so far, oldest first.
    pub fn hints(&self) -> &[HintUse] {
        &self.hints
    }

    /// The person resigns.
    pub fn resign(&mut self) -> Result<GameOver, PlayError> {
        if self.over.is_some() {
            return Err(PlayError::GameOver);
        }
        let over = GameOver {
            reason: EndReason::Resigned,
            winner: Some(self.player.other()),
        };
        self.over = Some(over);
        Ok(over)
    }

    /// The game's moves and how it stands, to save.
    pub fn record(&self) -> PlayRecord {
        let start = game::fen(self.start());
        PlayRecord {
            player: self.player,
            bot_level: self.bot_level,
            start_fen: (start != game::fen(&Chess::default())).then_some(start),
            moves: self.moves_uci(),
            over: self.over,
            hints: self.hints.clone(),
        }
    }

    /// The game a [`PlayRecord`] saved.
    pub fn from_record(record: &PlayRecord) -> Result<PlaySession, PlayError> {
        let start = match &record.start_fen {
            Some(fen) => game::parse_fen(fen)
                .ok_or_else(|| PlayError::BadSave(format!("bad start position {fen}")))?,
            None => Chess::default(),
        };
        let mut s = PlaySession {
            player: record.player,
            bot_level: record.bot_level,
            positions: vec![start],
            moves: Vec::new(),
            over: None,
            hints: Vec::new(),
        };
        for mv in &record.moves {
            let pos = s.position();
            let m = facts::parse_uci(pos, mv)
                .ok_or_else(|| PlayError::BadSave(format!("{mv} is not legal there")))?;
            let mut next = pos.clone();
            next.play_unchecked(m);
            s.positions.push(next);
            s.moves.push(m);
        }
        // A resignation isn't on the board; anything else is worked out again.
        s.over = record
            .over
            .filter(|o| o.reason == EndReason::Resigned)
            .or_else(|| detect_end(&s.positions));
        s.hints = record
            .hints
            .iter()
            .copied()
            .filter(|h| h.ply as usize <= s.moves.len())
            .collect();
        Ok(s)
    }
}

/// A move in UCI or SAN, if legal in `pos`.
fn parse_move(pos: &Chess, mv: &str) -> Option<Move> {
    let mv = mv.trim();
    facts::parse_uci(pos, mv).or_else(|| {
        mv.parse::<shakmaty::san::SanPlus>()
            .ok()
            .and_then(|s| s.san.to_move(pos).ok())
    })
}

/// A game against the bot as saved: the moves, and while it is on, the bot
/// (its random state and what it has seen this game) and the review's
/// analysis so far.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PlayRecord {
    pub player: Side,
    pub bot_level: u16,
    /// None for the usual start.
    #[serde(default)]
    pub start_fen: Option<String>,
    /// UCI, in order.
    pub moves: Vec<String>,
    #[serde(default)]
    pub over: Option<GameOver>,
    /// The hints the player asked for (see [`HintUse`]).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub hints: Vec<HintUse>,
}

/// Everything needed to carry on a game against the bot.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SavedPlay {
    pub game: PlayRecord,
    /// The bot as it was after its last move. Dropped once the game is over.
    #[serde(default)]
    pub bot: Option<HumanBot>,
    /// The options the review under the game runs with.
    pub review_options: ReviewOptions,
    /// The review's analysis so far. Dropped once the review is saved.
    #[serde(default)]
    pub review: Option<LiveProgress>,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn play_all(s: &mut PlaySession, moves: &[&str]) {
        for m in moves {
            let side = s.side_to_move();
            s.play(side, m).unwrap_or_else(|e| panic!("{m}: {e}"));
        }
    }

    #[test]
    fn checkmate_ends_the_game() {
        let mut s = PlaySession::new(Chess::default(), Side::White, 800);
        play_all(&mut s, &["e4", "e5", "Qh5", "Nc6", "Bc4", "Nf6"]);
        assert!(s.over().is_none());
        s.play(Side::White, "h5f7").unwrap();
        let over = s.over().unwrap();
        assert_eq!(over.reason, EndReason::Checkmate);
        assert_eq!(over.winner, Some(Side::White));
        assert_eq!(over.result(), "1-0");
        assert_eq!(s.play(Side::Black, "e8e7"), Err(PlayError::GameOver));
    }

    #[test]
    fn turns_are_kept() {
        let mut s = PlaySession::new(Chess::default(), Side::Black, 800);
        assert!(s.bot_to_move());
        assert_eq!(
            s.play(Side::Black, "e5"),
            Err(PlayError::NotYourTurn("Black"))
        );
        assert!(matches!(
            s.play(Side::White, "e2e5"),
            Err(PlayError::IllegalMove(_))
        ));
        s.play(Side::White, "e2e4").unwrap();
        assert!(!s.bot_to_move());
    }

    #[test]
    fn threefold_repetition_is_a_draw() {
        let mut s = PlaySession::new(Chess::default(), Side::White, 800);
        play_all(&mut s, &["Nf3", "Nf6", "Ng1", "Ng8", "Nf3", "Nf6", "Ng1"]);
        assert!(s.over().is_none(), "the start has been seen twice so far");
        s.play(Side::Black, "Ng8").unwrap();
        assert_eq!(
            s.over(),
            Some(GameOver {
                reason: EndReason::Repetition,
                winner: None
            })
        );
        assert_eq!(s.over().unwrap().result(), "1/2-1/2");
    }

    #[test]
    fn stalemate_fifty_moves_and_bare_kings() {
        let stale = game::parse_fen("7k/5Q2/6K1/8/8/8/8/8 b - - 0 1").unwrap();
        assert_eq!(detect_end(&[stale]).unwrap().reason, EndReason::Stalemate);

        let fifty = game::parse_fen("4k3/8/8/8/8/8/R7/4K3 w - - 100 80").unwrap();
        assert_eq!(detect_end(&[fifty]).unwrap().reason, EndReason::FiftyMoves);
        let not_yet = game::parse_fen("4k3/8/8/8/8/8/R7/4K3 w - - 99 80").unwrap();
        assert_eq!(detect_end(&[not_yet]), None);

        // Taking the last pawn leaves king and knight against king.
        let start = game::parse_fen("4k3/8/8/8/8/8/3p4/4K1N1 w - - 0 1").unwrap();
        let mut s = PlaySession::new(start, Side::White, 800);
        s.play(Side::White, "Kxd2").unwrap();
        assert_eq!(s.over().unwrap().reason, EndReason::InsufficientMaterial);
    }

    /// Plays the first legal move at an even score, and counts its searches.
    struct FirstMove(usize);
    impl crate::Engine for FirstMove {
        fn name(&self) -> String {
            "first move".into()
        }
        fn analyse(
            &mut self,
            fen: &str,
            _: &crate::SearchLimits,
            _: u32,
        ) -> Result<crate::Analysis, crate::EngineError> {
            self.0 += 1;
            let pos = game::parse_fen(fen).unwrap();
            let pv: Vec<String> = pos
                .legal_moves()
                .first()
                .map(|m| UciMove::from_standard(*m).to_string())
                .into_iter()
                .collect();
            if pv.is_empty() {
                return Ok(crate::Analysis::default());
            }
            Ok(crate::review::analysis(vec![(
                crate::Score::Cp(0),
                pv.iter().map(String::as_str).collect(),
            )]))
        }
    }

    #[test]
    fn review_progress_survives_a_save() {
        use crate::review::LiveReview;
        let mut s = PlaySession::new(Chess::default(), Side::White, 800);
        play_all(&mut s, &["e4", "e5", "Nf3"]);
        let mut live = LiveReview::new(Chess::default(), ReviewOptions::default());
        for &m in s.moves() {
            live.push_move(m);
        }
        let mut engine = FirstMove(0);
        live.analyse_next(&mut engine).unwrap();
        live.analyse_next(&mut engine).unwrap();
        live.analyse_next(&mut engine).unwrap();
        assert_eq!(live.pending(), 1);
        let json = serde_json::to_string(&live.progress()).unwrap();

        let mut again = LiveReview::new(Chess::default(), ReviewOptions::default());
        for &m in s.moves() {
            again.push_move(m);
        }
        again.restore_progress(serde_json::from_str(&json).unwrap());
        assert_eq!(again.pending(), 1);
        assert_eq!(again.judgement(1), live.judgement(1));
        assert!(again.judgement(1).is_some());
        let before = engine.0;
        again.analyse_next(&mut engine).unwrap();
        assert_eq!(engine.0, before + 1, "only the position left is analysed");
        assert_eq!(again.pending(), 0);
    }

    #[test]
    fn hints_count_once_a_move_and_are_saved() {
        let mut s = PlaySession::new(Chess::default(), Side::White, 800);
        assert!(s.note_hint(false));
        assert!(s.note_hint(true), "the deeper hint for the same move");
        assert!(s.note_hint(false), "asking again");
        assert_eq!(
            s.hints(),
            &[HintUse {
                ply: 0,
                deeper: true
            }]
        );
        play_all(&mut s, &["e4"]);
        assert!(!s.note_hint(false), "not on the bot's turn");
        play_all(&mut s, &["e5"]);
        assert!(s.note_hint(false));
        assert_eq!(s.hints().len(), 2);
        assert_eq!(
            s.hints()[1],
            HintUse {
                ply: 2,
                deeper: false
            }
        );

        let json = serde_json::to_string(&s.record()).unwrap();
        let back = PlaySession::from_record(&serde_json::from_str(&json).unwrap()).unwrap();
        assert_eq!(back.hints(), s.hints());
        // Saves from before hints read as none.
        let old = r#"{"player":"white","bot_level":800,"moves":["e2e4"]}"#;
        let back = PlaySession::from_record(&serde_json::from_str(old).unwrap()).unwrap();
        assert!(back.hints().is_empty());
        s.resign().unwrap();
        assert!(!s.note_hint(false), "not once the game is over");
    }

    #[test]
    fn resigning_and_saving() {
        let mut s = PlaySession::new(Chess::default(), Side::Black, 900);
        play_all(&mut s, &["d4", "Nf6", "c4"]);
        let saved = s.record();
        assert_eq!(saved.start_fen, None);
        assert_eq!(saved.moves, vec!["d2d4", "g8f6", "c2c4"]);
        let back = PlaySession::from_record(&saved).unwrap();
        assert_eq!(back.moves(), s.moves());
        assert_eq!(back.bot_level, 900);

        let over = s.resign().unwrap();
        assert_eq!(over.winner, Some(Side::White));
        let json = serde_json::to_string(&s.record()).unwrap();
        let back = PlaySession::from_record(&serde_json::from_str(&json).unwrap()).unwrap();
        assert_eq!(back.over(), Some(over));
    }
}
