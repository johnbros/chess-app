// SPDX-License-Identifier: GPL-3.0-or-later
use super::*;
use coach_core::Score as CoreScore;
use coach_core::game::Ply;
use coach_core::review::{analysis, judge};

const START: &str = "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1";
/// From the README: 3. Ng5?? hangs the knight to ...Qxg5.
const NG5: &str = "rnbqkbnr/ppp2ppp/3p4/4p3/4P3/5N2/PPPP1PPP/RNBQKB1R w KQkq - 0 3";

fn sample(name: &str) -> String {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../samples/");
    std::fs::read_to_string(format!("{path}{name}")).unwrap()
}

/// A judgement built from fixed engine lines, so no engine is needed.
fn ng5_judgement() -> cr::MoveJudgement {
    let before = position(NG5).unwrap();
    let mv = parse_move(&before, "Ng5").unwrap();
    let mut after = before.clone();
    after.play_unchecked(mv);
    let ply = Ply {
        index: 4,
        before,
        mv,
        after,
        last: None,
    };
    let before_lines = analysis(vec![
        (CoreScore::Cp(53), vec!["d2d4", "e5d4", "d1d4", "g8f6"]),
        (CoreScore::Cp(40), vec!["f1c4", "g8f6"]),
    ]);
    let after_lines = analysis(vec![
        (CoreScore::Cp(407), vec!["d8g5", "d2d4", "g5d8"]),
        (CoreScore::Cp(150), vec!["f7f6", "g5f3"]),
    ]);
    judge(&ply, &before_lines, &after_lines)
}

#[test]
fn judgements_cross_the_boundary_unchanged() {
    let core = ng5_judgement();
    assert!(core.verdict.is_error(), "{core:?}");
    assert!(!core.facts.is_empty());
    let ffi: MoveJudgement = core.clone().into();
    assert_eq!(ffi.played.san, "Ng5");
    assert_eq!(ffi.verdict, Verdict::Blunder);
    let back: cr::MoveJudgement = ffi.into();
    assert_eq!(back, core);
}

#[test]
fn explanations_from_a_judgement() {
    let ffi: MoveJudgement = ng5_judgement().into();
    let req = explain_request(ffi.clone(), Some(750), None);
    assert_eq!(req.focus, ExplainFocus::Miss);
    assert_eq!(req.player_level, Some(750));
    assert_eq!(req.facts, ffi.facts);

    // Same request as the core builds directly.
    let core_req = CoreRequest::from_judgement(&ng5_judgement(), Some(750));
    let json = explain_request_json(req.clone()).unwrap();
    assert_eq!(json, serde_json::to_string(&core_req).unwrap());
    assert!(json.contains("\"schema_version\":6"));

    let text = template_explanation(req.clone()).unwrap();
    assert_eq!(text.explainer, "template");
    assert!(text.tip.is_some());
    assert!(check_explanation(req.clone(), text.text.clone()).is_empty(), "{}", text.text);
    assert!(!check_explanation(req.clone(), "Ng5?? loses to Qg5".into()).is_empty());
    // A model's answer is also held to a few sentences.
    let long = ["Your knight goes where their queen can take it."; 6].join(" ");
    assert!(check_explanation(req.clone(), long.clone()).is_empty(), "{long}");
    assert!(!check_model_explanation(req.clone(), long).is_empty());

    // A model explainer words the notes; the draft is its fallback.
    let mp = model_prompt(req.clone());
    assert_eq!(mp.draft, text);
    assert!(!mp.prompt.contains(&text.text));
    assert!(mp.prompt.contains("Your knight moved to g5"), "{}", mp.prompt);
    let (_, notes) = mp.prompt.split_once("\n\n").unwrap();
    let read = check_model_answer(req.clone(), notes.to_owned());
    assert_eq!(read.ask_again, None, "{read:?}");
    assert!(!read.text.contains('\n'));
    let long = format!("{} {}", read.text, "How it ends up: they come out ahead.");
    assert!(check_model_answer(req.clone(), long.clone()).ask_again.is_some());
    assert_eq!(best_model_answer(req.clone(), vec![long]), Some(read.text));
    assert_eq!(best_model_answer(req.clone(), vec![]), None);

    // Told from the other side: the move is the opponent's.
    let theirs = explain_request(ffi.clone(), Some(750), Some(Side::Black));
    assert_eq!(theirs.player, Some(Side::Black));
    let words = template_explanation(theirs).unwrap().text;
    assert!(words.starts_with("Their knight"), "{words}");
    assert_eq!(
        move_idea_words(MoveIdea::Develop { piece: PieceKind::Knight }, false),
        "bring their knight into the game"
    );
    assert!(
        text.text.contains("Ng5") || text.text.contains("knight"),
        "{}",
        text.text
    );
}

#[test]
fn enum_words_come_from_the_core() {
    assert_eq!(verdict_name(Verdict::Blunder), "blunder");
    assert_eq!(verdict_symbol(Verdict::Blunder), "??");
    assert_eq!(miss_name(MissKind::HungPiece), "hung a piece");
    assert_eq!(score_display(Score::Mate { moves: -2 }), "#-2");
    assert!((win_chance(Score::Cp { centipawns: 0 }) - 0.5).abs() < 1e-9);
}

#[test]
fn review_options_round_trip() {
    let mut o = default_review_options();
    assert_eq!(o.limits.depth, Some(14));
    o.side = Some(Side::Black);
    o.deepen = Some(SearchLimits {
        depth: None,
        nodes: None,
        movetime_ms: Some(250),
    });
    let core: cr::ReviewOptions = o.clone().into();
    assert_eq!(
        core.deepen.as_ref().unwrap().movetime,
        Some(std::time::Duration::from_millis(250))
    );
    assert_eq!(ReviewOptions::from(core), o);
}

#[test]
fn board_state_of_the_start() {
    let b = board_state(START.into()).unwrap();
    assert_eq!(b.pieces.len(), 32);
    assert_eq!(b.side_to_move, Side::White);
    assert!(!b.in_check && !b.is_checkmate && !b.is_stalemate);
    assert_eq!(b.move_number, 1);
    let e1 = b.pieces.iter().find(|p| p.square == "e1").unwrap();
    assert_eq!((e1.piece, e1.side), (PieceKind::King, Side::White));
    assert!(matches!(
        board_state("not a fen".into()),
        Err(CoachError::BadPosition { .. })
    ));
}

#[test]
fn legal_moves_name_castling_by_the_king() {
    assert_eq!(legal_moves(START.into()).unwrap().len(), 20);
    let fen = "r3k2r/pppppppp/8/8/8/8/PPPPPPPP/R3K2R w KQkq - 0 1";
    let moves = legal_moves(fen.into()).unwrap();
    let short = moves.iter().find(|m| m.san == "O-O").unwrap();
    assert_eq!(
        (short.from.as_str(), short.to.as_str(), short.uci.as_str()),
        ("e1", "g1", "e1g1")
    );
    let promo = legal_moves("8/P7/8/8/8/8/8/k6K w - - 0 1".into()).unwrap();
    assert_eq!(promo.iter().filter(|m| m.from == "a7").count(), 4);
    assert!(
        promo
            .iter()
            .any(|m| m.promotion == Some(PieceKind::Queen) && m.uci == "a7a8q")
    );
}

#[test]
fn play_line_takes_san_or_uci_and_stops_at_illegal() {
    let steps = play_line(
        START.into(),
        vec!["e4".into(), "e7e5".into(), "Nf3".into(), "Ke8".into()],
    )
    .unwrap();
    assert_eq!(
        steps.iter().map(|s| s.san.as_str()).collect::<Vec<_>>(),
        ["e4", "e5", "Nf3"]
    );
    assert_eq!(steps[1].uci, "e7e5");
    assert!(
        steps[2]
            .fen_after
            .starts_with("rnbqkbnr/pppp1ppp/8/4p3/4P3/5N2/PPPP1PPP/RNBQKB1R b")
    );
    let mate = play_line(
        START.into(),
        "e4 e5 Qh5 Nc6 Bc4 Nf6 Qxf7#"
            .split(' ')
            .map(String::from)
            .collect(),
    )
    .unwrap();
    assert!(
        board_state(mate.last().unwrap().fen_after.clone())
            .unwrap()
            .is_checkmate
    );
}

#[test]
fn a_whole_game_is_told_from_the_players_side() {
    let moves: Vec<String> = vec!["e4".into(), "e5".into()];
    let white = play_line(START.into(), moves.clone()).unwrap();
    let black = play_line_for(START.into(), moves, Side::Black).unwrap();
    assert!(white[0].words.starts_with("You"), "{}", white[0].words);
    assert!(black[0].words.starts_with("They"), "{}", black[0].words);
    assert!(black[1].words.starts_with("You"), "{}", black[1].words);
}

#[test]
fn imports_pgn() {
    let g = import_pgn(sample("scholars-trap.pgn")).unwrap();
    assert_eq!(g.headers.white_elo, Some(750));
    assert_eq!(g.start_fen, START);
    assert_eq!(
        g.moves.iter().map(|m| m.san.as_str()).collect::<Vec<_>>(),
        ["e4", "e5", "Qh5", "Nc6", "Bc4", "Nf6", "Qxf7#"]
    );
    let all = import_pgn_games(sample("games.pgn"));
    assert!(all.games.len() >= 2, "{:?}", all.errors);
    assert!(all.errors.is_empty());
    assert!(matches!(
        import_pgn("".into()),
        Err(CoachError::BadPgn { .. })
    ));
}

#[test]
fn live_review_checks_moves_without_an_engine() {
    let live = LiveReview::new(None, default_review_options()).unwrap();
    live.push_move("e4".into()).unwrap();
    live.push_move("e7e5".into()).unwrap();
    assert!(matches!(
        live.push_move("Ke3".into()),
        Err(CoachError::IllegalMove { .. })
    ));
    assert_eq!(live.move_count().unwrap(), 2);
    assert_eq!(live.pending().unwrap(), 3);
    assert_eq!(live.judgement(0).unwrap(), None);
    assert!(
        live.current_fen()
            .unwrap()
            .starts_with("rnbqkbnr/pppp1ppp/8/4p3/4P3/8/PPPP1PPP/RNBQKBNR w")
    );
}

/// An engine to run real reviews with: the linked Stockfish when its network
/// is available (CI fetches it), else `$COACH_TEST_UCI` or an installed
/// Stockfish. None when there's no engine at all.
fn test_engine() -> Option<Arc<CoachEngine>> {
    if let Ok(e) = CoachEngine::new(None) {
        return Some(e);
    }
    let candidates = [
        std::env::var("COACH_TEST_UCI").ok(),
        Some("/usr/games/stockfish".into()),
    ];
    for path in candidates.into_iter().flatten() {
        if std::path::Path::new(&path).exists()
            && let Ok(e) = CoachEngine::uci(path)
        {
            return Some(e);
        }
    }
    eprintln!("no engine available: skipping");
    None
}

fn shallow() -> ReviewOptions {
    ReviewOptions {
        limits: SearchLimits {
            depth: Some(8),
            nodes: None,
            movetime_ms: None,
        },
        ..default_review_options()
    }
}

#[test]
fn reviews_a_game_with_a_real_engine() {
    let Some(engine) = test_engine() else { return };
    let live = LiveReview::from_pgn(sample("scholars-trap.pgn"), shallow()).unwrap();
    let mut judged = Vec::new();
    while live.pending().unwrap() > 0 {
        judged.extend(live.analyse_next(engine.clone()).unwrap());
    }
    assert_eq!(judged.len(), 7);
    let nf6 = live.judgement(5).unwrap().unwrap();
    assert_eq!(nf6.played.san, "Nf6");
    assert_eq!(nf6.miss, Some(MissKind::AllowedMate), "{nf6:?}");
    assert_eq!(nf6.refutation.first().map(String::as_str), Some("Qxf7#"));

    let review = live.finish(engine.clone()).unwrap();
    assert_eq!(review.moves.len(), 7);
    assert_eq!(review.evals_white.len(), 8);
    assert!(review.key_moments.contains(&5));
    assert!(matches!(
        live.finish(engine.clone()),
        Err(CoachError::ReviewFinished)
    ));
    assert!(matches!(live.pending(), Err(CoachError::ReviewFinished)));

    // The "your move" loop: the same blunder, judged on its own.
    let j = judge_move(
        engine.clone(),
        nf6.fen_before.clone(),
        "g8f6".into(),
        shallow(),
    )
    .unwrap();
    assert_eq!(j.miss, Some(MissKind::AllowedMate));
    let lines = analyse_position(engine, nf6.fen_before, shallow().limits, 2).unwrap();
    assert_eq!(lines.len(), 2);
    assert_eq!(lines[0].uci.len(), lines[0].san.len());
}

#[test]
fn skill_tracker_starts_empty_and_round_trips() {
    let t = SkillTracker::new(None).unwrap();
    assert_eq!(t.game_count(), 0);
    t.set_seed(Some(800), "chess.com rapid".into());
    let s = t.summary();
    assert_eq!(s.seed_rating, Some(800));
    assert_eq!(s.areas.len(), 5);
    assert!((700..=900).contains(&s.overall.rating), "{s:?}");
    let back = SkillTracker::new(Some(t.to_json())).unwrap();
    assert_eq!(back.summary(), s);
    assert!(SkillTracker::new(Some("not json".into())).is_err());
}

#[test]
fn skill_tracker_records_a_game() {
    let nets = concat!(env!("CARGO_MANIFEST_DIR"), "/../../nets");
    let Ok(players) = HumanPlayers::load(nets.into()) else { return };
    let pgn = "[Result \"1-0\"]\n\n1. e4 e5 2. Nf3 d6 3. Ng5 Qxg5 1-0";
    let mut judgements: Vec<MoveJudgement> = Vec::new();
    let mut j: MoveJudgement = ng5_judgement().into();
    j.ply = 4;
    judgements.push(j);
    let t = SkillTracker::new(None).unwrap();
    t.record_game(pgn.into(), judgements, Side::White, players.clone(), Some(900), true, Vec::new(), Some(86_400), Some("k".into())).unwrap();
    let s = t.summary();
    assert_eq!(s.games, 1);
    assert_eq!(s.moves, 1);
    assert_eq!(s.rated_results, 1);
    let history = t.level_history();
    assert_eq!(history.len(), 1);
    assert_eq!((history[0].at, &history[0].estimate), (86_400, &s.overall));
    assert_eq!(t.level_change(), None);
    assert!(!t.remove_game("other".into()) && t.game_count() == 1);
    assert!(t.remove_game("k".into()) && t.game_count() == 0);
    // Without a time, the day in the PGN.
    let dated = format!("[Date \"2024.03.05\"]\n{pgn}");
    let mut j: MoveJudgement = ng5_judgement().into();
    j.ply = 4;
    t.record_game(dated, vec![j], Side::White, players.clone(), None, false, Vec::new(), None, None).unwrap();
    assert_eq!(t.level_history()[0].at, 1_709_640_000);
    assert!(t.bot(players.clone()).is_some());
    assert_eq!(band_for_level(2200, players), Some(Band::AboveMaia));
}

/// Real games through the whole path: reviewed by the engine, saved in a
/// library, taken in, reported on and practised.
#[test]
fn own_games_become_practice_and_a_report() {
    let Some(engine) = test_engine() else { return };
    let dir = std::env::temp_dir().join(format!("coach-own-games-{}", std::process::id()));
    let library = GameLibrary::open(dir.to_string_lossy().into_owned()).unwrap();
    let mut n = 0;
    for file in ["games.pgn", "club-game.pgn", "scholars-trap.pgn"] {
        for game in coach_core::Game::all_from_pgn(&sample(file)).into_iter().flatten() {
            n += 1;
            let day = 86_400 * n;
            let player = coach_core::Side::Black;
            let pgn = coach_core::games::write_pgn(&game.headers, &game.start, &game.moves);
            let saved = coach_core::games::SavedGame {
                format: 1,
                id: format!("g{n}"),
                kind: coach_core::games::GameKind::Played,
                pgn: pgn.clone(),
                player: Some(player),
                opponent: Default::default(),
                result: coach_core::games::PlayerResult::from_pgn(
                    game.headers.result.as_deref().unwrap_or("1/2-1/2"),
                    player,
                )
                .or(Some(coach_core::games::PlayerResult::Drew)),
                end: None,
                plies: game.moves.len() as u32,
                started: day,
                ended: Some(day),
                updated: day,
                url: None,
                time_class: None,
                recorded: false,
                play: None,
                review_judging: 0,
            };
            library.store.save(&saved).unwrap();
            let live = LiveReview::from_pgn(pgn, shallow()).unwrap();
            while live.pending().unwrap() > 0 {
                live.analyse_next(engine.clone()).unwrap();
            }
            library.save_review(saved.id, live.finish(engine.clone()).unwrap()).unwrap();
        }
    }
    let own = OwnGames::new(None).unwrap();
    assert_eq!(own.take_in(library.clone()), n as u32);
    assert_eq!(own.take_in(library.clone()), 0);
    let report = own.report();
    eprintln!("{report:#?}");
    assert_eq!(report.games, n as u32);
    let now = 100 * 86_400;
    let ready = own.counts(None, now).ready;
    assert!(ready > 0);
    let mut seen = Vec::new();
    for _ in 0..ready {
        let m = own.pick(None, seen.clone(), false, now).unwrap();
        eprintln!("{} {} {:?} {:?} played {:?} good {:?}", m.id, m.position.fen, m.position.area, m.position.payoff, m.position.pitfall, m.position.good_moves);
        assert_eq!(m.position.side, Side::Black);
        // It can be put on the board: the lead-in leads to the position.
        let before = m.position.lead_in_fen.clone().unwrap();
        let steps = crate::play_line(before, m.position.lead_in.clone()).unwrap();
        assert_eq!(steps.last().unwrap().fen_after, m.position.fen);
        let good = m.position.good_moves[0].clone();
        assert!(own.record(m.id.clone(), good, Verdict::Inaccuracy, now).unwrap().right);
        seen.push(m.id);
    }
    assert_eq!(own.counts(None, now).ready, 0);
    let again = OwnGames::new(Some(own.to_json())).unwrap();
    assert_eq!(again.report(), own.report());
    let _ = std::fs::remove_dir_all(dir);
}
