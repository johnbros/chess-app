//! Loading a game from PGN.

use std::ops::ControlFlow;

use pgn_reader::{RawTag, Reader, SanPlus, Skip, Visitor};
use serde::{Deserialize, Serialize};
use shakmaty::fen::Fen;
use shakmaty::uci::UciMove;
use shakmaty::{CastlingMode, Chess, Color, EnPassantMode, Move, Position};

/// White or Black, in a form that serializes as "white" / "black".
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Side {
    White,
    Black,
}

impl Side {
    pub fn name(self) -> &'static str {
        match self {
            Side::White => "White",
            Side::Black => "Black",
        }
    }

    pub fn other(self) -> Side {
        match self {
            Side::White => Side::Black,
            Side::Black => Side::White,
        }
    }
}

impl From<Color> for Side {
    fn from(c: Color) -> Side {
        match c {
            Color::White => Side::White,
            Color::Black => Side::Black,
        }
    }
}

impl From<Side> for Color {
    fn from(s: Side) -> Color {
        match s {
            Side::White => Color::White,
            Side::Black => Color::Black,
        }
    }
}

/// A game: its headers, the starting position and the moves played.
#[derive(Clone, Debug)]
pub struct Game {
    pub headers: GameHeaders,
    pub start: Chess,
    pub moves: Vec<Move>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct GameHeaders {
    pub event: Option<String>,
    pub site: Option<String>,
    pub date: Option<String>,
    pub white: Option<String>,
    pub black: Option<String>,
    pub white_elo: Option<u16>,
    pub black_elo: Option<u16>,
    pub result: Option<String>,
    pub time_control: Option<String>,
}

impl GameHeaders {
    pub fn player(&self, color: Color) -> Option<&str> {
        match color {
            Color::White => self.white.as_deref(),
            Color::Black => self.black.as_deref(),
        }
    }

    pub fn elo(&self, color: Color) -> Option<u16> {
        match color {
            Color::White => self.white_elo,
            Color::Black => self.black_elo,
        }
    }
}

/// One move of the game with the positions around it.
#[derive(Clone, Debug)]
pub struct Ply {
    /// 0-based index into the game's moves.
    pub index: usize,
    pub before: Chess,
    pub mv: Move,
    pub after: Chess,
    /// The opponent's move just before this one, if any.
    pub last: Option<Move>,
}

impl Ply {
    pub fn mover(&self) -> Color {
        self.before.turn()
    }

    /// Full move number, as printed in PGN ("14" in "14... Nf6").
    pub fn move_number(&self) -> u32 {
        self.before.fullmoves().get()
    }

    pub fn san(&self) -> String {
        SanPlus::from_move(self.before.clone(), self.mv).to_string()
    }

    pub fn uci(&self) -> String {
        UciMove::from_standard(self.mv).to_string()
    }

    /// "14. Nf6" for White, "14... Nf6" for Black.
    pub fn label(&self) -> String {
        let dots = if self.mover() == Color::White { "." } else { "..." };
        format!("{}{} {}", self.move_number(), dots, self.san())
    }
}

impl Game {
    /// All positions from the start to the final position (moves + 1 entries).
    pub fn positions(&self) -> Vec<Chess> {
        let mut out = Vec::with_capacity(self.moves.len() + 1);
        let mut pos = self.start.clone();
        out.push(pos.clone());
        for &m in &self.moves {
            pos.play_unchecked(m);
            out.push(pos.clone());
        }
        out
    }

    pub fn plies(&self) -> Vec<Ply> {
        let positions = self.positions();
        self.moves
            .iter()
            .enumerate()
            .map(|(index, &mv)| Ply {
                index,
                before: positions[index].clone(),
                mv,
                after: positions[index + 1].clone(),
                last: index.checked_sub(1).map(|i| self.moves[i]),
            })
            .collect()
    }

    /// Parse the first game in a PGN string.
    pub fn from_pgn(pgn: &str) -> Result<Game, GameError> {
        let mut reader = Reader::new(pgn.as_bytes());
        let mut visitor = GameVisitor;
        match reader.read_game(&mut visitor) {
            Ok(Some(result)) => result,
            Ok(None) => Err(GameError::Empty),
            Err(e) => Err(GameError::Io(e.to_string())),
        }
    }

    /// Parse every game in a PGN string (a chess.com or Lichess export holds
    /// many). A game that fails to parse is returned as its error, so one bad
    /// game doesn't hide the rest.
    pub fn all_from_pgn(pgn: &str) -> Vec<Result<Game, GameError>> {
        let mut reader = Reader::new(pgn.as_bytes());
        let mut out = Vec::new();
        loop {
            match reader.read_game(&mut GameVisitor) {
                Ok(Some(result)) => out.push(result),
                Ok(None) => break,
                Err(e) => {
                    out.push(Err(GameError::Io(e.to_string())));
                    break;
                }
            }
        }
        out
    }
}

/// FEN of a position, with an en passant square only when a capture is legal.
pub fn fen(pos: &Chess) -> String {
    Fen::from_position(pos, EnPassantMode::Legal).to_string()
}

/// The position in a FEN, or None if it isn't a legal standard position.
pub fn parse_fen(fen: &str) -> Option<Chess> {
    fen.parse::<Fen>().ok()?.into_position(shakmaty::CastlingMode::Standard).ok()
}

#[derive(Debug, thiserror::Error)]
pub enum GameError {
    #[error("no game found in the PGN")]
    Empty,
    #[error("could not read the PGN: {0}")]
    Io(String),
    #[error("bad FEN header: {0}")]
    BadFen(String),
    #[error("illegal or unreadable move {san} at move {move_number}")]
    IllegalMove { san: String, move_number: u32 },
}

struct GameVisitor;

struct Tags {
    headers: GameHeaders,
    fen: Option<String>,
}

struct Movetext {
    headers: GameHeaders,
    pos: Chess,
    start: Chess,
    moves: Vec<Move>,
}

impl Visitor for GameVisitor {
    type Tags = Tags;
    type Movetext = Movetext;
    type Output = Result<Game, GameError>;

    fn begin_tags(&mut self) -> ControlFlow<Self::Output, Self::Tags> {
        ControlFlow::Continue(Tags { headers: GameHeaders::default(), fen: None })
    }

    fn tag(&mut self, tags: &mut Self::Tags, name: &[u8], value: RawTag<'_>) -> ControlFlow<Self::Output> {
        let value = value.decode_utf8_lossy().trim().to_owned();
        let h = &mut tags.headers;
        let text = || (!value.is_empty() && value != "?").then(|| value.clone());
        match name {
            b"Event" => h.event = text(),
            b"Site" => h.site = text(),
            b"Date" => h.date = text(),
            b"White" => h.white = text(),
            b"Black" => h.black = text(),
            b"WhiteElo" => h.white_elo = value.parse().ok(),
            b"BlackElo" => h.black_elo = value.parse().ok(),
            b"Result" => h.result = text(),
            b"TimeControl" => h.time_control = text(),
            b"FEN" => tags.fen = Some(value),
            _ => {}
        }
        ControlFlow::Continue(())
    }

    fn begin_movetext(&mut self, tags: Self::Tags) -> ControlFlow<Self::Output, Self::Movetext> {
        let start = match tags.fen {
            Some(fen) => {
                let parsed: Result<Chess, String> = fen
                    .parse::<Fen>()
                    .map_err(|e| e.to_string())
                    .and_then(|f| f.into_position(CastlingMode::Standard).map_err(|e| e.to_string()));
                match parsed {
                    Ok(pos) => pos,
                    Err(e) => {
                        return ControlFlow::Break(Err(GameError::BadFen(format!("{fen}: {e}"))));
                    }
                }
            }
            None => Chess::default(),
        };
        ControlFlow::Continue(Movetext { headers: tags.headers, pos: start.clone(), start, moves: Vec::new() })
    }

    fn san(&mut self, mt: &mut Self::Movetext, san_plus: SanPlus) -> ControlFlow<Self::Output> {
        match san_plus.san.to_move(&mt.pos) {
            Ok(m) => {
                mt.pos.play_unchecked(m);
                mt.moves.push(m);
                ControlFlow::Continue(())
            }
            Err(_) => ControlFlow::Break(Err(GameError::IllegalMove {
                san: san_plus.to_string(),
                move_number: mt.pos.fullmoves().get(),
            })),
        }
    }

    fn begin_variation(&mut self, _mt: &mut Self::Movetext) -> ControlFlow<Self::Output, Skip> {
        ControlFlow::Continue(Skip(true))
    }

    fn end_game(&mut self, mt: Self::Movetext) -> Self::Output {
        Ok(Game { headers: mt.headers, start: mt.start, moves: mt.moves })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_headers_and_moves() {
        let pgn = r#"[Event "Casual"]
[White "Alice"]
[Black "Bob"]
[WhiteElo "1200"]
[Result "1-0"]

1. e4 e5 2. Qh5 Nc6 3. Bc4 {threat} Nf6?? (3... g6) 4. Qxf7# 1-0
"#;
        let game = Game::from_pgn(pgn).unwrap();
        assert_eq!(game.headers.white.as_deref(), Some("Alice"));
        assert_eq!(game.headers.white_elo, Some(1200));
        assert_eq!(game.moves.len(), 7);
        let plies = game.plies();
        assert_eq!(plies[5].label(), "3... Nf6");
        assert_eq!(plies[6].san(), "Qxf7#");
        assert!(plies[6].after.is_checkmate());
    }

    #[test]
    fn reports_illegal_moves() {
        let err = Game::from_pgn("1. e4 e5 2. Ke3 *").unwrap_err();
        assert!(matches!(err, GameError::IllegalMove { move_number: 2, .. }));
    }

    #[test]
    fn honours_fen_header() {
        let pgn = "[FEN \"4k3/8/8/8/8/8/4P3/4K3 w - - 0 1\"]\n\n1. e4 *";
        let game = Game::from_pgn(pgn).unwrap();
        assert_eq!(game.moves.len(), 1);
        assert_eq!(fen(&game.positions()[1]), "4k3/8/8/8/4P3/8/8/4K3 b - - 0 1");
    }
}
