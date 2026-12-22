#!/usr/bin/env bash
# Makes samples/progress/ again: 24 games between two bots, one of them
# getting better from 600 to 900, taken in as that player's own games. The
# Swift tests and screenshots read it. Needs the release CLI and nets/.
set -euo pipefail
cd "$(dirname "$0")/.."
games=$(mktemp -d)
cargo build --release -q -p coach-cli --bins --example sample_progress
play() {
    local n=$1 me=$((600 + 13 * $1)) them=$((630 + 13 * $1))
    local white=bot:$me black=bot:$them
    [ $((n % 2)) -eq 1 ] && white=bot:$them black=bot:$me
    target/release/coach bot-games --white "$white" --black "$black" --seed $((100 + n)) \
        --depth 10 --max-moves 70 > "$games/$(printf %02d "$n").pgn" 2> /dev/null
}
export -f play
export games
seq 0 23 | xargs -P 4 -I{} bash -c 'play {}'
target/release/examples/sample_progress "$games" samples/progress
echo "The games are in $games"
