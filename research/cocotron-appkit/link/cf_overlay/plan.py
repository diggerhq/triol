# SPDX-License-Identifier: Apache-2.0
"""Host-only tplan and tstart preflight against a pinned image set."""

import hashlib
import itertools
import json
import struct
import subprocess
import sys
import tempfile
from pathlib import Path

MAIN = "/Applications/Ghostty.app/Contents/MacOS/ghostty"
DYLD = "/usr/lib/dyld"
UN = "/System/Library/Frameworks/UserNotifications.framework/Versions/A/UserNotifications"
CF = "/usr/lib/swift/libswiftCoreFoundation.dylib"


def segments(data):
    # Input hashes identify thin ARM64 Mach-O files. Exclude the unmapped guard.
    if data[:4] != b"\xcf\xfa\xed\xfe":
        raise ValueError("expected thin Mach-O")
    pos = 32
    for _ in range(struct.unpack_from("<I", data, 16)[0]):
        cmd, size = struct.unpack_from("<II", data, pos)
        if cmd == 25:
            seg, base, length = struct.unpack_from("<16sQQ", data, pos + 8)
            if length and not seg.startswith(b"__PAGEZERO"):
                yield base, base + length
        pos += size


def disjoint(spans):
    ordered = sorted(spans)
    for a, b in itertools.pairwise(ordered):
        if a[1] > b[0]:
            raise ValueError(f"overlap {a} {b}")


def main():
    expanded = sys.argv[1:2] == ["--expanded-store"]
    source, plan, start, *extra_images = map(Path, sys.argv[2 if expanded else 1 :])

    paths = json.loads(source.read_text()) if source.is_file() else {}
    rows = json.loads(Path(__file__).with_name("closure.json").read_text())
    darwin = "/usr/lib/swift/libswiftDarwin.dylib"
    dispatch = "/usr/lib/swift/libswiftDispatch.dylib"
    objc = "/usr/lib/swift/libswiftObjectiveC.dylib"
    system = "/usr/lib/swift/libswiftSystem.dylib"
    regex = "/usr/lib/swift/libswift_StringProcessing.dylib"
    logger = "/usr/lib/swift/libswiftos.dylib"
    webkit = "/System/Library/Frameworks/WebKit.framework/Versions/A/WebKit"
    service = "/System/Library/Frameworks/ServiceManagement.framework/Versions/A/ServiceManagement"
    sparkle = "/Applications/Ghostty.app/Contents/Frameworks/Sparkle.framework/Versions/B/Sparkle"
    appkit = "/usr/lib/swift/libswiftAppKit.dylib"
    additions = [
        (
            darwin,
            "5d8f3e5a23a206e73b9da05dabb5bb1021496b7240c1dc8743e9d956817739e4",
            dispatch,
        ),
        (
            dispatch,
            "4b66bb2fdea7070b7c729bffb941c58264014b10f93eb44935d6e405252c71ba",
            objc,
        ),
        (
            objc,
            "3642ca21872097cc685ad2fa9f3a8c5a46a59496fa2fa0fb49836ad3e241b237",
            system,
        ),
        (
            system,
            "27201752f6c287f43d721d713c81b34eaa700a4807a61b55c757fc4022e613ed",
            regex,
        ),
        (
            regex,
            "74baf3d432b0cd8a0aa73ce388e746e6d52fca8d430e93e11af618316464917e",
            logger,
        ),
        (
            logger,
            "a2d66b0d66ba432c479a9dfe43c71f541ea58ef1afb7e3ee2bc71563def8953c",
            appkit,
        ),
        (
            appkit,
            "840be421e6073b360eea75c24c8633759aaf2831ef8d69f8a420a834e3141840",
            service,
        ),
        (
            service,
            "7bfdbe65838f9550cf88c7e0f372aaac4eb23fe8145d363e09ef62f8392867df",
            webkit,
        ),
    ]
    if expanded and len(extra_images) != len(additions):
        raise ValueError("expanded store replay needs all 130 inputs")
    if len(extra_images) > len(additions):
        raise ValueError(
            "expected optional Darwin, Dispatch, ObjectiveC, System, _StringProcessing, os, AppKit, ServiceManagement in order"
        )
    cases = [({UN, CF}, UN), ({CF}, CF), (set(), darwin)]
    extra = {}
    for i, path in enumerate(extra_images, 1):
        key, sha, missing = additions[i - 1]
        rows.insert(
            -1,
            [
                key,
                sha,
                hex(0x1C0000000 - i * 0x4000000),
                hex(0x7C0008000 - i * 0x4000000),
            ],
        )
        cases = [(omit | {key}, want) for omit, want in cases] + [(set(), missing)]
        extra[key] = path
    files, sizes, ranges = {}, {}, [[], []]
    for key, sha, *slides in rows:
        path = (
            extra[key]
            if key in extra
            else Path(paths[key])
            if paths
            else source / key[1:]
        )
        data = path.read_bytes()
        if key in files or hashlib.sha256(data).hexdigest() != sha:
            raise ValueError(key)
        files[key] = str(path.resolve())
        sizes[key] = len(data)
        parts = list(segments(data))
        for spans, value in zip(ranges, slides, strict=True):
            slide = int(value, 16)
            start_va = slide + min(a for a, b in parts)
            end_va = slide + max(b for a, b in parts)
            spans.append((start_va & ~16383, (end_va + 16383) & ~16383, key))
    for spans in ranges:
        disjoint(spans)
    print("disjoint", len(files), "images on both layouts")
    for i in (0, 1):
        for omit, want in cases:
            args = ["--aliases", "--main", MAIN]
            for key, _, *slides in rows:
                if key not in omit and key != DYLD:
                    args.extend(
                        [
                            "--image",
                            key + "=" + files[key],
                            "--slide",
                            key + "=" + slides[i],
                        ]
                    )
            total = sum(n for key, n in sizes.items() if key not in omit)
            with tempfile.TemporaryDirectory() as tmp:
                dest = Path(tmp) / "launch"
                options = [
                    "--verify-signatures",
                    "--large-store",
                    "--arg",
                    MAIN,
                    "--interp",
                    DYLD + "=" + files[DYLD],
                    "--interp-slide",
                    rows[-1][2 + i],
                    "--out",
                    str(dest),
                ]
                if i:
                    options += [
                        "--store-va",
                        "0xb00004000",
                        "--handoff-va",
                        "0xc00000000",
                        "--stack-top",
                        "0x7fffffffc000",
                    ]
                for tool, extra in [(plan, []), (start, options)]:
                    result = subprocess.run(
                        [tool, *args, *extra],
                        text=True,
                        capture_output=True,
                        timeout=60,
                        check=False,
                    )
                    print(
                        i + 1, total, tool.name, result.stdout.strip()[:420], flush=True
                    )
                    if result.returncode != 1 or dest.exists():
                        raise ValueError(result.stderr)
                    report = json.loads(result.stdout)
                    # The 130th entry exceeds the original 128 images plus dyld.
                    if want == webkit and tool == start and not expanded:
                        if (
                            report["reason"] != "store"
                            or report["detail"]
                            != 'Store { path: "/usr/lib/dyld", why: "too many entries" }'
                        ):
                            raise ValueError(report)
                        continue
                    if want in (service, webkit) and sparkle not in report.get(
                        "image", report["detail"]
                    ):
                        raise ValueError(report)
                    if (
                        report["reason"] != "missing_dylib"
                        or want not in report["detail"]
                    ):
                        raise ValueError(report)


if __name__ == "__main__":
    main()
