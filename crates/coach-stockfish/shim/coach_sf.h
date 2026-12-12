// SPDX-License-Identifier: GPL-3.0-or-later
//
// A small C interface over Stockfish's in-process Engine class.
//
// This is the only boundary between the Rust core and Stockfish's C++ code.
// It is deliberately tiny: set a position, run a blocking search, read back
// the final line for each MultiPV slot. Everything chess-specific beyond that
// (facts, review, explanations) lives in Rust.
//
// Threading: one CoachSf is used from one thread at a time, except
// coach_sf_stop(), which may be called from any thread to end a search early.

#ifndef COACH_SF_H
#define COACH_SF_H

#include <stddef.h>
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

typedef struct CoachSf CoachSf;

// Score kinds reported in CoachSfLine.score_kind.
#define COACH_SF_SCORE_CP 0          // score_value is centipawns for the side to move
#define COACH_SF_SCORE_MATE 1        // score_value is moves to mate; negative = side to move gets mated
#define COACH_SF_SCORE_TABLEBASE 2   // score_value is a centipawn-like tablebase score

typedef struct {
    int32_t     multipv;      // 1-based slot
    int32_t     depth;
    int32_t     seldepth;
    int32_t     score_kind;
    int32_t     score_value;
    int32_t     wdl_win;      // per mille, -1 when unknown
    int32_t     wdl_draw;
    int32_t     wdl_loss;
    uint64_t    nodes;
    uint64_t    time_ms;
    const char* pv;           // space separated UCI moves, valid until the next search
} CoachSfLine;

typedef struct {
    int32_t  depth;        // 0 = no depth limit
    uint64_t nodes;        // 0 = no node limit
    int64_t  movetime_ms;  // 0 = no time limit
} CoachSfLimits;

// All functions returning int return 0 on success and a non-zero value on
// failure, with a message written into err (if err is not NULL).

// Create an engine. Global tables are initialised on first use.
int  coach_sf_new(CoachSf** out, char* err, size_t err_len);
void coach_sf_free(CoachSf* sf);

// 1 when the default network was compiled into the library.
int         coach_sf_has_embedded_network(void);
// The file name of the network this Stockfish version expects.
const char* coach_sf_network_name(void);
// 1 when a usable network is loaded (embedded or from a file).
int         coach_sf_network_ready(const CoachSf* sf);

// Load a network file. The file is checked in a scratch network first, so a
// bad path returns an error instead of terminating the process.
int coach_sf_load_network(CoachSf* sf, const char* path, char* err, size_t err_len);

// Set a UCI option such as "Threads", "Hash" or "MultiPV".
// EvalFile is rejected: use coach_sf_load_network.
int coach_sf_set_option(CoachSf* sf, const char* name, const char* value, char* err, size_t err_len);

// Clear hash and history between unrelated games.
void coach_sf_new_game(CoachSf* sf);

// Set the position from a FEN plus space separated UCI moves (moves may be
// NULL or empty).
int coach_sf_set_position(CoachSf* sf, const char* fen, const char* moves, char* err, size_t err_len);

// Run a blocking search on the current position. At least one limit must be
// set. When the side to move has no legal moves the search returns at once
// with no lines.
int coach_sf_search(CoachSf* sf, const CoachSfLimits* limits, char* err, size_t err_len);

// Ask a running search to stop. Safe to call from another thread.
void coach_sf_stop(CoachSf* sf);

// Results of the last search.
size_t      coach_sf_line_count(const CoachSf* sf);
int         coach_sf_line(const CoachSf* sf, size_t index, CoachSfLine* out);
const char* coach_sf_bestmove(const CoachSf* sf);  // "(none)" when there is no legal move

#ifdef __cplusplus
}
#endif

#endif
