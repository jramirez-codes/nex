"""The trailer's music: a calm electronic score synthesized with the standard library only.

D major / B minor at 120 BPM, one chord a 2 s bar. Pad and sub carry it; plucks, drums,
noise and a closing bell sit behind. The same arguments always write the same bytes.

    python3 tools/demo/music.py OUT.wav      # 30 s preview with the trailer's cuts
"""

import math
import random
import sys
import wave
from array import array
from operator import add
from pathlib import Path

RATE = 48_000
BPM = 120
BEAT = 60 / BPM
BAR = 4 * BEAT
TAU = 2 * math.pi

# Per chord: bass root, pad notes, pluck notes (MIDI numbers).
BM9 = (35, (50, 54, 57, 61), (73, 74, 78, 81))
GMAJ9 = (31, (50, 54, 57, 59), (74, 78, 79, 81))
DMAJ9 = (38, (54, 57, 61, 64), (74, 76, 78, 81))
AADD9 = (33, (52, 57, 59, 61), (71, 73, 76, 81))
LOOP = (BM9, GMAJ9, DMAJ9, AADD9)
ARP = (0, 2, 1, 3, 2, 1, 3, 2)


def hz(note: int) -> float:
    return 440 * 2 ** ((note - 69) / 12)


def frames(seconds: float) -> int:
    return round(seconds * RATE)


def silence(n: int) -> array:
    return array("f", bytes(4 * n))


def mix(bus: array, at: float, samples, gain: float = 1.0) -> None:
    """Add `samples` into `bus` from `at` seconds, clipped to the bus at both ends."""
    start = frames(at)
    skip = max(0, -start)
    start += skip
    n = min(len(samples) - skip, len(bus) - start)
    if n > 0:
        part = samples[skip:skip + n]
        bus[start:start + n] = array("f", [a + b * gain for a, b in zip(bus[start:start + n], part)])


def chords(duration: float, finale: float):
    """(start, chord) for every bar; from the finale's bar on it stays on Dmaj9."""
    for k in range(math.ceil(duration / BAR)):
        yield k * BAR, DMAJ9 if k >= int(finale // BAR) else LOOP[k % len(LOOP)]


def grid(start: float, stop: float, step: float, offset: float = 0.0):
    """Times `offset + k * step` within [start, stop]."""
    k = math.ceil((start - offset) / step - 1e-9)
    while offset + k * step <= stop + 1e-9:
        yield offset + k * step
        k += 1


def envelope(length: float, attack: float, release: float) -> array:
    n, a, r = frames(length), frames(attack), frames(release)
    env = array("f", [1.0]) * n
    for i in range(min(a, n)):
        env[i] = math.sin(math.pi / 2 * i / a) ** 2
    for i in range(min(r, n)):
        env[n - 1 - i] *= math.sin(math.pi / 2 * i / r) ** 2
    return env


def pad(left: array, right: array, duration: float, finale: float) -> None:
    size = 4096
    env = envelope(BAR + 1.2, 0.6, 1.2)
    for start, (_, notes, _) in chords(duration, finale):
        # The upper harmonics open up slowly over the piece.
        bright = 0.45 + 0.55 * start / duration
        table = [sum(bright ** (h - 1) / h ** 1.6 * math.sin(TAU * h * i / size) for h in range(1, 7))
                 for i in range(size)]
        for j, note in enumerate(notes):
            for cents in (-4, 4):
                step = hz(note) * 2 ** (cents / 1200) * size / RATE
                phase = (note * 397 + cents * 131) % size
                tone = array("f", [table[int(phase + i * step) % size] * e for i, e in enumerate(env)])
                pan = 0.5 + (j - 1.5) * 0.12 + cents * 0.04
                mix(left, start, tone, 0.075 * (1 - pan))
                mix(right, start, tone, 0.075 * pan)


def sub(bus: array, duration: float, finale: float, first: float) -> None:
    for start, (root, _, _) in chords(duration, finale):
        begin, end = max(start, first), start + BAR
        if begin >= end:
            continue
        w = TAU * hz(root) / RATE
        env = envelope(end - begin + 0.15, 0.08, 0.2)
        mix(bus, begin, array("f", [(math.sin(w * i) + 0.15 * math.sin(2 * w * i)) * e
                                    for i, e in enumerate(env)]), 0.2)


def pluck_note(note: int) -> array:
    w = TAU * hz(note) / RATE
    return array("f", [(math.sin(w * i) + 0.25 * math.sin(2 * w * i) + 0.08 * math.sin(3 * w * i))
                       * min(1.0, i / 150) * math.exp(-12 * i / RATE) * min(1.0, (frames(0.35) - i) / 500)
                       for i in range(frames(0.35))])


def plucks(left: array, right: array, duration: float, finale: float, first: float, busy: float) -> None:
    bars = dict(chords(duration, finale))
    notes: dict[int, array] = {}
    dry_l, dry_r = silence(len(left)), silence(len(right))
    for t in grid(first, min(finale, duration) - 0.25, BEAT / 4):
        sixteenth = round(t / (BEAT / 4))
        step = sixteenth % 16
        # 8ths throughout; a few 16ths join at `busy`.
        if step % 2 and not (t >= busy and step in (7, 13, 15)):
            continue
        note = bars[sixteenth // 16 * BAR][2][ARP[step // 2]]
        tone = notes.get(note) or notes.setdefault(note, pluck_note(note))
        pan = 0.3 if step % 4 < 2 else 0.7
        gain = 0.02 if step % 2 else 0.032
        mix(dry_l, t, tone, gain * (1 - pan))
        mix(dry_r, t, tone, gain * pan)
    echo(dry_l, dry_r, frames(0.75 * BEAT), 0.35)  # dotted 8th
    mix(left, 0, dry_l)
    mix(right, 0, dry_r)


def echo(left: array, right: array, delay: int, feedback: float) -> None:
    """A ping-pong delay, in place: each side's repeat comes back on the other."""
    for i in range(delay, len(left)):
        left[i] += feedback * right[i - delay]
        right[i] += feedback * left[i - delay]


def sweep(length: float, high: float, low: float, fall: float, decay: float) -> array:
    """A sine dropping from `high` to `low` Hz, dying away."""
    n, phase = frames(length), 0.0
    out = silence(n)
    for i in range(n):
        t = i / RATE
        phase += TAU * (low + (high - low) * math.exp(-t / fall)) / RATE
        out[i] = math.sin(phase) * math.exp(-t / decay) * min(1.0, i / 120, (n - i) / 960)
    return out


def kicks(bus: array, pad_l: array, pad_r: array, times) -> None:
    kick = sweep(0.25, 110, 45, 0.04, 0.09)
    depth = 1 - 10 ** (-3 / 20)
    rise, fall = frames(0.008), frames(0.25)
    duck = [1 - depth * (i / rise if i < rise else 1 - (i - rise) / fall) for i in range(rise + fall)]
    for t in times:
        mix(bus, t, kick, 0.11)
        start = frames(t)
        for side in (pad_l, pad_r):
            for i, g in enumerate(duck[:max(0, len(side) - start)], start):
                side[i] *= g


def noise(rnd: random.Random, length: float, low: float, high: float, shape) -> array:
    """Band-limited noise; `low` and `high` are one-pole cutoffs, `shape(x)` the level for x in 0..1.
    `high` may be a function of x, for a filter that opens."""
    n = frames(length)
    out, a, b = silence(n), 0.0, 0.0
    k_low = 1 - math.exp(-TAU * low / RATE)
    for i in range(n):
        x = i / n
        cut = high(x) if callable(high) else high
        v = rnd.uniform(-1, 1)
        a += (1 - math.exp(-TAU * cut / RATE)) * (v - a)
        b += k_low * (a - b)
        out[i] = (a - b) * shape(x)
    return out


def ticks(left: array, right: array, rnd: random.Random, times) -> None:
    tick = noise(rnd, 0.04, 5000, 12000, lambda x: min(1.0, x * 40) * (1 - x) ** 4)
    for t in times:
        mix(left, t, tick, 0.012)
        mix(right, t, tick, 0.018)


def booms(left: array, right: array, rnd: random.Random, cuts: list[float], turns: list[float]) -> None:
    boom = sweep(1.0, 75, 38, 0.12, 0.3)
    for side in (left, right):
        # Separate noise per side makes the swell wide.
        swell = noise(rnd, 0.4, 900, 7000, lambda x: x * x * min(1.0, (1 - x) * 8))
        for t in cuts:
            mix(side, t, boom, 0.11)
            mix(side, t - 0.4, swell, 0.035)
        for t in turns:
            mix(side, t, boom, 0.06)


def riser(left: array, right: array, rnd: random.Random, finale: float) -> None:
    for side in (left, right):
        rise = noise(rnd, 1.5, 300, lambda x: 400 * 16 ** x, lambda x: x * x * min(1.0, (1 - x) * 15))
        mix(side, finale - 1.75, rise, 0.09)


def impact(left: array, right: array, finale: float) -> None:
    hit = sweep(2.0, 90, 36, 0.15, 0.6)
    for side in (left, right):
        mix(side, finale, hit, 0.65)


def bell(left: array, right: array, duration: float, finale: float) -> None:
    n = frames(max(0.0, duration - finale))
    for j, note in enumerate((62, 69, 73, 76, 78)):
        w = TAU * hz(note + 12) / RATE
        tone = array("f", [(math.sin(w * i) * math.exp(-i / (1.6 * RATE))
                            + 0.3 * math.sin(2.76 * w * i) * math.exp(-i / (0.35 * RATE)))
                           * min(1.0, i / 200) for i in range(n)])
        at = finale + j * 0.018  # a slight strum
        mix(left, at, tone, 0.034 * (0.75 - j * 0.12))
        mix(right, at, tone, 0.034 * (0.27 + j * 0.12))


def reverb(dry: array, spread: int, wet: float = 0.25) -> array:
    """Schroeder: 4 parallel combs into 2 allpasses; `spread` detunes one side's delays."""
    n = len(dry)
    total = silence(n)
    for delay in (1427, 1781, 1973, 2099):
        delay += spread
        line = silence(n)
        for i in range(delay, n):
            line[i] = dry[i - delay] + 0.8 * line[i - delay]
        total = array("f", map(add, total, line))
    for delay in (241 + spread // 3, 83 + spread // 5):
        out = silence(n)
        for i in range(n):
            back = total[i - delay] + 0.7 * out[i - delay] if i >= delay else 0.0
            out[i] = back - 0.7 * total[i]
        total = out
    # A quarter of the combs' sum keeps the wet signal about as loud as the dry.
    return array("f", [(1 - wet) * d + wet * 0.25 * w for d, w in zip(dry, total)])


def master(left: array, right: array) -> array:
    """Fade both ends, soft-clip, normalize to -1.5 dBFS; returns interleaved 16-bit."""
    n, fade_in, fade_out = len(left), frames(0.4), frames(1.2)
    for side in (left, right):
        for i in range(min(fade_in, n)):
            side[i] *= i / fade_in
        for i in range(min(fade_out, n)):
            side[n - 1 - i] *= (i / fade_out) ** 2
    peak = max(max(map(abs, left), default=0.0), max(map(abs, right), default=0.0)) or 1.0
    drive = 0.8  # gentle: the finale's impact sets the peak, the bed stays well under it
    scale = 32767 * 10 ** (-1.5 / 20) / math.tanh(drive)
    pcm = array("h", bytes(4 * n))
    for channel, side in enumerate((left, right)):
        pcm[channel::2] = array("h", [round(math.tanh(drive * v / peak) * scale) for v in side])
    return pcm


def render(out: Path, duration: float, cuts: list[float], finale: float, turns: list[float],
           build: tuple[float, float, float]) -> None:
    """Write `out`, a 16-bit stereo WAV of exactly round(duration * RATE) frames: a boom at each of
    `cuts`, a softer one at each of `turns`; the kicks, the ticks and a few 16ths join at `build`'s
    three times."""
    n, rnd = frames(duration), random.Random(7)
    cuts = sorted(cuts)
    first = cuts[0] if cuts else 0.0
    last_drum = min(finale - 0.5, duration)

    pad_l, pad_r, wet_l, wet_r, dry_l, dry_r, low = (silence(n) for _ in range(7))
    pad(pad_l, pad_r, duration, finale)
    sub(low, duration, finale, first)
    kick, tick, busy = build
    kicks(low, pad_l, pad_r, grid(kick, last_drum, BEAT))
    for side in (dry_l, dry_r):
        mix(side, 0, low)
    ticks(dry_l, dry_r, rnd, grid(tick, last_drum, BEAT, BEAT / 2))
    booms(dry_l, dry_r, rnd, cuts, turns)
    riser(dry_l, dry_r, rnd, finale)
    impact(dry_l, dry_r, finale)
    plucks(wet_l, wet_r, duration, finale, first, busy)
    bell(wet_l, wet_r, duration, finale)

    left = array("f", map(add, reverb(array("f", map(add, pad_l, wet_l)), 0), dry_l))
    right = array("f", map(add, reverb(array("f", map(add, pad_r, wet_r)), 53), dry_r))
    pcm = master(left, right)
    if sys.byteorder == "big":
        pcm.byteswap()  # WAV is little-endian
    with wave.open(str(out), "wb") as f:
        f.setnchannels(2)
        f.setsampwidth(2)
        f.setframerate(RATE)
        f.writeframes(pcm.tobytes())


if __name__ == "__main__":
    if len(sys.argv) != 2:
        sys.exit("usage: python3 tools/demo/music.py OUT.wav")
    render(Path(sys.argv[1]), 30, [2.5, 6, 9, 12, 15, 21, 25], 27)
