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
# A miss must leave WebCore's once token untouched. Hold the successful
# probe until the shared loader has taken its own reference.
helper = """static bool videoToolboxAvailableForAV1()
{
    auto* handle = dlopen("/System/Library/Frameworks/VideoToolbox.framework/VideoToolbox", RTLD_NOW);
    if (!handle)
        return false;
    bool available = isVideoToolboxFrameworkAvailable();
    dlclose(handle);
    return available;
}

"""
start = "std::optional<MediaCapabilitiesInfo> validateAV1Parameters"
if text.count(start) != 1:
    sys.exit("unexpected validation function")
text = text.replace(start, helper + start)
for expression, guard in [
    (
        "!canLoad_VideoToolbox_VTCopyAV1DecoderCapabilitiesDictionary()",
        "!videoToolboxAvailableForAV1()\n        || ",
    ),
    (
        "canLoad_VideoToolbox_VTIsHardwareDecodeSupported()",
        "videoToolboxAvailableForAV1()\n            && ",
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
