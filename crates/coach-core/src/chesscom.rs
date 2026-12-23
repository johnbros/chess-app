//! Games from chess.com's public API, by username, with no sign-in.
//!
//! The app fetches (the network is the app's job, so each platform uses its
//! own): first `https://api.chess.com/pub/player/{username}/games/archives`,
//! a list of monthly archives, then the newest one or two of those, each a
//! month of games. This reads both and turns the games into
//! [`SavedGame`]s for the game store, skipping variants and games already
//! there. See `docs/PLAY.md`.

use std::collections::HashSet;

use serde::Deserialize;

use crate::game::{Game, Side};
use crate::games::{
    FORMAT, GameKind, GameStore, KEEP_FINISHED, Opponent, PlayerResult, SavedGame, StoreError,
    clean_id, newest_first,
};
use crate::play::EndReason;

const API: &str = "https://api.chess.com/pub/player/";

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum ChessComError {
    #[error("\"{0}\" isn't a chess.com username")]
    BadUsername(String),
    #[error("chess.com sent something unexpected: {0}")]
    BadReply(String),
}

/// Usernames are letters, digits, `_` and `-`.
pub fn valid_username(name: &str) -> bool {
    let n = name.trim();
    (2..=40).contains(&n.len())
        && n.chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
}

/// Where the list of a player's monthly archives is.
pub fn archives_url(username: &str) -> Result<String, ChessComError> {
    let name = username.trim();
    if !valid_username(name) {
        return Err(ChessComError::BadUsername(name.to_owned()));
    }
    Ok(format!("{API}{}/games/archives", name.to_ascii_lowercase()))
}

#[derive(Deserialize)]
struct Archives {
    archives: Vec<String>,
}

/// The newest `count` monthly archives in an archives reply, newest first.
/// Only chess.com's own API addresses are kept.
pub fn newest_archives(json: &str, count: usize) -> Result<Vec<String>, ChessComError> {
    let a: Archives =
        serde_json::from_str(json).map_err(|e| ChessComError::BadReply(e.to_string()))?;
    let mut urls: Vec<String> = a
        .archives
        .into_iter()
        .filter(|u| u.starts_with(API) && !u.contains("..") && !u.contains('?') && !u.contains('#'))
        .collect();
    // They come oldest first; the year and month at the end sort as text.
    urls.sort();
    urls.reverse();
    urls.truncate(count);
    Ok(urls)
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
pub struct ChessComPlayer {
    pub username: String,
    #[serde(default)]
    pub rating: Option<u16>,
    /// "win", "checkmated", "resigned", "timeout", "agreed", ...
    #[serde(default)]
    pub result: String,
}

/// One game of a monthly archive, as chess.com sends it (the parts used).
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
pub struct ChessComGame {
    pub url: String,
    #[serde(default)]
    pub pgn: String,
    /// Seconds since 1970.
    #[serde(default)]
    pub end_time: u64,
    #[serde(default)]
    pub time_class: Option<String>,
    /// "chess" for standard chess; variants have other rules.
    #[serde(default)]
    pub rules: String,
    pub white: ChessComPlayer,
    pub black: ChessComPlayer,
}

#[derive(Deserialize)]
struct Month {
    games: Vec<serde_json::Value>,
}

/// The games in a monthly archive reply. A game in a shape this doesn't
/// know is skipped rather than failing the month.
pub fn parse_games(json: &str) -> Result<Vec<ChessComGame>, ChessComError> {
    let m: Month =
        serde_json::from_str(json).map_err(|e| ChessComError::BadReply(e.to_string()))?;
    Ok(m.games
        .into_iter()
        .filter_map(|g| serde_json::from_value(g).ok())
        .collect())
}

impl ChessComGame {
    /// The side `username` played (any case), if either.
    pub fn side_of(&self, username: &str) -> Option<Side> {
        let u = username.trim();
        if self.white.username.eq_ignore_ascii_case(u) {
            Some(Side::White)
        } else if self.black.username.eq_ignore_ascii_case(u) {
            Some(Side::Black)
        } else {
            None
        }
    }

    pub fn is_standard(&self) -> bool {
        self.rules == "chess"
    }

    /// The result for `side` and how the game ended, from chess.com's codes.
    pub fn outcome(&self, side: Side) -> (Option<PlayerResult>, Option<EndReason>) {
        let (me, them) = match side {
            Side::White => (&self.white, &self.black),
            Side::Black => (&self.black, &self.white),
        };
        if me.result == "win" {
            return (Some(PlayerResult::Won), Some(loss_reason(&them.result)));
        }
        if them.result == "win" {
            return (Some(PlayerResult::Lost), Some(loss_reason(&me.result)));
        }
        match draw_reason(&me.result) {
            Some(reason) => (Some(PlayerResult::Drew), Some(reason)),
            None => (None, None),
        }
    }

    /// An id for the game from its page: "chesscom-live-123456".
    pub fn id(&self) -> String {
        let mut parts = self.url.trim_end_matches('/').rsplit('/');
        let number = parts.next().unwrap_or_default();
        let kind = parts.next().unwrap_or_default();
        clean_id(&format!("chesscom-{kind}-{number}"))
    }

    /// The game to store for `username`. None when they didn't play in it,
    /// it isn't standard chess, or its moves can't be read.
    pub fn to_saved(&self, username: &str) -> Option<SavedGame> {
        let side = self.side_of(username)?;
        if !self.is_standard() || !self.url.starts_with("https://") {
            return None;
        }
        let game = Game::from_pgn(&self.pgn).ok()?;
        let (result, end) = self.outcome(side);
        let them = match side {
            Side::White => &self.black,
            Side::Black => &self.white,
        };
        Some(SavedGame {
            format: FORMAT,
            id: self.id(),
            kind: GameKind::ChessCom,
            pgn: self.pgn.clone(),
            player: Some(side),
            opponent: Opponent {
                name: Some(them.username.clone()),
                rating: them.rating,
                bot_level: None,
            },
            // A finished game always has a result; fall back to the PGN's.
            result: result.or_else(|| {
                game.headers
                    .result
                    .as_deref()
                    .and_then(|r| PlayerResult::from_pgn(r, side))
            }),
            end,
            plies: game.moves.len() as u32,
            started: self.end_time,
            ended: Some(self.end_time),
            updated: self.end_time,
            url: Some(self.url.clone()),
            time_class: self.time_class.clone(),
            recorded: false,
            play: None,
            review_judging: 0,
        })
    }
}

/// How a game was lost, from the loser's code.
fn loss_reason(code: &str) -> EndReason {
    match code {
        "checkmated" => EndReason::Checkmate,
        "resigned" => EndReason::Resigned,
        "timeout" => EndReason::Timeout,
        "abandoned" => EndReason::Abandoned,
        _ => EndReason::Other,
    }
}

fn draw_reason(code: &str) -> Option<EndReason> {
    Some(match code {
        "agreed" => EndReason::Agreed,
        "repetition" => EndReason::Repetition,
        "stalemate" => EndReason::Stalemate,
        "insufficient" | "timevsinsufficient" => EndReason::InsufficientMaterial,
        "50move" => EndReason::FiftyMoves,
        _ => return None,
    })
}

/// What an import did.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ImportReport {
    /// New games now in the store.
    pub added: u32,
    /// Games already in the store.
    pub already_had: u32,
    /// Variants (Chess960, bughouse, ...) left out.
    pub not_standard: u32,
    /// Games whose moves couldn't be read, or that the player wasn't in.
    pub unreadable: u32,
    /// New games left out because the newest [`KEEP_FINISHED`] imports
    /// are all newer.
    pub too_old: u32,
}

impl ImportReport {
    pub fn merge(&mut self, other: &ImportReport) {
        self.added += other.added;
        self.already_had += other.already_had;
        self.not_standard += other.not_standard;
        self.unreadable += other.unreadable;
        self.too_old += other.too_old;
    }
}

/// Add a monthly archive's games played by `username` to `store`, as
/// [`import_months`] does with one month.
pub fn import_month(
    store: &GameStore,
    json: &str,
    username: &str,
) -> Result<ImportReport, ImportError> {
    import_months(store, &[json], username, KEEP_FINISHED)
}

/// Add the games `username` played in monthly archive replies to `store`,
/// skipping ones it already has (by page), and keep the newest `keep`
/// imported games: a new game older than all of those isn't added (so it
/// isn't added only to be deleted, again on every import), and older
/// imports it pushes out are deleted. Games against the bot are never
/// touched. `added` counts only new games that stay.
pub fn import_months(
    store: &GameStore,
    months: &[&str],
    username: &str,
    keep: usize,
) -> Result<ImportReport, ImportError> {
    if !valid_username(username) {
        return Err(ChessComError::BadUsername(username.trim().to_owned()).into());
    }
    let mut parsed = Vec::new();
    for json in months {
        parsed.extend(parse_games(json)?);
    }
    let mut locked = store.locked();
    let existing: Vec<SavedGame> = locked
        .games()
        .into_iter()
        .filter(|g| g.kind == GameKind::ChessCom)
        .collect();
    let mut seen: HashSet<String> = locked.store().urls();
    let mut ids: HashSet<String> = locked.games().into_iter().map(|g| g.id).collect();
    let mut report = ImportReport::default();
    let mut new: Vec<SavedGame> = Vec::new();
    for g in &parsed {
        if !g.is_standard() {
            report.not_standard += 1;
            continue;
        }
        if seen.contains(&g.url) {
            report.already_had += 1;
            continue;
        }
        let Some(saved) = g.to_saved(username) else {
            report.unreadable += 1;
            continue;
        };
        // Two games with one id (an odd URL): keep the first.
        if !ids.insert(saved.id.clone()) {
            report.already_had += 1;
            continue;
        }
        seen.insert(g.url.clone());
        new.push(saved);
    }

    // The newest `keep` of the imports there are and the new ones.
    let mut all: Vec<&SavedGame> = existing.iter().chain(new.iter()).collect();
    all.sort_by(|a, b| newest_first(a, b));
    let kept: HashSet<&str> = all.iter().take(keep).map(|g| g.id.as_str()).collect();
    for saved in &new {
        if !kept.contains(saved.id.as_str()) {
            report.too_old += 1;
            continue;
        }
        locked.save(saved)?;
        report.added += 1;
    }
    locked.prune(GameKind::ChessCom, keep);
    Ok(report)
}

#[derive(Debug, thiserror::Error)]
pub enum ImportError {
    #[error(transparent)]
    ChessCom(#[from] ChessComError),
    #[error(transparent)]
    Store(#[from] StoreError),
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::games::tests::temp_store;

    /// Hand-written in the shape chess.com documents for
    /// /pub/player/{username}/games/{YYYY}/{MM}; not real players' games.
    const MONTH: &str = r#"{
  "games": [
    {
      "url": "https://www.chess.com/game/live/1000000001",
      "pgn": "[Event \"Live Chess\"]\n[Site \"Chess.com\"]\n[White \"TestPlayer\"]\n[Black \"rival_one\"]\n[Result \"1-0\"]\n[WhiteElo \"760\"]\n[BlackElo \"744\"]\n\n1. e4 e5 2. Qh5 Nc6 3. Bc4 Nf6 4. Qxf7# 1-0\n",
      "time_control": "600",
      "end_time": 1765000000,
      "rated": true,
      "uuid": "00000000-0000-0000-0000-000000000001",
      "initial_setup": "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1",
      "fen": "r1bqkb1r/pppp1Qpp/2n2n2/4p3/2B1P3/8/PPPP1PPP/RNB1K1NR b KQkq - 0 4",
      "time_class": "rapid",
      "rules": "chess",
      "white": {"rating": 760, "result": "win", "@id": "https://api.chess.com/pub/player/testplayer", "username": "TestPlayer", "uuid": "a"},
      "black": {"rating": 744, "result": "checkmated", "@id": "https://api.chess.com/pub/player/rival_one", "username": "rival_one", "uuid": "b"}
    },
    {
      "url": "https://www.chess.com/game/live/1000000002",
      "pgn": "[Event \"Live Chess\"]\n[White \"rival_two\"]\n[Black \"TestPlayer\"]\n[Result \"1/2-1/2\"]\n\n1. d4 d5 2. c4 e6 1/2-1/2\n",
      "end_time": 1765100000,
      "time_class": "blitz",
      "rules": "chess",
      "white": {"rating": 801, "result": "agreed", "username": "rival_two"},
      "black": {"rating": 770, "result": "agreed", "username": "TestPlayer"}
    },
    {
      "url": "https://www.chess.com/game/daily/1000000003",
      "pgn": "[Event \"Let's Play\"]\n[White \"rival_one\"]\n[Black \"testplayer\"]\n[Result \"1-0\"]\n\n1. e4 e5 2. Nf3 1-0\n",
      "end_time": 1765200000,
      "time_class": "daily",
      "rules": "chess",
      "white": {"rating": 900, "result": "win", "username": "rival_one"},
      "black": {"rating": 700, "result": "timeout", "username": "testplayer"}
    },
    {
      "url": "https://www.chess.com/game/live/1000000004",
      "pgn": "[Event \"Live Chess - Chess960\"]\n\n1. e4 *\n",
      "end_time": 1765300000,
      "time_class": "blitz",
      "rules": "chess960",
      "white": {"rating": 900, "result": "win", "username": "rival_one"},
      "black": {"rating": 700, "result": "resigned", "username": "TestPlayer"}
    },
    {"unexpected": true}
  ]
}"#;

    const ARCHIVES: &str = r#"{"archives": [
        "https://api.chess.com/pub/player/testplayer/games/2025/10",
        "https://api.chess.com/pub/player/testplayer/games/2025/11",
        "https://api.chess.com/pub/player/testplayer/games/2025/12",
        "https://example.com/elsewhere/2026/01"
    ]}"#;

    #[test]
    fn usernames_and_archives() {
        assert_eq!(
            archives_url(" TestPlayer ").unwrap(),
            "https://api.chess.com/pub/player/testplayer/games/archives"
        );
        assert!(archives_url("a/b").is_err());
        assert!(archives_url("").is_err());
        assert!(!valid_username("../x"));
        let newest = newest_archives(ARCHIVES, 2).unwrap();
        assert_eq!(
            newest,
            [
                "https://api.chess.com/pub/player/testplayer/games/2025/12",
                "https://api.chess.com/pub/player/testplayer/games/2025/11"
            ]
        );
        assert_eq!(
            newest_archives(r#"{"archives": []}"#, 2).unwrap(),
            Vec::<String>::new()
        );
        assert!(newest_archives("<html>", 2).is_err());
    }

    #[test]
    fn reads_a_month() {
        let games = parse_games(MONTH).unwrap();
        assert_eq!(games.len(), 4, "the unknown entry is skipped");
        let g = &games[0];
        assert_eq!(g.side_of("testplayer"), Some(Side::White));
        assert_eq!(
            g.outcome(Side::White),
            (Some(PlayerResult::Won), Some(EndReason::Checkmate))
        );
        assert_eq!(g.id(), "chesscom-live-1000000001");
        let saved = g.to_saved("TESTPLAYER").unwrap();
        assert_eq!(saved.opponent.name.as_deref(), Some("rival_one"));
        assert_eq!(saved.opponent.rating, Some(744));
        assert_eq!(saved.plies, 7);
        assert_eq!(saved.time_class.as_deref(), Some("rapid"));

        assert_eq!(
            games[1].outcome(Side::Black),
            (Some(PlayerResult::Drew), Some(EndReason::Agreed))
        );
        assert_eq!(
            games[2].outcome(Side::Black),
            (Some(PlayerResult::Lost), Some(EndReason::Timeout))
        );
        assert_eq!(games[2].id(), "chesscom-daily-1000000003");
        assert!(!games[3].is_standard());
        assert!(games[0].to_saved("nobody").is_none());
    }

    #[test]
    fn imports_once() {
        let store = temp_store("chesscom");
        let first = import_month(&store, MONTH, "testplayer").unwrap();
        assert_eq!(
            first,
            ImportReport {
                added: 3,
                already_had: 0,
                not_standard: 1,
                unreadable: 0,
                too_old: 0,
            }
        );
        let again = import_month(&store, MONTH, "TestPlayer").unwrap();
        assert_eq!(
            again,
            ImportReport {
                added: 0,
                already_had: 3,
                not_standard: 1,
                unreadable: 0,
                too_old: 0,
            }
        );
        let list = store.list();
        assert_eq!(list.len(), 3);
        assert_eq!(list[0].id, "chesscom-daily-1000000003", "newest first");
        assert_eq!(list[0].result, Some(PlayerResult::Lost));
        assert!(import_month(&store, MONTH, "bad/name").is_err());
        let _ = std::fs::remove_dir_all(store.dir());
    }

    /// A month of `n` rapid wins for testplayer, ending at `first`, `first +
    /// 10`, ...
    fn month_of(n: u64, first: u64) -> String {
        let games: Vec<String> = (0..n)
            .map(|i| {
                format!(
                    r#"{{"url": "https://www.chess.com/game/live/{id}",
  "pgn": "[White \"testplayer\"]\n[Black \"rival\"]\n[Result \"1-0\"]\n\n1. e4 e5 2. Qh5 Nc6 3. Bc4 Nf6 4. Qxf7# 1-0\n",
  "end_time": {end}, "time_class": "blitz", "rules": "chess",
  "white": {{"rating": 800, "result": "win", "username": "testplayer"}},
  "black": {{"rating": 800, "result": "checkmated", "username": "rival"}}}}"#,
                    id = 5_000_000 + first + i,
                    end = first + 10 * i,
                )
            })
            .collect();
        format!(r#"{{"games": [{}]}}"#, games.join(","))
    }

    fn bot_game(id: &str, ended: u64) -> SavedGame {
        let mut g = crate::games::tests::finished(id, ended);
        g.kind = GameKind::Played;
        g.url = None;
        g.opponent = Opponent {
            bot_level: Some(900),
            ..Opponent::default()
        };
        g
    }

    #[test]
    fn imports_keep_their_own_newest_and_never_touch_bot_games() {
        let store = temp_store("chesscom-keep");
        // Three older games against the bot, one unfinished.
        store.save(&bot_game("play-1", 10)).unwrap();
        store.save(&bot_game("play-2", 20)).unwrap();
        let mut on = bot_game("play-3", 30);
        on.result = None;
        on.ended = None;
        store.save(&on).unwrap();

        // Five new games, keeping four imports: the oldest isn't added.
        let month = month_of(5, 1_000);
        let first = import_months(&store, &[&month], "testplayer", 4).unwrap();
        assert_eq!((first.added, first.too_old, first.already_had), (4, 1, 0));
        let kinds = |k| store.games().into_iter().filter(|g| g.kind == k).count();
        assert_eq!(kinds(GameKind::ChessCom), 4);
        assert_eq!(kinds(GameKind::Played), 3, "bot games stay");

        // Importing again adds nothing and deletes nothing.
        let again = import_months(&store, &[&month], "testplayer", 4).unwrap();
        assert_eq!((again.added, again.too_old, again.already_had), (0, 1, 4));
        assert_eq!(kinds(GameKind::ChessCom), 4);

        // Newer games push out the oldest imports, except one being recorded.
        let oldest_kept = "chesscom-live-5001001";
        assert!(store.load(oldest_kept).is_ok());
        assert!(store.claim_recording(oldest_kept).unwrap());
        let newer = month_of(2, 2_000);
        let third = import_months(&store, &[&newer, &month], "testplayer", 4).unwrap();
        assert_eq!((third.added, third.too_old), (2, 1));
        assert!(
            store.load(oldest_kept).is_ok(),
            "its recording is under way"
        );
        assert_eq!(kinds(GameKind::ChessCom), 5);
        assert_eq!(kinds(GameKind::Played), 3);
        store.finish_recording(oldest_kept, true).unwrap();
        assert_eq!(store.prune(4), 1);
        assert!(store.load(oldest_kept).is_err());
        assert_eq!(store.unfinished().unwrap().id, "play-3");
        let _ = std::fs::remove_dir_all(store.dir());
    }
}
