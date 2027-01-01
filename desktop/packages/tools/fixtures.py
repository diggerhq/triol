#!/usr/bin/env python3
"""Assemble the H03 app, volume and disk images, and the negative cases (original, Apache-2.0).

usage: fixtures.py FIXTURES_DIR OUT

Writes OUT/Hello (universal), OUT/app/, OUT/Hello.hfs, OUT/Hello.dmg and OUT/cases/<name>.dmg
for every case in vectors/h03-v0.json. Each negative case changes one thing in an otherwise
good build, so the expected error names the fault the case plants.
"""
import copy
import json
import os
import shutil
import struct
import sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import h03img as H  # noqa: E402

fx, out = sys.argv[1], sys.argv[2]
pkg = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
rd = lambda p: open(os.path.join(out, p), "rb").read()  # noqa: E731

hello = rd("hello.arm64")
arm64e = H.set_subtype(rd("decoy.arm64e"), 2)
x86 = rd("decoy.x86_64")
assert H.macho_cpu(hello) == (0x0100000C, 0)
assert H.macho_cpu(arm64e) == (0x0100000C, 2)
assert H.macho_cpu(x86)[0] == 0x01000007


def slices(*names):
    table = {"x86_64": (0x01000007, 3, x86), "arm64e": (0x0100000C, 2, arm64e),
             "arm64": (0x0100000C, 0, hello)}
    return [table[n] for n in names]


universal = H.fat(slices("x86_64", "arm64e", "arm64"))
open(os.path.join(out, "Hello"), "wb").write(universal)
info = open(os.path.join(fx, "Info.plist"), "rb").read()


def tree(exe=universal, plist=info, exe_name="Hello", exe_mode=0o755, extra=None):
    """The Hello volume as H.Node objects; extra(root, nodes) edits it in place."""
    N = H.Node
    root = N("", "dir", mode=H.S_IFDIR | 0o755)
    app = N("Hello.app", "dir", mode=H.S_IFDIR | 0o755)
    contents = N("Contents", "dir", mode=H.S_IFDIR | 0o755)
    macos = N("MacOS", "dir", mode=H.S_IFDIR | 0o755)
    res = N("Resources", "dir", mode=H.S_IFDIR | 0o755)
    exe_node = N(exe_name, "file", exe, H.S_IFREG | exe_mode)
    plist_node = N("Info.plist", "file", plist, H.S_IFREG | 0o644)
    macos.children = [exe_node]
    res.children = [N("greeting.txt", "file", b"Hello from a Tirol H03 fixture.\n", H.S_IFREG | 0o644)]
    contents.children = [plist_node, macos, N("PkgInfo", "file", b"APPL????", H.S_IFREG | 0o644), res]
    app.children = [contents]
    root.children = [
        N("Applications", "link", b"/Applications", H.S_IFLNK | 0o755, b"slnk", b"rhap"),
        app,
        N("README.txt", "file", b"Drag Hello to Applications.\n", H.S_IFREG | 0o644),
    ]
    nodes = {"root": root, "app": app, "contents": contents, "macos": macos, "exe": exe_node,
             "plist": plist_node}
    if extra:
        extra(root, nodes)
    return root


# Host copy of the tree, for 7-Zip comparison.
app_dir = os.path.join(out, "app")
shutil.rmtree(app_dir, ignore_errors=True)


def materialise(node, path):
    for c in node.children:
        p = os.path.join(path, c.name)
        if c.kind == "dir":
            os.makedirs(p)
            materialise(c, p)
        elif c.kind == "link":
            os.symlink(c.data.decode(), p)
        else:
            open(p, "wb").write(c.data)
            os.chmod(p, c.mode & 0o777)


os.makedirs(app_dir)
materialise(tree(), app_dir)
hfs = H.hfs(tree())
open(os.path.join(out, "Hello.hfs"), "wb").write(hfs)
open(os.path.join(out, "Hello.dmg"), "wb").write(H.udif(hfs))
# Same app on an H+ (case-folding) volume: the reader must accept both signatures.
open(os.path.join(out, "HelloHPlus.dmg"), "wb").write(H.udif(H.hfs(tree(), hfsx=False)))


# ---- negative and variant cases -------------------------------------------------------------

def plist_with(body):
    return (b'<?xml version="1.0" encoding="UTF-8"?>\n<plist version="1.0">\n' + body + b"\n</plist>\n")


def info_replace(a, b):
    assert a in info
    return info.replace(a, b)


def many_files(root, nodes):
    # Enough entries to need several catalog leaves and an index node.
    nodes["res"] = [c for c in nodes["contents"].children if c.name == "Resources"][0]
    for i in range(120):
        nodes["res"].children.append(H.Node("strings-%03d-%s.txt" % (i, "x" * 40), "file", b"s%d\n" % i,
                                            H.S_IFREG | 0o644))


def exe_symlink(root, nodes):
    nodes["macos"].children = [H.Node("Hello", "link", b"../../../README.txt", H.S_IFLNK | 0o755, b"slnk", b"rhap")]


def two_apps(root, nodes):
    other = copy.deepcopy(nodes["app"])
    other.name = "Other.app"
    root.children.append(other)


def app_symlink(root, nodes):
    root.children = [c for c in root.children if c.name != "Hello.app"]
    root.children.append(H.Node("Hello.app", "link", b"/Applications/Hello.app", H.S_IFLNK | 0o755, b"slnk", b"rhap"))


def dup_name(root, nodes):
    nodes["macos"].children.append(H.Node("Hello", "file", b"dup", H.S_IFREG | 0o755))


def no_exe(root, nodes):
    nodes["macos"].children = []


def chunk_compress(chunks):
    for c in chunks:
        if c[0] == 1:
            c[0] = 0x80000005
            return


def chunk_len(chunks):
    for c in chunks:
        if c[0] == 1:
            c[4] -= 512
            return


def chunk_gap(chunks):
    # Drop the first zero run: the chunks no longer cover the disk.
    for i, c in enumerate(chunks):
        if c[0] == 2:
            del chunks[i]
            return
    raise AssertionError("no zero chunk")


def chunk_outside(chunks):
    for c in chunks:
        if c[0] == 1:
            c[3] += 1 << 30
            return


def xml_dupkey(x):
    return x.replace(b"<key>resource-fork</key>", b"<key>resource-fork</key>\n\t<string/>\n\t<key>resource-fork</key>", 1)


def dmg(tree_kw=None, hfs_mut=None, udif_mut=None, hfsx=True):
    return H.udif(H.hfs(tree(**(tree_kw or {})), hfsx=hfsx, mut=hfs_mut), udif_mut)


def raw_edit(blob, fn):
    b = bytearray(blob)
    fn(b)
    return bytes(b)


def koly_version(b):
    b[-512 + 4:-512 + 8] = struct.pack(">I", 5)


def koly_segments(b):
    b[-512 + 56:-512 + 64] = struct.pack(">II", 1, 2)


def koly_rsrc(b):
    b[-512 + 40:-512 + 56] = struct.pack(">QQ", 0, 16)


def encrypted_header(blob):
    # An encrypted image has no koly trailer; it starts with "encrcdsa".
    return b"encrcdsa" + struct.pack(">I", 2) + blob[12:-512] + b"\0" * 512


good = rd("Hello.dmg")
builders = {
    "hello": lambda: good,
    "hello_hplus": lambda: rd("HelloHPlus.dmg"),
    "hello_multileaf": lambda: dmg({"extra": many_files}),
    # UDIF container
    "encrypted_encrcdsa": lambda: encrypted_header(good),
    "encrypted_cdsaencr": lambda: good[:-512] + b"cdsaencr" + good[-504:],
    "truncated": lambda: good[:-100],
    "compressed_chunk": lambda: dmg(udif_mut={"chunk_edits": [chunk_compress]}),
    "segmented": lambda: raw_edit(good, koly_segments),
    "koly_version": lambda: raw_edit(good, koly_version),
    "resource_fork": lambda: raw_edit(good, koly_rsrc),
    "partition_map": lambda: dmg(udif_mut={"partitions": 2}),
    "data_fork_length": lambda: dmg(udif_mut={"data_len_extra": 512}),
    "koly_sectors": lambda: dmg(udif_mut={"koly_sectors_extra": 8}),
    "blkx_sectors": lambda: dmg(udif_mut={"mish_sectors_extra": 8}),
    "chunk_length": lambda: dmg(udif_mut={"chunk_edits": [chunk_len]}),
    "chunk_gap": lambda: dmg(udif_mut={"chunk_edits": [chunk_gap]}),
    "chunk_outside": lambda: dmg(udif_mut={"chunk_edits": [chunk_outside]}),
    "data_checksum": lambda: dmg(udif_mut={"data_crc_xor": 1}),
    "xml_duplicate_key": lambda: dmg(udif_mut={"xml_edit": xml_dupkey}),
    "xml_unclosed": lambda: dmg(udif_mut={"xml_edit": lambda x: x.replace(b"</plist>", b"")}),
    # HFS+ volume
    "hfs_signature": lambda: dmg(hfs_mut={"signature": b"HZ"}),
    "hfs_journaled": lambda: dmg(hfs_mut={"vol_attr_or": 0x2000}),
    "hfs_inconsistent": lambda: dmg(hfs_mut={"vol_attr_or": 0x800}),
    "hfs_block_count": lambda: dmg(hfs_mut={"total_extra": 64}),
    "hfs_leaf_records": lambda: dmg({"extra": many_files}, hfs_mut={"leaf_records_extra": 1}),
    "hfs_leaf_loop": lambda: dmg({"extra": many_files}, hfs_mut={"leaf_loop": 1}),
    "exe_size_past_extent": lambda: dmg(hfs_mut={"file_size_extra": {"Hello": 1 << 20}}),
    "exe_extent_outside": lambda: dmg(hfs_mut={"file_extents": {"Hello": [(1 << 20, 64)]},
                                               "file_blocks_extra": {"Hello": 0}}),
    "exe_extents_overflow": lambda: dmg(hfs_mut={"file_blocks_extra": {"Hello": 1}}),
    "exe_compressed": lambda: dmg(hfs_mut={"compressed": ["Hello"]}),
    "duplicate_catalog_name": lambda: dmg({"extra": dup_name}),
    # Bundle
    "two_apps": lambda: dmg({"extra": two_apps}),
    "app_symlink": lambda: dmg({"extra": app_symlink}),
    "exe_symlink": lambda: dmg({"extra": exe_symlink}),
    "exe_missing": lambda: dmg({"extra": no_exe}),
    "exe_not_executable": lambda: dmg({"exe_mode": 0o644}),
    "exec_parent": lambda: dmg({"plist": info_replace(b"<string>Hello</string>\n\t<key>CFBundleIdentifier",
                                                      b"<string>../../../README.txt</string>\n\t<key>CFBundleIdentifier")}),
    "exec_slash": lambda: dmg({"plist": info_replace(b"<string>Hello</string>\n\t<key>CFBundleIdentifier",
                                                     b"<string>MacOS/Hello</string>\n\t<key>CFBundleIdentifier")}),
    "exec_dotdot": lambda: dmg({"plist": info_replace(b"<string>Hello</string>\n\t<key>CFBundleIdentifier",
                                                      b"<string>..</string>\n\t<key>CFBundleIdentifier")}),
    "plist_duplicate_key": lambda: dmg({"plist": info_replace(b"<key>CFBundleName</key>",
                                                              b"<key>CFBundleVersion</key>\n\t<string>2</string>\n\t<key>CFBundleName</key>")}),
    "plist_unclosed": lambda: dmg({"plist": info.replace(b"</dict>\n</plist>", b"</dict>\n")}),
    "plist_binary": lambda: dmg({"plist": b"bplist00\xd1\x01\x02_\x10\x12CFBundleExecutableUHello\x08\x0b\x20\x00\x00\x00\x00\x00\x00\x01\x01\x00\x00\x00\x00\x00\x00\x00\x03\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x26"}),
    "plist_bad_entity": lambda: dmg({"plist": info_replace(b"<string>Hello</string>\n\t<key>CFBundlePackageType",
                                                           b"<string>Hel&bogus;lo</string>\n\t<key>CFBundlePackageType")}),
    "plist_not_appl": lambda: dmg({"plist": info_replace(b"<string>APPL</string>", b"<string>BNDL</string>")}),
    "plist_no_executable": lambda: dmg({"plist": info_replace(b"\t<key>CFBundleExecutable</key>\n\t<string>Hello</string>\n", b"")}),
    "plist_array_root": lambda: dmg({"plist": plist_with(b"<array><string>Hello</string></array>")}),
    # Slices
    "thin_arm64": lambda: dmg({"exe": hello}),
    "arm64e_only": lambda: dmg({"exe": H.fat(slices("x86_64", "arm64e"))}),
    "x86_64_only": lambda: dmg({"exe": H.fat(slices("x86_64"))}),
    "thin_x86_64": lambda: dmg({"exe": x86}),
    "slice_overlap": lambda: dmg({"exe": H.fat(slices("x86_64", "arm64"), mut={"size_delta": {0: 1 << 14}})}),
    "slice_misaligned": lambda: dmg({"exe": H.fat(slices("x86_64", "arm64"), mut={"offset_delta": {1: 8}})}),
    "slice_outside": lambda: dmg({"exe": H.fat(slices("x86_64", "arm64"), mut={"size_delta": {1: 1 << 20}})}),
    "slice_duplicate": lambda: dmg({"exe": H.fat(slices("arm64", "arm64"))}),
    "slice_header_mismatch": lambda: dmg({"exe": H.fat([(0x0100000C, 0, x86)])}),
    "slice_dylib": lambda: dmg({"exe": H.fat([(0x0100000C, 0, rd("libSystem.B.dylib"))])}),
}

def catalog_depth(vol):
    start = struct.unpack_from(">I", vol, 1024 + 272 + 16)[0] * H.BS  # catalog extent 0
    return struct.unpack_from(">H", vol, start + 14)[0]


assert catalog_depth(hfs) == 1
assert catalog_depth(H.hfs(tree(extra=many_files))) >= 2, "multileaf case needs an index node"

vec = json.load(open(os.path.join(pkg, "vectors", "h03-v0.json")))
names = [c["name"] for c in vec["cases"]]
assert sorted(names) == sorted(builders), set(names) ^ set(builders)
cases = os.path.join(out, "cases")
shutil.rmtree(cases, ignore_errors=True)
os.makedirs(cases)
for n in names:
    open(os.path.join(cases, n + ".dmg"), "wb").write(builders[n]())
print("h03 fixtures: %d cases" % len(names))
