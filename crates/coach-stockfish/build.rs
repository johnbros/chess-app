// SPDX-License-Identifier: GPL-3.0-or-later
//
// Compiles Stockfish (vendor/Stockfish, a git submodule) plus our C shim into
// a static library.
//
// Network: Stockfish needs its NNUE network file. If the file is present at
// build time (nets/<name>, or the path in COACH_STOCKFISH_NET) it is embedded
// into the library, so the engine works with no files next to it. Without it
// the library still builds, and the network must be loaded at runtime.
// COACH_SF_NO_EMBED=1 skips embedding even when the file is there: the apps
// ship the network as a resource instead (see docs/apple-apps-plan.md).
// `scripts/fetch-net.sh` downloads the right file.
//
// Speed: Stockfish is always compiled with optimisations, even in debug
// builds. When building for the machine you're on, it uses -march=native;
// set COACH_PORTABLE=1 to build for the target's baseline instead.

use std::env;
use std::fs;
use std::path::{Path, PathBuf};

fn main() {
    let manifest = PathBuf::from(env::var("CARGO_MANIFEST_DIR").unwrap());
    let workspace = manifest.join("../..").canonicalize().unwrap();
    let sf_src = workspace.join("vendor/Stockfish/src");
    let shim = manifest.join("shim");

    if !sf_src.join("engine.cpp").exists() {
        panic!(
            "Stockfish sources not found at {}.\nRun: git submodule update --init",
            sf_src.display()
        );
    }

    for path in [&shim, &sf_src, &manifest.join("build.rs")] {
        println!("cargo:rerun-if-changed={}", path.display());
    }
    for var in ["COACH_STOCKFISH_NET", "COACH_PORTABLE", "COACH_SF_PEXT", "COACH_SF_NO_EMBED"] {
        println!("cargo:rerun-if-env-changed={var}");
    }

    let net_name = network_name(&sf_src);
    println!("cargo:rustc-env=COACH_SF_NET_NAME={net_name}");

    let target = env::var("TARGET").unwrap();
    let host = env::var("HOST").unwrap();
    let arch = env::var("CARGO_CFG_TARGET_ARCH").unwrap();
    let os = env::var("CARGO_CFG_TARGET_OS").unwrap();
    let pointer_width = env::var("CARGO_CFG_TARGET_POINTER_WIDTH").unwrap();
    let features: Vec<String> = env::var("CARGO_CFG_TARGET_FEATURE")
        .unwrap_or_default()
        .split(',')
        .map(str::to_owned)
        .collect();

    let mut build = cc::Build::new();
    build
        .cpp(true)
        .std("c++17")
        .opt_level(3)
        .debug(false)
        .warnings(false)
        .define("NDEBUG", None)
        .include(&sf_src)
        .include(&shim)
        .flag("-include")
        .flag(shim.join("sf_arch.h").to_str().unwrap());

    if pointer_width == "64" {
        build.define("IS_64BIT", None);
    }
    if env::var_os("COACH_SF_PEXT").is_some() {
        build.define("COACH_SF_PEXT", None);
    }

    let native = target == host && env::var_os("COACH_PORTABLE").is_none();
    if native {
        let flag = if arch == "aarch64" { "-mcpu=native" } else { "-march=native" };
        build.flag_if_supported(flag);
    } else if arch == "x86_64" {
        // Follow the Rust target features (e.g. RUSTFLAGS="-C target-cpu=x86-64-v3").
        let map = [
            ("ssse3", "-mssse3"),
            ("sse4.1", "-msse4.1"),
            ("popcnt", "-mpopcnt"),
            ("avx2", "-mavx2"),
            ("bmi1", "-mbmi"),
            ("bmi2", "-mbmi2"),
            ("avx512f", "-mavx512f"),
            ("avx512bw", "-mavx512bw"),
            ("avx512dq", "-mavx512dq"),
            ("avx512vl", "-mavx512vl"),
            ("avx512vnni", "-mavx512vnni"),
        ];
        for (feature, flag) in map {
            if features.iter().any(|f| f == feature) {
                build.flag(flag);
            }
        }
    }

    let network = if env::var_os("COACH_SF_NO_EMBED").is_some() { None } else { find_network(&workspace, &net_name) };
    match network {
        Some(dir) => {
            // incbin looks the file up by name on the include path.
            build.include(&dir);
            println!("cargo:rerun-if-changed={}", dir.join(&net_name).display());
            println!("cargo:rustc-cfg=coach_sf_embedded");
        }
        None if env::var_os("COACH_SF_NO_EMBED").is_some() => {
            build.define("NNUE_EMBEDDING_OFF", None);
        }
        None => {
            build.define("NNUE_EMBEDDING_OFF", None);
            println!(
                "cargo:warning=Stockfish network {net_name} not found; building without an \
                 embedded network. Run scripts/fetch-net.sh to embed it, or load it at runtime."
            );
        }
    }
    println!("cargo:rustc-check-cfg=cfg(coach_sf_embedded)");

    for file in stockfish_sources(&sf_src) {
        build.file(sf_src.join(file));
    }
    build.file(shim.join("coach_sf.cpp"));
    build.compile("coach_stockfish");

    if os == "linux" || os == "android" {
        println!("cargo:rustc-link-lib=pthread");
    }
}

/// The network file name this Stockfish version expects, from evaluate.h.
fn network_name(sf_src: &Path) -> String {
    let header = fs::read_to_string(sf_src.join("evaluate.h")).expect("read evaluate.h");
    header
        .lines()
        .find_map(|line| {
            let rest = line.trim().strip_prefix("#define EvalFileDefaultName")?;
            Some(rest.trim().trim_matches('"').to_owned())
        })
        .expect("EvalFileDefaultName not found in evaluate.h")
}

/// Directory holding the network file, if it is available at build time.
fn find_network(workspace: &Path, name: &str) -> Option<PathBuf> {
    if let Some(path) = env::var_os("COACH_STOCKFISH_NET") {
        let path = PathBuf::from(path);
        if !path.is_file() {
            panic!("COACH_STOCKFISH_NET points to {}, which is not a file", path.display());
        }
        if path.file_name().and_then(|n| n.to_str()) == Some(name) {
            return path.parent().map(Path::to_path_buf);
        }
        // incbin needs the exact file name, so copy it under that name.
        let out = PathBuf::from(env::var("OUT_DIR").unwrap()).join("net");
        fs::create_dir_all(&out).unwrap();
        fs::copy(&path, out.join(name)).expect("copy network");
        return Some(out);
    }
    let dir = workspace.join("nets");
    // A real network is tens of megabytes; anything tiny is a failed download
    // or a Git LFS pointer.
    let ok = fs::metadata(dir.join(name)).map(|m| m.len() > 1_000_000).unwrap_or(false);
    ok.then_some(dir)
}

/// Stockfish's own source list (SRCS in its Makefile), minus main.cpp.
fn stockfish_sources(sf_src: &Path) -> Vec<String> {
    let makefile = fs::read_to_string(sf_src.join("Makefile")).expect("read Makefile");
    let mut files = Vec::new();
    let mut in_srcs = false;
    for line in makefile.lines() {
        let line = line.trim();
        if let Some(rest) = line.strip_prefix("SRCS =") {
            in_srcs = true;
            files.extend(rest.split_whitespace().map(str::to_owned));
        } else if in_srcs {
            files.extend(line.split_whitespace().map(str::to_owned));
        }
        if in_srcs && !line.ends_with('\\') {
            break;
        }
    }
    files.retain(|f| f != "\\" && f != "main.cpp");
    assert!(files.len() > 10, "could not read SRCS from Stockfish's Makefile");
    files
}
