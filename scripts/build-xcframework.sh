#!/usr/bin/env bash
# SPDX-License-Identifier: GPL-3.0-or-later
#
# Build the chess coach core for Apple platforms and put it where the Swift
# package in apple/ChessCoachKit expects it:
#
#   apple/ChessCoachKit/Frameworks/coach_ffiFFI.xcframework   static libraries + C header
#   apple/ChessCoachKit/Sources/CoachCore/Generated/coach_ffi.swift   Swift bindings
#
# Run it on a Mac with Xcode, after any change to the Rust side. The Xcode
# project never runs Cargo itself.
#
#   scripts/build-xcframework.sh            # iOS device, iOS simulator, Apple silicon Mac
#   INTEL_MAC=1 scripts/build-xcframework.sh   # also x86_64 Macs (universal macOS library)
#   PROFILE=debug scripts/build-xcframework.sh # faster builds; Stockfish itself is always optimised
#
# Stockfish's network is not embedded (COACH_SF_NO_EMBED=1): the apps ship it
# as a resource and pass its path to CoachEngine(networkPath:). Run
# scripts/fetch-net.sh to get the file.
set -euo pipefail

root=$(cd "$(dirname "$0")/.." && pwd)
cd "$root"

if [ "$(uname -s)" != "Darwin" ]; then
    echo "This script needs macOS with Xcode (xcodebuild, lipo). On Linux use scripts/swift-linux.sh." >&2
    exit 1
fi
if [ ! -f vendor/Stockfish/src/engine.cpp ]; then
    echo "Stockfish sources missing. Run: git submodule update --init" >&2
    exit 1
fi

profile=${PROFILE:-release}
cargo_profile=()
[ "$profile" = "release" ] && cargo_profile=(--release)

# Matches the minimum OS in docs/apple-apps-plan.md (Foundation Models needs 26).
export IPHONEOS_DEPLOYMENT_TARGET=${IPHONEOS_DEPLOYMENT_TARGET:-26.0}
export MACOSX_DEPLOYMENT_TARGET=${MACOSX_DEPLOYMENT_TARGET:-26.0}
# Nothing tuned to this Mac's CPU; no network baked into the library.
export COACH_PORTABLE=1
export COACH_SF_NO_EMBED=1

targets=(aarch64-apple-ios aarch64-apple-ios-sim aarch64-apple-darwin)
[ -n "${INTEL_MAC:-}" ] && targets+=(x86_64-apple-darwin)
rustup target add "${targets[@]}"

for t in "${targets[@]}"; do
    echo "==> Building coach-ffi for $t"
    cargo build -p coach-ffi --lib "${cargo_profile[@]}" --target "$t"
done

lib() { echo "target/$1/$profile/libcoach_ffi.a"; }

pkg="$root/apple/ChessCoachKit"
build="$root/target/apple"
rm -rf "$build"
mkdir -p "$build/headers" "$build/macos"

echo "==> Generating Swift bindings"
# Library mode reads the interface from the compiled library, so the bindings
# always match the code. Use the host's own dynamic library for that.
cargo build -p coach-ffi "${cargo_profile[@]}" --features bindgen --bin uniffi-bindgen
host_lib="target/$profile/libcoach_ffi.dylib"
cargo build -p coach-ffi --lib "${cargo_profile[@]}"
"target/$profile/uniffi-bindgen" generate --library "$host_lib" --language swift --out-dir "$build/bindings"

cp "$build/bindings/coach_ffiFFI.h" "$build/headers/"
# Xcode looks for the module map under this exact name inside an XCFramework.
cp "$build/bindings/coach_ffiFFI.modulemap" "$build/headers/module.modulemap"

macos_lib=$(lib aarch64-apple-darwin)
if [ -n "${INTEL_MAC:-}" ]; then
    lipo -create "$(lib aarch64-apple-darwin)" "$(lib x86_64-apple-darwin)" -output "$build/macos/libcoach_ffi.a"
    macos_lib="$build/macos/libcoach_ffi.a"
fi

echo "==> Creating the XCFramework"
rm -rf "$pkg/Frameworks/coach_ffiFFI.xcframework"
mkdir -p "$pkg/Frameworks"
xcodebuild -create-xcframework \
    -library "$(lib aarch64-apple-ios)" -headers "$build/headers" \
    -library "$(lib aarch64-apple-ios-sim)" -headers "$build/headers" \
    -library "$macos_lib" -headers "$build/headers" \
    -output "$pkg/Frameworks/coach_ffiFFI.xcframework"

mkdir -p "$pkg/Sources/CoachCore/Generated"
cp "$build/bindings/coach_ffi.swift" "$pkg/Sources/CoachCore/Generated/coach_ffi.swift"

echo "Done. Open apple/ChessCoachKit/Package.swift in Xcode (or the app project that uses it)."
net=$(sed -n 's/^#define EvalFileDefaultName *"\(nn-[0-9a-f]*\.nnue\)".*/\1/p' vendor/Stockfish/src/evaluate.h | head -n 1)
if [ ! -f "nets/$net" ]; then
    echo "Note: nets/$net is missing; run scripts/fetch-net.sh so the app can bundle it."
fi
