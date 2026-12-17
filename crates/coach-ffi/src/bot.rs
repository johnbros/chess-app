// SPDX-License-Identifier: GPL-3.0-or-later
//! The bot to play against, for Swift: plays like a person at its level,
//! with slips and missed chances at the rates real players make them. See
//! `docs/BOT.md`.

use std::sync::{Arc, Mutex};

use coach_core::bot as cb;
use shakmaty::{Chess, Move, Position};

use crate::profile::SkillArea;
use crate::types::Concept;
use crate::{CoachEngine, CoachError, HumanPlayers, lock, parse_move, position};

/// Why the bot played its move.
#[derive(Copy, Clone, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum BotMoveKind {
    /// A sound move a person at the level would play.
    Natural,
    /// The only legal move.
    Forced,
    /// A slip that loses a mistake's worth.
    Mistake,
    /// A slip that loses a blunder's worth.
    Blunder,
    /// The player had just blundered and the bot didn't take the chance.
    MissedChance,
    /// None of the likely moves was sound: the engine's move.
    EngineMove,
}

impl From<cb::BotMoveKind> for BotMoveKind {
    fn from(k: cb::BotMoveKind) -> Self {
        match k {
            cb::BotMoveKind::Natural => BotMoveKind::Natural,
            cb::BotMoveKind::Forced => BotMoveKind::Forced,
            cb::BotMoveKind::Mistake => BotMoveKind::Mistake,
            cb::BotMoveKind::Blunder => BotMoveKind::Blunder,
            cb::BotMoveKind::MissedChance => BotMoveKind::MissedChance,
            cb::BotMoveKind::EngineMove => BotMoveKind::EngineMove,
        }
    }
}

#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct BotMove {
    pub uci: String,
    pub san: String,
    pub kind: BotMoveKind,
    /// Maia's chance a person at the level plays it.
    pub human_chance: f32,
    /// Winning chances it gives up, on Lichess's -1 to 1 scale.
    pub drop: f32,
    /// For a slip: what the punishment is.
    pub concept: Option<Concept>,
    /// For a slip: the kind of chance the player is working on.
    pub teaches: bool,
}

impl From<cb::BotMove> for BotMove {
    fn from(m: cb::BotMove) -> Self {
        BotMove {
            uci: m.uci,
            san: m.san,
            kind: m.kind.into(),
            human_chance: m.human_chance,
            drop: m.drop,
            concept: m.concept.map(Into::into),
            teaches: m.teaches,
        }
    }
}

/// One game against the bot. Make a new one per game.
#[derive(uniffi::Object)]
pub struct BotOpponent {
    bot: Mutex<cb::HumanBot>,
    players: Arc<HumanPlayers>,
}

#[uniffi::export]
impl BotOpponent {
    /// A bot at `level` (up to 2600; above that, play Stockfish held to the
    /// rating, see `BotSettings`). `teach` are the areas its slips should
    /// leave chances in (`SkillTracker.teachingAreas()`). `seed` makes the
    /// game repeatable.
    #[uniffi::constructor]
    pub fn new(level: u16, players: Arc<HumanPlayers>, teach: Vec<SkillArea>, seed: u64) -> Result<Arc<Self>, CoachError> {
        if players.inner.is_empty() {
            return Err(CoachError::EngineNotReady { message: "no Maia networks are loaded".into() });
        }
        let bot = cb::HumanBot::new(level, &players.inner, seed)
            .ok_or_else(|| CoachError::BadLevel {
                message: format!("the human-like bot plays up to {}, not {level}; use Stockfish above that", cb::BOT_HIGHEST),
            })?
            .with_teaching(cb::Teaching { areas: teach.into_iter().map(Into::into).collect(), topics: Vec::new() });
        Ok(Arc::new(BotOpponent { bot: Mutex::new(bot), players }))
    }

    /// A bot saved with `savedState`, to carry on a game that was put away.
    #[uniffi::constructor]
    pub fn restore(saved: String, players: Arc<HumanPlayers>) -> Result<Arc<Self>, CoachError> {
        let bot: cb::HumanBot = serde_json::from_str(&saved)
            .map_err(|e| CoachError::BadLevel { message: format!("not a saved bot: {e}") })?;
        Ok(Arc::new(BotOpponent { bot: Mutex::new(bot), players }))
    }

    /// The bot's state (its level, rates and what it has seen this game),
    /// to save with a game that is put away. Every `choose` changes it.
    pub fn saved_state(&self) -> String {
        serde_json::to_string(&*lock(&self.bot)).unwrap_or_default()
    }

    pub fn level(&self) -> u16 {
        lock(&self.bot).level
    }

    /// The bot's move after `moves` (UCI or SAN) from `start_fen` (the
    /// usual start when nil). Ask once per move: each call moves the bot's
    /// game on (its random choices and how often it has slipped).
    pub fn choose(&self, engine: Arc<CoachEngine>, start_fen: Option<String>, moves: Vec<String>) -> Result<BotMove, CoachError> {
        let start = match start_fen {
            Some(f) => position(&f)?,
            None => Chess::default(),
        };
        let mut history = vec![start];
        let mut last: Option<Move> = None;
        for m in &moves {
            let pos = history.last().expect("start").clone();
            let mv = parse_move(&pos, m)?;
            let mut next = pos;
            next.play_unchecked(mv);
            history.push(next);
            last = Some(mv);
        }
        let mut bot = lock(&self.bot);
        let model = self.players.inner.clone();
        let m = engine.with(|e| bot.choose(&history, last, e, &model))?;
        Ok(m.into())
    }
}
