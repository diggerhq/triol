#!/usr/bin/env python3
"""Offline checks for I02 tooling, no Darling build needed.

Positive: inventory.py reads synthesized thin and fat arm64 Mach-O dylibs
(install name, deps, re-exports); table.py + verify.py accept rows from it.
Negative controls: a row the build did not produce, a real image with the wrong\ninstall name or type, and a failure missing from the build log are rejected by name.
"""
import json, os, struct, subprocess, sys, tempfile

HERE = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))


def dylib_cmd(cmd, name):
    name = name.encode() + b"\0"
    size = (24 + len(name) + 7) & ~7
    return struct.pack("<6I", cmd, size, 24, 2, 0x10000, 0x10000) + name.ljust(size - 24, b"\0")


def macho(cpu, ftype, cmds):
    body = b"".join(cmds)
    return struct.pack("<8I", 0xFEEDFACF, cpu, 0, ftype, len(cmds), len(body), 0, 0) + body


def run(*a):
    return subprocess.run([sys.executable, "-I", *a], capture_output=True, text=True)


def main():
    t = tempfile.mkdtemp()
    b = os.path.join(t, "build", "src", "external", "libfoo")
    os.makedirs(b)
    arm = macho(0x0100000C, 6, [dylib_cmd(0xD, "/usr/lib/libfoo.dylib"), dylib_cmd(0xC, "/usr/lib/libSystem.B.dylib"),
                                dylib_cmd(0x8000001F, "/usr/lib/system/libbar.dylib")])
    open(os.path.join(b, "libfoo.dylib"), "wb").write(arm)
    x86 = macho(0x01000007, 6, [dylib_cmd(0xD, "/usr/lib/libfat.dylib")])
    armf = macho(0x0100000C, 6, [dylib_cmd(0xD, "/usr/lib/libfat.dylib")])
    hdr = struct.pack(">2I", 0xCAFEBABE, 2) + struct.pack(">5I", 0x01000007, 3, 4096, len(x86), 12) \
        + struct.pack(">5I", 0x0100000C, 0, 8192, len(armf), 12)
    fat = hdr.ljust(4096, b"\0") + x86.ljust(4096, b"\0") + armf
    open(os.path.join(b, "libfat.dylib"), "wb").write(fat)
    open(os.path.join(b, "notes.txt"), "w").write("not mach-o")
    src = os.path.join(t, "src")
    os.makedirs(os.path.join(src, "src", "external", "libfoo"))
    open(os.path.join(src, "src", "external", "libfoo", "LICENSE"), "w").write("SPDX-License-Identifier: MIT\n")
    subs = os.path.join(t, "subs.txt")
    open(subs, "w").write(" 0123abc src/external/libfoo (heads/x)\n")

    inv, table = os.path.join(t, "inv.json"), os.path.join(t, "table.json")
    r = run(os.path.join(HERE, "inventory.py"), os.path.join(t, "build"), inv)
    assert r.returncode == 0, r.stderr
    imgs = {i["path"]: i for i in json.load(open(inv))["images"]}
    assert set(imgs) == {"src/external/libfoo/libfoo.dylib", "src/external/libfoo/libfat.dylib"}, imgs
    foo = imgs["src/external/libfoo/libfoo.dylib"]["slices"][0]
    assert foo["arch"] == "arm64" and foo["id"] == "/usr/lib/libfoo.dylib", foo
    assert foo["deps"] == ["/usr/lib/libSystem.B.dylib"] and foo["reexports"] == ["/usr/lib/system/libbar.dylib"], foo
    assert [s["arch"] for s in imgs["src/external/libfoo/libfat.dylib"]["slices"]] == ["x86_64", "arm64"]

    r = run(os.path.join(HERE, "table.py"), inv, src, subs, table)
    assert r.returncode == 0, r.stderr
    rows = json.load(open(table))["rows"]
    assert len(rows) == 2 and all(x["license"] == "MIT" and x["source_rev"] == "0123abc" for x in rows), rows
    r = run(os.path.join(HERE, "verify.py"), table, inv)
    assert r.returncode == 0, r.stdout
    print("PASS positive: inventory, table and verify agree on 2 arm64 dylibs")

    # Negative control: a row the build never produced.
    rows.append(dict(rows[0], image="src/external/libfoo/libinvented.dylib", install_name="/usr/lib/libinvented.dylib"))
    json.dump({"rows": rows}, open(table, "w"))
    r = run(os.path.join(HERE, "verify.py"), table, inv)
    assert r.returncode == 1 and "REJECT not reproduced by build: src/external/libfoo/libinvented.dylib" in r.stdout, r.stdout
    print("PASS negative: unreproduced row rejected by name")

    # Negative control: a real image path whose install name or type the build does not match.
    for field, value in (("install_name", "/usr/lib/libwrong.dylib"), ("type", "bundle")):
        bad = [dict(x) for x in rows[:2]]
        bad[0][field] = value
        json.dump({"rows": bad}, open(table, "w"))
        r = run(os.path.join(HERE, "verify.py"), table, inv)
        assert r.returncode == 1 and f"REJECT not reproduced by build: {bad[0]['image']}" in r.stdout, (field, r.stdout)
    print("PASS negative: row with wrong install name or type rejected by name")

    # Negative control: a failure the build log does not record.
    log = os.path.join(t, "ninja.log")
    open(log, "w").write("[1/2] Linking x\nFAILED: src/a/real\nld: library not found for -lX\n")
    r = run(os.path.join(HERE, "table.py"), inv, src, subs, table, log, os.path.join(t, "TABLE.md"))
    assert r.returncode == 0, r.stderr
    doc = json.load(open(table))
    assert doc["failures"] == [{"target": "src/a/real", "cause": "ld: library not found for -lX"}], doc["failures"]
    assert run(os.path.join(HERE, "verify.py"), table, inv, log).returncode == 0
    doc["failures"].append({"target": "src/a/invented", "cause": "x"})
    json.dump(doc, open(table, "w"))
    r = run(os.path.join(HERE, "verify.py"), table, inv, log)
    assert r.returncode == 1 and "REJECT failure not in build log: src/a/invented" in r.stdout, r.stdout
    print("PASS negative: failure missing from build log rejected by name")


if __name__ == "__main__":
    main()
