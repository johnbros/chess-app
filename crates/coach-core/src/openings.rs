//! Opening names for game review.
//!
//! The names come from the lichess-org/chess-openings list (CC0, see
//! `data/openings/COPYING.txt`), bundled in the binary. Each entry is stored
//! by the position its moves reach, so a game that gets there by another
//! move order still gets the name. Names are labels for the review, in line
//! with how the curriculum treats openings: the name of the opening a game
//! was close to, not a line to memorise.

use std::collections::HashMap;
use std::sync::OnceLock;

use serde::{Deserialize, Serialize};
use shakmaty::fen::Epd;
use shakmaty::san::San;
use shakmaty::{Chess, EnPassantMode, Position};

const LISTS: [&str; 5] = [
    include_str!("../data/openings/a.tsv"),
    include_str!("../data/openings/b.tsv"),
    include_str!("../data/openings/c.tsv"),
    include_str!("../data/openings/d.tsv"),
    include_str!("../data/openings/e.tsv"),
];

/// Only the first moves of a game are looked up; past this, a match is a
/// transposition into a far-off book position, not the game's opening.
const MAX_PLY: usize = 40;

/// The named opening a game reached.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Opening {
    /// ECO code, such as "C50".
    pub eco: String,
    /// Full name, such as "Italian Game: Two Knights Defense".
    pub name: String,
    /// How many plies (half-moves) into the game the named position came.
    pub ply: usize,
}

impl Opening {
    /// The family part of the name, before any colon: "Italian Game".
    pub fn family(&self) -> &str {
        self.name.split(':').next().unwrap_or(&self.name).trim()
    }
}

fn key(pos: &Chess) -> String {
    Epd::from_position(pos, EnPassantMode::Legal).to_string()
}

/// Play the moves of one list entry ("1. e4 e5 2. Nf3") from the start.
fn play(pgn: &str) -> Option<Chess> {
    let mut pos = Chess::default();
    for token in pgn.split_whitespace() {
        if token.ends_with('.') {
            continue;
        }
        let m = San::from_ascii(token.as_bytes()).ok()?.to_move(&pos).ok()?;
        pos.play_unchecked(m);
    }
    Some(pos)
}

struct Entry {
    eco: &'static str,
    name: &'static str,
}

fn table() -> &'static HashMap<String, Entry> {
    static TABLE: OnceLock<HashMap<String, Entry>> = OnceLock::new();
    TABLE.get_or_init(|| {
        let mut table = HashMap::new();
        for line in LISTS.iter().flat_map(|l| l.lines()).filter(|l| !l.starts_with("eco\t")) {
            let mut cols = line.split('\t');
            let (Some(eco), Some(name), Some(pgn)) = (cols.next(), cols.next(), cols.next()) else {
                continue;
            };
            if let Some(pos) = play(pgn) {
                // The list names each position once; keep the first if not.
                table.entry(key(&pos)).or_insert(Entry { eco, name });
            }
        }
        table
    })
}

/// The name of a position, if it is in the list.
pub fn lookup(pos: &Chess) -> Option<(&'static str, &'static str)> {
    table().get(&key(pos)).map(|e| (e.eco, e.name))
}

/// The deepest named position among a game's first moves. `positions` starts
/// with the starting position; games from a set-up position get no name.
pub fn name_game(positions: &[Chess]) -> Option<Opening> {
    if positions.first() != Some(&Chess::default()) {
        return None;
    }
    positions
        .iter()
        .enumerate()
        .take(MAX_PLY + 1)
        .skip(1)
        .filter_map(|(ply, pos)| {
            lookup(pos).map(|(eco, name)| Opening { eco: eco.to_string(), name: name.to_string(), ply })
        })
        .next_back()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn positions(moves: &str) -> Vec<Chess> {
        let mut pos = Chess::default();
        let mut out = vec![pos.clone()];
        for san in moves.split_whitespace() {
            let m = San::from_ascii(san.as_bytes()).unwrap().to_move(&pos).unwrap();
            pos.play_unchecked(m);
            out.push(pos.clone());
        }
        out
    }

    #[test]
    fn every_entry_is_legal() {
        let bad: Vec<&str> = LISTS
            .iter()
            .flat_map(|l| l.lines())
            .filter(|l| !l.starts_with("eco\t"))
            .filter(|l| l.split('\t').nth(2).and_then(play).is_none())
            .collect();
        assert!(bad.is_empty(), "{bad:?}");
        assert!(table().len() > 3000);
    }

    #[test]
    fn names_the_deepest_position() {
        let o = name_game(&positions("e4 e5 Nf3 Nc6 Bc4 Bc5 a3 a6")).unwrap();
        assert_eq!(o.eco, "C50");
        assert_eq!(o.family(), "Italian Game");
        assert!(o.ply >= 6);
    }

    #[test]
    fn finds_transpositions() {
        let direct = name_game(&positions("e4 e5 Nf3 Nc6 Bc4")).unwrap();
        let other = name_game(&positions("Nf3 Nc6 e4 e5 Bc4")).unwrap();
        assert_eq!(direct.name, "Italian Game");
        assert_eq!(other.name, direct.name);
        assert_eq!(other.ply, 5);
    }

    #[test]
    fn set_up_positions_get_no_name() {
        let mut ps = positions("e4 e5");
        ps.remove(0);
        assert_eq!(name_game(&ps), None);
    }
}
