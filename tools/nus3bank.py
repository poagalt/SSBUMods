#!/usr/bin/env python3
"""Reads and rebuilds `.nus3bank` TONE tables and `.tonelabel` files, for growing a sound bank.

    python tools/nus3bank.py tones <bank.nus3bank>        list every tone: index, kind, name, children

A bank is three files, and an entry has to exist in all three to be playable:

    .nus3audio   the audio, one entry per tone, IN TONE ORDER   (tools/nus3audio.py)
    .nus3bank    the TONE table: playback settings per tone     (this file)
    .tonelabel   label hash -> tone index, which PLAY_SE looks up (this file)

THE LAYOUT, read off 13.0.4/13.0.5 fighter banks pulled from the console and checked across all 63
of them in work/sound/arc (2026-10-20), little-endian:

    "NUS3" u32 size(file - 8)
    "BANKTOC " u32 toc_size, u32 n, (tag[4], u32 size)[n]       then the n sections, each
    tag[4] u32 size, body[size]                                  in TOC order

The sections seen are PROP BINF GRP DTON TONE MARK JUNK PACK; Incineroar's bank has no MARK, so
none is assumed. GRP (673 named mixer groups) and DTON (default tones) are BYTE-IDENTICAL across
fighter banks, which is what makes a donor's tone record valid in Pikachu's bank as it stands: the
group indices inside a record (e.g. 0x29a 0x278 0x289) name the same groups in both.

TONE body: u32 count, then (u32 offset, u32 size)[count] with offsets from the body start, then the
records packed in order. TONE i plays .nus3audio entry i -- every bank's tone names and audio names
agree index for index -- so a record has no track field and is linked by position.

A record is u32 0, u32 kind, then for kind 0x7f (a CONTAINER) a u8 name length at +8, and for the
plain kinds (0x87e7ffff and the flagged 0x97e7ffff / 0xa7e7ffff) a further u32 and the length at
+12; the name is NUL-terminated and padded to 4. A container then has u32 type, u32 payload_size and
a payload of 4-word children whose 4th word is a TONE INDEX in the same bank:

    type 1 (play together)   payload = 0xffffffff, n, then n x (u32 flag, u32 0, f32 weight, u32 index)
    type 3 (pick one)        payload = n, 0, then n x (u32 ?, f32 cumulative p, u32 1, u32 index)

So a container copied into another bank must bring its children with it, re-indexed. 66 of the
3,486 tone records across the pulled banks are containers.

.tonelabel: u32 1, u32 count, then (u32 crc32(lowercase name), u32 len | index << 8)[count], sorted
by the hash40 value (len << 32 | crc). Every tone is labelled. Checked against Pikachu's, Byleth's
and Incineroar's: all 61 / 156 / 110 entries reproduce exactly.
"""
import struct
import sys
import zlib

CONTAINER = 0x7F


def sections(d):
    """[(tag, body_offset, size)] in file order."""
    if d[:4] != b"NUS3" or d[8:16] != b"BANKTOC ":
        raise ValueError("not a nus3bank")
    n = struct.unpack_from("<I", d, 20)[0]
    off = 24 + 8 * n
    out = []
    for i in range(n):
        tag = bytes(d[24 + 8 * i:28 + 8 * i])
        size = struct.unpack_from("<I", d, 28 + 8 * i)[0]
        if bytes(d[off:off + 4]) != tag or struct.unpack_from("<I", d, off + 4)[0] != size:
            raise ValueError("section %r header disagrees with the TOC" % tag)
        out.append((tag, off + 8, size))
        off += 8 + size
    if off != len(d):
        raise ValueError("sections end at %d, file is %d" % (off, len(d)))
    return out


def tone(rec):
    """Decode one TONE record: (kind, name, children_index_word_offsets or None)."""
    kind = struct.unpack_from("<I", rec, 4)[0]
    at = 8 if kind == CONTAINER else 12
    nl = rec[at]
    name = bytes(rec[at + 1:at + nl]).decode("ascii")
    if kind != CONTAINER:
        return kind, name, None
    p = (at + 1 + nl + 3) // 4 * 4
    typ, plen = struct.unpack_from("<II", rec, p)
    words = struct.unpack_from("<%dI" % (plen // 4), rec, p + 8)
    if typ == 1:
        if words[0] != 0xFFFFFFFF:
            raise ValueError("%s: type 1 container without its 0xffffffff" % name)
        n = words[1]
    elif typ == 3:
        n = words[0]
    else:
        raise ValueError("%s: container type %d is not one this reads" % (name, typ))
    if plen != 8 + 16 * n:
        raise ValueError("%s: %d children do not fill a %d-byte payload" % (name, n, plen))
    return kind, name, [p + 8 + 4 * (2 + 4 * j + 3) for j in range(n)]


def tones(d):
    """[(name, record_bytes, kind, child_offsets)] for the bank's TONE table, in index order."""
    tone_sec = [s for s in sections(d) if s[0] == b"TONE"]
    if len(tone_sec) != 1:
        raise ValueError("no single TONE section")
    _, body, size = tone_sec[0]
    count = struct.unpack_from("<I", d, body)[0]
    out = []
    for i in range(count):
        o, sz = struct.unpack_from("<II", d, body + 4 + 8 * i)
        rec = bytes(d[body + o:body + o + sz])
        kind, name, kids = tone(rec)
        out.append((name, rec, kind, kids))
    return out


def children(rec, kids):
    return [struct.unpack_from("<I", rec, k)[0] for k in kids]


def reindex(rec, kids, mapping):
    """The record with each child index replaced through `mapping` (old index -> new)."""
    b = bytearray(rec)
    for k in kids:
        old = struct.unpack_from("<I", b, k)[0]
        struct.pack_into("<I", b, k, mapping[old])
    return bytes(b)


def build(d, records):
    """The bank `d` with its TONE table replaced by `records` (bytes each). Every other section is
    kept byte for byte, except JUNK, which is resized so PACK's body keeps its 64-byte alignment."""
    secs = sections(d)
    table = struct.pack("<I", len(records))
    off = 4 + 8 * len(records)
    for r in records:
        if len(r) % 4:
            raise ValueError("a TONE record is not 4-byte sized")
        table += struct.pack("<II", off, len(r))
        off += len(r)
    tone_body = table + b"".join(records)
    bodies = []
    for tag, body, size in secs:
        bodies.append([tag, tone_body if tag == b"TONE" else bytes(d[body:body + size])])
    # PACK alignment: as the original file had it, mod 64.
    want = None
    for tag, body, size in secs:
        if tag == b"PACK":
            want = body % 64
    head = 24 + 8 * len(bodies)
    if want is not None and any(t == b"JUNK" for t, _ in bodies):
        pos = head
        for i, (tag, body) in enumerate(bodies):
            if tag == b"JUNK":
                junk_at = pos
            if tag == b"PACK":
                pack_body = pos + 8
            pos += 8 + len(body)
        ji = [i for i, (t, _) in enumerate(bodies) if t == b"JUNK"][0]
        cur = len(bodies[ji][1])
        shift = (want - pack_body) % 64
        bodies[ji][1] = b"\0" * (cur + shift if cur + shift >= 4 else cur + shift + 64)
    toc = b"".join(tag + struct.pack("<I", len(body)) for tag, body in bodies)
    rest = b"".join(tag + struct.pack("<I", len(body)) + body for tag, body in bodies)
    banktoc = b"BANKTOC " + struct.pack("<II", 4 + len(toc), len(bodies)) + toc
    out = banktoc + rest
    return b"NUS3" + struct.pack("<I", len(out)) + out


def tonelabel(names):
    """A .tonelabel for tones named `names`, index = position."""
    ents = []
    for i, n in enumerate(names):
        low = n.lower().encode("ascii")
        if len(low) > 0xFF:
            raise ValueError("label too long: %s" % n)
        ents.append(((len(low) << 32) | zlib.crc32(low), zlib.crc32(low), len(low) | (i << 8)))
    ents.sort()
    if len({e[0] for e in ents}) != len(ents):
        raise ValueError("two tones share a label hash")
    return struct.pack("<II", 1, len(ents)) + b"".join(struct.pack("<II", c, li) for _, c, li in ents)


def read_tonelabel(t):
    ver, cnt = struct.unpack_from("<II", t, 0)
    return {struct.unpack_from("<I", t, 8 + 8 * i)[0]: struct.unpack_from("<I", t, 12 + 8 * i)[0] >> 8
            for i in range(cnt)}


def main():
    if len(sys.argv) == 3 and sys.argv[1] == "tones":
        d = open(sys.argv[2], "rb").read()
        for i, (name, rec, kind, kids) in enumerate(tones(d)):
            extra = "" if kids is None else "  -> %s" % children(rec, kids)
            print("%4d  %-10s %s%s" % (i, "container" if kind == CONTAINER else hex(kind), name, extra))
        return
    sys.exit(__doc__)


if __name__ == "__main__":
    main()
