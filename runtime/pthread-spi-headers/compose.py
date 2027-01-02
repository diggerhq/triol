# SPDX-License-Identifier: Apache-2.0
"""Build a separate compile profile from pinned Tirol inputs in scratch space."""
from pathlib import Path


def compose(base: Path, dest: Path):
    (dest / "sys/_pthread").mkdir(parents=True)

    def extend(path, old, new):
        text = (base / path).read_text()
        if text.count(old) != 1:
            raise ValueError(f"unexpected I03-1-1 declaration in {path}: {old}")
        (dest / path).write_text(text.replace(old, new))

    extend("sys/_pthread/_pthread_types.h", "TIROL_STORAGE(pthread_attr_t, 64);", """
typedef struct {
    long sig;
    unsigned long qosclass;
    unsigned char qosset, schedset;
    char reserved[46];
} pthread_attr_t;
_Static_assert(sizeof(pthread_attr_t) == 64, "attribute size");""")
    extend("types_internal.h", "    char reserved[97];",
           "    bool wq_outsideqos;\n    char reserved[96];")
    path = dest / "types_internal.h"
    text = path.read_text().replace("#include <stdbool.h>", "#include <stdbool.h>\n#include <qos_profile.h>")
    anchor = "} *pthread_globals_t;"
    if text.count(anchor) != 1:
        raise ValueError("unexpected I03-1-1 globals")
    path.write_text(text.replace(anchor, """
    uint16_t qmp_logical[THREAD_QOS_LAST], qmp_physical[THREAD_QOS_LAST];
    uint16_t cluster_physical[THREAD_QOS_LAST];""" + "\n" + anchor))
