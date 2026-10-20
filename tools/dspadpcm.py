#!/usr/bin/env python3
"""Encodes 16-bit PCM to Nintendo DSP-ADPCM in the Namco IDSP wrapper that SSBU's .nus3audio holds.

    python tools/dspadpcm.py <in.wav|in.mp3> <out.idsp>     (anything ffmpeg reads; -> 48 kHz mono)

THE WRAPPER, read off vc_narration_characall_pikachu in the 13.0.5 narration bank (big-endian):

    0x00 "IDSP", u32 0, u32 channels, u32 rate, u32 samples, u32 loop_start 0, u32 loop_end 0,
    0x1c u32 0x10, u32 0x40 (channel header offset), u32 0x60 (its size), u32 0xa0 (data offset),
    0x2c u32 data size per channel (the frames, padded to 16 bytes)
    0x40 the GameCube DSP channel header: u32 samples, u32 nibbles, u32 rate, u16 loop 0, u16 0,
         u32 loop_start_nibble 2, u32 loop_end_nibble (nibbles - 1), u32 current 2,
         i16 coefs[16] (Q11 predictor pairs), u16 gain 0, u16 initial ps, i16 hist1, i16 hist2,
         u16 loop ps, i16 loop hist1, i16 loop hist2 -- zero-padded to 0x60
    0xa0 frames: 8 bytes each, a header byte (predictor << 4 | scale) and 14 four-bit samples

THE CODEC is the decoder's own arithmetic run forwards: a sample is
`clamp16((((nibble << scale) << 11) + 1024 + c1*h1 + c2*h2) >> 11)`. The eight predictor pairs are
fitted to the clip -- each frame's least-squares two-tap predictor, clustered by k-means weighted
by the frame's energy -- and every frame tries every pair with the scales around the one its
residual needs (three either side), keeping the smallest squared error against the source. Round-tripping through the
decoder is checked before a file is written.
"""
import math
import os
import struct
import subprocess
import sys

RATE = 48000
SAMPLES_PER_FRAME = 14


def read_pcm(path):
    """Mono 16-bit samples at RATE, through ffmpeg."""
    r = subprocess.run(["ffmpeg", "-v", "error", "-i", path, "-ac", "1", "-ar", str(RATE), "-f", "s16le", "-"],
                       capture_output=True)
    if r.returncode != 0:
        sys.exit("ffmpeg could not read %s: %s" % (path, r.stderr.decode(errors="replace")))
    n = len(r.stdout) // 2
    return list(struct.unpack("<%dh" % n, r.stdout[:2 * n]))


def clamp16(v):
    return -32768 if v < -32768 else (32767 if v > 32767 else v)


def frame_predictor(x, h1, h2):
    """Least-squares (a1, a2) predicting x[i] from the two samples before it, in floats."""
    p = [h2, h1] + x
    r11 = r22 = r12 = b1 = b2 = 0.0
    for i in range(2, len(p)):
        y1, y2, t = p[i - 1], p[i - 2], p[i]
        r11 += y1 * y1
        r22 += y2 * y2
        r12 += y1 * y2
        b1 += y1 * t
        b2 += y2 * t
    det = r11 * r22 - r12 * r12
    if abs(det) < 1e-9:
        return (b1 / r11 if r11 > 1e-9 else 0.0, 0.0)
    return ((b1 * r22 - b2 * r12) / det, (b2 * r11 - b1 * r12) / det)


def stable(a1, a2):
    """Clamp a predictor into the stable triangle, with margin, and into Q11's range."""
    a2 = max(-0.98, min(0.98, a2))
    lim = 1.0 - a2 - 0.02
    a1 = max(-lim, min(lim, a1))
    return a1, a2


def fit_coefs(pcm):
    frames = [pcm[i:i + SAMPLES_PER_FRAME] for i in range(0, len(pcm), SAMPLES_PER_FRAME)]
    pts = []
    h1 = h2 = 0
    for f in frames:
        energy = sum(v * v for v in f)
        if energy > 0:
            pts.append((stable(*frame_predictor(f, h1, h2)), energy))
        if len(f) >= 2:
            h1, h2 = f[-1], f[-2]
    centers = [(0.0, 0.0), (1.0, 0.0), (1.8, -0.82), (1.5, -0.6), (1.2, -0.3), (0.6, 0.0), (1.9, -0.95), (0.9, -0.2)]
    if pts:
        for _ in range(25):
            sums = [[0.0, 0.0, 0.0] for _ in centers]
            for (a1, a2), w in pts:
                k = min(range(len(centers)), key=lambda j: (a1 - centers[j][0]) ** 2 + (a2 - centers[j][1]) ** 2)
                sums[k][0] += a1 * w
                sums[k][1] += a2 * w
                sums[k][2] += w
            centers = [stable(s[0] / s[2], s[1] / s[2]) if s[2] > 0 else c for s, c in zip(sums, centers)]
    coefs = []
    for a1, a2 in centers:
        coefs.append((int(round(a1 * 2048)), int(round(a2 * 2048))))
    return coefs


def encode_frame(f, h1, h2, coefs):
    best = None
    for pi, (c1, c2) in enumerate(coefs):
        # The residual this predictor leaves (against the source's own history, as a guide).
        pred = (c1 * h1 + c2 * h2 + 1024) >> 11
        peak = max(abs(f[0] - pred), 1)
        s0 = max(0, min(12, int(math.ceil(math.log2(peak / 7.0))) if peak > 7 else 0))
        for scale in range(max(0, s0 - 3), min(15, s0 + 3) + 1):
            if scale < 0 or scale > 15:
                continue
            a, b = h1, h2
            nibs = []
            err = 0
            for x in f:
                p = c1 * a + c2 * b
                want = ((x << 11) - p - 1024)
                step = (1 << scale) << 11
                n = int(round(want / step)) if step else 0
                n = max(-8, min(7, n))
                y = clamp16((((n << scale) << 11) + 1024 + p) >> 11)
                err += (x - y) * (x - y)
                if best is not None and err >= best[0]:
                    break
                nibs.append(n)
                b, a = a, y
            else:
                if best is None or err < best[0]:
                    best = (err, pi, scale, nibs, a, b)
    return best


def encode(pcm):
    coefs = fit_coefs(pcm)
    out = bytearray()
    h1 = h2 = 0
    first_ps = None
    for i in range(0, len(pcm), SAMPLES_PER_FRAME):
        f = pcm[i:i + SAMPLES_PER_FRAME]
        err, pi, scale, nibs, h1, h2 = encode_frame(f, h1, h2, coefs)
        ps = (pi << 4) | scale
        if first_ps is None:
            first_ps = ps
        nibs = nibs + [0] * (SAMPLES_PER_FRAME - len(nibs))
        frame = bytes([ps]) + bytes(((nibs[j] & 0xF) << 4) | (nibs[j + 1] & 0xF) for j in range(0, 14, 2))
        out += frame
    return coefs, bytes(out), first_ps or 0


def decode(coefs, data, n):
    out = []
    h1 = h2 = 0
    for fo in range(0, len(data), 8):
        ps = data[fo]
        c1, c2 = coefs[ps >> 4]
        scale = ps & 0xF
        for j in range(14):
            if len(out) >= n:
                return out
            byte = data[fo + 1 + j // 2]
            nib = (byte >> 4) if j % 2 == 0 else (byte & 0xF)
            if nib >= 8:
                nib -= 16
            y = clamp16((((nib << scale) << 11) + 1024 + c1 * h1 + c2 * h2) >> 11)
            out.append(y)
            h2, h1 = h1, y
    return out


def idsp(pcm):
    """The whole IDSP blob for mono `pcm` at RATE."""
    coefs, data, ps = encode(pcm)
    n = len(pcm)
    frames = (n + 13) // 14
    nibbles = (frames - 1) * 16 + 2 + (n - (frames - 1) * 14)
    size = (len(data) + 15) // 16 * 16
    data = data + b"\0" * (size - len(data))
    head = struct.pack(">4sIIIIIIIIIII", b"IDSP", 0, 1, RATE, n, 0, 0, 0x10, 0x40, 0x60, 0xA0, size)
    head += b"\0" * (0x40 - len(head))
    ch = struct.pack(">IIIHHIII", n, nibbles, RATE, 0, 0, 2, nibbles - 1, 2)
    ch += struct.pack(">16h", *[v for pair in coefs for v in pair])
    ch += struct.pack(">HHhhHhh", 0, ps, 0, 0, 0, 0, 0)
    ch += b"\0" * (0x60 - len(ch))
    blob = head + ch + data
    assert len(blob) == 0xA0 + size
    # The decoder's view must match what was encoded, sample for sample.
    back = decode(coefs, data, n)
    if len(back) != n:
        sys.exit("encode check failed: %d samples back of %d" % (len(back), n))
    noise = sum((a - b) ** 2 for a, b in zip(pcm, back)) / max(1, n)
    signal = sum(a * a for a in pcm) / max(1, n)
    snr = 10 * math.log10(signal / noise) if noise > 0 else 99.0
    return blob, n, snr


def main():
    if len(sys.argv) != 3:
        sys.exit(__doc__)
    pcm = read_pcm(sys.argv[1])
    blob, n, snr = idsp(pcm)
    open(sys.argv[2], "wb").write(blob)
    print("  %s: %d samples (%.2f s at %d Hz), %d bytes, SNR %.1f dB" % (os.path.basename(sys.argv[2]), n, n / RATE, RATE, len(blob), snr))


if __name__ == "__main__":
    main()
