// SPDX-License-Identifier: GPL-3.0-or-later
//! Hints while playing the bot, for Swift: what the opponent is trying to
//! do, never the move to play. `PlayGame::hint` finds the threat; these turn
//! it into words. See `coach_core::hint` and `docs/PLAY.md`.

use coach_core::hint as chi;

use crate::types::{MoveIdea, PieceKind, PieceOn, Side};

/// What the opponent is up to.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash, uniffi::Enum)]
pub enum ThreatKind {
    /// The player is in check: that comes first.
    InCheck,
    /// They could force checkmate.
    Mate,
    /// One of their pieces would attack two of the player's at once.
    Fork,
    /// They would win material.
    Material,
    /// Their move would make their position much better.
    Strong,
    /// Nothing real is threatened.
    Nothing,
}

impl From<chi::ThreatKind> for ThreatKind {
    fn from(k: chi::ThreatKind) -> Self {
        match k {
            chi::ThreatKind::InCheck => ThreatKind::InCheck,
            chi::ThreatKind::Mate => ThreatKind::Mate,
            chi::ThreatKind::Fork => ThreatKind::Fork,
            chi::ThreatKind::Material => ThreatKind::Material,
            chi::ThreatKind::Strong => ThreatKind::Strong,
            chi::ThreatKind::Nothing => ThreatKind::Nothing,
        }
    }
}

impl From<ThreatKind> for chi::ThreatKind {
    fn from(k: ThreatKind) -> Self {
        match k {
            ThreatKind::InCheck => chi::ThreatKind::InCheck,
            ThreatKind::Mate => chi::ThreatKind::Mate,
            ThreatKind::Fork => chi::ThreatKind::Fork,
            ThreatKind::Material => chi::ThreatKind::Material,
            ThreatKind::Strong => chi::ThreatKind::Strong,
            ThreatKind::Nothing => chi::ThreatKind::Nothing,
        }
    }
}

/// How the player's own last move let a threat in.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash, uniffi::Enum)]
pub enum Opened {
    /// The piece that moved was the only one protecting the piece in danger.
    LeftGuard { piece: PieceKind },
    /// The piece that moved stood between the attacker and its target.
    OpenedLine { piece: PieceKind },
}

impl From<chi::Opened> for Opened {
    fn from(o: chi::Opened) -> Self {
        match o {
            chi::Opened::LeftGuard { piece } => Opened::LeftGuard { piece: piece.into() },
            chi::Opened::OpenedLine { piece } => Opened::OpenedLine { piece: piece.into() },
        }
    }
}

impl From<Opened> for chi::Opened {
    fn from(o: Opened) -> Self {
        match o {
            Opened::LeftGuard { piece } => chi::Opened::LeftGuard { piece: piece.into() },
            Opened::OpenedLine { piece } => chi::Opened::OpenedLine { piece: piece.into() },
        }
    }
}

/// Everything a hint may say, from the engine and Maia. Field for field as
/// in `coach_core::hint::HintRequest`.
#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct HintRequest {
    pub schema_version: u32,
    /// The position, with the player to move.
    pub fen: String,
    pub player: Side,
    pub player_level: Option<u16>,
    pub bot_level: u16,
    pub kind: ThreatKind,
    /// Their move carrying out the threat, as if it were their turn (UCI),
    /// and the engine's line after it.
    pub threat_move: Option<String>,
    pub threat_line: Vec<String>,
    /// "They take your knight with their bishop."
    pub threat_words: Option<String>,
    /// How likely a player at the bot's level is to play it.
    pub chance: Option<f32>,
    pub idea: Option<MoveIdea>,
    pub mate_in: Option<u32>,
    /// Material they would win, in pawns.
    pub pawns: i32,
    pub won: Vec<PieceKind>,
    /// Their pieces making the threat, where they stand now.
    pub attackers: Vec<PieceOn>,
    /// The player's pieces in danger, where they stand now.
    pub targets: Vec<PieceOn>,
    /// Set when the player's own last move let the threat in.
    #[uniffi(default = None)]
    pub opened: Option<Opened>,
    /// The player's best move (UCI): never shown, only checked against.
    pub avoid: Option<String>,
}

impl From<chi::HintRequest> for HintRequest {
    fn from(r: chi::HintRequest) -> Self {
        HintRequest {
            schema_version: r.schema_version,
            fen: r.fen,
            player: r.player.into(),
            player_level: r.player_level,
            bot_level: r.bot_level,
            kind: r.kind.into(),
            threat_move: r.threat_move,
            threat_line: r.threat_line,
            threat_words: r.threat_words,
            chance: r.chance,
            idea: r.idea.map(Into::into),
            mate_in: r.mate_in,
            pawns: r.pawns,
            won: r.won.into_iter().map(Into::into).collect(),
            attackers: r.attackers.into_iter().map(Into::into).collect(),
            targets: r.targets.into_iter().map(Into::into).collect(),
            opened: r.opened.map(Into::into),
            avoid: r.avoid,
        }
    }
}

impl From<HintRequest> for chi::HintRequest {
    fn from(r: HintRequest) -> Self {
        chi::HintRequest {
            schema_version: r.schema_version,
            fen: r.fen,
            player: r.player.into(),
            player_level: r.player_level,
            bot_level: r.bot_level,
            kind: r.kind.into(),
            threat_move: r.threat_move,
            threat_line: r.threat_line,
            threat_words: r.threat_words,
            chance: r.chance,
            idea: r.idea.map(Into::into),
            mate_in: r.mate_in,
            pawns: r.pawns,
            won: r.won.into_iter().map(Into::into).collect(),
            attackers: r.attackers.into_iter().map(Into::into).collect(),
            targets: r.targets.into_iter().map(Into::into).collect(),
            opened: r.opened.map(Into::into),
            avoid: r.avoid,
        }
    }
}

/// A hint ready to show.
#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct Hint {
    /// The first tap: one sentence on the threat.
    pub text: String,
    /// The second tap: which pieces to look at. Nil when there's nothing
    /// more to point at.
    pub deeper: Option<String>,
    /// Squares to mark with the deeper hint, such as "c6".
    pub squares: Vec<String>,
    /// "template", or the model that wrote `text`.
    pub writer: String,
}

impl From<chi::Hint> for Hint {
    fn from(h: chi::Hint) -> Self {
        Hint {
            text: h.text,
            deeper: h.deeper,
            squares: h.squares,
            writer: h.writer,
        }
    }
}

/// What a language model is given for a hint.
#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct HintPrompt {
    pub instructions: String,
    pub prompt: String,
    /// The template hint: shown when the model is missing or its words fail
    /// `check_hint`. Its deeper hint and squares are always the ones used.
    pub draft: Hint,
    /// False when a model has nothing to add: show the draft.
    pub use_model: bool,
}

impl From<chi::HintPrompt> for HintPrompt {
    fn from(p: chi::HintPrompt) -> Self {
        HintPrompt {
            instructions: p.instructions,
            prompt: p.prompt,
            draft: p.draft.into(),
            use_model: p.use_model,
        }
    }
}

/// The hint in fixed plain words: always there, and the fallback.
#[uniffi::export]
pub fn template_hint(request: HintRequest) -> Hint {
    chi::template_hint(&request.into()).into()
}

/// The instructions and prompt for a model to word the first hint. The
/// prompt never holds the player's best move.
#[uniffi::export]
pub fn hint_prompt(request: HintRequest) -> HintPrompt {
    chi::hint_prompt(&request.into()).into()
}

/// Problems with a hint's wording; empty means it can be shown. Above all it
/// must never give away the player's best move, in notation, in words or as
/// advice.
#[uniffi::export]
pub fn check_hint(request: HintRequest, text: String) -> Vec<String> {
    chi::check_hint(&request.into(), &text)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// White's bishop on b5 is attacked by the pawn on a6 (after 1.e4 e5
    /// 2.Nf3 Nc6 3.Bb5 a6); the best move takes the knight on c6.
    fn request() -> HintRequest {
        HintRequest {
            schema_version: chi::HINT_SCHEMA_VERSION,
            fen: "r1bqkbnr/1ppp1ppp/p1n5/1B2p3/4P3/5N2/PPPP1PPP/RNBQK2R w KQkq - 0 4".into(),
            player: Side::White,
            player_level: Some(750),
            bot_level: 800,
            kind: ThreatKind::Material,
            threat_move: Some("a6b5".into()),
            threat_line: vec!["a6b5".into()],
            threat_words: Some("They take your bishop with their pawn.".into()),
            chance: Some(0.8),
            idea: Some(MoveIdea::WinPiece {
                piece: PieceKind::Bishop,
                with: PieceKind::Pawn,
            }),
            mate_in: None,
            pawns: 3,
            won: vec![PieceKind::Bishop],
            attackers: vec![PieceOn {
                piece: PieceKind::Pawn,
                square: "a6".into(),
            }],
            targets: vec![PieceOn {
                piece: PieceKind::Bishop,
                square: "b5".into(),
            }],
            opened: Some(Opened::LeftGuard { piece: PieceKind::Knight }),
            avoid: Some("b5c6".into()),
        }
    }

    #[test]
    fn hints_cross_the_boundary() {
        let r = request();
        let core: chi::HintRequest = r.clone().into();
        assert_eq!(HintRequest::from(core), r);

        let hint = template_hint(r.clone());
        assert_eq!(
            hint.text,
            "Your bishop is in danger: their pawn can take it, and your bishop is worth more."
        );
        assert_eq!(
            hint.deeper.as_deref(),
            Some("Look at your bishop and their pawn.")
        );
        assert_eq!(hint.squares, vec!["b5".to_owned(), "a6".to_owned()]);
        assert!(check_hint(r.clone(), hint.text.clone()).is_empty());

        let prompt = hint_prompt(r.clone());
        assert!(prompt.use_model);
        assert_eq!(prompt.draft, hint);
        assert!(!prompt.prompt.contains("c6"), "{}", prompt.prompt);
        assert!(
            prompt
                .prompt
                .contains("They take your bishop with their pawn."),
            "{}",
            prompt.prompt
        );

        // The best move takes the knight: never in the words.
        assert!(!check_hint(r.clone(), "Take their knight with your bishop.".into()).is_empty());
        assert!(!check_hint(r.clone(), "Bxc6 wins.".into()).is_empty());
        assert!(!check_hint(r, "The best move is right there.".into()).is_empty());
    }
}
