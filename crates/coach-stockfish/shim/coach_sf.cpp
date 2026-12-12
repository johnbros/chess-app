// SPDX-License-Identifier: GPL-3.0-or-later
//
// Implementation of the C interface in coach_sf.h on top of Stockfish's
// Engine class (vendor/Stockfish/src/engine.h).

#include "coach_sf.h"

#include <algorithm>
#include <condition_variable>
#include <cstdio>
#include <cstring>
#include <map>
#include <memory>
#include <mutex>
#include <optional>
#include <sstream>
#include <string>
#include <vector>

#include "attacks.h"
#include "engine.h"
#include "evaluate.h"
#include "misc.h"
#include "movegen.h"
#include "nnue/network.h"
#include "nnue/nnue_misc.h"
#include "position.h"
#include "score.h"
#include "search.h"

using namespace Stockfish;

namespace {

struct StoredLine {
    int         multipv    = 0;
    int         depth      = 0;
    int         seldepth   = 0;
    int         scoreKind  = COACH_SF_SCORE_CP;
    int         scoreValue = 0;
    int         wdl[3]     = {-1, -1, -1};
    u64         nodes      = 0;
    u64         timeMs     = 0;
    std::string pv;
};

void write_error(char* err, size_t len, const std::string& msg) {
    if (!err || len == 0)
        return;
    std::snprintf(err, len, "%s", msg.c_str());
}

void init_globals() {
    static std::once_flag once;
    std::call_once(once, [] {
        Attacks::init();
        Position::init();
    });
}

// Whether the embedded network parses. Checked once in a scratch network so
// we never reach Stockfish's verify step (which exits the process) with a
// missing network.
bool embedded_network_ok() {
#if defined(NNUE_EMBEDDING_OFF)
    return false;
#else
    static std::once_flag once;
    static bool           ok = false;
    std::call_once(once, [] {
        auto                 scratch = std::make_unique<Eval::NNUE::Network>();
        Eval::NNUE::EvalFile file{std::nullopt, ""};
        scratch->load_internal(file);
        ok = file.current.has_value();
    });
    return ok;
#endif
}

void parse_wdl(std::string_view s, int out[3]) {
    out[0] = out[1] = out[2] = -1;
    if (s.empty())
        return;
    std::istringstream is{std::string(s)};
    int                w, d, l;
    if (is >> w >> d >> l)
    {
        out[0] = w;
        out[1] = d;
        out[2] = l;
    }
}

}  // namespace

struct CoachSf {
    Engine engine;
    bool   networkReady = false;

    std::mutex                    mutex;
    std::condition_variable       cv;
    bool                          searchDone = true;
    std::map<int, StoredLine>     lines;  // keyed by multipv slot
    std::vector<StoredLine>       results;
    std::string                   bestmove;

    CoachSf() :
        engine(std::nullopt) {}
};

extern "C" {

int coach_sf_has_embedded_network(void) {
#if defined(NNUE_EMBEDDING_OFF)
    return 0;
#else
    return 1;
#endif
}

const char* coach_sf_network_name(void) { return EvalFileDefaultName; }

int coach_sf_new(CoachSf** out, char* err, size_t err_len) {
    if (!out)
    {
        write_error(err, err_len, "coach_sf_new: out is null");
        return 1;
    }
    init_globals();

    auto* sf         = new CoachSf();
    sf->networkReady = embedded_network_ok();

    {
        std::istringstream wdl("name UCI_ShowWDL value true");
        sf->engine.get_options().setoption(wdl);
    }

    sf->engine.set_on_verify_network([](std::string_view) {});
    sf->engine.set_on_update_no_moves([](const Engine::InfoShort&) {});
    // Every callback must be set: Stockfish calls them unconditionally, and an
    // empty std::function throws bad_function_call when the search starts.
    sf->engine.set_on_start([] {});
    sf->engine.set_on_iter([](const Engine::InfoIter&) {});
    sf->engine.set_on_update_full([sf](const Engine::InfoFull& info) {
        StoredLine line;
        line.multipv  = int(info.multiPV);
        line.depth    = info.depth;
        line.seldepth = info.selDepth;
        if (info.score.is<Score::Mate>())
        {
            int plies       = info.score.get<Score::Mate>().plies;
            line.scoreKind  = COACH_SF_SCORE_MATE;
            line.scoreValue = (plies > 0 ? plies + 1 : plies) / 2;
        }
        else if (info.score.is<Score::Tablebase>())
        {
            auto tb         = info.score.get<Score::Tablebase>();
            line.scoreKind  = COACH_SF_SCORE_TABLEBASE;
            line.scoreValue = (tb.win ? 20000 : -20000) - tb.plies;
        }
        else
        {
            line.scoreKind  = COACH_SF_SCORE_CP;
            line.scoreValue = info.score.get<Score::InternalUnits>().value;
        }
        parse_wdl(info.wdl, line.wdl);
        line.nodes  = info.nodes;
        line.timeMs = info.timeMs;
        line.pv     = std::string(info.pv);

        std::lock_guard<std::mutex> lock(sf->mutex);
        sf->lines[line.multipv] = std::move(line);
    });
    sf->engine.set_on_bestmove([sf](std::string_view best, std::string_view) {
        {
            std::lock_guard<std::mutex> lock(sf->mutex);
            sf->bestmove   = std::string(best);
            sf->searchDone = true;
        }
        sf->cv.notify_all();
    });

    *out = sf;
    return 0;
}

void coach_sf_free(CoachSf* sf) {
    if (!sf)
        return;
    sf->engine.stop();
    sf->engine.wait_for_search_finished();
    delete sf;
}

int coach_sf_network_ready(const CoachSf* sf) { return sf && sf->networkReady ? 1 : 0; }

int coach_sf_load_network(CoachSf* sf, const char* path, char* err, size_t err_len) {
    if (!sf || !path || !*path)
    {
        write_error(err, err_len, "no network path given");
        return 1;
    }

    // Stockfish's option parser joins whitespace-separated tokens with single
    // spaces, so a path with leading, trailing or repeated whitespace would
    // not round-trip through it.
    std::string        p(path);
    std::istringstream tok(p);
    std::string        rejoined, t;
    while (tok >> t)
        rejoined += (rejoined.empty() ? "" : " ") + t;
    if (rejoined != p)
    {
        write_error(err, err_len, "network path has unusual whitespace: " + p);
        return 1;
    }

    // Load into a scratch network first: a failed load inside the engine would
    // leave it in a state where the next search terminates the process.
    {
        auto                 scratch = std::make_unique<Eval::NNUE::Network>();
        Eval::NNUE::EvalFile file{std::nullopt, ""};
        scratch->load_external(std::filesystem::path{}, path_from_utf8(p), file);
        if (!file.current.has_value() || *file.current != path_from_utf8(p))
        {
            write_error(err, err_len,
                        "could not load network " + p + " (expected " + EvalFileDefaultName
                          + " for this Stockfish version)");
            return 1;
        }
    }

    std::istringstream cmd("name EvalFile value " + p);
    sf->engine.get_options().setoption(cmd);
    sf->networkReady = true;
    return 0;
}

int coach_sf_set_option(CoachSf* sf, const char* name, const char* value, char* err, size_t err_len) {
    if (!sf || !name || !value)
    {
        write_error(err, err_len, "option name and value are required");
        return 1;
    }
    std::string n(name);
    std::string lower = n;
    std::transform(lower.begin(), lower.end(), lower.begin(),
                   [](unsigned char c) { return char(std::tolower(c)); });
    if (lower == "evalfile")
    {
        write_error(err, err_len, "use coach_sf_load_network to change the network");
        return 1;
    }
    if (!sf->engine.get_options().count(n))
    {
        write_error(err, err_len, "no such option: " + n);
        return 1;
    }
    std::istringstream cmd("name " + n + " value " + std::string(value));
    sf->engine.get_options().setoption(cmd);
    return 0;
}

void coach_sf_new_game(CoachSf* sf) {
    if (sf)
        sf->engine.search_clear();
}

int coach_sf_set_position(CoachSf* sf, const char* fen, const char* moves, char* err, size_t err_len) {
    if (!sf || !fen)
    {
        write_error(err, err_len, "a FEN is required");
        return 1;
    }
    std::vector<std::string> list;
    if (moves)
    {
        std::istringstream is(moves);
        std::string        m;
        while (is >> m)
            list.push_back(m);
    }
    auto result = sf->engine.set_position(fen, list);
    if (result.has_value())
    {
        write_error(err, err_len, std::string(result->what()));
        return 1;
    }
    return 0;
}

int coach_sf_search(CoachSf* sf, const CoachSfLimits* limits, char* err, size_t err_len) {
    if (!sf || !limits)
    {
        write_error(err, err_len, "search limits are required");
        return 1;
    }
    if (limits->depth <= 0 && limits->nodes == 0 && limits->movetime_ms <= 0)
    {
        write_error(err, err_len, "set a depth, node or time limit");
        return 1;
    }
    if (!sf->networkReady)
    {
        write_error(err, err_len,
                    std::string("no network loaded (expected ") + EvalFileDefaultName + ")");
        return 1;
    }

    {
        std::lock_guard<std::mutex> lock(sf->mutex);
        sf->lines.clear();
        sf->results.clear();
        sf->bestmove.clear();
    }

    // A position with no legal moves has nothing to search.
    {
        StateInfo st;
        Position  pos;
        auto      setErr = pos.set(sf->engine.fen(), false, &st);
        if (!setErr.has_value() && MoveList<LEGAL>(pos).size() == 0)
        {
            std::lock_guard<std::mutex> lock(sf->mutex);
            sf->bestmove = "(none)";
            return 0;
        }
    }

    Search::LimitsType l;
    l.startTime = now();
    if (limits->depth > 0)
        l.depth = limits->depth;
    if (limits->nodes > 0)
        l.nodes = limits->nodes;
    if (limits->movetime_ms > 0)
        l.movetime = TimePoint(limits->movetime_ms);

    {
        std::lock_guard<std::mutex> lock(sf->mutex);
        sf->searchDone = false;
    }
    sf->engine.go(l);
    {
        std::unique_lock<std::mutex> lock(sf->mutex);
        sf->cv.wait(lock, [sf] { return sf->searchDone; });
    }
    sf->engine.wait_for_search_finished();

    std::lock_guard<std::mutex> lock(sf->mutex);
    for (auto& [slot, line] : sf->lines)
        sf->results.push_back(line);
    return 0;
}

void coach_sf_stop(CoachSf* sf) {
    if (sf)
        sf->engine.stop();
}

size_t coach_sf_line_count(const CoachSf* sf) { return sf ? sf->results.size() : 0; }

int coach_sf_line(const CoachSf* sf, size_t index, CoachSfLine* out) {
    if (!sf || !out || index >= sf->results.size())
        return 1;
    const StoredLine& s = sf->results[index];
    out->multipv        = s.multipv;
    out->depth          = s.depth;
    out->seldepth       = s.seldepth;
    out->score_kind     = s.scoreKind;
    out->score_value    = s.scoreValue;
    out->wdl_win        = s.wdl[0];
    out->wdl_draw       = s.wdl[1];
    out->wdl_loss       = s.wdl[2];
    out->nodes          = s.nodes;
    out->time_ms        = s.timeMs;
    out->pv             = s.pv.c_str();
    return 0;
}

const char* coach_sf_bestmove(const CoachSf* sf) { return sf ? sf->bestmove.c_str() : ""; }

}  // extern "C"
