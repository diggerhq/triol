# SPDX-License-Identifier: Apache-2.0
"""Generate an optional Clang overlay without editing the pinned WebKit tree."""

import hashlib
import json
import sys
from pathlib import Path

root, out = (Path(a).resolve() for a in sys.argv[1:])
source = root / "Source/WebCore/platform/graphics/cocoa/AV1UtilitiesCocoa.mm"
if (
    hashlib.sha256(source.read_bytes()).hexdigest()
    != "f7dead863ef6a46a8bbaf774aa6ca33d72fd74ed22c01f91993a47a3ecfdf965"
):
    sys.exit("expected darling-webkit 30ac25c3 AV1UtilitiesCocoa.mm")
text = source.read_text()
for expression, guard in [
    (
        "!canLoad_VideoToolbox_VTCopyAV1DecoderCapabilitiesDictionary()",
        "!isVideoToolboxFrameworkAvailable()\n        || ",
    ),
    (
        "canLoad_VideoToolbox_VTIsHardwareDecodeSupported()",
        "isVideoToolboxFrameworkAvailable()\n            && ",
    ),
]:
    if text.count(expression) != 1:
        sys.exit("unexpected call site")
    text = text.replace(expression, guard + expression)
out.mkdir()
target = out / source.name
target.write_text(text)
overlay = {
    "version": 0,
    "use-external-names": False,
    "roots": [{"type": "file", "name": str(source), "external-contents": str(target)}],
}
(out / "overlay.json").write_text(json.dumps(overlay, indent=2) + "\n")
