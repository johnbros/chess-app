//! Chess coach core: game parsing, engine-agnostic analysis, the fact layer,
//! game review and the explainer interface.
//!
//! The engine itself lives behind the [`engine::Engine`] trait so the core
//! stays pure Rust and testable; `coach-stockfish` links Stockfish in and
//! `coach-uci` drives any UCI engine binary.

pub mod bot;
pub mod chesscom;
pub mod engine;
pub mod explain;
pub mod facts;
pub mod ideas;
pub mod words;
pub mod game;
pub mod games;
pub mod hint;
pub mod human;
pub mod learn;
pub mod lesson;
pub mod maia;
pub mod openings;
pub mod play;
pub mod own_games;
pub mod practice;
pub mod practice_pack;
pub mod profile;
pub mod report;
pub mod review;
pub mod story;
pub mod stretch;
pub mod swings;
pub mod unit_practice;

pub use engine::{Analysis, Engine, EngineError, EngineLine, Score, SearchLimits};
pub use explain::{
    AnswerCheck, Detail, ExplainError, ExplainRequest, Explainer, Explanation, MomentKind, ModelPrompt, TemplateExplainer,
    best_of_answers, check_model, check_model_answer, check_plain, model_prompt,
};
pub use ideas::MoveIdea;
pub use facts::{Concept, Fact, Phase};
pub use game::{Game, GameError, Side};
pub use lesson::{CheckOptions, CheckReport, Unit, check_structure, check_unit};
pub use maia::{MaiaError, MaiaNet};
pub use openings::Opening;
pub use report::{GameInsights, PlayerReport, game_insights, opening_habits, player_report};
pub use human::{Band, HumanModel, HumanPick, HumanView};
pub use profile::{SkillProfile, SkillSummary, game_evidence, game_evidence_with_hints};
pub use story::{LineEnd, LineStory, settle_line};
pub use review::{GameReview, MissKind, MoveJudgement, ReviewOptions, Verdict, review_game};
