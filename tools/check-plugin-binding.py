"""Does a Skyline plugin bind its own functions to itself?

    python -I tools/check-plugin-binding.py <plugin.nro or .so>...          each module's self-references
    python -I tools/check-plugin-binding.py --clash <dir or files>...       names two modules both define

WHY THIS EXISTS (2026-10-21, the crash on clicking Training). skyline-rs's `#[skyline::hook]`
makes every hook function `#[no_mangle]`, and the skyline target links with `--export-dynamic` and
without `-Bsymbolic`. So a plugin's own `install_hook!` takes its hook's address THROUGH THE DYNAMIC
SYMBOL TABLE, and the loader resolves that name to the FIRST loaded module that defines it. Rat of
Doom's no-CSK roster code (charaslot/native.rs) used CSK's own function names; Rat loads first, so
CSK 5.0.7 installed Rat's `set_chara_color_ui` as its hook. Rat had never installed that one (CSK
was present, so Rat took the CSK route), its original was unset, and `call_original!` panicked on
the main thread as the CSS opened. The builder's fighters were worse off: seven of them export the
same `get_param_float`, `is_flag`, `change_status_request`..., so every one of them installed the
first one's hooks, and their own never ran.

A module linked with `-Bsymbolic` (each crate's build.rs) resolves its own names at link time, and
this reports nothing for it. `--clash` lists the names several modules define: harmless between
modules that are all -Bsymbolic, but a module that is not (a third-party plugin) still binds to
whichever copy loaded first.

Exit status 1 when a module references one of its own exported functions by name (or, with
--clash, when a clashing name is referenced by name by any module that defines it)."""
import os
import struct
import sys
from collections import defaultdict

R_NONE = 0
# `main` is looked up per module by Skyline itself, never through another module. skyline-rs's
# `__custom_init`/`__custom_fini` are every plugin's DT_INIT/DT_FINI; smashline reaches its fini by
# name, so it binds to the first plugin's, but a fini runs only when a module unloads, which a
# plugin never does.
SKIP = {"main", "__custom_init", "__custom_fini"}


def load(path):
    d = open(path, "rb").read()
    if d[:4] == b"\x7fELF":
        return elf(d)
    return nro(d, path)


def dyn_tables(d, dyn, v2o):
    tags = defaultdict(list)
    i = dyn
    while True:
        tag, val = struct.unpack_from("<qQ", d, i)
        i += 16
        if tag == 0:
            break
        tags[tag].append(val)
    t = {k: v[0] for k, v in tags.items()}
    symtab, strtab = v2o(t[6]), v2o(t[5])
    if 4 in t:
        n, = struct.unpack_from("<I", d, v2o(t[4]) + 4)
    elif 0x6FFFFEF5 in t:
        g = v2o(t[0x6FFFFEF5])
        nbuckets, symoffset, bloom_size, shift = struct.unpack_from("<IIII", d, g)
        buckets = g + 16 + bloom_size * 8
        chains = buckets + nbuckets * 4
        last = max(struct.unpack_from("<%dI" % nbuckets, d, buckets)) if nbuckets else 0
        if last < symoffset:
            n = symoffset
        else:
            while True:
                h, = struct.unpack_from("<I", d, chains + (last - symoffset) * 4)
                if h & 1:
                    break
                last += 1
            n = last + 1
    else:
        n = (strtab - symtab) // 24
    syms = [None]
    for k in range(1, n):
        st_name, st_info, st_other, st_shndx, st_value, st_size = struct.unpack_from("<IBBHQQ", d, symtab + k * 24)
        end = d.index(b"\0", strtab + st_name)
        syms.append((d[strtab + st_name:end].decode("utf-8", "replace"), st_info >> 4, st_info & 0xF, st_shndx != 0))
    refs = set()
    for at, size in ((7, 8), (0x17, 2)):  # DT_RELA/DT_RELASZ, DT_JMPREL/DT_PLTRELSZ
        if at not in t:
            continue
        o = v2o(t[at])
        total = t[size] if size in t else 0
        for j in range(total // 24):
            r_off, r_info, r_add = struct.unpack_from("<QQq", d, o + j * 24)
            s = r_info >> 32
            if s and s < len(syms):
                refs.add(s)
    return syms, refs


def nro(d, path):
    mod0, = struct.unpack_from("<I", d, 4)
    if d[mod0:mod0 + 4] != b"MOD0":
        raise SystemExit("%s: not an NRO (no MOD0)" % path)
    dyn_rel, = struct.unpack_from("<i", d, mod0 + 4)
    return dyn_tables(d, mod0 + dyn_rel, lambda v: v)


def elf(d):
    phoff, = struct.unpack_from("<Q", d, 0x20)
    phentsize, phnum = struct.unpack_from("<HH", d, 0x36)
    loads, dyn = [], None
    for i in range(phnum):
        typ, flags, off, vaddr, paddr, filesz, memsz, align = struct.unpack_from("<IIQQQQQQ", d, phoff + i * phentsize)
        if typ == 1:
            loads.append((vaddr, off, filesz))
        elif typ == 2:
            dyn = off

    def v2o(v):
        for vaddr, off, filesz in loads:
            if vaddr <= v < vaddr + filesz:
                return off + v - vaddr
        raise ValueError(hex(v))
    return dyn_tables(d, dyn, v2o)


def exported(syms):
    return {s[0] for s in syms[1:] if s[3] and s[1] in (1, 2) and s[0]}


def self_refs(syms, refs):
    """Functions this module defines and exports AND reaches by name: interposable."""
    return sorted({syms[i][0] for i in refs if syms[i][3] and syms[i][2] == 2 and syms[i][1] in (1, 2)} - SKIP)


def files(args):
    out = []
    for a in args:
        if os.path.isdir(a):
            out += sorted(os.path.join(a, f) for f in os.listdir(a) if f.endswith(".nro"))
        else:
            out.append(a)
    return out


def main(argv):
    clash = "--clash" in argv
    paths = files([a for a in argv if a != "--clash"])
    if not paths:
        print(__doc__)
        return 2
    mods = {}
    bad = False
    for p in paths:
        syms, refs = load(p)
        mods[os.path.basename(p)] = (syms, refs)
        if not clash:
            s = self_refs(syms, refs)
            if s:
                bad = True
                print("%s: reaches %d of its own functions by name, so another plugin's copy can replace them: %s"
                      % (os.path.basename(p), len(s), ", ".join(s[:12]) + (" ..." if len(s) > 12 else "")))
            else:
                print("%s: binds its own functions to itself" % os.path.basename(p))
    if clash:
        by = defaultdict(list)
        for m, (syms, refs) in mods.items():
            for name in exported(syms) - SKIP:
                by[name].append(m)
        for name in sorted(n for n, ms in by.items() if len(ms) > 1):
            reached = [m for m in by[name] if name in self_refs(*mods[m])]
            if reached:
                bad = True
            print("%-40s defined by %s%s" % (name, ", ".join(by[name]),
                                             "; reached by name in " + ", ".join(reached) if reached else ""))
    return 1 if bad else 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
