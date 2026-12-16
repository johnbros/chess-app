#!/usr/bin/env sh
# Download the Maia-1 networks (CSSLab/maia-chess, GPL-3.0) into nets/.
# They predict the move a human of about that rating plays; coach-core's
# maia module runs them, and its tests use maia-1100 and maia-1900.
set -eu

root=$(cd "$(dirname "$0")/.." && pwd)
mkdir -p "$root/nets"
base="https://raw.githubusercontent.com/CSSLab/maia-chess/master/maia_weights"

sha() {
    if command -v sha256sum >/dev/null 2>&1; then sha256sum "$1" | cut -d' ' -f1
    else shasum -a 256 "$1" | cut -d' ' -f1; fi
}

fetch() {
    name="maia-$1.pb.gz"
    want=$2
    dest="$root/nets/$name"
    if [ -f "$dest" ] && [ "$(sha "$dest")" = "$want" ]; then
        echo "$name already present"
        return 0
    fi
    echo "Downloading $name from $base/$name"
    if curl -fL --retry 3 -o "$dest.part" "$base/$name" && [ "$(sha "$dest.part")" = "$want" ]; then
        mv "$dest.part" "$dest"
        echo "Saved $dest"
        return 0
    fi
    echo "That download failed or didn't match the expected checksum." >&2
    rm -f "$dest.part"
    return 1
}

fetch 1100 e1cf1cd0c96b8a4fa6a275f4b9fd54ed1ffebf9fe44641b9fceded310e9619c4
fetch 1500 35ab6f20421d59e1df3b17c5a5016947af4c6761368ef84044a9a9c7619a9a00
fetch 1900 e2f565f42d7cd9f122557e6dc4eb84e5bbaedceda1d404dc485d3611c7c97a12
