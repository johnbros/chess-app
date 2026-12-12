#!/usr/bin/env sh
# Download the NNUE network this Stockfish version expects into nets/.
# With it there at build time, the network is embedded in the binary.
set -eu

root=$(cd "$(dirname "$0")/.." && pwd)
header="$root/vendor/Stockfish/src/evaluate.h"
if [ ! -f "$header" ]; then
    echo "Stockfish sources missing. Run: git submodule update --init" >&2
    exit 1
fi

name=$(sed -n 's/^#define EvalFileDefaultName *"\(nn-[0-9a-f]*\.nnue\)".*/\1/p' "$header" | head -n 1)
[ -n "$name" ] || { echo "could not read the network name from $header" >&2; exit 1; }
dest="$root/nets/$name"
mkdir -p "$root/nets"

sha() {
    if command -v sha256sum >/dev/null 2>&1; then sha256sum "$1" | cut -c1-12
    else shasum -a 256 "$1" | cut -c1-12; fi
}
want=$(echo "$name" | sed 's/^nn-\([0-9a-f]\{12\}\).*/\1/')

if [ -f "$dest" ] && [ "$(sha "$dest")" = "$want" ]; then
    echo "$name already present"
    exit 0
fi

for url in \
    "https://tests.stockfishchess.org/api/nn/$name" \
    "https://github.com/official-stockfish/networks/raw/master/$name"; do
    echo "Downloading $name from $url"
    if curl -fL --retry 3 -o "$dest.part" "$url" && [ "$(sha "$dest.part")" = "$want" ]; then
        mv "$dest.part" "$dest"
        echo "Saved $dest"
        exit 0
    fi
    echo "That download failed or didn't match the expected checksum." >&2
    rm -f "$dest.part"
done
exit 1
