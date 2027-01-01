# SPDX-License-Identifier: Apache-2.0
"""Check every header identifier against the reviewed, pinned interface inventory."""
import json
from pathlib import Path
import re
import sys

HERE = Path(__file__).resolve().parent
BUILTINS = set("typedef void long int unsigned char enum extern const define pragma once".split())
BUILTINS.update("uint64_t uint16_t uintptr_t mach_port_name_t kern_return_t pthread_priority_t".split())


def check(headers, facts):
    cited = set()
    for fact in facts:
        if not re.fullmatch(r"(xnu|libpthread):[\w./]+#L\d+(-L\d+)?", fact["source"]):
            raise ValueError(f"missing pinned citation for {fact['names']}")
        cited.update(fact["names"])
    for path, text in headers.items():
        code = re.sub(r"//.*|^#include .*", "", text, flags=re.M)
        unknown = set(re.findall(r"\b[A-Za-z_]\w*", code)) - BUILTINS - cited
        if unknown:
            raise ValueError(f"{path}: uncited identifiers {sorted(unknown)}")


if __name__ == "__main__":
    facts = json.loads((HERE / "PROVENANCE.json").read_text())["facts"]
    headers = {p.relative_to(HERE): p.read_text() for p in HERE.rglob("*.h")}
    check(headers, facts)
    headers[Path("spawn.h")] += "\nextern int invented_spi(void);\n"
    try:
        check(headers, facts)
    except ValueError as exc:
        if "invented_spi" not in str(exc):
            raise
        print(f"negative control: {exc}", file=sys.stderr)
    else:
        raise RuntimeError("uncited SPI accepted")
