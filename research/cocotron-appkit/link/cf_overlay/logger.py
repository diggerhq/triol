# SPDX-License-Identifier: Apache-2.0
import sys
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parents[1]))
from link.cf_overlay.signed import check


def sources(out):
    logger = out / "Logger.swift"
    logger.write_text(
        "@_exported import LogABI\n"
        + (HERE.parent / "swift_os/Logger.swift").read_text()
    )
    return [logger]


check(
    sys.argv[1:],
    module="os",
    source=HERE / "logging",
    ordinal=44,
    count=8,
    main="/bin/logger",
    main_source="main.c",
    sources=sources,
    c_flags=["-fblocks"],
    extra_deps={
        "/usr/lib/system/libsystem_trace.dylib": {"_os_log_create", "__os_log_impl"}
    },
)
