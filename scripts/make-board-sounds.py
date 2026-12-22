#!/usr/bin/env python3
"""Makes the board's sounds: apple/ChessCoachKit/Sources/ChessCoachUI/Sounds/*.wav.

The sounds are computed here, not recorded, so they belong to the app and share
its licence. A wooden knock is a few quickly dying tones at the uneven
intervals a small block rings at, with a short puff of noise for the contact.

    scripts/make-board-sounds.py      # needs nothing but Python 3
"""
import math
import random
import struct
import wave
from pathlib import Path

RATE = 44100
OUT = Path(__file__).resolve().parent.parent / "apple/ChessCoachKit/Sources/ChessCoachUI/Sounds"

# A block's tones: (times the lowest one, how loud, how fast it dies).
WOOD = [(1.0, 1.0, 1.0), (2.57, 0.42, 1.7), (4.95, 0.16, 2.6)]


def knock(out, at, pitch, loud, decay=0.022, contact=0.25, seed=1):
    """Adds a knock on wood to `out`, `at` seconds in."""
    rng = random.Random(seed)
    start = int(at * RATE)
    smooth = 0.0
    for i in range(len(out) - start):
        t = i / RATE
        attack = min(1.0, t / 0.0008)
        tone = sum(
            level * math.exp(-t * faster / decay) * math.sin(2 * math.pi * pitch * ratio * t)
            for ratio, level, faster in WOOD
        )
        # Noise with its hiss smoothed away.
        smooth += 0.22 * (rng.uniform(-1, 1) - smooth)
        out[start + i] += loud * attack * (tone + contact * 4 * smooth * math.exp(-t / 0.004))


def ring(out, at, pitch, loud, decay=0.07):
    """Adds a soft bell tone, for check."""
    start = int(at * RATE)
    for i in range(len(out) - start):
        t = i / RATE
        attack = min(1.0, t / 0.004)
        tone = math.sin(2 * math.pi * pitch * t) + 0.25 * math.sin(2 * math.pi * 2 * pitch * t) * math.exp(-t / 0.03)
        out[start + i] += loud * attack * math.exp(-t / decay) * tone


def silence(seconds):
    return [0.0] * int(seconds * RATE)


def save(name, samples, peak):
    """Writes `samples` with their loudest point at `peak` of full scale."""
    fade = int(0.01 * RATE)
    for i in range(fade):
        samples[-1 - i] *= i / fade
    scale = peak * 32767 / max(abs(s) for s in samples)
    OUT.mkdir(parents=True, exist_ok=True)
    with wave.open(str(OUT / f"{name}.wav"), "wb") as f:
        f.setnchannels(1)
        f.setsampwidth(2)
        f.setframerate(RATE)
        f.writeframes(b"".join(struct.pack("<h", round(s * scale)) for s in samples))


# A piece put down.
move = silence(0.16)
knock(move, 0, pitch=440, loud=1.0)
save("move", move, 0.42)

# One piece knocks another away, then lands: brighter, then lower.
capture = silence(0.22)
knock(capture, 0, pitch=720, loud=0.8, decay=0.014, contact=0.45, seed=2)
knock(capture, 0.045, pitch=390, loud=1.0, decay=0.026, contact=0.3, seed=3)
save("capture", capture, 0.6)

# The piece lands and a soft tone follows it.
check = silence(0.36)
knock(check, 0, pitch=440, loud=1.0)
ring(check, 0.035, pitch=880, loud=0.38)
save("check", check, 0.5)
