// SPDX-License-Identifier: GPL-3.0-or-later
//
// Force-included into every Stockfish translation unit by build.rs.
//
// Stockfish's Makefile picks SIMD paths with -DUSE_* flags. Here we derive the
// same flags from what the compiler is targeting (its predefined macros), so
// the engine follows whatever -march / --target the build uses: -march=native
// for local builds, a fixed baseline for portable or cross builds.

#ifndef COACH_SF_ARCH_H
#define COACH_SF_ARCH_H

#if defined(__x86_64__) || defined(_M_X64)
    #if defined(__SSE2__) && !defined(USE_SSE2)
        #define USE_SSE2 1
    #endif
    #if defined(__SSSE3__) && !defined(USE_SSSE3)
        #define USE_SSSE3 1
    #endif
    #if defined(__SSE4_1__) && !defined(USE_SSE41)
        #define USE_SSE41 1
    #endif
    #if defined(__POPCNT__) && !defined(USE_POPCNT)
        #define USE_POPCNT 1
    #endif
    #if defined(__AVX2__) && !defined(USE_AVX2)
        #define USE_AVX2 1
    #endif
    #if defined(__AVX512F__) && defined(__AVX512BW__) && defined(__AVX512DQ__) \
      && defined(__AVX512VL__) && !defined(USE_AVX512)
        #define USE_AVX512 1
    #endif
    #if defined(USE_AVX512) && defined(__AVX512VNNI__) && !defined(USE_VNNI)
        #define USE_VNNI 1
    #endif
    #if defined(USE_VNNI) && defined(__AVX512IFMA__) && defined(__AVX512VBMI__) \
      && defined(__AVX512VBMI2__) && defined(__AVX512VPOPCNTDQ__) && defined(__AVX512BITALG__) \
      && defined(__GFNI__) && defined(__VAES__) && defined(__VPCLMULQDQ__) && !defined(USE_AVX512ICL)
        #define USE_AVX512ICL 1
    #endif
    #if !defined(USE_AVX512) && defined(__AVX2__) && defined(__AVXVNNI__) && !defined(USE_VNNI)
        #define USE_VNNI 1
        #define USE_AVXVNNI 1
    #endif
    // PEXT is slow on AMD Zen 1 and 2, so it is only used when asked for.
    #if defined(COACH_SF_PEXT) && defined(__BMI2__) && !defined(USE_PEXT)
        #define USE_PEXT 1
    #endif
    // Stockfish headers use these intrinsics types; the Makefile build gets
    // the header through other paths, so include it here once.
    #if defined(USE_SSE2)
        #include <immintrin.h>
    #endif
#endif

#if defined(__aarch64__) || defined(_M_ARM64)
    #if !defined(USE_POPCNT)
        #define USE_POPCNT 1
    #endif
    #if !defined(USE_NEON)
        #define USE_NEON 8
    #endif
    #if defined(__ARM_FEATURE_DOTPROD) && !defined(USE_NEON_DOTPROD)
        #define USE_NEON_DOTPROD 1
    #endif
#endif

#endif
