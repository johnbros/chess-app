// SPDX-License-Identifier: GPL-3.0-or-later
//! chess.com import for Swift. The app fetches (only when the player asks)
//! and these read the replies: `chesscom_archives_url`, then
//! `chesscom_newest_archives` on its reply, then
//! `GameLibrary.import_chesscom_month` on each month. See `docs/PLAY.md`.

use coach_core::chesscom as cc;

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
}

impl From<cc::ImportReport> for ChessComImport {
    fn from(r: cc::ImportReport) -> Self {
        ChessComImport {
            added: r.added,
            already_had: r.already_had,
            not_standard: r.not_standard,
            unreadable: r.unreadable,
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
    /// Add the standard games `username` played in a monthly archive reply,
    /// skipping games already here. Call `prune` after the last month.
    pub fn import_chesscom_month(
        &self,
        json: String,
        username: String,
    ) -> Result<ChessComImport, GameStoreError> {
        Ok(cc::import_month(&self.store, &json, &username)?.into())
    }
}
