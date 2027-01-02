# SPDX-License-Identifier: Apache-2.0
import sys
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parents[1]))
from link.cf_overlay.signed import check

source = HERE / "objc"
check(
    sys.argv[1:],
    module="ObjectiveC",
    source=source,
    ordinal=36,
    count=7,
    main="/bin/keys",
    main_source="main.m",
    sources=lambda out: [source / "Overlay.swift"],
    objc_imports={
        "_sel_registerName",
        "_objc_msgSend",
        "_objc_opt_self",
        "_OBJC_CLASS_$_NSObject",
    },
)
