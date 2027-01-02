# SPDX-License-Identifier: Apache-2.0
"""Create a private Clang overlay for one pinned WebCore source."""

import hashlib
import json
import sys
from pathlib import Path

SIGNATURE = "PlatformGPUID gpuIDForDisplayMask(GLuint displayMask)\n{\n"
GUARD = """    auto* library = PAL::OpenGLLibrary(true);
    if (!library)
        return 0;

    _STORE_IN_DLSYM_SECTION static const char queryName[] = "CGLQueryRendererInfo";
    _STORE_IN_DLSYM_SECTION static const char describeName[] = "CGLDescribeRenderer";
    _STORE_IN_DLSYM_SECTION static const char destroyName[] = "CGLDestroyRendererInfo";
    if (!dlsym(library, queryName) || !dlsym(library, describeName) || !dlsym(library, destroyName))
        return 0;

"""


def prepare(root, out):
    source = root / "Source/WebCore/platform/mac/PlatformScreenMac.mm"
    original = source.read_bytes()
    if (
        hashlib.sha256(original).hexdigest()
        != "25c9f8dfe7c2d190f8b6680919e353979503f292b9f5df7346f1dc0f7619f5dd"
    ):
        sys.exit("expected PlatformScreenMac.mm from darling-webkit 30ac25c3")
    text = original.decode()
    if text.count(SIGNATURE) != 1:
        sys.exit("unexpected renderer function")
    out.mkdir()
    target = out / source.name
    target.write_text(text.replace(SIGNATURE, SIGNATURE + GUARD))
    overlay = {
        "version": 0,
        "use-external-names": False,
        "roots": [
            {"type": "file", "name": str(source), "external-contents": str(target)}
        ],
    }
    (out / "overlay.json").write_text(json.dumps(overlay, indent=2) + "\n")


if __name__ == "__main__":
    prepare(*(Path(arg).resolve() for arg in sys.argv[1:]))
