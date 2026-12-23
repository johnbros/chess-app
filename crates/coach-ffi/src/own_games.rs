// SPDX-License-Identifier: GPL-3.0-or-later
//! The player's own games for Swift: positions they got wrong, brought back
//! as practice on a schedule, and the report on what keeps costing them.
//! See `docs/OWN_GAMES.md` and `coach_core::own_games`.

use std::sync::{Arc, Mutex};

use coach_core::own_games as og;
use coach_core::report as rp;

use crate::games::{GameLibrary, SavedGameKind};
use crate::practice::PracticePosition;
use crate::profile::SkillArea;
use crate::types::Verdict;
use crate::{CoachError, lock};

/// A pattern across the player's games.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash, uniffi::Enum)]
pub enum FindingKind {
    LeftPieces,
    MissedThreats,
    Tricks,
    GotMated,
    MissedWins,
    MissedMates,
    LostWins,
    SlowFinish,
    SlowStart,
}

impl From<rp::FindingKind> for FindingKind {
    fn from(k: rp::FindingKind) -> Self {
        match k {
            rp::FindingKind::LeftPieces => FindingKind::LeftPieces,
            rp::FindingKind::MissedThreats => FindingKind::MissedThreats,
            rp::FindingKind::Tricks => FindingKind::Tricks,
            rp::FindingKind::GotMated => FindingKind::GotMated,
            rp::FindingKind::MissedWins => FindingKind::MissedWins,
            rp::FindingKind::MissedMates => FindingKind::MissedMates,
            rp::FindingKind::LostWins => FindingKind::LostWins,
            rp::FindingKind::SlowFinish => FindingKind::SlowFinish,
            rp::FindingKind::SlowStart => FindingKind::SlowStart,
        }
    }
}

impl From<FindingKind> for rp::FindingKind {
    fn from(k: FindingKind) -> Self {
        match k {
            FindingKind::LeftPieces => rp::FindingKind::LeftPieces,
            FindingKind::MissedThreats => rp::FindingKind::MissedThreats,
            FindingKind::Tricks => rp::FindingKind::Tricks,
            FindingKind::GotMated => rp::FindingKind::GotMated,
            FindingKind::MissedWins => rp::FindingKind::MissedWins,
            FindingKind::MissedMates => rp::FindingKind::MissedMates,
            FindingKind::LostWins => rp::FindingKind::LostWins,
            FindingKind::SlowFinish => rp::FindingKind::SlowFinish,
            FindingKind::SlowStart => rp::FindingKind::SlowStart,
        }
    }
}

/// Something that keeps costing the player, in plain words.
#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct Finding {
    pub kind: FindingKind,
    pub title: String,
    /// How often, and what it cost.
    pub detail: String,
    /// One thing to do about it.
    pub tip: String,
    pub count: u32,
    pub games: u32,
    /// The area of the profile it works on, for practice when there are no
    /// positions of the player's own.
    pub area: SkillArea,
}

/// Blunders a game over some games.
#[derive(Copy, Clone, Debug, PartialEq, uniffi::Record)]
pub struct BlunderRate {
    pub games: u32,
    pub per_game: f32,
}

/// What the player's newest games say about them.
#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct GamesReport {
    /// Games it reads (the newest 20 at most).
    pub games: u32,
    pub wins: u32,
    pub draws: u32,
    pub losses: u32,
    /// The costliest first; empty with too few games, or nothing that
    /// happens more than once.
    pub findings: Vec<Finding>,
    pub blunders: BlunderRate,
    /// As many games before those, once there are enough to compare.
    pub blunders_before: Option<BlunderRate>,
}

/// A position from one of the player's own games that they got wrong.
#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct OwnMistake {
    pub id: String,
    /// Ready to practise; `pitfall` is the move they played in the game.
    pub position: PracticePosition,
    pub game_id: String,
    pub game_kind: SavedGameKind,
    /// The opponent's name, or the bot's level.
    pub opponent_name: Option<String>,
    pub bot_level: Option<u16>,
    /// When the game was played, in seconds since 1970.
    pub played: u64,
    /// Games it happened in.
    pub times: u32,
    pub tries: u32,
    pub right: u32,
    /// It wasn't due yet.
    pub early: bool,
}

/// How a try at an own mistake went.
#[derive(Copy, Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct OwnResult {
    /// The first move was good this time.
    pub right: bool,
    /// The same move as in the game.
    pub same_move: bool,
    /// Right often enough that it won't come back.
    pub learned: bool,
    /// When it comes back otherwise, in seconds since 1970.
    pub back: i64,
}

/// How many own mistakes there are to practise.
#[derive(Copy, Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct OwnCounts {
    pub ready: u32,
    pub waiting: u32,
    pub learned: u32,
    /// When the next is due, when none is ready.
    pub next: Option<i64>,
}

/// The player's own games: the facts of each reviewed one and the positions
/// to practise. Keep it as JSON (`to_json`) and pass it back in when the app
/// starts.
#[derive(uniffi::Object)]
pub struct OwnGames {
    inner: Mutex<og::OwnGames>,
}

#[uniffi::export]
impl OwnGames {
    /// From saved JSON, or a new empty one when `json` is nil.
    #[uniffi::constructor]
    pub fn new(json: Option<String>) -> Result<Arc<Self>, CoachError> {
        let own = match json {
            Some(j) => og::OwnGames::from_json(&j).map_err(|e| CoachError::BadPgn {
                message: format!("couldn't read your games' positions: {e}"),
            })?,
            None => og::OwnGames::new(),
        };
        Ok(Arc::new(OwnGames { inner: Mutex::new(own) }))
    }

    pub fn to_json(&self) -> String {
        lock(&self.inner).to_json()
    }

    /// Take in every reviewed game in `library` that isn't here yet.
    /// Returns how many were. Reads files: call it off the main thread.
    pub fn take_in(&self, library: Arc<GameLibrary>) -> u32 {
        let mut taken = 0;
        for game in library.store.games() {
            let wanted =
                game.is_finished() && lock(&self.inner).wants(&game.id, game.sort_time() as i64, game.review_judging);
            if !wanted || !library.store.has_review(&game.id) {
                continue;
            }
            if let Ok(Some(review)) = library.store.load_review(&game.id)
                && lock(&self.inner).take_in(&game, &review)
            {
                // Deleted while its review was read: it stays forgotten.
                if library.store.load(&game.id).is_err() {
                    lock(&self.inner).forget(&game.id);
                } else {
                    taken += 1;
                }
            }
        }
        taken
    }

    /// The player deleted a game: its facts and positions go too.
    pub fn forget(&self, game_id: String) {
        lock(&self.inner).forget(&game_id);
    }

    /// Games taken in and still kept.
    pub fn game_count(&self) -> u32 {
        lock(&self.inner).games.len() as u32
    }

    /// What the newest games say.
    pub fn report(&self) -> GamesReport {
        let r = lock(&self.inner).report();
        let rate = |b: og::BlunderRate| BlunderRate { games: b.games, per_game: b.per_game };
        GamesReport {
            games: r.games,
            wins: r.wins,
            draws: r.draws,
            losses: r.losses,
            findings: r
                .findings
                .into_iter()
                .map(|f| Finding {
                    kind: f.kind.into(),
                    area: SkillArea::from_focus(f.kind.area()),
                    title: f.title,
                    detail: f.detail,
                    tip: f.tip,
                    count: f.count,
                    games: f.games,
                })
                .collect(),
            blunders: rate(r.blunders),
            blunders_before: r.blunders_before.map(rate),
        }
    }

    /// How many positions there are: all of them, or those that work on a
    /// finding. `now` is unix seconds.
    pub fn counts(&self, finding: Option<FindingKind>, now: i64) -> OwnCounts {
        let c = lock(&self.inner).counts(finding.map(Into::into), now);
        OwnCounts { ready: c.ready, waiting: c.waiting, learned: c.learned, next: c.next }
    }

    /// The next position to practise. `seen` are the ones already shown in
    /// this sitting, the latest last: they wait until the rest have come up.
    /// With none due, `early` gives the one due soonest.
    pub fn pick(&self, finding: Option<FindingKind>, seen: Vec<String>, early: bool, now: i64) -> Option<OwnMistake> {
        let own = lock(&self.inner);
        let p = own.pick(finding.map(Into::into), &seen, early, now)?;
        let m = p.mistake;
        let game = m.latest();
        Some(OwnMistake {
            id: m.id.clone(),
            position: m.position.clone().into(),
            game_id: game.game.clone(),
            game_kind: game.kind.into(),
            opponent_name: game.opponent.name.clone(),
            bot_level: game.opponent.bot_level,
            played: game.played.max(0) as u64,
            times: m.games.len() as u32,
            tries: m.tries,
            right: m.right,
            early: p.early,
        })
    }

    /// Record a try: the player's first move (SAN) and the stretch's
    /// verdict on it. Nil when the position is gone.
    pub fn record(&self, id: String, first_move: String, verdict: Verdict, now: i64) -> Option<OwnResult> {
        let r = lock(&self.inner).record(&id, &first_move, verdict.into(), now)?;
        Some(OwnResult { right: r.right, same_move: r.same_move, learned: r.learned, back: r.back })
    }
}
