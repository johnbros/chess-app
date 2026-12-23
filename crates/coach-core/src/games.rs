//! The player's games, kept for review: games played against the bot (the
//! unfinished one too, so it can be carried on) and games imported from
//! chess.com. One folder, one small JSON file per game
//! (`<id>.game.json`), and beside it the game's finished review
//! (`<id>.review.json`) once there is one, so listing stays quick however
//! big the reviews are. Every write goes to a temporary file first and is
//! then renamed over the old one, so a crash never leaves half a file.
//! Changes that read a file and write it back hold the folder's lock (one
//! per folder, shared by every `GameStore` opened on it), so two of them
//! never undo each other. See `docs/PLAY.md`.

use std::collections::{HashMap, HashSet};
use std::fs;
use std::hash::{BuildHasher, Hasher};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use shakmaty::san::SanPlus;
use shakmaty::{Chess, Move, Position};

use crate::game::{self, GameHeaders, Side};
use crate::play::{EndReason, HintUse, PlaySession, SavedPlay};
use crate::review::GameReview;

/// The version of the files written here. A file from a newer app is left
/// alone rather than misread.
pub const FORMAT: u32 = 1;
/// Finished games kept of each kind (games against the bot, imports);
/// older ones are deleted. The unfinished game never is, nor a game whose
/// recording is in progress, and imports never push out games against the
/// bot.
pub const KEEP_FINISHED: usize = 100;

const GAME_SUFFIX: &str = ".game.json";
const REVIEW_SUFFIX: &str = ".review.json";

#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GameKind {
    /// Played here against the bot.
    Played,
    /// Imported from chess.com.
    ChessCom,
}

/// The result for the person whose games these are.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PlayerResult {
    Won,
    Lost,
    Drew,
}

impl PlayerResult {
    /// The result for `player` of a game with PGN result `result`.
    pub fn from_pgn(result: &str, player: Side) -> Option<PlayerResult> {
        let white = match result.trim() {
            "1-0" => PlayerResult::Won,
            "0-1" => PlayerResult::Lost,
            "1/2-1/2" => return Some(PlayerResult::Drew),
            _ => return None,
        };
        Some(match (player, white) {
            (Side::White, r) => r,
            (Side::Black, PlayerResult::Won) => PlayerResult::Lost,
            (Side::Black, _) => PlayerResult::Won,
        })
    }
}

/// Who the player played.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Opponent {
    /// Their name, for a person (a chess.com username).
    #[serde(default)]
    pub name: Option<String>,
    /// Their rating where they played (chess.com's scale for imports).
    #[serde(default)]
    pub rating: Option<u16>,
    /// The bot's level, for a game against the bot.
    #[serde(default)]
    pub bot_level: Option<u16>,
}

/// One game as stored.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SavedGame {
    pub format: u32,
    /// Also the file name: letters, digits, `-` and `_` only.
    pub id: String,
    pub kind: GameKind,
    /// The whole game. For a game still being played, the moves so far.
    pub pgn: String,
    /// The side the player had, when known.
    pub player: Option<Side>,
    #[serde(default)]
    pub opponent: Opponent,
    /// None while the game is still on.
    #[serde(default)]
    pub result: Option<PlayerResult>,
    #[serde(default)]
    pub end: Option<EndReason>,
    /// Half-moves played.
    pub plies: u32,
    /// Seconds since 1970 (UTC): when the game started, when it ended (for
    /// imports, chess.com's end time) and when this file last changed.
    pub started: u64,
    #[serde(default)]
    pub ended: Option<u64>,
    pub updated: u64,
    /// The game's page, for an import; games are told apart by it.
    #[serde(default)]
    pub url: Option<String>,
    /// "rapid", "blitz", "bullet" or "daily", for an import.
    #[serde(default)]
    pub time_class: Option<String>,
    /// True once the game has counted toward the player's skill profile.
    #[serde(default)]
    pub recorded: bool,
    /// For a game against the bot: what's needed to carry it on.
    #[serde(default)]
    pub play: Option<SavedPlay>,
    /// The judging version of the review saved with it (0: none, or one
    /// made before reviews were marked), so the list can tell which reviews
    /// are out of date without reading them.
    #[serde(default)]
    pub review_judging: u32,
}

impl SavedGame {
    pub fn is_finished(&self) -> bool {
        self.result.is_some()
    }

    /// When the game was last played: its end, or its last move.
    pub fn sort_time(&self) -> u64 {
        self.ended.unwrap_or(self.updated)
    }
}

/// A line in the list of games: everything but the moves.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GameSummary {
    pub id: String,
    pub kind: GameKind,
    pub player: Option<Side>,
    pub opponent: Opponent,
    pub result: Option<PlayerResult>,
    pub end: Option<EndReason>,
    pub plies: u32,
    /// When the game was last played (see [`SavedGame::sort_time`]).
    pub date: u64,
    pub url: Option<String>,
    pub time_class: Option<String>,
    /// A finished review is saved with the game, so it opens at once.
    pub has_review: bool,
    /// That review was made by this app's judging; an older one is made
    /// again when the game is opened.
    pub review_is_current: bool,
    pub recorded: bool,
    /// The position now, for a game still being played (to draw it).
    pub fen: Option<String>,
    /// The hints asked for in a game against the bot.
    pub hints: Vec<HintUse>,
}

#[derive(Debug, thiserror::Error)]
pub enum StoreError {
    #[error("couldn't save or read your games: {0}")]
    Io(String),
    #[error("that game isn't there any more")]
    NotFound(String),
    #[error("a saved game couldn't be read: {0}")]
    BadData(String),
}

impl From<std::io::Error> for StoreError {
    fn from(e: std::io::Error) -> Self {
        StoreError::Io(e.to_string())
    }
}

/// Seconds since 1970, now.
pub fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

/// What every `GameStore` on one folder shares: the lock, and the games
/// whose recording into the skill profile is under way.
#[derive(Debug, Default)]
pub struct StoreShared {
    recording: HashSet<String>,
}

/// One lock per folder, however many times it is opened.
fn shared_for(dir: &Path) -> Arc<Mutex<StoreShared>> {
    static ALL: OnceLock<Mutex<HashMap<PathBuf, Arc<Mutex<StoreShared>>>>> = OnceLock::new();
    let key = fs::canonicalize(dir).unwrap_or_else(|_| dir.to_path_buf());
    let mut all = ALL
        .get_or_init(Default::default)
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    all.entry(key).or_default().clone()
}

/// A folder of saved games.
#[derive(Clone, Debug)]
pub struct GameStore {
    dir: PathBuf,
    shared: Arc<Mutex<StoreShared>>,
}

/// The store with its folder's lock held: read a game, change it and write
/// it back without another writer slipping in between. Dropping it lets go.
pub struct LockedStore<'a> {
    store: &'a GameStore,
    shared: MutexGuard<'a, StoreShared>,
}

impl GameStore {
    /// The store in `dir`, made if it isn't there.
    pub fn open(dir: impl Into<PathBuf>) -> Result<GameStore, StoreError> {
        let dir = dir.into();
        fs::create_dir_all(&dir)?;
        let shared = shared_for(&dir);
        Ok(GameStore { dir, shared })
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }

    /// Take the folder's lock (shared with every store on this folder).
    pub fn locked(&self) -> LockedStore<'_> {
        LockedStore {
            store: self,
            shared: self.shared.lock().unwrap_or_else(|e| e.into_inner()),
        }
    }

    fn game_path(&self, id: &str) -> Result<PathBuf, StoreError> {
        check_id(id)?;
        Ok(self.dir.join(format!("{id}{GAME_SUFFIX}")))
    }

    fn review_path(&self, id: &str) -> Result<PathBuf, StoreError> {
        check_id(id)?;
        Ok(self.dir.join(format!("{id}{REVIEW_SUFFIX}")))
    }

    /// A new id for a game, unused in this store: `prefix` and the time.
    pub fn new_id(&self, prefix: &str) -> String {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_millis())
            .unwrap_or(0);
        let base = format!("{}-{nanos}", clean_id(prefix));
        let mut id = base.clone();
        let mut n = 1;
        while self.dir.join(format!("{id}{GAME_SUFFIX}")).exists() {
            n += 1;
            id = format!("{base}-{n}");
        }
        id
    }

    /// Every game, newest first.
    pub fn games(&self) -> Vec<SavedGame> {
        let Ok(entries) = fs::read_dir(&self.dir) else {
            return Vec::new();
        };
        let mut games: Vec<SavedGame> = entries
            .flatten()
            .filter(|e| e.file_name().to_string_lossy().ends_with(GAME_SUFFIX))
            .filter_map(|e| read_game(&e.path()).ok())
            .collect();
        games.sort_by(newest_first);
        games
    }

    /// The list of games, newest first.
    pub fn list(&self) -> Vec<GameSummary> {
        self.games()
            .into_iter()
            .map(|g| {
                let has_review = self.has_review(&g.id);
                let fen = g
                    .play
                    .as_ref()
                    .filter(|_| !g.is_finished())
                    .and_then(|p| PlaySession::from_record(&p.game).ok())
                    .map(|s| game::fen(s.position()));
                let hints = g
                    .play
                    .as_ref()
                    .map(|p| p.game.hints.clone())
                    .unwrap_or_default();
                GameSummary {
                    fen,
                    hints,
                    date: g.sort_time(),
                    id: g.id,
                    kind: g.kind,
                    player: g.player,
                    opponent: g.opponent,
                    result: g.result,
                    end: g.end,
                    plies: g.plies,
                    url: g.url,
                    time_class: g.time_class,
                    review_is_current: has_review && g.review_judging >= crate::review::JUDGING_VERSION,
                    has_review,
                    recorded: g.recorded,
                }
            })
            .collect()
    }

    pub fn load(&self, id: &str) -> Result<SavedGame, StoreError> {
        let path = self.game_path(id)?;
        if !path.exists() {
            return Err(StoreError::NotFound(id.to_owned()));
        }
        read_game(&path)
    }

    /// Write `game`, atomically.
    pub fn save(&self, game: &SavedGame) -> Result<(), StoreError> {
        self.locked().save(game)
    }

    /// Delete a game and its review. Deleting one that isn't there is fine.
    pub fn delete(&self, id: &str) -> Result<(), StoreError> {
        self.locked().delete(id)
    }

    /// The finished review saved with a game, if any. A review that can't be
    /// read (from a newer app, say) counts as none, so it is made again.
    pub fn load_review(&self, id: &str) -> Result<Option<GameReview>, StoreError> {
        let path = self.review_path(id)?;
        match fs::read(&path) {
            Ok(bytes) => Ok(serde_json::from_slice(&bytes).ok()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(e.into()),
        }
    }

    /// True when a finished review is saved with the game.
    pub fn has_review(&self, id: &str) -> bool {
        self.review_path(id).map(|p| p.exists()).unwrap_or(false)
    }

    pub fn save_review(&self, id: &str, review: &GameReview) -> Result<(), StoreError> {
        self.locked().save_review(id, review)
    }

    /// The game against the bot still being played, if there is one (the
    /// newest, should there ever be two).
    pub fn unfinished(&self) -> Option<SavedGame> {
        self.games()
            .into_iter()
            .find(|g| g.kind == GameKind::Played && !g.is_finished())
    }

    /// The pages of the imported games, to tell new imports from ones
    /// already here.
    pub fn urls(&self) -> HashSet<String> {
        self.games().into_iter().filter_map(|g| g.url).collect()
    }

    /// Delete finished games beyond the newest `keep` of each kind (see
    /// [`KEEP_FINISHED`]). Returns how many went.
    pub fn prune(&self, keep: usize) -> usize {
        let mut locked = self.locked();
        locked.prune(GameKind::Played, keep) + locked.prune(GameKind::ChessCom, keep)
    }

    /// Claim the game for recording into the skill profile: true, and the
    /// game is marked recorded at once, when nobody has recorded it or is
    /// recording it; false otherwise. Call [`GameStore::finish_recording`]
    /// when done.
    pub fn claim_recording(&self, id: &str) -> Result<bool, StoreError> {
        let mut locked = self.locked();
        let mut game = locked.load(id)?;
        if game.recorded || locked.shared.recording.contains(id) {
            return Ok(false);
        }
        game.recorded = true;
        locked.save(&game)?;
        locked.shared.recording.insert(id.to_owned());
        Ok(true)
    }

    /// The recording claimed with [`GameStore::claim_recording`] is over:
    /// the game counted, or (`counted` false) it didn't, and its mark is
    /// taken off so it can be recorded later.
    pub fn finish_recording(&self, id: &str, counted: bool) -> Result<(), StoreError> {
        let mut locked = self.locked();
        locked.shared.recording.remove(id);
        if counted {
            return Ok(());
        }
        match locked.load(id) {
            Ok(mut game) if game.recorded => {
                game.recorded = false;
                locked.save(&game)
            }
            Ok(_) | Err(StoreError::NotFound(_)) => Ok(()),
            Err(e) => Err(e),
        }
    }

    /// True while the game's recording is under way.
    pub fn is_recording(&self, id: &str) -> bool {
        self.locked().shared.recording.contains(id)
    }
}

impl LockedStore<'_> {
    pub fn store(&self) -> &GameStore {
        self.store
    }

    pub fn load(&self, id: &str) -> Result<SavedGame, StoreError> {
        self.store.load(id)
    }

    pub fn games(&self) -> Vec<SavedGame> {
        self.store.games()
    }

    /// Write `game`, atomically.
    pub fn save(&self, game: &SavedGame) -> Result<(), StoreError> {
        let path = self.store.game_path(&game.id)?;
        let mut game = game.clone();
        game.format = FORMAT;
        // A game written again without its review's mark (the game being
        // played, saved after each move) keeps the mark it had.
        if game.review_judging == 0
            && let Ok(old) = self.store.load(&game.id)
        {
            game.review_judging = old.review_judging;
        }
        let json = serde_json::to_vec(&game).map_err(|e| StoreError::BadData(e.to_string()))?;
        write_atomic(&path, &json)
    }

    /// Delete a game and its review. Deleting one that isn't there is fine.
    pub fn delete(&self, id: &str) -> Result<(), StoreError> {
        for path in [self.store.game_path(id)?, self.store.review_path(id)?] {
            match fs::remove_file(&path) {
                Ok(()) => {}
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
                Err(e) => return Err(e.into()),
            }
        }
        Ok(())
    }

    pub fn save_review(&self, id: &str, review: &GameReview) -> Result<(), StoreError> {
        if !self.store.game_path(id)?.exists() {
            return Err(StoreError::NotFound(id.to_owned()));
        }
        let json = serde_json::to_vec(review).map_err(|e| StoreError::BadData(e.to_string()))?;
        write_atomic(&self.store.review_path(id)?, &json)?;
        // Mark the game with the judging that made its review.
        let mut game = self.store.load(id)?;
        if game.review_judging != review.judging {
            game.review_judging = review.judging;
            self.save(&game)?;
        }
        Ok(())
    }

    /// True while the game's recording is under way.
    pub fn is_recording(&self, id: &str) -> bool {
        self.shared.recording.contains(id)
    }

    /// Delete finished games of `kind` beyond the newest `keep`, never one
    /// whose recording is under way. Returns how many went.
    pub fn prune(&mut self, kind: GameKind, keep: usize) -> usize {
        let old: Vec<SavedGame> = self
            .games()
            .into_iter()
            .filter(|g| g.kind == kind && g.is_finished())
            .skip(keep)
            .collect();
        old.iter()
            .filter(|g| !self.is_recording(&g.id))
            .filter(|g| self.delete(&g.id).is_ok())
            .count()
    }
}

/// Newest first: by when last played, then by id.
pub fn newest_first(a: &SavedGame, b: &SavedGame) -> std::cmp::Ordering {
    b.sort_time()
        .cmp(&a.sort_time())
        .then_with(|| b.id.cmp(&a.id))
}

fn read_game(path: &Path) -> Result<SavedGame, StoreError> {
    let bytes = fs::read(path)?;
    let game: SavedGame =
        serde_json::from_slice(&bytes).map_err(|e| StoreError::BadData(e.to_string()))?;
    if game.format > FORMAT {
        return Err(StoreError::BadData(format!(
            "{} is from a newer version of the app",
            path.display()
        )));
    }
    Ok(game)
}

/// Ids name files, so they may only hold letters, digits, `-` and `_`.
fn check_id(id: &str) -> Result<(), StoreError> {
    let ok = !id.is_empty()
        && id.len() <= 100
        && id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_');
    if ok {
        Ok(())
    } else {
        Err(StoreError::NotFound(id.to_owned()))
    }
}

/// `text` with everything but letters, digits, `-` and `_` taken out.
pub fn clean_id(text: &str) -> String {
    let id: String = text
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_')
        .take(80)
        .collect();
    if id.is_empty() { "game".to_owned() } else { id }
}

/// Write `bytes` to `path` so that a reader sees either the old file or the
/// whole new one: a temporary file in the same folder, flushed to disk,
/// then renamed over the old one.
pub fn write_atomic(path: &Path, bytes: &[u8]) -> Result<(), StoreError> {
    let dir = path
        .parent()
        .ok_or_else(|| StoreError::Io(format!("{} has no folder", path.display())))?;
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    // Unique to this write, so two writes of one file (from two threads, or
    // two processes) never share a temporary file.
    static COUNTER: AtomicU64 = AtomicU64::new(0);
    let n = COUNTER.fetch_add(1, Ordering::Relaxed);
    let random = std::collections::hash_map::RandomState::new()
        .build_hasher()
        .finish();
    let tmp = dir.join(format!(
        ".{name}.{}-{n}-{random:016x}.tmp",
        std::process::id()
    ));
    let result = (|| {
        let mut f = fs::File::create(&tmp)?;
        f.write_all(bytes)?;
        f.sync_all()?;
        drop(f);
        fs::rename(&tmp, path)
    })();
    if result.is_err() {
        let _ = fs::remove_file(&tmp);
    }
    Ok(result?)
}

/// A game as PGN: the headers (a `FEN` tag when it didn't start from the
/// usual position), then the moves in SAN and the result.
pub fn write_pgn(headers: &GameHeaders, start: &Chess, moves: &[Move]) -> String {
    let mut out = String::new();
    let result = headers.result.clone().unwrap_or_else(|| "*".to_owned());
    let tag = |out: &mut String, name: &str, value: &str| {
        let value = value.replace('\\', "\\\\").replace('"', "\\\"");
        out.push_str(&format!("[{name} \"{value}\"]\n"));
    };
    let or_q = |v: &Option<String>| v.clone().unwrap_or_else(|| "?".to_owned());
    tag(&mut out, "Event", &or_q(&headers.event));
    tag(&mut out, "Site", &or_q(&headers.site));
    tag(&mut out, "Date", &or_q(&headers.date));
    tag(&mut out, "White", &or_q(&headers.white));
    tag(&mut out, "Black", &or_q(&headers.black));
    tag(&mut out, "Result", &result);
    if let Some(elo) = headers.white_elo {
        tag(&mut out, "WhiteElo", &elo.to_string());
    }
    if let Some(elo) = headers.black_elo {
        tag(&mut out, "BlackElo", &elo.to_string());
    }
    if let Some(tc) = &headers.time_control {
        tag(&mut out, "TimeControl", tc);
    }
    let start_fen = game::fen(start);
    if start_fen != game::fen(&Chess::default()) {
        tag(&mut out, "SetUp", "1");
        tag(&mut out, "FEN", &start_fen);
    }
    out.push('\n');

    let mut pos = start.clone();
    let mut words: Vec<String> = Vec::new();
    for (i, &m) in moves.iter().enumerate() {
        let number = pos.fullmoves().get();
        if pos.turn().is_white() {
            words.push(format!("{number}."));
        } else if i == 0 {
            words.push(format!("{number}..."));
        }
        words.push(SanPlus::from_move_and_play_unchecked(&mut pos, m).to_string());
    }
    words.push(result);
    let mut line = String::new();
    for w in words {
        if !line.is_empty() && line.len() + 1 + w.len() > 79 {
            out.push_str(&line);
            out.push('\n');
            line.clear();
        }
        if !line.is_empty() {
            line.push(' ');
        }
        line.push_str(&w);
    }
    out.push_str(&line);
    out.push('\n');
    out
}

/// "2026.12.16" for a time in seconds since 1970 (UTC).
pub fn pgn_date(secs: u64) -> String {
    let (y, m, d) = civil_from_days((secs / 86_400) as i64);
    format!("{y:04}.{m:02}.{d:02}")
}

/// Year, month and day of a day count since 1970 (Howard Hinnant's method).
fn civil_from_days(z: i64) -> (i64, u32, u32) {
    let z = z + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    let y = yoe + era * 400 + i64::from(m <= 2);
    (y, m, d)
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::game::Game;

    /// A fresh, empty folder under the system's temporary folder.
    pub(crate) fn temp_store(name: &str) -> GameStore {
        let dir = std::env::temp_dir().join(format!(
            "coach-games-{name}-{}-{}",
            std::process::id(),
            now()
        ));
        let _ = fs::remove_dir_all(&dir);
        GameStore::open(dir).unwrap()
    }

    pub(crate) fn finished(id: &str, ended: u64) -> SavedGame {
        SavedGame {
            format: FORMAT,
            id: id.to_owned(),
            kind: GameKind::ChessCom,
            pgn: "1. e4 e5 1-0".to_owned(),
            player: Some(Side::White),
            opponent: Opponent {
                name: Some("someone".into()),
                rating: Some(900),
                bot_level: None,
            },
            result: Some(PlayerResult::Won),
            end: Some(EndReason::Resigned),
            plies: 2,
            started: ended,
            ended: Some(ended),
            updated: ended,
            url: Some(format!("https://www.chess.com/game/live/{id}")),
            time_class: Some("rapid".into()),
            recorded: false,
            play: None,
            review_judging: 0,
        }
    }

    #[test]
    fn saves_lists_newest_first_and_deletes() {
        let store = temp_store("list");
        store.save(&finished("a", 100)).unwrap();
        store.save(&finished("c", 300)).unwrap();
        store.save(&finished("b", 200)).unwrap();
        let ids: Vec<String> = store.list().into_iter().map(|g| g.id).collect();
        assert_eq!(ids, ["c", "b", "a"]);
        assert_eq!(store.load("b").unwrap(), finished("b", 200));
        assert!(store.urls().contains("https://www.chess.com/game/live/a"));

        store.delete("b").unwrap();
        store.delete("b").unwrap();
        assert!(matches!(store.load("b"), Err(StoreError::NotFound(_))));
        assert_eq!(store.list().len(), 2);
        // No temporary files are left behind.
        let names: Vec<String> = fs::read_dir(store.dir())
            .unwrap()
            .flatten()
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .collect();
        assert!(names.iter().all(|n| n.ends_with(GAME_SUFFIX)), "{names:?}");
        let _ = fs::remove_dir_all(store.dir());
    }

    #[test]
    fn ids_cant_leave_the_folder() {
        let store = temp_store("ids");
        assert!(store.load("../secret").is_err());
        let mut g = finished("x", 1);
        g.id = "../x".into();
        assert!(store.save(&g).is_err());
        assert_eq!(clean_id("play/../1"), "play1");
        let _ = fs::remove_dir_all(store.dir());
    }

    #[test]
    fn prune_keeps_the_newest_finished_and_every_unfinished() {
        let store = temp_store("prune");
        for i in 0..5 {
            store.save(&finished(&format!("g{i}"), 100 + i)).unwrap();
        }
        let mut on = finished("on", 1);
        on.kind = GameKind::Played;
        on.result = None;
        on.ended = None;
        store.save(&on).unwrap();
        assert_eq!(store.prune(3), 2);
        let ids: Vec<String> = store.list().into_iter().map(|g| g.id).collect();
        assert_eq!(ids, ["g4", "g3", "g2", "on"]);
        assert_eq!(store.unfinished().unwrap().id, "on");
        let _ = fs::remove_dir_all(store.dir());
    }

    #[test]
    fn prune_counts_each_kind_apart() {
        let store = temp_store("prune-kinds");
        for i in 0..4 {
            let mut g = finished(&format!("bot{i}"), 10 + i);
            g.kind = GameKind::Played;
            store.save(&g).unwrap();
            store.save(&finished(&format!("cc{i}"), 100 + i)).unwrap();
        }
        // Newer imports don't push out games against the bot.
        assert_eq!(store.prune(2), 4);
        let ids: Vec<String> = store.list().into_iter().map(|g| g.id).collect();
        assert_eq!(ids, ["cc3", "cc2", "bot3", "bot2"]);
        let _ = fs::remove_dir_all(store.dir());
    }

    #[test]
    fn a_game_is_claimed_for_recording_once() {
        let store = temp_store("claim");
        store.save(&finished("g", 5)).unwrap();
        // Two stores on one folder share the claim.
        let other = GameStore::open(store.dir()).unwrap();
        assert!(store.claim_recording("g").unwrap());
        assert!(store.load("g").unwrap().recorded, "marked at once");
        assert!(!other.claim_recording("g").unwrap());
        assert!(other.is_recording("g"));
        // It failed: the mark comes off and it can be claimed again.
        store.finish_recording("g", false).unwrap();
        assert!(!store.load("g").unwrap().recorded);
        assert!(other.claim_recording("g").unwrap());
        other.finish_recording("g", true).unwrap();
        assert!(!store.is_recording("g"));
        assert!(!store.claim_recording("g").unwrap(), "counted already");
        assert!(store.claim_recording("missing").is_err());
        let _ = fs::remove_dir_all(store.dir());
    }

    #[test]
    fn concurrent_writes_of_one_file_all_land_whole() {
        let store = temp_store("race");
        store.save(&finished("g", 1)).unwrap();
        let threads: Vec<_> = (0..8)
            .map(|t| {
                let store = GameStore::open(store.dir()).unwrap();
                std::thread::spawn(move || {
                    for i in 0..25 {
                        let locked = store.locked();
                        let mut g = locked.load("g").unwrap();
                        g.plies += 1;
                        g.updated = t * 100 + i;
                        locked.save(&g).unwrap();
                        drop(locked);
                        // Atomic writes of one file from many threads at
                        // once, without the lock: each has its own
                        // temporary file, so every one succeeds.
                        write_atomic(&store.dir().join("shared.bin"), &[t as u8; 4096]).unwrap();
                    }
                })
            })
            .collect();
        for t in threads {
            t.join().unwrap();
        }
        // Every read-change-write counted: none undid another.
        assert_eq!(store.load("g").unwrap().plies, 2 + 8 * 25);
        let shared = fs::read(store.dir().join("shared.bin")).unwrap();
        assert!(shared.len() == 4096 && shared.iter().all(|&b| b == shared[0]));
        let names: Vec<String> = fs::read_dir(store.dir())
            .unwrap()
            .flatten()
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .collect();
        assert!(names.iter().all(|n| !n.ends_with(".tmp")), "{names:?}");
        let _ = fs::remove_dir_all(store.dir());
    }

    #[test]
    fn unreadable_files_are_skipped() {
        let store = temp_store("bad");
        store.save(&finished("good", 5)).unwrap();
        fs::write(store.dir().join(format!("bad{GAME_SUFFIX}")), b"{not json").unwrap();
        let mut newer = finished("newer", 6);
        newer.format = FORMAT + 1;
        fs::write(
            store.dir().join(format!("newer{GAME_SUFFIX}")),
            serde_json::to_vec(&newer).unwrap(),
        )
        .unwrap();
        assert_eq!(store.list().len(), 1);
        let _ = fs::remove_dir_all(store.dir());
    }

    #[test]
    fn pgn_round_trips() {
        let pgn = "1. e4 e5 2. Nf3 Nc6 3. Bb5 a6 4. O-O Nf6 *";
        let game = Game::from_pgn(pgn).unwrap();
        let headers = GameHeaders {
            event: Some("Game against the bot".into()),
            white: Some("You".into()),
            black: Some("Bot \"about 900\"".into()),
            black_elo: Some(900),
            result: Some("1-0".into()),
            date: Some(pgn_date(1_781_568_000)),
            ..GameHeaders::default()
        };
        let text = write_pgn(&headers, &game.start, &game.moves);
        assert!(text.contains("[Date \"2026.06.16\"]"), "{text}");
        assert!(
            text.contains("1. e4 e5 2. Nf3 Nc6 3. Bb5 a6 4. O-O Nf6 1-0"),
            "{text}"
        );
        let back = Game::from_pgn(&text).unwrap();
        assert_eq!(back.moves, game.moves);
        assert_eq!(back.headers.black.as_deref(), Some("Bot \"about 900\""));
        assert_eq!(back.headers.black_elo, Some(900));

        let fen = "4k3/8/8/8/8/8/4P3/4K3 b - - 0 1";
        let start = game::parse_fen(fen).unwrap();
        let m = crate::facts::parse_uci(&start, "e8d7").unwrap();
        let text = write_pgn(&GameHeaders::default(), &start, &[m]);
        assert!(text.contains("1... Kd7 *"), "{text}");
        assert_eq!(Game::from_pgn(&text).unwrap().moves.len(), 1);
    }

    #[test]
    fn results_for_the_player() {
        assert_eq!(
            PlayerResult::from_pgn("1-0", Side::Black),
            Some(PlayerResult::Lost)
        );
        assert_eq!(
            PlayerResult::from_pgn("0-1", Side::Black),
            Some(PlayerResult::Won)
        );
        assert_eq!(
            PlayerResult::from_pgn("1/2-1/2", Side::White),
            Some(PlayerResult::Drew)
        );
        assert_eq!(PlayerResult::from_pgn("*", Side::White), None);
        assert_eq!(pgn_date(0), "1970.01.01");
    }
}
