#!/usr/bin/env sh
# Download all nine Maia-1 networks (1100 to 1900) (CSSLab/maia-chess, GPL-3.0) into nets/.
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
fetch 1200 ead4ba953f233ae732999ebc1e2b675378148527ebcfad2f0acbc5e4c224d98e
fetch 1300 36195f87bf4761834baa0bf87472b18509a7261a9d7d6f1a8443261369a733f2
fetch 1400 d5353ea6766356dad2d28920c6692f37a5f30963767f1a3105d33b4d0af011e8
fetch 1500 35ab6f20421d59e1df3b17c5a5016947af4c6761368ef84044a9a9c7619a9a00
fetch 1600 d2c9e5948581acf4b9fc0b1e720c5dc0fe64ce80cfc4a239d3f8a42e1176c876
fetch 1700 d277eacd792d340a30abb464dc65127254e65cac57abca17facc469889b96478
fetch 1800 0031ad7c4256b1fd09fbebd28418d644d68b26cd2a45df4967ccf5c7ec9c4965
fetch 1900 e2f565f42d7cd9f122557e6dc4eb84e5bbaedceda1d404dc485d3611c7c97a12
