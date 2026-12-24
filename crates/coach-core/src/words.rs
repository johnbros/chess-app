//! Plain words for moves, for players who don't read chess notation.
//!
//! "You take their bishop with your knight", "They push a pawn and give
//! check". Every phrase is built from the move itself, so it is always true;
//! the board shows where the pieces go.

use shakmaty::san::San;
use shakmaty::{Chess, Color, Move, Piece, Position, Rank, Role, attacks};

use crate::facts::{PieceKind, parse_uci};

/// Words that make a square name after them a place on the board ("on g2",
/// "guards f7") rather than a pawn move ("Black played g6", "after f6").
const PLACES: &[&str] = &[
    "on", "to", "onto", "into", "from", "at", "off", "of", "through", "via", "about", "around", "against",
    "near", "toward", "towards", "behind", "between", "beside", "past", "the", "your", "their", "white's",
    "black's", "both", "has", "left", "reach", "reaches", "reaching", "guard", "guards", "guarding",
    "defend", "defends", "defending", "cover", "covers", "covering", "attack", "attacks", "attacking", "hit",
    "hits", "hitting", "take", "takes", "taking", "leave", "leaves", "leaving", "control", "controls", "hold",
    "holds", "eye", "eyes", "eyeing", "block", "blocks",
];

/// The same, for words that only make a place together: "heads for d3".
const PLACE_PHRASES: &[&str] = &["head for", "heads for", "heading for", "looking for", "but not"];

/// Phrases whose last word is a place word, but which name a move here:
/// "instead of g4", "a good reply to e4".
const MOVE_PHRASES: &[&str] = &["instead of", "because of", "reply to", "answer to", "response to", "thanks to"];

/// Words that make the square before them a pawn move, even after a place
/// word: "the e5 push", "your c5 break".
const PUSHES: &[&str] = &["push", "pushes", "break", "breaks", "advance", "advances"];

/// The moves `text` writes in chess notation, for text that should keep to
/// plain words: anything like "Nxg2+", "exd5", "O-O", "1.e4" or "...c5", and
/// a bare square used as a pawn move ("Black played g6"). Naming a square as
/// a place is plain words ("your queen was guarding g2"), so a square is fine
/// after a word that makes it one, and in a list that starts that way ("on
/// d4, e4 and e5"). It errs on the strict side: "f7 is weak" is reported,
/// "the pawn on f7 is weak" isn't. It can't catch every pawn move named by
/// its square ("your d5 opens the center"), so read the plain words too.
pub fn moves_in_notation(text: &str) -> Vec<String> {
    let is_square = |t: &str| {
        let b = t.as_bytes();
        b.len() == 2 && (b'a'..=b'h').contains(&b[0]) && (b'1'..=b'8').contains(&b[1])
    };
    let squares = |t: &str| t.as_bytes().windows(2).filter(|w| is_square(std::str::from_utf8(w).unwrap_or(""))).count();
    let punctuation = |c: char| ".,;:()\"'!?\u{2026}".contains(c);
    let clean = |raw: &'_ str| raw.trim_matches(punctuation).to_lowercase();
    let words: Vec<&str> = text
        .split(|c: char| c.is_whitespace() || "\u{2014}\u{2013}/".contains(c))
        .filter(|w| !w.is_empty())
        .collect();
    let mut found = Vec::new();
    // The words so far are a list of squares that began as places.
    let mut listing = false;
    for (i, raw) in words.iter().enumerate() {
        let previous = if i > 0 { words[i - 1] } else { "" };
        let word = raw.trim_matches(punctuation);
        let word = word.strip_suffix("'s").unwrap_or(word);
        // "1.e4", "12...Nf6", "...c5": numbered or dotted moves.
        let unnumbered = word.trim_start_matches(|c: char| c.is_ascii_digit());
        let dotted = raw.trim_start_matches(['(', '"', '\'']).starts_with("..")
            || (unnumbered.len() < word.len() && unnumbered.starts_with('.'));
        let mv = unnumbered.trim_start_matches('.');
        if crate::explain::is_move_notation(mv)
            || word.starts_with("0-0")
            || squares(word) > 1
            || (is_square(mv) && dotted)
        {
            found.push(word.to_owned());
            listing = false;
        } else if is_square(word) {
            let ends = previous.ends_with(['.', '!', '?', ':', ';']);
            let before = clean(previous);
            let phrase = if i > 1 { format!("{} {before}", clean(words[i - 2])) } else { String::new() };
            let place = (PLACES.contains(&before.as_str()) && !MOVE_PHRASES.contains(&phrase.as_str()))
                || PLACE_PHRASES.contains(&phrase.as_str());
            let continues = listing && (is_square(&before) || before == "and" || before == "or");
            let pushed = words.get(i + 1).is_some_and(|w| PUSHES.contains(&clean(w).as_str()));
            listing = !ends && !pushed && (continues || place);
            if !listing {
                found.push(format!("{previous} {word}").trim().to_owned());
            }
        } else if !matches!(word, "and" | "or") {
            listing = false;
        }
    }
    found
}

/// How a move is put into words.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum Form {
    /// "You take their bishop with your knight."
    Narrate,
    /// "take their bishop with your knight", for "A better move was to ...".
    Infinitive,
    /// "taking their bishop with your knight", for "... instead would ...".
    Gerund,
    /// "took their bishop with your knight", for "In the game you ...".
    Past,
}

/// Describe `m`, played in `pos`, for the player who has `you`. `previous` is
/// the move just before it, so a recapture reads "take back".
pub fn describe_move(pos: &Chess, m: Move, you: Color, previous: Option<Move>, form: Form) -> String {
    let mine = pos.turn() == you;
    let own = if mine { "your" } else { "their" };
    let other = if mine { "their" } else { "your" };
    let mover_name = piece(m.role());

    let (verb, rest): (&str, String) = if m.is_castle() {
        ("castle", String::new())
    } else if let Some(victim) = m.capture() {
        let recapture = previous.is_some_and(|p| p.is_capture() && p.to() == m.to());
        if recapture {
            ("take", format!("back with {own} {mover_name}"))
        } else if m.is_en_passant() {
            ("take", format!("{other} pawn in passing"))
        } else {
            ("take", format!("{other} {} with {own} {mover_name}", piece(victim)))
        }
    } else if m.role() == Role::Pawn {
        ("push", format!("{own} pawn"))
    } else if m.role() == Role::King {
        ("move", format!("{own} king"))
    } else {
        ("move", format!("{own} {mover_name}"))
    };

    let mut phrase = match form {
        Form::Gerund => gerund(verb).to_owned(),
        Form::Past => past(verb).to_owned(),
        _ => verb.to_owned(),
    };
    if !rest.is_empty() {
        phrase.push(' ');
        phrase.push_str(&rest);
    }
    if let Some(promoted) = m.promotion() {
        if m.capture().is_none() {
            phrase.push_str(" to the last row");
        }
        let make = match form {
            Form::Gerund => "making",
            Form::Past => "made",
            _ => "make",
        };
        phrase.push_str(&format!(" and {make} {}", with_article(piece(promoted))));
    }

    let mut after = pos.clone();
    after.play_unchecked(m);
    if form == Form::Narrate {
        let who = if mine { "You" } else { "They" };
        let mut s = format!("{who} {phrase}");
        if after.is_checkmate() {
            s.push_str(". Checkmate!");
        } else if after.is_check() {
            s.push_str(". Check!");
        } else {
            s.push('.');
        }
        s
    } else {
        if after.is_checkmate() {
            phrase.push_str(", which is checkmate");
        } else if after.is_check() {
            phrase.push_str(", with check");
        }
        phrase
    }
}

/// A move for a step label under the board: the move in words and, for a
/// quiet move, its point when the board shows it plainly: the piece it goes
/// after, or a knight or bishop brought out. Captures and checks say enough.
pub fn describe_step(pos: &Chess, m: Move, you: Color, previous: Option<Move>) -> String {
    let base = describe_move(pos, m, you, previous, Form::Narrate);
    let mut after = pos.clone();
    after.play_unchecked(m);
    if after.is_check() || m.is_capture() || m.is_promotion() {
        return base;
    }
    let mine = pos.turn() == you;
    let (who, own, other) = if mine { ("You", "your", "their") } else { ("They", "their", "your") };
    if m.is_castle() {
        return format!("{who} castle, tucking {own} king away.");
    }
    let mover = pos.turn();
    let board = after.board();
    let piece_on = Piece { color: mover, role: m.role() };
    let hits = attacks::attacks(m.to(), piece_on, board.occupied()) & board.by_color(!mover) & !board.kings();
    let before = m.from().map(|f| attacks::attacks(f, piece_on, pos.board().occupied())).unwrap_or_default();
    let value = crate::facts::value;
    let target = (hits & !before)
        .into_iter()
        .filter_map(|sq| board.role_at(sq).map(|r| (sq, r)))
        // A real threat: a bigger piece, or one nothing guards.
        .filter(|&(sq, r)| value(r) > value(m.role()) || !board.attacks_to(sq, !mover, board.occupied()).any())
        .max_by_key(|&(_, r)| value(r));
    if let Some((_, r)) = target {
        return format!("{}, going after {other} {}.", base.trim_end_matches('.'), piece(r));
    }
    let back = if mover == Color::White { Rank::First } else { Rank::Eighth };
    if matches!(m.role(), Role::Knight | Role::Bishop) && m.from().is_some_and(|f| f.rank() == back) {
        return format!("{who} bring out {own} {}.", piece(m.role()));
    }
    base
}

/// Describe `m` without a "you": "White takes a bishop with a knight.", for
/// whole games where neither side is the player.
pub fn describe_move_neutral(pos: &Chess, m: Move, previous: Option<Move>) -> String {
    let who = if pos.turn() == Color::White { "White" } else { "Black" };
    let mover_name = piece(m.role());
    let mut s = if m.is_castle() {
        format!("{who} castles")
    } else if let Some(victim) = m.capture() {
        if previous.is_some_and(|p| p.is_capture() && p.to() == m.to()) {
            format!("{who} takes back with {}", with_article(mover_name))
        } else if m.is_en_passant() {
            format!("{who} takes a pawn in passing")
        } else {
            format!("{who} takes {} with {}", with_article(piece(victim)), with_article(mover_name))
        }
    } else if m.role() == Role::Pawn {
        format!("{who} pushes a pawn")
    } else if m.role() == Role::King {
        format!("{who} moves the king")
    } else {
        format!("{who} moves {}", with_article(mover_name))
    };
    if let Some(promoted) = m.promotion() {
        if m.capture().is_none() {
            s.push_str(" to the last row");
        }
        s.push_str(&format!(" and makes {}", with_article(piece(promoted))));
    }
    let mut after = pos.clone();
    after.play_unchecked(m);
    s.push_str(if after.is_checkmate() {
        ". Checkmate!"
    } else if after.is_check() {
        ". Check!"
    } else {
        "."
    });
    s
}

/// Describe each move of a line of UCI or SAN moves from `start`, for the
/// player who has `you`. Stops at the first move that isn't legal.
pub fn describe_line(start: &Chess, moves: &[String], you: Color) -> Vec<String> {
    let mut pos = start.clone();
    let mut previous = None;
    let mut out = Vec::new();
    for mv in moves {
        let Some(m) = parse_any(&pos, mv) else { break };
        out.push(describe_move(&pos, m, you, previous, Form::Narrate));
        pos.play_unchecked(m);
        previous = Some(m);
    }
    out
}

/// A move given as UCI or SAN, if legal in `pos`.
pub fn parse_any(pos: &Chess, mv: &str) -> Option<Move> {
    let mv = mv.trim();
    parse_uci(pos, mv).or_else(|| {
        let san = mv.trim_end_matches(['+', '#', '!', '?']);
        san.parse::<San>().ok()?.to_move(pos).ok()
    })
}

fn gerund(verb: &str) -> &'static str {
    match verb {
        "take" => "taking",
        "push" => "pushing",
        "castle" => "castling",
        _ => "moving",
    }
}

fn past(verb: &str) -> &'static str {
    match verb {
        "take" => "took",
        "push" => "pushed",
        "castle" => "castled",
        _ => "moved",
    }
}

fn piece(role: Role) -> &'static str {
    PieceKind::from(role).name()
}

/// "a knight", "an ..." (no piece starts with a vowel, but be safe).
pub fn with_article(word: &str) -> String {
    let an = word.chars().next().is_some_and(|c| "aeiou".contains(c));
    format!("{} {word}", if an { "an" } else { "a" })
}

/// Capitalize the first letter.
pub fn capitalize(s: &str) -> String {
    let mut c = s.chars();
    match c.next() {
        Some(f) => f.to_uppercase().collect::<String>() + c.as_str(),
        None => String::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_moves_in_notation_and_leaves_places_alone() {
        for plain in [
            "Your queen was guarding g2.",
            "The knight lands on e4 and attacks the pawn on f2.",
            "Pawns on or aimed at e4, d4, e5 and d5 take space.",
            "It covers g7 and h8, the king's only other squares.",
            "Your d4 pawn holds. Push the e-pawn two squares.",
            "The diagonal from e8 to h5 is open, and White's c4 bishop takes f7's guard.",
            "The knight heads for d3 and c4. The rook covers g8 but not h6.",
            "Queen takes, rook takes, checkmate in 2 moves. It's 3 points for 1.",
        ] {
            assert_eq!(moves_in_notation(plain), Vec::<String>::new(), "{plain}");
        }
        for (text, moves) in [
            ("After Nxf7 the queen is hit.", vec!["Nxf7"]),
            ("It's mate: Qxf7#.", vec!["Qxf7#"]),
            ("Black played g6.", vec!["played g6"]),
            ("Now g6 attacks it.", vec!["Now g6"]),
            ("After exd5, play Na5.", vec!["exd5", "Na5"]),
            ("Usually 1.e4 e5, then 2. Nf3 Nc6.", vec!["1.e4", "1.e4 e5", "Nf3", "Nc6"]),
            ("Follow up with ...b5 and castle (O-O).", vec!["b5", "O-O"]),
            ("Promote with e8=Q+.", vec!["e8=Q+"]),
            ("White castles. e4 is next.", vec!["castles. e4"]),
            ("e4 first.", vec!["e4"]),
            ("The e8-h5 diagonal.", vec!["e8-h5"]),
            ("Your pawn is on d4. e5 comes next.", vec!["d4. e5"]),
            ("Targets for your d6 and c5 breaks.", vec!["and c5"]),
            ("Instead of g4, castle.", vec!["of g4"]),
            ("A good reply to e4 is the c-pawn.", vec!["to e4"]),
            ("Get ready for g5.", vec!["for g5"]),
            ("Black castles 0-0-0.", vec!["0-0-0"]),
            ("Nxf7\u{2014}winning, and Rxe8+/Qxe8.", vec!["Nxf7", "Rxe8+", "Qxe8"]),
            ("March a5-a6-a7.", vec!["a5-a6-a7"]),
        ] {
            assert_eq!(moves_in_notation(text), moves, "{text}");
        }
    }
    use shakmaty::CastlingMode;
    use shakmaty::fen::Fen;

    fn pos(fen: &str) -> Chess {
        fen.parse::<Fen>().unwrap().into_position(CastlingMode::Standard).unwrap()
    }

    fn line(fen: &str, moves: &[&str], you: Color) -> Vec<String> {
        describe_line(&pos(fen), &moves.iter().map(|s| s.to_string()).collect::<Vec<_>>(), you)
    }

    #[test]
    fn step_labels_say_the_point_of_a_quiet_move() {
        let step = |fen: &str, mv: &str, you: Color| {
            let p = pos(fen);
            let m = parse_any(&p, mv).unwrap();
            describe_step(&p, m, you, None)
        };
        let start = "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1";
        assert_eq!(step(start, "g1f3", Color::White), "You bring out your knight.");
        assert_eq!(step(start, "g1f3", Color::Black), "They bring out their knight.");
        assert_eq!(step(start, "e2e4", Color::White), "You push your pawn.");
        // A knight hop that hits a bigger piece says so.
        let fork = "4k3/8/8/8/3q4/8/8/2N1K3 w - - 0 1";
        assert_eq!(step(fork, "c1e2", Color::White), "You move your knight, going after their queen.");
        let castle = "4k3/8/8/8/8/8/8/4K2R w K - 0 1";
        assert_eq!(step(castle, "e1g1", Color::White), "You castle, tucking your king away.");
    }

    #[test]
    fn narrates_a_trade_with_take_back() {
        let words = line("4k3/8/1b6/2N5/8/8/1PP5/4K3 w - - 0 1", &["c5b7", "e8d7"], Color::Black);
        assert_eq!(words, vec!["They move their knight.", "You move your king."]);
        let words = line("4k3/2p5/1b6/2N5/8/8/8/4K3 w - - 0 1", &["c5a6", "e8d7"], Color::White);
        assert_eq!(words[0], "You move your knight.");
        // A trade, seen by the side that takes back.
        let words = line("4k3/2p5/1b6/3N4/8/8/8/4K3 w - - 0 1", &["d5b6", "c7b6"], Color::Black);
        assert_eq!(words, vec!["They take your bishop with their knight.", "You take back with your pawn."]);
    }

    #[test]
    fn checks_castling_and_promotion() {
        let words = line("4k3/8/8/8/8/8/8/R3K2R w KQ - 0 1", &["e1g1", "e8d7", "a1a7"], Color::White);
        assert_eq!(words, vec!["You castle.", "They move their king.", "You move your rook. Check!"]);
        let words = line("7k/1P6/8/8/8/8/8/K7 w - - 0 1", &["b8=Q+"], Color::Black);
        assert_eq!(words, vec!["They push their pawn to the last row and make a queen. Check!"]);
        let words = line("6k1/5ppp/8/8/8/8/8/K3R3 w - - 0 1", &["Re8#"], Color::White);
        assert_eq!(words, vec!["You move your rook. Checkmate!"]);
    }

    #[test]
    fn neutral_words_for_whole_games() {
        let p = pos("4k3/2p5/1b6/3N4/8/8/8/4K3 w - - 0 1");
        let m = parse_any(&p, "Nxb6").unwrap();
        assert_eq!(describe_move_neutral(&p, m, None), "White takes a bishop with a knight.");
        let mut after = p.clone();
        after.play_unchecked(m);
        let r = parse_any(&after, "cxb6").unwrap();
        assert_eq!(describe_move_neutral(&after, r, Some(m)), "Black takes back with a pawn.");
    }

    #[test]
    fn infinitive_and_gerund() {
        let p = pos("4k3/8/1b6/2N5/8/8/8/4K3 w - - 0 1");
        let m = parse_any(&p, "Nd7").unwrap();
        assert_eq!(describe_move(&p, m, Color::White, None, Form::Infinitive), "move your knight");
        let p = pos("4k3/2p5/1b6/3N4/8/8/8/4K3 w - - 0 1");
        let m = parse_any(&p, "Nxb6").unwrap();
        assert_eq!(describe_move(&p, m, Color::White, None, Form::Gerund), "taking their bishop with your knight");
        assert_eq!(describe_move(&p, m, Color::White, None, Form::Past), "took their bishop with your knight");
    }
}
