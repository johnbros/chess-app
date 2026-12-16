//! `coach practice-pack`: score the candidates `scripts/lichess/practice_games.py`
//! picked from Lichess games and write the bundled practice positions
//! (`data/practice/positions.json`). See docs/PRACTICE.md.

use std::collections::{BTreeMap, HashMap};
use std::io::Write;
use std::path::Path;

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use shakmaty::san::SanPlus;
use shakmaty::{Chess, Position};

use coach_core::engine::{Engine, SearchLimits};
use coach_core::facts::{Phase, phase};
use coach_core::game::fen;
use coach_core::practice::{self, Pitfall, Tier};
use coach_core::practice_pack::{PackPosition, PayoffKind, PracticePack, pack_area, pack_rating};

#[derive(Deserialize)]
struct GameLine {
    site: String,
    white_elo: u16,
    black_elo: u16,
    moves: Vec<String>,
    candidates: Vec<Candidate>,
}

#[derive(Deserialize)]
struct Candidate {
    ply: usize,
    kind: String,
    played: Option<String>,
    loss: Option<f32>,
}

/// A scored candidate, kept in the cache so a rerun only scores new ones
/// (and choosing, rating and filing positions can change without scoring
/// again).
#[derive(Clone, Serialize, Deserialize)]
struct Scored {
    id: String,
    kind: String,
    /// The game's id on Lichess, its players' average rating, and the ply.
    game: String,
    rating: u16,
    ply: usize,
    lead_in_fen: String,
    lead_in: String,
    /// None: not worth practising.
    scored: Option<practice::PracticePosition>,
}

impl Scored {
    fn pack_position(&self) -> Option<PackPosition> {
        let p = self.scored.as_ref()?;
        let pos: Chess = p
            .fen
            .parse::<shakmaty::fen::Fen>()
            .ok()?
            .into_position(shakmaty::CastlingMode::Standard)
            .ok()?;
        let ph = phase(&pos);
        Some(PackPosition {
            id: self.id.clone(),
            fen: p.fen.clone(),
            lead_in_fen: Some(self.lead_in_fen.clone()),
            lead_in: vec![self.lead_in.clone()],
            side: p.side,
            phase: ph,
            band: self.rating / 200 * 200,
            rating: pack_rating(self.rating, p),
            length: p.length,
            tier: p.tier,
            payoff: p.payoff.into(),
            area: pack_area(p, ph),
            best: p.best.clone(),
            good_moves: p.good_moves.clone(),
            pitfall: p.pitfall.as_ref().map(|f| f.played.clone()),
            source: format!("https://lichess.org/{}#{}", self.game, self.ply),
        })
    }
}

pub struct Options<'a> {
    pub games: &'a Path,
    pub out: &'a Path,
    pub cache: Option<&'a Path>,
    pub per_cell: usize,
    pub limits: SearchLimits,
    pub engine_name: String,
}

pub fn run(opts: Options<'_>, engine: &mut dyn Engine) -> Result<()> {
    let text = std::fs::read_to_string(opts.games)
        .with_context(|| format!("reading {}", opts.games.display()))?;
    let mut cache: HashMap<String, Scored> = HashMap::new();
    if let Some(path) = opts.cache
        && let Ok(old) = std::fs::read_to_string(path)
    {
        for line in old.lines() {
            if let Ok(s) = serde_json::from_str::<Scored>(line) {
                cache.insert(s.id.clone(), s);
            }
        }
    }
    let mut cache_out = match opts.cache {
        Some(path) => Some(
            std::fs::OpenOptions::new()
                .create(true)
                .append(true)
                .open(path)
                .with_context(|| format!("opening {}", path.display()))?,
        ),
        None => None,
    };

    let games: Vec<GameLine> = text
        .lines()
        .filter_map(|l| serde_json::from_str(l).ok())
        .collect();
    let total: usize = games.iter().map(|g| g.candidates.len()).sum();
    let mut scored: Vec<Scored> = Vec::new();
    let mut done = 0;
    for g in &games {
        let game_id = g.site.rsplit('/').next().unwrap_or("").to_owned();
        let positions = replay(&g.moves);
        let rating = (g.white_elo / 2 + g.black_elo / 2).max(400);
        for c in &g.candidates {
            done += 1;
            let id = format!("{game_id}-{}", c.ply);
            if let Some(s) = cache.get(&id) {
                scored.push(s.clone());
                continue;
            }
            let (Some(pos), Some(before)) = (
                positions.get(c.ply),
                c.ply.checked_sub(1).and_then(|p| positions.get(p)),
            ) else {
                continue;
            };
            let analysis = engine.analyse(&fen(pos), &opts.limits, 4)?;
            let p = match (&c.played, c.loss) {
                (Some(played), Some(loss)) if c.kind == "pitfall" => practice::score_mistake(
                    pos,
                    &analysis,
                    Pitfall {
                        played: played.clone(),
                        loss,
                    },
                ),
                _ => practice::score_position(pos, &analysis),
            };
            let s = Scored {
                id,
                kind: c.kind.clone(),
                game: game_id.clone(),
                rating,
                ply: c.ply,
                lead_in_fen: fen(before),
                lead_in: g.moves[c.ply - 1].clone(),
                scored: p,
            };
            if let Some(out) = &mut cache_out {
                writeln!(out, "{}", serde_json::to_string(&s)?)?;
            }
            scored.push(s);
            if done % 20 == 0 {
                eprint!("\rscored {done}/{total}");
            }
        }
    }
    eprintln!("\rscored {done}/{total}");

    let usable: Vec<(&Scored, PackPosition)> = scored
        .iter()
        .filter_map(|s| Some((s, s.pack_position()?)))
        .collect();
    eprintln!(
        "{} of {} candidates are worth practising",
        usable.len(),
        scored.len()
    );
    let chosen = select(&usable, opts.per_cell);
    let pack = PracticePack {
        version: 1,
        source: "Lichess open database (database.lichess.org), lichess_db_standard_rated_2026-11, \
                 the first 80 MB; CC0"
            .into(),
        engine: opts.engine_name,
        positions: chosen,
    };
    if let Some(dir) = opts.out.parent() {
        std::fs::create_dir_all(dir)?;
    }
    // One position per line: small, and diffs stay readable.
    let mut text = format!(
        "{{\"version\":{},\"source\":{},\"engine\":{},\"positions\":[\n",
        pack.version,
        serde_json::to_string(&pack.source)?,
        serde_json::to_string(&pack.engine)?
    );
    for (i, p) in pack.positions.iter().enumerate() {
        text.push_str(&serde_json::to_string(p)?);
        text.push_str(if i + 1 < pack.positions.len() {
            ",\n"
        } else {
            "\n"
        });
    }
    text.push_str("]}\n");
    std::fs::write(opts.out, text).with_context(|| format!("writing {}", opts.out.display()))?;
    print_counts(&pack.positions);
    Ok(())
}

/// The position after each ply, from the start (index 0) until a move
/// doesn't parse.
fn replay(moves: &[String]) -> Vec<Chess> {
    let mut pos = Chess::default();
    let mut out = vec![pos.clone()];
    for m in moves {
        let Some(mv) = m
            .parse::<SanPlus>()
            .ok()
            .and_then(|s| s.san.to_move(&pos).ok())
        else {
            break;
        };
        pos.play_unchecked(mv);
        out.push(pos.clone());
    }
    out
}

/// Up to `per_cell` positions for each rating band and phase, mixing the
/// kinds of position (punish, pitfall, convert, keep the edge) and how hard
/// they are, at most two from a game.
/// A scored candidate and the pack position built from it.
type Item<'a> = (&'a Scored, PackPosition);

fn select(scored: &[Item], per_cell: usize) -> Vec<PackPosition> {
    let mut cells: BTreeMap<(u16, u8), Vec<&Item>> = BTreeMap::new();
    for item in scored {
        let ph = match item.1.phase {
            Phase::Opening => 0,
            Phase::Middlegame => 1,
            Phase::Endgame => 2,
        };
        cells.entry((item.1.band, ph)).or_default().push(item);
    }
    let mut per_game: HashMap<&str, usize> = HashMap::new();
    let mut out = Vec::new();
    for list in cells.values_mut() {
        // A fixed order that isn't the games' order.
        list.sort_by_key(|(s, _)| hash(&s.id));
        // Round-robin over (kind, tier) so no one kind fills the cell; a
        // positional edge only after the concrete ones.
        let mut groups: BTreeMap<(u8, &str, Tier), Vec<&Item>> = BTreeMap::new();
        for item in list.iter() {
            let positional = u8::from(item.1.payoff == PayoffKind::Positional);
            groups
                .entry((positional, item.0.kind.as_str(), item.1.tier))
                .or_default()
                .push(item);
        }
        let mut taken = 0;
        let mut round = 0;
        while taken < per_cell {
            let mut any = false;
            for g in groups.values() {
                let Some((s, p)) = g.get(round) else { continue };
                any = true;
                let n = per_game.entry(s.game.as_str()).or_default();
                if *n >= 2 || taken >= per_cell {
                    continue;
                }
                *n += 1;
                taken += 1;
                out.push(p.clone());
            }
            if !any {
                break;
            }
            round += 1;
        }
    }
    out.sort_by(|a, b| (a.rating, &a.id).cmp(&(b.rating, &b.id)));
    out
}

fn hash(s: &str) -> u64 {
    s.bytes().fold(0xcbf2_9ce4_8422_2325u64, |h, b| {
        (h ^ u64::from(b)).wrapping_mul(0x100_0000_01b3)
    })
}

fn print_counts(positions: &[PackPosition]) {
    let mut by: BTreeMap<u16, [usize; 3]> = BTreeMap::new();
    for p in positions {
        let i = match p.phase {
            Phase::Opening => 0,
            Phase::Middlegame => 1,
            Phase::Endgame => 2,
        };
        by.entry(p.band).or_default()[i] += 1;
    }
    println!(
        "{} positions (band: opening, middlegame, endgame)",
        positions.len()
    );
    for (band, [o, m, e]) in by {
        println!("  {band}-{}: {o}, {m}, {e}", band + 199);
    }
    let mut tiers: BTreeMap<&str, usize> = BTreeMap::new();
    let mut areas: BTreeMap<&str, usize> = BTreeMap::new();
    for p in positions {
        *tiers.entry(p.tier.name()).or_default() += 1;
        *areas.entry(p.area.name()).or_default() += 1;
    }
    println!("  tiers: {tiers:?}");
    println!("  areas: {areas:?}");
}
