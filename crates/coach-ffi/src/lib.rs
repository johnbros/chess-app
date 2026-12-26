// SPDX-License-Identifier: GPL-3.0-or-later
//! The chess coach core for Swift (and any other UniFFI language).
//!
//! This is the only crate the apps see. It exposes the narrow surface listed
//! in `docs/apple-apps-plan.md`: an engine, live (move by move) and batch
//! review, the "your move" judge, PGN import, explanation requests and the
//! template explainer, plus the board helpers a UI needs (legal moves,
//! playing out a line), so no chess rules are re-implemented in Swift.
//!
//! Every call that searches blocks until the search ends. The apps call them
//! from a background actor; [`CoachEngine::stop`] ends a search early from any
//! thread.

use std::sync::{Arc, Mutex, MutexGuard};

use coach_core::engine::{Analysis, CachedEngine, Engine, EngineError, SearchLimits as CoreLimits};
use coach_core::explain::{Explainer, TemplateExplainer};
use coach_core::game::{self as cg, Game};
use coach_core::review as cr;
use coach_core::{ExplainRequest as CoreRequest, facts, words};
use coach_stockfish::{Stockfish, StopHandle};
use coach_uci::UciEngine;
use shakmaty::fen::Fen;
use shakmaty::san::SanPlus;
use shakmaty::uci::UciMove;
use shakmaty::{CastlingMode, Chess, Move, Position};

mod bot;
mod chesscom;
mod games;
mod hint;
mod learn;
mod own_games;
mod play;
mod practice;
mod profile;
mod types;
mod unit_practice;
pub use chesscom::*;
pub use games::*;
pub use hint::*;
pub use learn::*;
pub use own_games::*;
pub use play::*;
pub use practice::*;
pub use profile::*;
pub use types::*;
pub use unit_practice::*;

uniffi::setup_scaffolding!();

#[derive(Debug, thiserror::Error, uniffi::Error)]
pub enum CoachError {
    /// The engine can't search yet, usually because its network file is missing.
    #[error("{message}")]
    EngineNotReady { message: String },
    #[error("{message}")]
    EngineFailed { message: String },
    #[error("{message}")]
    BadPosition { message: String },
    #[error("{message}")]
    BadPgn { message: String },
    #[error("{message}")]
    IllegalMove { message: String },
    #[error("this review has already been finished")]
    ReviewFinished,
    #[error("{message}")]
    ExplainFailed { message: String },
    /// A bot level (or saved bot) the human-like bot can't play.
    #[error("{message}")]
    BadLevel { message: String },
}

impl From<EngineError> for CoachError {
    fn from(e: EngineError) -> Self {
        match e {
            EngineError::NotReady(m) => CoachError::EngineNotReady { message: m },
            EngineError::BadPosition(m) => CoachError::BadPosition { message: m },
            EngineError::Failed(m) => CoachError::EngineFailed { message: m },
        }
    }
}

impl From<cg::GameError> for CoachError {
    fn from(e: cg::GameError) -> Self {
        CoachError::BadPgn {
            message: e.to_string(),
        }
    }
}

pub(crate) fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    // A panic mid-call is already reported to Swift as an error; the data is
    // still usable, so don't make every later call fail too.
    m.lock().unwrap_or_else(|e| e.into_inner())
}

// ---------- engine ----------

// Both kinds remember their analyses, so a position judged once (in a
// review, say) gets the same verdict when the player tries it again.
enum Inner {
    Stockfish(CachedEngine<Stockfish>),
    Uci(CachedEngine<UciEngine>),
}

impl Inner {
    fn engine(&mut self) -> &mut dyn Engine {
        match self {
            Inner::Stockfish(e) => e,
            Inner::Uci(e) => e,
        }
    }
}

/// A chess engine. The apps make one per app and share it.
#[derive(uniffi::Object)]
pub struct CoachEngine {
    inner: Mutex<Inner>,
    stop: Option<StopHandle>,
    name: String,
}

#[uniffi::export]
impl CoachEngine {
    /// Stockfish, compiled into the library. `network_path` is the NNUE
    /// network file (or a folder holding it); with none, the embedded network
    /// is used if the library was built with one, else the usual search
    /// (`$CHESS_COACH_NET`, then `nets/` near the working directory).
    #[uniffi::constructor]
    pub fn new(network_path: Option<String>) -> Result<Arc<Self>, CoachError> {
        let sf = Stockfish::new()?
            .with_network_search(network_path.as_deref().map(std::path::Path::new))?;
        let stop = Some(sf.stop_handle());
        let name = sf.name();
        Ok(Arc::new(CoachEngine {
            inner: Mutex::new(Inner::Stockfish(CachedEngine::new(sf))),
            stop,
            name,
        }))
    }

    /// Any UCI engine binary, such as a Stockfish you already have installed.
    /// For desktop builds and tests; iOS can't start other programs.
    #[uniffi::constructor]
    pub fn uci(path: String) -> Result<Arc<Self>, CoachError> {
        let e = UciEngine::start(std::path::Path::new(&path))?;
        let name = e.name();
        Ok(Arc::new(CoachEngine {
            inner: Mutex::new(Inner::Uci(CachedEngine::new(e))),
            stop: None,
            name,
        }))
    }

    /// Such as "Stockfish 19".
    pub fn name(&self) -> String {
        self.name.clone()
    }

    /// Set an engine option, such as `Threads` or `Hash` (in MB).
    pub fn set_option(&self, name: String, value: String) -> Result<(), CoachError> {
        let mut inner = lock(&self.inner);
        match &mut *inner {
            Inner::Stockfish(e) => e.inner_mut().set_option(&name, &value)?,
            Inner::Uci(e) => e.inner_mut().set_option(&name, &value)?,
        }
        Ok(())
    }

    /// End the current search as soon as possible; it returns what it has.
    /// Safe from any thread. Does nothing for UCI engines.
    pub fn stop(&self) {
        if let Some(stop) = &self.stop {
            stop.stop();
        }
    }

    /// Forget the hash and history, as before a new game.
    pub fn new_game(&self) -> Result<(), CoachError> {
        lock(&self.inner).engine().new_game()?;
        Ok(())
    }
}

impl CoachEngine {
    fn with<T>(
        &self,
        f: impl FnOnce(&mut dyn Engine) -> Result<T, EngineError>,
    ) -> Result<T, CoachError> {
        let mut inner = lock(&self.inner);
        Ok(f(inner.engine())?)
    }
}

/// True when this build of the library has Stockfish's network built in.
#[uniffi::export]
pub fn has_embedded_network() -> bool {
    coach_stockfish::has_embedded_network()
}

/// The file name of the network this Stockfish expects, such as "nn-....nnue".
#[uniffi::export]
pub fn network_file_name() -> String {
    coach_stockfish::network_name().to_owned()
}

// ---------- human players (Maia) ----------

/// Maia networks that predict the moves human players make at a rating.
/// Load once and share between reviews.
#[derive(uniffi::Object)]
pub struct HumanPlayers {
    pub(crate) inner: Arc<coach_core::HumanModel>,
}

#[uniffi::export]
impl HumanPlayers {
    /// Load every `maia-NNNN.pb.gz` (or `.pb`) in `folder`.
    #[uniffi::constructor]
    pub fn load(folder: String) -> Result<Arc<Self>, CoachError> {
        let model = coach_core::HumanModel::load_dir(std::path::Path::new(&folder))
            .map_err(|e| CoachError::EngineNotReady { message: e.to_string() })?;
        if model.is_empty() {
            return Err(CoachError::EngineNotReady {
                message: format!("no Maia networks in {folder}"),
            });
        }
        Ok(Arc::new(HumanPlayers { inner: Arc::new(model) }))
    }

    /// The ratings of the networks loaded, lowest first.
    pub fn ratings(&self) -> Vec<u16> {
        self.inner.ratings()
    }
}

// ---------- review ----------

/// Depth 14, three lines per position, five key moments per side.
#[uniffi::export]
pub fn default_review_options() -> ReviewOptions {
    cr::ReviewOptions::default().into()
}

/// A review that follows a game move by move.
///
/// Push moves as they are played and call `analyse_next` whenever the engine
/// is free; when the game ends, `finish` analyses what's left, deepens the key
/// moments if asked and returns the whole review.
#[derive(uniffi::Object)]
pub struct LiveReview {
    inner: Mutex<Option<cr::LiveReview>>,
}

impl LiveReview {
    fn with<T>(
        &self,
        f: impl FnOnce(&mut cr::LiveReview) -> Result<T, CoachError>,
    ) -> Result<T, CoachError> {
        let mut guard = lock(&self.inner);
        let live = guard.as_mut().ok_or(CoachError::ReviewFinished)?;
        f(live)
    }
}

#[uniffi::export]
impl LiveReview {
    /// A review of a game starting from `start_fen` (the normal starting
    /// position when nil), with no moves yet.
    #[uniffi::constructor]
    pub fn new(start_fen: Option<String>, options: ReviewOptions) -> Result<Arc<Self>, CoachError> {
        let start = match start_fen {
            Some(fen) => position(&fen)?,
            None => Chess::default(),
        };
        let live = cr::LiveReview::new(start, options.into());
        Ok(Arc::new(LiveReview {
            inner: Mutex::new(Some(live)),
        }))
    }

    /// A review of the first game in a PGN, with all its moves pushed.
    #[uniffi::constructor]
    pub fn from_pgn(pgn: String, options: ReviewOptions) -> Result<Arc<Self>, CoachError> {
        let game = Game::from_pgn(&pgn)?;
        let live = cr::LiveReview::from_game(&game, options.into());
        Ok(Arc::new(LiveReview {
            inner: Mutex::new(Some(live)),
        }))
    }

    /// Say how players at `ReviewOptions.level` would play each mistake.
    pub fn set_human_players(&self, players: Arc<HumanPlayers>) -> Result<(), CoachError> {
        self.with(|live| {
            live.set_human(players.inner.clone());
            Ok(())
        })
    }

    /// Add the next move, in UCI ("e2e4") or SAN ("e4"). Throws if it isn't
    /// legal in the current position.
    pub fn push_move(&self, played: String) -> Result<(), CoachError> {
        self.with(|live| {
            let m = parse_move(live.position(), &played)?;
            live.push_move(m);
            Ok(())
        })
    }

    /// The current position as FEN.
    pub fn current_fen(&self) -> Result<String, CoachError> {
        self.with(|live| Ok(cg::fen(live.position())))
    }

    /// Moves pushed so far.
    pub fn move_count(&self) -> Result<u32, CoachError> {
        self.with(|live| Ok(live.moves().len() as u32))
    }

    /// Positions not analysed yet.
    pub fn pending(&self) -> Result<u32, CoachError> {
        self.with(|live| Ok(live.pending() as u32))
    }

    /// Analyse the earliest position still waiting. Returns the plies that
    /// got judged as a result (none when there was nothing to do). This holds
    /// the review for the whole search, so other calls on it wait: call it
    /// off the main thread.
    pub fn analyse_next(&self, engine: Arc<CoachEngine>) -> Result<Vec<u32>, CoachError> {
        self.with(|live| {
            let judged = engine.with(|e| live.analyse_next(e))?;
            Ok(judged.into_iter().map(|i| i as u32).collect())
        })
    }

    /// The judgement of move `ply` (0-based), once both of its positions are analysed.
    pub fn judgement(&self, ply: u32) -> Result<Option<MoveJudgement>, CoachError> {
        self.with(|live| Ok(live.judgement(ply as usize).cloned().map(Into::into)))
    }

    /// Finish the review. Afterwards every call on this object throws
    /// `ReviewFinished`. If the engine fails, the review is kept as it was,
    /// so the analysis done so far isn't lost and `finish` can be retried.
    pub fn finish(&self, engine: Arc<CoachEngine>) -> Result<GameReview, CoachError> {
        let mut slot = lock(&self.inner);
        let live = slot.as_ref().ok_or(CoachError::ReviewFinished)?.clone();
        let review = engine.with(|e| live.finish(e))?;
        *slot = None;
        Ok(review.into())
    }
}

/// Judge one move in a position: the "how would you move here?" loop.
/// `played` is UCI or SAN.
#[uniffi::export]
pub fn judge_move(
    engine: Arc<CoachEngine>,
    fen: String,
    played: String,
    options: ReviewOptions,
) -> Result<MoveJudgement, CoachError> {
    let pos = position(&fen)?;
    let m = parse_move(&pos, &played)?;
    let options: cr::ReviewOptions = options.into();
    let j = engine.with(|e| cr::judge_move(e, &pos, m, &options))?;
    Ok(j.into())
}

/// The engine's top lines for a position, for showing "the best move here".
#[uniffi::export]
pub fn analyse_position(
    engine: Arc<CoachEngine>,
    fen: String,
    limits: SearchLimits,
    multipv: u32,
) -> Result<Vec<EngineLine>, CoachError> {
    let pos = position(&fen)?;
    let limits: CoreLimits = limits.into();
    let a: Analysis = engine.with(|e| e.analyse(&cg::fen(&pos), &limits, multipv.max(1)))?;
    Ok(a.lines
        .into_iter()
        .map(|l| EngineLine {
            rank: l.rank,
            depth: l.depth,
            score: l.score.into(),
            san: facts::san_line(&pos, &l.pv, l.pv.len()),
            uci: l.pv,
        })
        .collect())
}

/// One engine line, best first.
#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct EngineLine {
    /// 1 for the best line.
    pub rank: u32,
    pub depth: u32,
    /// For the side to move.
    pub score: Score,
    pub uci: Vec<String>,
    pub san: Vec<String>,
}

// ---------- PGN ----------

fn record(game: &Game) -> GameRecord {
    let mut pos = game.start.clone();
    let start_fen = cg::fen(&pos);
    let mut previous = None;
    let moves = game
        .moves
        .iter()
        .map(|&m| {
            let uci = UciMove::from_standard(m).to_string();
            let words = words::describe_move_neutral(&pos, m, previous);
            let san = SanPlus::from_move_and_play_unchecked(&mut pos, m).to_string();
            previous = Some(m);
            LineStep {
                uci,
                san,
                words,
                fen_after: cg::fen(&pos),
            }
        })
        .collect();
    GameRecord {
        headers: game.headers.clone().into(),
        start_fen,
        moves,
    }
}

/// Read the first game in a PGN.
#[uniffi::export]
pub fn import_pgn(pgn: String) -> Result<GameRecord, CoachError> {
    Ok(record(&Game::from_pgn(&pgn)?))
}

/// Every game in a PGN (a chess.com or Lichess export holds many).
#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct PgnImport {
    pub games: Vec<GameRecord>,
    /// One message per game that couldn't be read.
    pub errors: Vec<String>,
}

#[uniffi::export]
pub fn import_pgn_games(pgn: String) -> PgnImport {
    let mut out = PgnImport {
        games: Vec::new(),
        errors: Vec::new(),
    };
    for (i, g) in Game::all_from_pgn(&pgn).into_iter().enumerate() {
        match g {
            Ok(game) => out.games.push(record(&game)),
            Err(e) => out.errors.push(format!("game {}: {e}", i + 1)),
        }
    }
    out
}

// ---------- explanations ----------

/// The request an explainer works from, for one judged move.
/// `player_level` is the player's rating, if known. `player` is the side the
/// reader played: the opponent's moves are then told as "they". None talks to
/// whoever moved as "you".
#[uniffi::export]
pub fn explain_request(judgement: MoveJudgement, player_level: Option<u16>, player: Option<Side>) -> ExplainRequest {
    let j: cr::MoveJudgement = judgement.into();
    CoreRequest::from_judgement(&j, player_level).for_player(player.map(Into::into)).into()
}

/// What a language-model explainer (Apple's on-device model, or a small
/// open model later) sends to its model for this request. The model writes
/// from the moves and facts in the prompt, never from the draft, which is
/// what to show if its answer fails `check_explanation`.
#[uniffi::export]
pub fn model_prompt(request: ExplainRequest) -> ModelPrompt {
    let r: CoreRequest = request.into();
    coach_core::model_prompt(&r).into()
}

/// Problems with a model's wording for this request: chess notation,
/// numbers or pieces the facts don't back, engine symbols. Empty means the
/// text can be shown; otherwise show the template draft instead.
#[uniffi::export]
pub fn check_explanation(request: ExplainRequest, text: String) -> Vec<String> {
    let r: CoreRequest = request.into();
    coach_core::check_plain(&r, &text)
}

/// Everything [`check_explanation`] checks, and the length a model's answer
/// should keep to: a few sentences, with what is won or lost said once for
/// each line. Empty means a model's text can be shown; otherwise show the
/// template draft instead.
#[uniffi::export]
pub fn check_model_explanation(request: ExplainRequest, text: String) -> Vec<String> {
    let r: CoreRequest = request.into();
    coach_core::check_model(&r, &text)
}

/// The version of the judging this app reviews with. A saved review with
/// a lower `judging` is out of date: make it again when its game is opened.
#[uniffi::export]
pub fn judging_version() -> u32 {
    coach_core::review::JUDGING_VERSION
}

/// A model's answer, tidied and read. Show `text` when `ask_again` is
/// empty. Otherwise ask the model `ask_again` in a fresh conversation, and
/// when every try has a problem, show [`best_model_answer`].
#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct ModelAnswerCheck {
    /// The answer as one paragraph.
    pub text: String,
    /// What it says that the moves don't back.
    pub wrong: Vec<String>,
    /// How it reads: too long, copied from the prompt, notation.
    pub style: Vec<String>,
    pub ask_again: Option<String>,
}

/// [`check_model_explanation`], sorted, with what to ask the model next.
#[uniffi::export]
pub fn check_model_answer(request: ExplainRequest, text: String) -> ModelAnswerCheck {
    let r: CoreRequest = request.into();
    let c = coach_core::check_model_answer(&r, &text);
    ModelAnswerCheck { text: c.text, wrong: c.wrong, style: c.style, ask_again: c.ask_again }
}

/// The opening sentences of the first answer that are fine by themselves,
/// or None when no answer starts well: show the template draft then.
#[uniffi::export]
pub fn best_model_answer(request: ExplainRequest, answers: Vec<String>) -> Option<String> {
    let r: CoreRequest = request.into();
    coach_core::best_of_answers(&r, &answers)
}

/// A move idea in plain words, as a "to ..." phrase: "castle and get your
/// king safe". `mine` is false for the opponent's move ("their knight").
#[uniffi::export]
pub fn move_idea_words(idea: MoveIdea, mine: bool) -> String {
    let i: coach_core::MoveIdea = idea.into();
    i.phrase(mine, coach_core::ideas::VerbForm::Base)
}

/// The request as JSON, in the shape documented in `coach-core`'s
/// `explain.rs`: what an on-device model gets as its prompt's data.
#[uniffi::export]
pub fn explain_request_json(request: ExplainRequest) -> Result<String, CoachError> {
    let r: CoreRequest = request.into();
    serde_json::to_string(&r).map_err(|e| CoachError::ExplainFailed {
        message: e.to_string(),
    })
}

/// Plain-word explanation from fixed templates: always available, offline,
/// and the fallback for every other explainer.
#[uniffi::export]
pub fn template_explanation(request: ExplainRequest) -> Result<Explanation, CoachError> {
    let r: CoreRequest = request.into();
    let e = TemplateExplainer
        .explain(&r)
        .map_err(|e| CoachError::ExplainFailed {
            message: e.to_string(),
        })?;
    Ok(e.into())
}

// ---------- words for enums, kept in one place ----------

/// Such as "blunder".
#[uniffi::export]
pub fn verdict_name(verdict: Verdict) -> String {
    cr::Verdict::from(verdict).name().to_owned()
}

/// Such as "??" for a blunder ("" for good moves).
#[uniffi::export]
pub fn verdict_symbol(verdict: Verdict) -> String {
    cr::Verdict::from(verdict).symbol().to_owned()
}

/// Such as "hung a piece".
#[uniffi::export]
pub fn miss_name(miss: MissKind) -> String {
    cr::MissKind::from(miss).name().to_owned()
}

/// Such as "+1.25" or "#3".
#[uniffi::export]
pub fn score_display(score: Score) -> String {
    coach_core::Score::from(score).display()
}

/// Expected score from 0.0 (lost) to 1.0 (won), on the curve the reviews use.
#[uniffi::export]
pub fn win_chance(score: Score) -> f64 {
    coach_core::Score::from(score).win_chance()
}

// ---------- board helpers ----------

fn position(fen: &str) -> Result<Chess, CoachError> {
    let bad = |e: String| CoachError::BadPosition {
        message: format!("{fen}: {e}"),
    };
    fen.trim()
        .parse::<Fen>()
        .map_err(|e| bad(e.to_string()))?
        .into_position(CastlingMode::Standard)
        .map_err(|e| bad(e.to_string()))
}

/// A move in UCI or SAN, if legal in `pos`.
fn parse_move(pos: &Chess, mv: &str) -> Result<Move, CoachError> {
    let mv = mv.trim();
    if let Some(m) = facts::parse_uci(pos, mv) {
        return Ok(m);
    }
    mv.parse::<SanPlus>()
        .ok()
        .and_then(|s| s.san.to_move(pos).ok())
        .ok_or_else(|| CoachError::IllegalMove {
            message: format!("{mv} is not a legal move in {}", cg::fen(pos)),
        })
}

fn side(c: shakmaty::Color) -> Side {
    cg::Side::from(c).into()
}

/// The pieces and state of a position, for drawing it.
#[uniffi::export]
pub fn board_state(fen: String) -> Result<BoardState, CoachError> {
    let pos = position(&fen)?;
    let board = pos.board();
    let pieces = board
        .occupied()
        .into_iter()
        .filter_map(|sq| {
            board.piece_at(sq).map(|p| PlacedPiece {
                square: sq.to_string(),
                piece: facts::PieceKind::from(p.role).into(),
                side: side(p.color),
            })
        })
        .collect();
    Ok(BoardState {
        fen: cg::fen(&pos),
        pieces,
        side_to_move: side(pos.turn()),
        in_check: pos.is_check(),
        is_checkmate: pos.is_checkmate(),
        is_stalemate: pos.is_stalemate(),
        move_number: pos.fullmoves().get(),
    })
}

/// Every legal move in a position. Castling is given king-to-target
/// ("e1g1"), the way a player drags it.
#[uniffi::export]
pub fn legal_moves(fen: String) -> Result<Vec<BoardMove>, CoachError> {
    let pos = position(&fen)?;
    Ok(pos
        .legal_moves()
        .into_iter()
        .map(|m| {
            let uci = UciMove::from_standard(m).to_string();
            BoardMove {
                san: SanPlus::from_move(pos.clone(), m).to_string(),
                from: uci[0..2].to_owned(),
                to: uci[2..4].to_owned(),
                promotion: m.promotion().map(|r| facts::PieceKind::from(r).into()),
                uci,
            }
        })
        .collect())
}

/// Play a line (UCI or SAN moves, mixed is fine) from a position, for
/// stepping through the best line or the refutation on a board. Stops at the
/// first move that isn't legal, so the result can be shorter than `moves`.
/// Each step's words are from the point of view of the side to move in
/// `fen` ("You take ...", "They push ...").
#[uniffi::export]
pub fn play_line(fen: String, moves: Vec<String>) -> Result<Vec<LineStep>, CoachError> {
    let you = position(&fen)?.turn();
    line_steps(&fen, &moves, you)
}

/// [`play_line`] for a whole game: each step's words are from `player`'s
/// point of view ("You take ...", "They push ..."), whoever moves first.
#[uniffi::export]
pub fn play_line_for(fen: String, moves: Vec<String>, player: types::Side) -> Result<Vec<LineStep>, CoachError> {
    line_steps(&fen, &moves, cg::Side::from(player).into())
}

fn line_steps(fen: &str, moves: &[String], you: shakmaty::Color) -> Result<Vec<LineStep>, CoachError> {
    let start = position(fen)?;
    let mut pos = start.clone();
    let mut parsed = Vec::new();
    for mv in moves {
        let Ok(m) = parse_move(&pos, mv) else { break };
        pos.play_unchecked(m);
        parsed.push(m);
    }
    // Each move in words, with where the material stands after a capture.
    let said = coach_core::explain::narrate_line(&start, &parsed, you);
    let mut pos = start;
    let mut out = Vec::new();
    for (m, words) in parsed.into_iter().zip(said) {
        let uci = UciMove::from_standard(m).to_string();
        let san = SanPlus::from_move_and_play_unchecked(&mut pos, m).to_string();
        out.push(LineStep {
            uci,
            san,
            words,
            fen_after: cg::fen(&pos),
        });
    }
    Ok(out)
}

/// A move the player with the move in `fen` made, for "In the game you ...":
/// "took their bishop with your knight".
#[uniffi::export]
pub fn past_move_in_words(fen: String, played: String) -> Result<String, CoachError> {
    let pos = position(&fen)?;
    let m = parse_move(&pos, &played)?;
    Ok(words::describe_move(&pos, m, pos.turn(), None, words::Form::Past))
}

/// A move in plain words for the player who has the move in `fen`: "take
/// their bishop with your knight". For "A better move was to ...".
#[uniffi::export]
pub fn move_in_words(fen: String, played: String) -> Result<String, CoachError> {
    let pos = position(&fen)?;
    let m = parse_move(&pos, &played)?;
    Ok(words::describe_move(
        &pos,
        m,
        pos.turn(),
        None,
        words::Form::Infinitive,
    ))
}

#[cfg(test)]
mod tests;
