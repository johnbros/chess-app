//! Any UCI engine binary (Stockfish, Lc0, ...) as a [`coach_core::Engine`].
//!
//! The apps link Stockfish in (`coach-stockfish`). This crate is for desktop
//! tools and tests: point it at an engine you already have.

use std::io::{BufRead, BufReader, Write};
use std::path::Path;
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};

use coach_core::engine::{Analysis, Engine, EngineError, EngineLine, Score, SearchLimits};

pub struct UciEngine {
    child: Child,
    stdin: ChildStdin,
    stdout: BufReader<ChildStdout>,
    name: String,
    multipv: u32,
}

fn io(e: std::io::Error) -> EngineError {
    EngineError::Failed(format!("engine I/O: {e}"))
}

impl UciEngine {
    /// Start the engine and finish the UCI handshake.
    pub fn start(path: &Path) -> Result<UciEngine, EngineError> {
        let mut child = Command::new(path)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|e| EngineError::NotReady(format!("could not start {}: {e}", path.display())))?;
        let stdin = child.stdin.take().expect("piped stdin");
        let stdout = BufReader::new(child.stdout.take().expect("piped stdout"));
        let mut engine = UciEngine { child, stdin, stdout, name: path.display().to_string(), multipv: 1 };
        engine.send("uci")?;
        loop {
            let line = engine.read_line()?;
            if let Some(name) = line.strip_prefix("id name ") {
                engine.name = name.trim().to_owned();
            }
            if line.trim() == "uciok" {
                break;
            }
        }
        // Ask for win/draw/loss estimates; engines that don't know the option ignore it.
        engine.send("setoption name UCI_ShowWDL value true")?;
        engine.sync()?;
        Ok(engine)
    }

    pub fn set_option(&mut self, name: &str, value: &str) -> Result<(), EngineError> {
        self.send(&format!("setoption name {name} value {value}"))?;
        self.sync()
    }

    fn send(&mut self, cmd: &str) -> Result<(), EngineError> {
        writeln!(self.stdin, "{cmd}").map_err(io)?;
        self.stdin.flush().map_err(io)
    }

    fn read_line(&mut self) -> Result<String, EngineError> {
        let mut line = String::new();
        if self.stdout.read_line(&mut line).map_err(io)? == 0 {
            return Err(EngineError::Failed("engine exited".into()));
        }
        Ok(line)
    }

    fn sync(&mut self) -> Result<(), EngineError> {
        self.send("isready")?;
        while self.read_line()?.trim() != "readyok" {}
        Ok(())
    }
}

impl Drop for UciEngine {
    fn drop(&mut self) {
        let _ = self.send("quit");
        let _ = self.child.wait();
    }
}

impl Engine for UciEngine {
    fn name(&self) -> String {
        self.name.clone()
    }

    fn new_game(&mut self) -> Result<(), EngineError> {
        self.send("ucinewgame")?;
        self.sync()
    }

    fn analyse(&mut self, fen: &str, limits: &SearchLimits, multipv: u32) -> Result<Analysis, EngineError> {
        if limits.is_empty() {
            return Err(EngineError::Failed("a search needs a depth, node or time limit".into()));
        }
        if fen.contains('\n') {
            return Err(EngineError::BadPosition(fen.to_owned()));
        }
        let multipv = multipv.max(1);
        if multipv != self.multipv {
            self.set_option("MultiPV", &multipv.to_string())?;
            self.multipv = multipv;
        }
        self.send(&format!("position fen {fen}"))?;
        let mut go = String::from("go");
        if let Some(d) = limits.depth {
            go += &format!(" depth {d}");
        }
        if let Some(n) = limits.nodes {
            go += &format!(" nodes {n}");
        }
        if let Some(t) = limits.movetime {
            go += &format!(" movetime {}", t.as_millis().max(1));
        }
        self.send(&go)?;

        let mut lines: Vec<EngineLine> = Vec::new();
        loop {
            let line = self.read_line()?;
            let line = line.trim();
            if line.starts_with("bestmove") {
                break;
            }
            if let Some(parsed) = parse_info(line) {
                match lines.iter_mut().find(|l| l.rank == parsed.rank) {
                    Some(slot) => *slot = parsed,
                    None => lines.push(parsed),
                }
            }
        }
        lines.sort_by_key(|l| l.rank);
        Ok(Analysis { lines })
    }
}

/// Parse an `info` line that carries a principal variation. Bound-only lines
/// (`lowerbound` / `upperbound`) are skipped: they are not final scores.
pub fn parse_info(line: &str) -> Option<EngineLine> {
    let mut words = line.split_whitespace();
    if words.next()? != "info" {
        return None;
    }
    let (mut rank, mut depth, mut score, mut wdl, mut pv) = (1, 0, None, None, Vec::new());
    while let Some(w) = words.next() {
        match w {
            "multipv" => rank = words.next()?.parse().ok()?,
            "depth" => depth = words.next()?.parse().ok()?,
            "score" => {
                let kind = words.next()?;
                let value: i32 = words.next()?.parse().ok()?;
                score = Some(match kind {
                    "cp" => Score::Cp(value),
                    "mate" => Score::Mate(value),
                    _ => return None,
                });
            }
            "lowerbound" | "upperbound" => return None,
            "wdl" => {
                let w: u16 = words.next()?.parse().ok()?;
                let d: u16 = words.next()?.parse().ok()?;
                let l: u16 = words.next()?.parse().ok()?;
                wdl = Some([w, d, l]);
            }
            "pv" => {
                pv = words.by_ref().map(str::to_owned).collect();
            }
            "string" => return None,
            _ => {}
        }
    }
    if pv.is_empty() {
        return None;
    }
    Some(EngineLine { rank, depth, score: score?, pv, wdl })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_info_lines() {
        let l = parse_info(
            "info depth 18 seldepth 25 multipv 2 score cp -35 wdl 40 880 80 nodes 1 nps 2 hashfull 0 tbhits 0 time 3 pv e7e5 g1f3",
        )
        .unwrap();
        assert_eq!((l.rank, l.depth, l.score), (2, 18, Score::Cp(-35)));
        assert_eq!(l.wdl, Some([40, 880, 80]));
        assert_eq!(l.pv, vec!["e7e5", "g1f3"]);

        let m = parse_info("info depth 5 score mate -2 pv h7h6 d1h5").unwrap();
        assert_eq!(m.score, Score::Mate(-2));
        assert!(parse_info("info depth 20 score cp 30 lowerbound pv e2e4").is_none());
        assert!(parse_info("info depth 1 currmove e2e4 currmovenumber 1").is_none());
        assert!(parse_info("info string NNUE evaluation enabled").is_none());
    }
}
