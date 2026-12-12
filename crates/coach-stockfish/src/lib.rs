//! Stockfish compiled into the process, behind [`coach_core::Engine`].
//!
//! Stockfish's evaluation needs its NNUE network file (about 100 MB). If the
//! file sat in `nets/` (or `COACH_STOCKFISH_NET` pointed at it) at build time,
//! it is embedded in the binary and [`Stockfish::new`] is ready at once.
//! Otherwise load it at run time with [`Stockfish::load_network`] or
//! [`Stockfish::with_network_search`]. `scripts/fetch-net.sh` downloads it.

use std::ffi::{CStr, CString, c_char};
use std::path::{Path, PathBuf};
use std::ptr::NonNull;
use std::sync::Arc;

use coach_core::engine::{Analysis, Engine, EngineError, EngineLine, Score, SearchLimits};

mod ffi {
    use std::ffi::c_char;

    #[repr(C)]
    pub struct CoachSf {
        _private: [u8; 0],
    }

    #[repr(C)]
    pub struct CoachSfLine {
        pub multipv: i32,
        pub depth: i32,
        pub seldepth: i32,
        pub score_kind: i32,
        pub score_value: i32,
        pub wdl_win: i32,
        pub wdl_draw: i32,
        pub wdl_loss: i32,
        pub nodes: u64,
        pub time_ms: u64,
        pub pv: *const c_char,
    }

    #[repr(C)]
    pub struct CoachSfLimits {
        pub depth: i32,
        pub nodes: u64,
        pub movetime_ms: i64,
    }

    pub const SCORE_MATE: i32 = 1;

    unsafe extern "C" {
        pub fn coach_sf_new(out: *mut *mut CoachSf, err: *mut c_char, len: usize) -> i32;
        pub fn coach_sf_free(sf: *mut CoachSf);
        pub fn coach_sf_has_embedded_network() -> i32;
        pub fn coach_sf_network_name() -> *const c_char;
        pub fn coach_sf_network_ready(sf: *const CoachSf) -> i32;
        pub fn coach_sf_load_network(sf: *mut CoachSf, path: *const c_char, err: *mut c_char, len: usize) -> i32;
        pub fn coach_sf_set_option(
            sf: *mut CoachSf,
            name: *const c_char,
            value: *const c_char,
            err: *mut c_char,
            len: usize,
        ) -> i32;
        pub fn coach_sf_new_game(sf: *mut CoachSf);
        pub fn coach_sf_set_position(
            sf: *mut CoachSf,
            fen: *const c_char,
            moves: *const c_char,
            err: *mut c_char,
            len: usize,
        ) -> i32;
        pub fn coach_sf_search(sf: *mut CoachSf, limits: *const CoachSfLimits, err: *mut c_char, len: usize) -> i32;
        pub fn coach_sf_stop(sf: *mut CoachSf);
        pub fn coach_sf_line_count(sf: *const CoachSf) -> usize;
        pub fn coach_sf_line(sf: *const CoachSf, index: usize, out: *mut CoachSfLine) -> i32;
    }
}

/// Owns the C engine. Shared with [`StopHandle`]s, freed when the last goes.
struct Handle(NonNull<ffi::CoachSf>);

// SAFETY: the C engine may be moved between threads. All calls except
// coach_sf_stop go through `&mut Stockfish`, so they never overlap;
// coach_sf_stop is documented as safe to call from any thread.
unsafe impl Send for Handle {}
unsafe impl Sync for Handle {}

impl Drop for Handle {
    fn drop(&mut self) {
        // SAFETY: the pointer came from coach_sf_new and is freed exactly once.
        unsafe { ffi::coach_sf_free(self.0.as_ptr()) }
    }
}

/// Stops a running search from another thread.
#[derive(Clone)]
pub struct StopHandle(Arc<Handle>);

impl StopHandle {
    pub fn stop(&self) {
        // SAFETY: valid pointer; coach_sf_stop is thread safe.
        unsafe { ffi::coach_sf_stop(self.0.0.as_ptr()) }
    }
}

/// Stockfish running in this process.
pub struct Stockfish {
    handle: Arc<Handle>,
    multipv: u32,
    network: Option<PathBuf>,
}

const ERR_LEN: usize = 512;

fn call(f: impl FnOnce(*mut c_char, usize) -> i32) -> Result<(), String> {
    let mut buf = [0 as c_char; ERR_LEN];
    if f(buf.as_mut_ptr(), ERR_LEN) == 0 {
        Ok(())
    } else {
        // SAFETY: the shim always NUL-terminates within ERR_LEN.
        Err(unsafe { CStr::from_ptr(buf.as_ptr()) }.to_string_lossy().into_owned())
    }
}

fn cstring(s: &str) -> Result<CString, String> {
    CString::new(s).map_err(|_| format!("unexpected NUL byte in {s:?}"))
}

/// The Stockfish version linked in, e.g. "Stockfish 19".
pub const VERSION: &str = "Stockfish 19";

/// File name of the NNUE network this Stockfish expects.
pub fn network_name() -> &'static str {
    // SAFETY: returns a static NUL-terminated string.
    unsafe { CStr::from_ptr(ffi::coach_sf_network_name()) }.to_str().unwrap_or("")
}

/// True when the network was embedded at build time.
pub fn has_embedded_network() -> bool {
    // SAFETY: plain query.
    unsafe { ffi::coach_sf_has_embedded_network() == 1 }
}

impl Stockfish {
    /// Create an engine. Ready to search only if the network is embedded;
    /// otherwise call [`Stockfish::load_network`] or
    /// [`Stockfish::with_network_search`] first.
    pub fn new() -> Result<Stockfish, EngineError> {
        let mut raw = std::ptr::null_mut();
        // SAFETY: out-pointer is valid; err buffer handled by `call`.
        call(|e, n| unsafe { ffi::coach_sf_new(&mut raw, e, n) }).map_err(EngineError::Failed)?;
        let ptr = NonNull::new(raw).ok_or_else(|| EngineError::Failed("engine allocation failed".into()))?;
        Ok(Stockfish { handle: Arc::new(Handle(ptr)), multipv: 1, network: None })
    }

    fn ptr(&self) -> *mut ffi::CoachSf {
        self.handle.0.as_ptr()
    }

    /// True when a network is loaded and searches can run.
    pub fn is_ready(&self) -> bool {
        // SAFETY: valid pointer.
        unsafe { ffi::coach_sf_network_ready(self.ptr()) == 1 }
    }

    /// Where the network came from: `None` means embedded (or not loaded).
    pub fn network_path(&self) -> Option<&Path> {
        self.network.as_deref()
    }

    /// Load the network from a file. A wrong or broken file is an error, not a crash.
    pub fn load_network(&mut self, path: &Path) -> Result<(), EngineError> {
        let path = path.canonicalize().map_err(|e| EngineError::NotReady(format!("{}: {e}", path.display())))?;
        let c = cstring(&path.to_string_lossy()).map_err(EngineError::NotReady)?;
        // SAFETY: valid pointer and C string.
        call(|e, n| unsafe { ffi::coach_sf_load_network(self.ptr(), c.as_ptr(), e, n) }).map_err(EngineError::NotReady)?;
        self.network = Some(path);
        Ok(())
    }

    /// Make sure a network is loaded: the embedded one, `explicit` if given,
    /// else `$CHESS_COACH_NET`, else `nets/<name>` next to the current
    /// directory or the executable (or any of their parents).
    pub fn with_network_search(mut self, explicit: Option<&Path>) -> Result<Stockfish, EngineError> {
        if let Some(path) = explicit {
            let path = if path.is_dir() { path.join(network_name()) } else { path.to_owned() };
            self.load_network(&path)?;
            return Ok(self);
        }
        if self.is_ready() {
            return Ok(self);
        }
        let candidates = network_candidates();
        for path in &candidates {
            if path.is_file() && self.load_network(path).is_ok() {
                return Ok(self);
            }
        }
        Err(EngineError::NotReady(format!(
            "Stockfish needs its network file {name} (about 100 MB). Run scripts/fetch-net.sh, \
             or pass --net PATH, or set CHESS_COACH_NET. Looked in: {}",
            candidates.iter().map(|p| p.display().to_string()).collect::<Vec<_>>().join(", "),
            name = network_name(),
        )))
    }

    /// Set a UCI option, e.g. `Threads` or `Hash`.
    pub fn set_option(&mut self, name: &str, value: &str) -> Result<(), EngineError> {
        let n = cstring(name).map_err(EngineError::Failed)?;
        let v = cstring(value).map_err(EngineError::Failed)?;
        // SAFETY: valid pointer and C strings.
        call(|e, len| unsafe { ffi::coach_sf_set_option(self.ptr(), n.as_ptr(), v.as_ptr(), e, len) })
            .map_err(EngineError::Failed)
    }

    pub fn stop_handle(&self) -> StopHandle {
        StopHandle(self.handle.clone())
    }
}

fn network_candidates() -> Vec<PathBuf> {
    let name = network_name();
    let mut out = Vec::new();
    if let Some(env) = std::env::var_os("CHESS_COACH_NET") {
        let p = PathBuf::from(env);
        out.push(if p.is_dir() { p.join(name) } else { p });
    }
    let mut roots = Vec::new();
    if let Ok(cwd) = std::env::current_dir() {
        roots.push(cwd);
    }
    if let Ok(exe) = std::env::current_exe()
        && let Some(dir) = exe.parent() {
            roots.push(dir.to_owned());
        }
    for root in roots {
        for dir in root.ancestors() {
            let p = dir.join("nets").join(name);
            if !out.contains(&p) {
                out.push(p);
            }
        }
    }
    out
}

impl Engine for Stockfish {
    fn name(&self) -> String {
        VERSION.to_owned()
    }

    fn new_game(&mut self) -> Result<(), EngineError> {
        // SAFETY: valid pointer.
        unsafe { ffi::coach_sf_new_game(self.ptr()) };
        Ok(())
    }

    fn analyse(&mut self, fen: &str, limits: &SearchLimits, multipv: u32) -> Result<Analysis, EngineError> {
        if limits.is_empty() {
            return Err(EngineError::Failed("a search needs a depth, node or time limit".into()));
        }
        let multipv = multipv.max(1);
        if multipv != self.multipv {
            self.set_option("MultiPV", &multipv.to_string())?;
            self.multipv = multipv;
        }
        let c_fen = cstring(fen).map_err(EngineError::BadPosition)?;
        // SAFETY: valid pointer and C string; moves may be NULL.
        call(|e, n| unsafe { ffi::coach_sf_set_position(self.ptr(), c_fen.as_ptr(), std::ptr::null(), e, n) })
            .map_err(EngineError::BadPosition)?;
        let c_limits = ffi::CoachSfLimits {
            depth: limits.depth.map_or(0, |d| d as i32),
            nodes: limits.nodes.unwrap_or(0),
            movetime_ms: limits.movetime.map_or(0, |t| t.as_millis().max(1) as i64),
        };
        // SAFETY: valid pointer; blocks until the search finishes.
        call(|e, n| unsafe { ffi::coach_sf_search(self.ptr(), &c_limits, e, n) }).map_err(|msg| {
            if self.is_ready() { EngineError::Failed(msg) } else { EngineError::NotReady(msg) }
        })?;

        // SAFETY: valid pointer.
        let count = unsafe { ffi::coach_sf_line_count(self.ptr()) };
        let mut lines = Vec::with_capacity(count);
        for i in 0..count {
            let mut raw = ffi::CoachSfLine {
                multipv: 0,
                depth: 0,
                seldepth: 0,
                score_kind: 0,
                score_value: 0,
                wdl_win: -1,
                wdl_draw: -1,
                wdl_loss: -1,
                nodes: 0,
                time_ms: 0,
                pv: std::ptr::null(),
            };
            // SAFETY: valid pointer and out struct.
            if unsafe { ffi::coach_sf_line(self.ptr(), i, &mut raw) } != 0 {
                continue;
            }
            let pv = if raw.pv.is_null() {
                Vec::new()
            } else {
                // SAFETY: valid until the next search; copied right away.
                unsafe { CStr::from_ptr(raw.pv) }.to_string_lossy().split_whitespace().map(str::to_owned).collect()
            };
            let score =
                if raw.score_kind == ffi::SCORE_MATE { Score::Mate(raw.score_value) } else { Score::Cp(raw.score_value) };
            let wdl = (raw.wdl_win >= 0).then_some([raw.wdl_win as u16, raw.wdl_draw as u16, raw.wdl_loss as u16]);
            lines.push(EngineLine { rank: raw.multipv as u32, depth: raw.depth as u32, score, pv, wdl });
        }
        lines.sort_by_key(|l| l.rank);
        Ok(Analysis { lines })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reports_network_name() {
        assert!(network_name().starts_with("nn-") && network_name().ends_with(".nnue"));
    }

    #[test]
    fn missing_network_is_an_error_not_a_crash() {
        let mut sf = Stockfish::new().unwrap();
        let err = sf.load_network(Path::new("/definitely/not/here.nnue")).unwrap_err();
        assert!(matches!(err, EngineError::NotReady(_)));
        let bogus = std::env::temp_dir().join("coach-bogus.nnue");
        std::fs::write(&bogus, b"not a network").unwrap();
        assert!(sf.load_network(&bogus).is_err());
        if !has_embedded_network() {
            assert!(!sf.is_ready());
            let err = sf.analyse("rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1", &SearchLimits::depth(1), 1).unwrap_err();
            assert!(matches!(err, EngineError::NotReady(_)));
        }
    }

    /// Runs only when a network is available (embedded, or found on disk).
    #[test]
    fn finds_mate_in_one() {
        let Ok(mut sf) = Stockfish::new().unwrap().with_network_search(None) else {
            eprintln!("skipping: no Stockfish network available");
            return;
        };
        let a = sf.analyse("6k1/5ppp/8/8/8/8/5PPP/R5K1 w - - 0 1", &SearchLimits::depth(8), 2).unwrap();
        let best = a.best().unwrap();
        assert_eq!(best.pv[0], "a1a8");
        assert_eq!(best.score, Score::Mate(1));
        assert_eq!(a.lines.len(), 2);
        // Checkmated side to move: no lines, no hang.
        let mated = sf.analyse("R5k1/5ppp/8/8/8/8/5PPP/6K1 b - - 0 1", &SearchLimits::depth(4), 1).unwrap();
        assert!(mated.lines.is_empty());
    }
}
