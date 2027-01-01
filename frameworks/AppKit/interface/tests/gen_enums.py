#!/usr/bin/env python3
"""Write an Objective-C test that checks vectors/enums.json against the headers.

Enumerators are checked at compile time; the two static const window levels
and the type sizes are checked when the program runs.
"""
import json
import sys

RUNTIME = {"NSNormalWindowLevel", "NSFloatingWindowLevel"}


def check_sources(d):
    """Every value and size cites at least one ref:file:line from d["refs"]."""
    for table, cites in (("values", "sources"), ("sizes", "size_sources")):
        missing = [n for n in d[table] if not d[cites].get(n)]
        assert not missing, f"{table} without a source: {missing}"
        extra = set(d[cites]) - set(d[table])
        assert not extra, f"{cites} for unknown names: {sorted(extra)}"
        for name, refs in d[cites].items():
            for ref in refs:
                key, path, line = ref.split(":")
                assert key in d["refs"] and path and int(line) > 0, f"{name}: bad source {ref}"
    for name in d["divergent"]:
        assert name in d["values"], f"divergent note for unknown {name}"


def main(vector, out):
    d = json.load(open(vector))
    assert d["v"] == 0
    check_sources(d)
    lines = ["#import <AppKit/AppKit.h>", "#include <stdio.h>", ""]
    for name, value in d["values"].items():
        v = int(value, 16) if isinstance(value, str) else value
        if name in RUNTIME:
            continue
        lines.append(f'_Static_assert((unsigned long long){name} == {v}ULL, "{name}");')
    for name, size in d["sizes"].items():
        lines.append(f'_Static_assert(sizeof({name}) == {size}, "sizeof {name}");')
    lines += ["", "int main(void) {", "    int bad = 0;"]
    for name in sorted(RUNTIME):
        v = d["values"][name]
        lines.append(f'    if ({name} != {v}) {{ printf("FAIL {name}\\n"); bad = 1; }}')
    n = len(d["values"]) + len(d["sizes"])
    lines += [f'    if (!bad) printf("enums: {n} values match vectors/enums.json\\n");',
              "    return bad;", "}", ""]
    open(out, "w").write("\n".join(lines))


if __name__ == "__main__":
    main(sys.argv[1], sys.argv[2])
