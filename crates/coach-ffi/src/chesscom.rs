// SPDX-License-Identifier: GPL-3.0-or-later
//! chess.com import for Swift. The app fetches (only when the player asks)
//! and these read the replies: `chesscom_archives_url`, then
//! `chesscom_newest_archives` on its reply, then `GameLibrary.import_chesscom`
//! on the months. See `docs/PLAY.md`.

use coach_core::chesscom as cc;
use coach_core::games as cgs;

use crate::games::{GameLibrary, GameStoreError};

/// What an import did.
#[derive(Clone, Debug, Default, PartialEq, Eq, uniffi::Record)]
pub struct ChessComImport {
    pub added: u32,
    /// Games already in the library.
    pub already_had: u32,
    /// Variants (Chess960, bughouse, ...) left out.
    pub not_standard: u32,
    /// Games whose moves couldn't be read.
    pub unreadable: u32,
    /// New games left out because the newest 100 imports are all newer.
    pub too_old: u32,
}

impl From<cc::ImportReport> for ChessComImport {
    fn from(r: cc::ImportReport) -> Self {
        ChessComImport {
            added: r.added,
            already_had: r.already_had,
            not_standard: r.not_standard,
            unreadable: r.unreadable,
            too_old: r.too_old,
        }
    }
}

impl From<cc::ChessComError> for GameStoreError {
    fn from(e: cc::ChessComError) -> Self {
        GameStoreError::ChessCom {
            message: e.to_string(),
        }
    }
}

impl From<cc::ImportError> for GameStoreError {
    fn from(e: cc::ImportError) -> Self {
        match e {
            cc::ImportError::ChessCom(e) => e.into(),
            cc::ImportError::Store(e) => e.into(),
        }
    }
}

/// True for something that can be a chess.com username.
#[uniffi::export]
pub fn chesscom_username_valid(username: String) -> bool {
    cc::valid_username(&username)
}

/// The address of a player's list of monthly archives.
#[uniffi::export]
pub fn chesscom_archives_url(username: String) -> Result<String, GameStoreError> {
    Ok(cc::archives_url(&username)?)
}

/// The newest `count` monthly archives in the reply to
/// `chesscom_archives_url`, newest first (only chess.com API addresses).
#[uniffi::export]
pub fn chesscom_newest_archives(json: String, count: u32) -> Result<Vec<String>, GameStoreError> {
    Ok(cc::newest_archives(&json, count as usize)?)
}

#[uniffi::export]
impl GameLibrary {
    /// Add the standard games `username` played in monthly archive replies
    /// (`months`, any order), skipping games already here, and keep the
    /// newest 100 imports. Games against the bot are never touched; `added`
    /// counts only new games that stay.
    pub fn import_chesscom(
        &self,
        months: Vec<String>,
        username: String,
    ) -> Result<ChessComImport, GameStoreError> {
        let months: Vec<&str> = months.iter().map(String::as_str).collect();
        Ok(cc::import_months(&self.store, &months, &username, cgs::KEEP_FINISHED)?.into())
    }
}
