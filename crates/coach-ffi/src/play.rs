// SPDX-License-Identifier: GPL-3.0-or-later
//! A game against the bot for Swift, saved after every move so closing the
//! app never loses it. The review runs underneath: `analyse_next` while the
//! player thinks, `finish_review` when the game is over. See `docs/PLAY.md`.
//!
//! The game, the bot and the review each have their own lock, so the board
//! (`state`, `play_move`, `resign`) answers at once while the bot or the
//! review is searching on the engine's queue.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use coach_core::bot as cb;
use coach_core::game::{self as cg, GameHeaders};
use coach_core::games as cgs;
use coach_core::hint as chi;
use coach_core::play as cp;
use coach_core::review as cr;
use shakmaty::Chess;
use shakmaty::san::SanPlus;

use crate::bot::BotMove;
use crate::games::{GameLibrary, GameOver};
use crate::hint::HintRequest;
use crate::profile::SkillArea;
use crate::types::{BoardMove, GameReview, ReviewOptions, Side};
use crate::{CoachEngine, CoachError, HumanPlayers, legal_moves, lock};

/// How to start a game against the bot.
#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct PlaySettings {
    /// The side the player takes.
    pub player: Side,
    /// The bot's level, up to 2600 (`SkillTracker.challenge().level`, or the
    /// player's own pick).
    pub level: u16,
    /// What the bot's slips should leave chances in
    /// (`SkillTracker.teachingAreas()`).
    pub teach: Vec<SkillArea>,
    /// Makes the bot's choices repeatable; pick at random for a new game.
    pub seed: u64,
    /// The review that runs under the game (`playReviewOptions()`). Its side
    /// and opponent level are set from the game; set `level` to the
    /// player's level.
    pub review: ReviewOptions,
}

/// The game as the board shows it.
#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct PlayState {
    /// The game's id in the library.
    pub id: String,
    pub fen: String,
    pub player: Side,
    pub bot_level: u16,
    pub side_to_move: Side,
    /// The last move, in UCI, for highlighting it.
    pub last_move: Option<String>,
    /// Half-moves played.
    pub plies: u32,
    /// The moves so far in short notation (SAN), White's first, for the
    /// move list under the board.
    pub moves: Vec<String>,
    /// Set once the game is over.
    pub over: Option<GameOver>,
    /// Positions the review hasn't analysed yet.
    pub review_pending: u32,
    /// Moves the player asked for a hint on (a deeper hint for the same
    /// move doesn't add one).
    pub hints_used: u32,
}

/// The review under a game against the bot: moderate depth while playing
/// (12), deeper on the key moments at the end (16).
#[uniffi::export]
pub fn play_review_options() -> ReviewOptions {
    cr::ReviewOptions {
        limits: coach_core::SearchLimits::depth(12),
        deepen: Some(coach_core::SearchLimits::depth(16)),
        ..cr::ReviewOptions::default()
    }
    .into()
}

/// A game against the bot. Start one with `new`, or carry on the saved one
/// with `resume_play_game`. Every change is saved to the library at once.
#[derive(uniffi::Object)]
pub struct PlayGame {
    id: String,
    started: u64,
    library: Arc<GameLibrary>,
    players: Arc<HumanPlayers>,
    review_options: cr::ReviewOptions,
    session: Mutex<cp::PlaySession>,
    /// Held while the bot searches.
    bot: Mutex<cb::HumanBot>,
    /// The bot after its last move, for saving without waiting on a search.
    bot_saved: Mutex<cb::HumanBot>,
    /// Held while the review searches; None once finished.
    review: Mutex<Option<cr::LiveReview>>,
    /// The review's analysis after its last search, for saving.
    progress: Mutex<cr::LiveProgress>,
    /// One save at a time, from whichever thread. Why the last one
    /// failed, if it did.
    saving: Mutex<Option<String>>,
    /// The game's file has been written (or was there to resume).
    saved_once: AtomicBool,
    /// The game's file went after it was written: the player deleted the
    /// game. It isn't written again.
    deleted: AtomicBool,
}

fn play_error(e: cp::PlayError) -> CoachError {
    CoachError::IllegalMove {
        message: e.to_string(),
    }
}

#[uniffi::export]
impl PlayGame {
    /// A new game. Any unfinished game in the library is ended first, as
    /// resigned (ask the player before starting one), so there is never
    /// more than one.
    #[uniffi::constructor]
    pub fn new(
        library: Arc<GameLibrary>,
        players: Arc<HumanPlayers>,
        settings: PlaySettings,
    ) -> Result<Arc<Self>, CoachError> {
        if players.inner.is_empty() {
            return Err(CoachError::EngineNotReady {
                message: "no Maia networks are loaded".into(),
            });
        }
        let bot = cb::HumanBot::new(settings.level, &players.inner, settings.seed)
            .ok_or_else(|| CoachError::BadLevel {
                message: format!("the bot plays at levels up to {}, not {}", cb::BOT_HIGHEST, settings.level),
            })?
            .with_teaching(cb::Teaching {
                areas: settings.teach.into_iter().map(Into::into).collect(),
                topics: Vec::new(),
            });
        end_unfinished(&library.store);

        let player: cg::Side = settings.player.into();
        let mut options: cr::ReviewOptions = settings.review.into();
        options.side = Some(player);
        options.opponent_level = Some(settings.level);
        let id = library.store.new_id("play");
        let session = cp::PlaySession::new(Chess::default(), player, settings.level);
        let game = PlayGame::assemble(
            id,
            cgs::now(),
            library,
            players,
            options,
            session,
            bot,
            None,
        );
        game.save();
        Ok(Arc::new(game))
    }

    pub fn id(&self) -> String {
        self.id.clone()
    }

    pub fn state(&self) -> PlayState {
        let s = lock(&self.session);
        self.state_of(&s)
    }

    /// The player's legal moves; none while it's the bot's turn or the game
    /// is over.
    pub fn legal_moves(&self) -> Vec<BoardMove> {
        let fen = {
            let s = lock(&self.session);
            if s.over().is_some() || s.side_to_move() != s.player {
                return Vec::new();
            }
            cg::fen(s.position())
        };
        legal_moves(fen).unwrap_or_default()
    }

    /// The player's move, in UCI or SAN. Saved before this returns.
    pub fn play_move(&self, played: String) -> Result<PlayState, CoachError> {
        let state = {
            let mut s = lock(&self.session);
            let player = s.player;
            s.play(player, &played).map_err(play_error)?;
            self.state_of(&s)
        };
        self.save();
        Ok(state)
    }

    /// True when it's the bot's turn.
    pub fn bot_to_move(&self) -> bool {
        lock(&self.session).bot_to_move()
    }

    /// The bot thinks and plays its move. Nil when it isn't the bot's turn
    /// (or the game ended while it thought). Saved before this returns.
    pub fn bot_move(&self, engine: Arc<CoachEngine>) -> Result<Option<BotMove>, CoachError> {
        let (history, last, plies) = {
            let s = lock(&self.session);
            if !s.bot_to_move() {
                return Ok(None);
            }
            (
                s.positions().to_vec(),
                s.moves().last().copied(),
                s.moves().len(),
            )
        };
        let mut bot = lock(&self.bot);
        let model = self.players.inner.clone();
        let chosen = engine.with(|e| bot.choose(&history, last, e, &model))?;
        {
            let mut s = lock(&self.session);
            if s.moves().len() != plies || !s.bot_to_move() {
                return Ok(None);
            }
            let side = s.side_to_move();
            s.play(side, &chosen.uci).map_err(play_error)?;
        }
        *lock(&self.bot_saved) = bot.clone();
        drop(bot);
        self.save();
        Ok(Some(chosen.into()))
    }

    /// What the bot is trying to do, for a hint: a short search for the
    /// player's best move (only so nothing shown gives it away), then the
    /// bot's likely moves as if it were its turn, checked by the engine.
    /// Counts as a hint for the player's next move, and is saved. `plies` is
    /// the number of moves on the board when the player asked. Nil when
    /// it isn't the player's turn, or the game has moved on from there
    /// (before or while it looked). Call it off the main thread; word it
    /// with `template_hint` or a model.
    pub fn hint(
        &self,
        engine: Arc<CoachEngine>,
        plies: u32,
    ) -> Result<Option<HintRequest>, CoachError> {
        let plies = plies as usize;
        let (history, bot_level) = {
            let s = lock(&self.session);
            if s.over().is_some() || s.side_to_move() != s.player || s.moves().len() != plies {
                return Ok(None);
            }
            (s.positions().to_vec(), s.bot_level)
        };
        let model = self.players.inner.clone();
        let level = self.review_options.level;
        let options = chi::HintOptions::default();
        let request =
            engine.with(|e| chi::hint_request(&history, bot_level, level, e, &model, &options))?;
        {
            let mut s = lock(&self.session);
            if s.moves().len() != plies || !s.note_hint(false) {
                return Ok(None);
            }
        }
        self.save();
        Ok(Some(request.into()))
    }

    /// The player opened the deeper hint for their next move. Saved.
    pub fn note_deeper_hint(&self) -> PlayState {
        let state = {
            let mut s = lock(&self.session);
            s.note_hint(true);
            self.state_of(&s)
        };
        self.save();
        state
    }

    /// The moves (indexes into the game's moves) the player had a hint
    /// for, to pass to `SkillTracker.record_game`.
    pub fn hinted_plies(&self) -> Vec<u32> {
        lock(&self.session).hints().iter().map(|h| h.ply).collect()
    }

    /// The player resigns. Saved before this returns.
    pub fn resign(&self) -> Result<PlayState, CoachError> {
        let state = {
            let mut s = lock(&self.session);
            s.resign().map_err(play_error)?;
            self.state_of(&s)
        };
        self.save();
        Ok(state)
    }

    /// Analyse the next position the review hasn't, if any. Returns the
    /// positions still waiting. Call it while the player thinks, off the
    /// main thread.
    pub fn analyse_next(&self, engine: Arc<CoachEngine>) -> Result<u32, CoachError> {
        let mut slot = lock(&self.review);
        let Some(live) = slot.as_mut() else {
            return Ok(0);
        };
        self.catch_up(live);
        if live.pending() > 0 {
            engine.with(|e| live.analyse_next(e))?;
            *lock(&self.progress) = live.progress();
        }
        Ok(live.pending() as u32)
    }

    /// Positions the review hasn't analysed yet.
    pub fn review_pending(&self) -> u32 {
        let positions = lock(&self.session).positions().len();
        let analysed = lock(&self.progress).analysed();
        positions.saturating_sub(analysed) as u32
    }

    /// Once the game is over: analyse what's left, look again more deeply
    /// at the key moments, and return the review. It is kept with the game
    /// in the library, so the game list opens it at once.
    pub fn finish_review(&self, engine: Arc<CoachEngine>) -> Result<GameReview, CoachError> {
        let (over, headers) = {
            let s = lock(&self.session);
            (s.over(), self.headers(&s))
        };
        if over.is_none() {
            return Err(CoachError::IllegalMove {
                message: "the game isn't over yet".into(),
            });
        }
        let mut slot = lock(&self.review);
        let live = slot.as_mut().ok_or(CoachError::ReviewFinished)?;
        self.catch_up(live);
        live.set_headers(headers);
        let review = engine.with(|e| live.clone().finish(e))?;
        *slot = None;
        drop(slot);
        // Keep the review with the game; the analysis under it isn't needed
        // any more. A failed write only costs reviewing it again later.
        if self.library.store.save_review(&self.id, &review).is_ok() {
            *lock(&self.progress) = cr::LiveProgress::default();
            self.save();
        }
        Ok(review.into())
    }

    /// The game as PGN.
    pub fn pgn(&self) -> String {
        let s = lock(&self.session);
        cgs::write_pgn(&self.headers(&s), s.start(), s.moves())
    }

    /// Why the last save failed, if it did (the game goes on in memory and
    /// the next move tries again). Nil once the game was deleted: see
    /// `was_deleted`.
    pub fn save_error(&self) -> Option<String> {
        lock(&self.saving).clone()
    }

    /// True once the player deleted this game from the list: it is no
    /// longer saved (a move finishing afterwards doesn't bring it back).
    pub fn was_deleted(&self) -> bool {
        self.deleted.load(Ordering::SeqCst)
    }
}

impl PlayGame {
    /// The unfinished game in the library, ready to carry on: the board, the
    /// bot as it was, and the review's analysis so far. Nil when there is
    /// none.
    fn resume(
        library: Arc<GameLibrary>,
        players: Arc<HumanPlayers>,
    ) -> Result<Option<Arc<Self>>, CoachError> {
        let Some(saved) = library.store.unfinished() else {
            return Ok(None);
        };
        let bad = |m: String| CoachError::BadPgn {
            message: format!("the unfinished game couldn't be read: {m}"),
        };
        let play = saved
            .play
            .clone()
            .ok_or_else(|| bad("it has no moves saved".into()))?;
        let session = cp::PlaySession::from_record(&play.game).map_err(|e| bad(e.to_string()))?;
        let bot = match play.bot {
            Some(bot) => bot,
            None => cb::HumanBot::new(play.game.bot_level, &players.inner, saved.started)
                .ok_or_else(|| bad("its bot level can't be played".into()))?,
        };
        let game = PlayGame::assemble(
            saved.id,
            saved.started,
            library,
            players,
            play.review_options,
            session,
            bot,
            play.review,
        );
        game.saved_once.store(true, Ordering::SeqCst);
        Ok(Some(Arc::new(game)))
    }

    #[allow(clippy::too_many_arguments)]
    fn assemble(
        id: String,
        started: u64,
        library: Arc<GameLibrary>,
        players: Arc<HumanPlayers>,
        review_options: cr::ReviewOptions,
        session: cp::PlaySession,
        bot: cb::HumanBot,
        progress: Option<cr::LiveProgress>,
    ) -> PlayGame {
        let mut live = cr::LiveReview::new(session.start().clone(), review_options.clone());
        if review_options.level.is_some() {
            live.set_human(players.inner.clone());
        }
        for &m in session.moves() {
            live.push_move(m);
        }
        if let Some(p) = progress {
            live.restore_progress(p);
        }
        let progress = live.progress();
        PlayGame {
            id,
            started,
            library,
            players,
            review_options,
            session: Mutex::new(session),
            bot_saved: Mutex::new(bot.clone()),
            bot: Mutex::new(bot),
            review: Mutex::new(Some(live)),
            progress: Mutex::new(progress),
            saving: Mutex::new(None),
            saved_once: AtomicBool::new(false),
            deleted: AtomicBool::new(false),
        }
    }

    /// Push the moves played since the review last looked.
    fn catch_up(&self, live: &mut cr::LiveReview) {
        let s = lock(&self.session);
        for &m in s.moves().iter().skip(live.moves().len()) {
            live.push_move(m);
        }
    }

    fn state_of(&self, s: &cp::PlaySession) -> PlayState {
        let analysed = lock(&self.progress).analysed();
        PlayState {
            id: self.id.clone(),
            fen: cg::fen(s.position()),
            player: s.player.into(),
            bot_level: s.bot_level,
            side_to_move: s.side_to_move().into(),
            last_move: s.moves_uci().pop(),
            plies: s.moves().len() as u32,
            moves: s
                .positions()
                .iter()
                .zip(s.moves())
                .map(|(pos, &m)| SanPlus::from_move(pos.clone(), m).to_string())
                .collect(),
            over: s.over().map(Into::into),
            review_pending: s.positions().len().saturating_sub(analysed) as u32,
            hints_used: s.hints().len() as u32,
        }
    }

    fn headers(&self, s: &cp::PlaySession) -> GameHeaders {
        game_headers(s, self.started)
    }

    /// Write the game to the library. A failure is kept for `save_error`.
    /// Holds the library's lock from reading the old file to writing the
    /// new one, so a mark made meanwhile (recorded, the review) isn't lost.
    fn save(&self) {
        let mut saving = lock(&self.saving);
        if self.was_deleted() {
            return;
        }
        let mut game = {
            let s = lock(&self.session);
            let bot = lock(&self.bot_saved).clone();
            let progress = lock(&self.progress).clone();
            saved_game(
                &self.id,
                self.started,
                &s,
                Some(bot),
                self.review_options.clone(),
                Some(progress),
            )
        };
        let mut just_ended = game.is_finished();
        let mut locked = self.library.store.locked();
        match locked.load(&self.id) {
            Ok(old) => {
                // Ended elsewhere (a new game was started on another
                // screen): don't bring it back.
                if old.is_finished() && !game.is_finished() {
                    *saving = Some("this game was ended when another one started".into());
                    return;
                }
                // Don't undo a mark made through the library meanwhile.
                just_ended &= !old.is_finished();
                game.recorded |= old.recorded;
                game.ended = old.ended.or(game.ended);
                if locked.store().has_review(&self.id)
                    && let Some(play) = game.play.as_mut()
                {
                    play.review = None;
                }
            }
            // Deleted from the list after it was first written (a bot move
            // finishing afterwards, say): leave it deleted.
            Err(cgs::StoreError::NotFound(_)) if self.saved_once.load(Ordering::SeqCst) => {
                self.deleted.store(true, Ordering::SeqCst);
                *saving = None;
                return;
            }
            Err(_) => {}
        }
        *saving = locked.save(&game).err().map(|e| e.to_string());
        if saving.is_none() {
            self.saved_once.store(true, Ordering::SeqCst);
            if just_ended {
                // Keep the list to the newest finished games against the bot.
                locked.prune(cgs::GameKind::Played, cgs::KEEP_FINISHED);
            }
        }
    }
}

/// The unfinished game in the library, ready to carry on: the board, the
/// bot as it was, and the review's analysis so far. Nil when there is none.
#[uniffi::export]
pub fn resume_play_game(
    library: Arc<GameLibrary>,
    players: Arc<HumanPlayers>,
) -> Result<Option<Arc<PlayGame>>, CoachError> {
    PlayGame::resume(library, players)
}

/// The headers of a game against the bot.
fn game_headers(s: &cp::PlaySession, started: u64) -> GameHeaders {
    let bot = format!("Bot (about {})", s.bot_level);
    let (white, black) = match s.player {
        cg::Side::White => ("You".to_owned(), bot),
        cg::Side::Black => (bot, "You".to_owned()),
    };
    let elo = Some(s.bot_level);
    GameHeaders {
        event: Some("Game against the bot".into()),
        site: Some("Offline Chess Coach".into()),
        date: Some(cgs::pgn_date(started)),
        white: Some(white),
        black: Some(black),
        white_elo: if s.player == cg::Side::Black {
            elo
        } else {
            None
        },
        black_elo: if s.player == cg::Side::White {
            elo
        } else {
            None
        },
        result: Some(
            s.over()
                .map(|o| o.result().to_owned())
                .unwrap_or_else(|| "*".into()),
        ),
        time_control: None,
    }
}

/// The library's record of a game against the bot. Once it is over the bot
/// isn't kept.
fn saved_game(
    id: &str,
    started: u64,
    s: &cp::PlaySession,
    bot: Option<cb::HumanBot>,
    review_options: cr::ReviewOptions,
    progress: Option<cr::LiveProgress>,
) -> cgs::SavedGame {
    let over = s.over();
    let now = cgs::now();
    let pgn = cgs::write_pgn(&game_headers(s, started), s.start(), s.moves());
    cgs::SavedGame {
        format: cgs::FORMAT,
        id: id.to_owned(),
        kind: cgs::GameKind::Played,
        pgn,
        player: Some(s.player),
        opponent: cgs::Opponent {
            name: None,
            rating: None,
            bot_level: Some(s.bot_level),
        },
        result: over.and_then(|o| cgs::PlayerResult::from_pgn(o.result(), s.player)),
        end: over.map(|o| o.reason),
        plies: s.moves().len() as u32,
        started,
        ended: over.map(|_| now),
        updated: now,
        url: None,
        time_class: None,
        recorded: false,
        play: Some(cp::SavedPlay {
            game: s.record(),
            bot: if over.is_some() { None } else { bot },
            review_options,
            review: progress.filter(|p| p.analysed() > 0),
        }),
        // Kept from the saved game by the store when this is 0.
        review_judging: 0,
    }
}

/// End the library's unfinished game as resigned, keeping it for review.
fn end_unfinished(store: &cgs::GameStore) {
    let locked = store.locked();
    let Some(old) = locked
        .games()
        .into_iter()
        .find(|g| g.kind == cgs::GameKind::Played && !g.is_finished())
    else {
        return;
    };
    let Some(play) = old.play.clone() else {
        let _ = locked.delete(&old.id);
        return;
    };
    let Ok(mut s) = cp::PlaySession::from_record(&play.game) else {
        let _ = locked.delete(&old.id);
        return;
    };
    if s.over().is_none() {
        let _ = s.resign();
    }
    let mut game = saved_game(
        &old.id,
        old.started,
        &s,
        None,
        play.review_options,
        play.review,
    );
    game.recorded = old.recorded;
    let _ = locked.save(&game);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn library(name: &str) -> Arc<GameLibrary> {
        let dir =
            std::env::temp_dir().join(format!("coach-ffi-play-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        GameLibrary::open(dir.to_string_lossy().into_owned()).unwrap()
    }

    #[test]
    fn headers_and_saved_records() {
        let mut s = cp::PlaySession::new(Chess::default(), cg::Side::Black, 900);
        s.play(cg::Side::White, "e4").unwrap();
        let h = game_headers(&s, 0);
        assert_eq!(h.white.as_deref(), Some("Bot (about 900)"));
        assert_eq!(h.white_elo, Some(900));
        assert_eq!(h.black.as_deref(), Some("You"));
        assert_eq!(h.result.as_deref(), Some("*"));

        let lib = library("records");
        let g = saved_game("play-1", 10, &s, None, cr::ReviewOptions::default(), None);
        assert_eq!(g.result, None);
        assert_eq!(g.plies, 1);
        lib.store.save(&g).unwrap();
        assert_eq!(lib.unfinished().unwrap().id, "play-1");

        // Starting another game ends this one as resigned.
        end_unfinished(&lib.store);
        assert!(lib.unfinished().is_none());
        let ended = lib.store.load("play-1").unwrap();
        assert_eq!(ended.result, Some(cgs::PlayerResult::Lost));
        assert_eq!(ended.end, Some(cp::EndReason::Resigned));
        assert!(ended.pgn.contains("1-0"), "{}", ended.pgn);
        let list = lib.list();
        assert_eq!(list[0].bot_level, Some(900));
        let _ = std::fs::remove_dir_all(lib.store.dir());
    }

    /// A game deleted from the list while the bot thinks isn't brought back
    /// by the move that finishes. Skipped without Maia's networks in nets/.
    #[test]
    fn a_deleted_game_stays_deleted() {
        let nets = concat!(env!("CARGO_MANIFEST_DIR"), "/../../nets");
        let Ok(players) = HumanPlayers::load(nets.into()) else {
            eprintln!("no Maia networks in nets/: skipping");
            return;
        };
        let lib = library("deleted");
        let settings = PlaySettings {
            player: Side::White,
            level: 800,
            teach: Vec::new(),
            seed: 3,
            review: crate::default_review_options(),
        };
        let game = PlayGame::new(lib.clone(), players.clone(), settings).unwrap();
        game.play_move("e2e4".into()).unwrap();
        assert!(lib.unfinished().is_some());
        assert!(!game.was_deleted());

        lib.delete(game.id()).unwrap();
        // What a bot move finishing now would do: save.
        game.resign().unwrap();
        assert!(game.was_deleted());
        assert_eq!(game.save_error(), None, "not an error to show");
        assert!(lib.list().is_empty(), "{:?}", lib.list());
        let _ = std::fs::remove_dir_all(lib.store.dir());
    }

    /// Hints are counted once a move and survive closing the game. Needs
    /// Maia's networks in nets/ (not the engine: no hint is looked up here).
    #[test]
    fn hints_are_counted_and_saved() {
        let nets = concat!(env!("CARGO_MANIFEST_DIR"), "/../../nets");
        let Ok(players) = HumanPlayers::load(nets.into()) else {
            eprintln!("no Maia networks in nets/: skipping");
            return;
        };
        let lib = library("hints");
        let settings = PlaySettings {
            player: Side::White,
            level: 800,
            teach: Vec::new(),
            seed: 5,
            review: crate::default_review_options(),
        };
        let game = PlayGame::new(lib.clone(), players.clone(), settings).unwrap();
        assert_eq!(game.state().hints_used, 0);
        assert_eq!(game.note_deeper_hint().hints_used, 1);
        assert_eq!(game.note_deeper_hint().hints_used, 1, "once a move");
        game.play_move("e2e4".into()).unwrap();
        assert_eq!(
            game.note_deeper_hint().hints_used,
            1,
            "not on the bot's turn"
        );
        assert_eq!(game.hinted_plies(), vec![0]);
        drop(game);

        let listed = lib.unfinished().unwrap();
        assert_eq!(
            (listed.hints_used, listed.hinted_plies.clone()),
            (1, vec![0])
        );
        let game = resume_play_game(lib.clone(), players).unwrap().unwrap();
        assert_eq!(game.state().hints_used, 1);
        game.resign().unwrap();
        assert_eq!(lib.list()[0].hints_used, 1, "kept once the game is over");
        let _ = std::fs::remove_dir_all(lib.store.dir());
    }

    /// A real game: a few moves against the bot, put away, carried on,
    /// resigned and reviewed. Skipped without the engine's and Maia's
    /// networks in nets/.
    #[test]
    fn plays_saves_resumes_and_reviews() {
        let nets = concat!(env!("CARGO_MANIFEST_DIR"), "/../../nets");
        let (Ok(engine), Ok(players)) = (
            CoachEngine::new(Some(nets.into())),
            HumanPlayers::load(nets.into()),
        ) else {
            eprintln!("no networks in nets/: skipping");
            return;
        };
        let lib = library("real");
        let review = ReviewOptions {
            limits: crate::types::SearchLimits {
                depth: Some(6),
                nodes: None,
                movetime_ms: None,
            },
            deepen: None,
            level: Some(750),
            ..crate::default_review_options()
        };
        let settings = PlaySettings {
            player: Side::White,
            level: 800,
            teach: vec![SkillArea::Tactics],
            seed: 7,
            review,
        };
        let game = PlayGame::new(lib.clone(), players.clone(), settings).unwrap();
        assert!(!game.bot_to_move());
        assert!(
            game.bot_move(engine.clone()).unwrap().is_none(),
            "not the bot's turn"
        );
        assert!(game.play_move("e7e5".into()).is_err());
        // A hint: nothing is threatened at the start, and it counts.
        assert!(
            game.hint(engine.clone(), 1).unwrap().is_none(),
            "not that position"
        );
        let hint = game
            .hint(engine.clone(), 0)
            .unwrap()
            .expect("the player's turn");
        assert_eq!(hint.kind, crate::hint::ThreatKind::Nothing);
        assert!(
            crate::hint::check_hint(hint.clone(), crate::hint::template_hint(hint).text).is_empty()
        );
        assert_eq!(game.state().hints_used, 1);
        game.play_move("e2e4".into()).unwrap();
        assert!(
            game.hint(engine.clone(), 1).unwrap().is_none(),
            "the bot's turn"
        );
        assert!(game.legal_moves().is_empty(), "the bot's turn");
        let reply = game
            .bot_move(engine.clone())
            .unwrap()
            .expect("the bot moves");
        assert_eq!(game.state().last_move.as_deref(), Some(reply.uci.as_str()));
        assert_eq!(game.analyse_next(engine.clone()).unwrap(), 2);
        assert_eq!(game.analyse_next(engine.clone()).unwrap(), 1);
        game.play_move("g1f3".into()).unwrap();
        let state = game.state();
        assert_eq!(state.plies, 3);
        assert_eq!(state.moves.len(), 3);
        assert_eq!(state.moves[0], "e4");
        assert_eq!(state.moves[2], "Nf3");
        assert_eq!(state.review_pending, 2);
        let bot = lock(&game.bot_saved).clone();
        drop(game);

        // The app was closed: everything comes back.
        let summary = lib.unfinished().expect("an unfinished game");
        assert_eq!(summary.result, None);
        assert_eq!(summary.plies, 3);
        let game = resume_play_game(lib.clone(), players.clone())
            .unwrap()
            .expect("resumable");
        assert_eq!(game.state(), state);
        assert_eq!(*lock(&game.bot_saved), bot);
        assert!(game.bot_to_move());
        game.bot_move(engine.clone())
            .unwrap()
            .expect("the bot moves");

        let over = game.resign().unwrap().over.unwrap();
        assert_eq!(over.winner, Some(Side::Black));
        assert!(lib.unfinished().is_none());
        let review = game.finish_review(engine.clone()).unwrap();
        assert_eq!(review.moves.len(), 4);
        let listed = &lib.list()[0];
        assert!(listed.has_review);
        assert_eq!(listed.result, Some(crate::games::PlayerResult::Lost));
        assert_eq!(listed.end, Some(crate::games::EndReason::Resigned));
        assert_eq!(lib.review(listed.id.clone()).unwrap(), Some(review));
        let saved = lib.store.load(&listed.id).unwrap();
        assert!(
            saved
                .play
                .as_ref()
                .is_some_and(|p| p.review.is_none() && p.bot.is_none())
        );
        assert!(coach_core::Game::from_pgn(&saved.pgn).is_ok_and(|g| g.moves.len() == 4));
        let _ = std::fs::remove_dir_all(lib.store.dir());
    }

    #[test]
    fn reviews_cross_back_unchanged() {
        let review = cr::GameReview {
            judging: cr::JUDGING_VERSION,
            headers: GameHeaders {
                white: Some("You".into()),
                ..GameHeaders::default()
            },
            engine: "test".into(),
            options: cr::ReviewOptions::default(),
            moves: Vec::new(),
            key_moments: vec![1, 3],
            great_moves: vec![2],
            white: cr::SideSummary {
                moves: 2,
                accuracy: 90.5,
                inaccuracies: 1,
                mistakes: 0,
                blunders: 1,
            },
            black: cr::SideSummary {
                moves: 2,
                accuracy: 70.0,
                inaccuracies: 0,
                mistakes: 1,
                blunders: 0,
            },
            evals_white: vec![coach_core::Score::Cp(20), coach_core::Score::Mate(-2)],
            opening: Some(coach_core::Opening {
                eco: "C50".into(),
                name: "Italian Game".into(),
                ply: 5,
            }),
        };
        let ffi: GameReview = review.clone().into();
        let back: cr::GameReview = ffi.into();
        assert_eq!(back, review);
    }
}
