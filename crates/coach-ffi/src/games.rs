// SPDX-License-Identifier: GPL-3.0-or-later
//! The player's saved games for Swift: games played against the bot and
//! games imported from chess.com, kept in a folder for review. See
//! `docs/PLAY.md` and `coach_core::games`.

use std::sync::Arc;

use coach_core::games as cgs;
use coach_core::openings as co;
use coach_core::play as cp;
use coach_core::review as cr;

use crate::types::{GameReview, Opening, Side, SideSummary};

/// How a game ended.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash, uniffi::Enum)]
pub enum EndReason {
    Checkmate,
    Resigned,
    /// Ran out of time (imported games only).
    Timeout,
    Stalemate,
    /// The same position three times.
    Repetition,
    /// Fifty moves each without a capture or a pawn move.
    FiftyMoves,
    /// Neither side can checkmate with what's left.
    InsufficientMaterial,
    /// The players agreed a draw.
    Agreed,
    Abandoned,
    Other,
}

impl From<cp::EndReason> for EndReason {
    fn from(r: cp::EndReason) -> Self {
        match r {
            cp::EndReason::Checkmate => EndReason::Checkmate,
            cp::EndReason::Resigned => EndReason::Resigned,
            cp::EndReason::Timeout => EndReason::Timeout,
            cp::EndReason::Stalemate => EndReason::Stalemate,
            cp::EndReason::Repetition => EndReason::Repetition,
            cp::EndReason::FiftyMoves => EndReason::FiftyMoves,
            cp::EndReason::InsufficientMaterial => EndReason::InsufficientMaterial,
            cp::EndReason::Agreed => EndReason::Agreed,
            cp::EndReason::Abandoned => EndReason::Abandoned,
            cp::EndReason::Other => EndReason::Other,
        }
    }
}

impl From<EndReason> for cp::EndReason {
    fn from(r: EndReason) -> Self {
        match r {
            EndReason::Checkmate => cp::EndReason::Checkmate,
            EndReason::Resigned => cp::EndReason::Resigned,
            EndReason::Timeout => cp::EndReason::Timeout,
            EndReason::Stalemate => cp::EndReason::Stalemate,
            EndReason::Repetition => cp::EndReason::Repetition,
            EndReason::FiftyMoves => cp::EndReason::FiftyMoves,
            EndReason::InsufficientMaterial => cp::EndReason::InsufficientMaterial,
            EndReason::Agreed => cp::EndReason::Agreed,
            EndReason::Abandoned => cp::EndReason::Abandoned,
            EndReason::Other => cp::EndReason::Other,
        }
    }
}

/// A finished game: why it ended, and the winner (nil for a draw).
#[derive(Copy, Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct GameOver {
    pub reason: EndReason,
    pub winner: Option<Side>,
}

impl From<cp::GameOver> for GameOver {
    fn from(o: cp::GameOver) -> Self {
        GameOver {
            reason: o.reason.into(),
            winner: o.winner.map(Into::into),
        }
    }
}

#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash, uniffi::Enum)]
pub enum SavedGameKind {
    /// Played here against the bot.
    Played,
    /// Imported from chess.com.
    ChessCom,
}

impl From<cgs::GameKind> for SavedGameKind {
    fn from(k: cgs::GameKind) -> Self {
        match k {
            cgs::GameKind::Played => SavedGameKind::Played,
            cgs::GameKind::ChessCom => SavedGameKind::ChessCom,
        }
    }
}

/// The result for the player.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash, uniffi::Enum)]
pub enum PlayerResult {
    Won,
    Lost,
    Drew,
}

impl From<cgs::PlayerResult> for PlayerResult {
    fn from(r: cgs::PlayerResult) -> Self {
        match r {
            cgs::PlayerResult::Won => PlayerResult::Won,
            cgs::PlayerResult::Lost => PlayerResult::Lost,
            cgs::PlayerResult::Drew => PlayerResult::Drew,
        }
    }
}

/// One line of the list of games.
#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct SavedGameSummary {
    pub id: String,
    pub kind: SavedGameKind,
    /// The side the player had, when known.
    pub player: Option<Side>,
    /// The opponent's name, for a person (a chess.com username).
    pub opponent_name: Option<String>,
    /// The opponent's rating where they played (chess.com's scale).
    pub opponent_rating: Option<u16>,
    /// The bot's level, for a game against the bot.
    pub bot_level: Option<u16>,
    /// Nil while the game is still being played.
    pub result: Option<PlayerResult>,
    pub end: Option<EndReason>,
    /// Half-moves played.
    pub plies: u32,
    /// When the game was last played, in seconds since 1970.
    pub date: u64,
    pub url: Option<String>,
    /// "rapid", "blitz", "bullet" or "daily", for an import.
    pub time_class: Option<String>,
    /// A finished review is saved with it, so it opens at once.
    pub has_review: bool,
    /// That review was made by this app's judging; an older one is made
    /// again when the game is opened or looked through.
    pub review_is_current: bool,
    /// It has counted toward the skill profile.
    pub recorded: bool,
    /// The position now, for a game still being played (to draw it).
    pub fen: Option<String>,
    /// Moves the player asked for a hint on, in a game against the bot.
    pub hints_used: u32,
    /// Those moves, as indexes into the game's moves, for
    /// `SkillTracker.record_game`.
    pub hinted_plies: Vec<u32>,
}

impl From<cgs::GameSummary> for SavedGameSummary {
    fn from(g: cgs::GameSummary) -> Self {
        SavedGameSummary {
            id: g.id,
            kind: g.kind.into(),
            player: g.player.map(Into::into),
            opponent_name: g.opponent.name,
            opponent_rating: g.opponent.rating,
            bot_level: g.opponent.bot_level,
            result: g.result.map(Into::into),
            end: g.end.map(Into::into),
            plies: g.plies,
            date: g.date,
            url: g.url,
            time_class: g.time_class,
            has_review: g.has_review,
            review_is_current: g.review_is_current,
            recorded: g.recorded,
            fen: g.fen,
            hints_used: g.hints.len() as u32,
            hinted_plies: g.hints.iter().map(|h| h.ply).collect(),
        }
    }
}

#[derive(Debug, thiserror::Error, uniffi::Error)]
pub enum GameStoreError {
    /// The folder or a file couldn't be read or written.
    #[error("{message}")]
    Io { message: String },
    #[error("{message}")]
    NotFound { message: String },
    #[error("{message}")]
    BadData { message: String },
    /// From a chess.com import: a bad username or an unexpected reply.
    #[error("{message}")]
    ChessCom { message: String },
}

impl From<cgs::StoreError> for GameStoreError {
    fn from(e: cgs::StoreError) -> Self {
        let message = e.to_string();
        match e {
            cgs::StoreError::Io(_) => GameStoreError::Io { message },
            cgs::StoreError::NotFound(_) => GameStoreError::NotFound { message },
            cgs::StoreError::BadData(_) => GameStoreError::BadData { message },
        }
    }
}

// The review comes back from Swift to be kept with its game, so it is
// converted this way too, field for field as in types.rs.
impl From<SideSummary> for cr::SideSummary {
    fn from(s: SideSummary) -> Self {
        cr::SideSummary {
            moves: s.moves as usize,
            accuracy: s.accuracy,
            inaccuracies: s.inaccuracies as usize,
            mistakes: s.mistakes as usize,
            blunders: s.blunders as usize,
        }
    }
}

impl From<Opening> for co::Opening {
    fn from(o: Opening) -> Self {
        co::Opening {
            eco: o.eco,
            name: o.name,
            ply: o.ply as usize,
        }
    }
}

impl From<GameReview> for cr::GameReview {
    fn from(r: GameReview) -> Self {
        let indexes = |v: Vec<u32>| v.into_iter().map(|i| i as usize).collect();
        cr::GameReview {
            judging: r.judging,
            headers: r.headers.into(),
            engine: r.engine,
            options: r.options.into(),
            moves: r.moves.into_iter().map(Into::into).collect(),
            key_moments: indexes(r.key_moments),
            great_moves: indexes(r.great_moves),
            white: r.white.into(),
            black: r.black.into(),
            evals_white: r.evals_white.into_iter().map(Into::into).collect(),
            opening: r.opening.map(Into::into),
        }
    }
}

/// The player's saved games: a folder, one file per game. Safe to share
/// between screens; every write is atomic.
#[derive(uniffi::Object)]
pub struct GameLibrary {
    pub(crate) store: cgs::GameStore,
}

#[uniffi::export]
impl GameLibrary {
    /// The games in `folder` (made if it isn't there).
    #[uniffi::constructor]
    pub fn open(folder: String) -> Result<Arc<Self>, GameStoreError> {
        Ok(Arc::new(GameLibrary {
            store: cgs::GameStore::open(folder)?,
        }))
    }

    /// Every game, newest first: the unfinished one too.
    pub fn list(&self) -> Vec<SavedGameSummary> {
        self.store.list().into_iter().map(Into::into).collect()
    }

    /// The game being played, if any (`resume_play_game` carries it on).
    pub fn unfinished(&self) -> Option<SavedGameSummary> {
        let id = self.store.unfinished()?.id;
        self.list().into_iter().find(|g| g.id == id)
    }

    /// The game as PGN, for reviewing it.
    pub fn pgn(&self, id: String) -> Result<String, GameStoreError> {
        Ok(self.store.load(&id)?.pgn)
    }

    /// The finished review saved with the game, if any.
    pub fn review(&self, id: String) -> Result<Option<GameReview>, GameStoreError> {
        Ok(self.store.load_review(&id)?.map(Into::into))
    }

    /// Keep a finished review with its game, so it opens at once next time.
    pub fn save_review(&self, id: String, review: GameReview) -> Result<(), GameStoreError> {
        let review: cr::GameReview = review.into();
        let locked = self.store.locked();
        locked.save_review(&id, &review)?;
        // A game against the bot no longer needs the review's analysis.
        let mut game = locked.load(&id)?;
        let finished = game.result.is_some();
        if let Some(play) = game
            .play
            .as_mut()
            .filter(|p| finished && p.review.is_some())
        {
            play.review = None;
            locked.save(&game)?;
        }
        Ok(())
    }

    /// Note that the game has counted toward the skill profile, so it is
    /// never added twice. (`claim_recording` does this before recording.)
    pub fn mark_recorded(&self, id: String) -> Result<(), GameStoreError> {
        let locked = self.store.locked();
        let mut game = locked.load(&id)?;
        if !game.recorded {
            game.recorded = true;
            locked.save(&game)?;
        }
        Ok(())
    }

    /// Before adding the game to the skill profile: true when it may be
    /// added, and it is marked recorded at once, so no other screen (or
    /// copy of the app) adds it too; false when it counted already or is
    /// being added. Every true is followed by `finish_recording`.
    pub fn claim_recording(&self, id: String) -> Result<bool, GameStoreError> {
        Ok(self.store.claim_recording(&id)?)
    }

    /// The recording `claim_recording` allowed is over. `counted` false
    /// (it failed) takes the mark off, so it is tried again later.
    pub fn finish_recording(&self, id: String, counted: bool) -> Result<(), GameStoreError> {
        Ok(self.store.finish_recording(&id, counted)?)
    }

    /// Delete a game and its review.
    pub fn delete(&self, id: String) -> Result<(), GameStoreError> {
        Ok(self.store.delete(&id)?)
    }

    /// Delete finished games beyond the newest `keep` of each kind (games
    /// against the bot and imports are counted apart), never the
    /// unfinished one or one being recorded. Returns how many went.
    pub fn prune(&self, keep: u32) -> u32 {
        self.store.prune(keep as usize) as u32
    }
}

/// How many finished games of each kind are kept (100).
#[uniffi::export]
pub fn games_kept() -> u32 {
    cgs::KEEP_FINISHED as u32
}
