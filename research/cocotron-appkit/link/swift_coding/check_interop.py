# SPDX-License-Identifier: Apache-2.0
"""Exercise standalone coding and both shared Foundation Clang import orders."""
import argparse
from pathlib import Path
import subprocess
import tempfile

HERE = Path(__file__).resolve().parent


def check(url, string, errors, headers, bridges, notifications):
    inputs = [HERE, HERE.parent / "swift_data/bridge", url, headers]
    shared = {"TirolStringInterop": [string, string / "shared"], "TirolErrorInterop": [errors]}
    cases = [["TirolCoding"], *[["TirolCoding", name] for name in shared],
             ["TirolCoding", *shared], [*reversed(shared), "TirolCoding"]]
    if bridges:
        shared["TirolBridgeInterop"] = [bridges]
    if notifications:
        shared["TirolNotificationInterop"] = [notifications]
    if bridges or notifications:
        cases.extend([["TirolCoding", *shared], [*reversed(shared), "TirolCoding"]])
    for modules in cases:
        paths = inputs + [path for name in modules for path in shared.get(name, [])]
        imports = "".join(f"@import {name};\n" for name in modules)
        # Exercise lookup of the declarations even if Clang lazily loads modules.
        source = imports + """
id readItem(NSArray *items) { return [items objectAtIndex:0]; }
void writeItem(NSMutableDictionary *dict, NSString *key, NSObject *value) {
    [dict setObject:value forKey:key];
    TCPut(dict, key, value);
    (void)[dict allKeys];
    (void)[dict objectForKey:key];
}
"""
        if "TirolBridgeInterop" in modules:
            source += """
void bridgeItems(NSDictionary *dict, NSString *key) {
    (void)TCItem(TBKeys(dict), 0);
    (void)TCGet(dict, key);
    (void)TBValue(dict, (__bridge const void *)key);
    (void)TBBoolean(1);
    (void)TCInt(42);
}
"""
        if "TirolNotificationInterop" in modules:
            source += """
void notificationValue(NSNotification *note) {
    (void)TirolValue(note.userInfo, note.name);
    (void)TCGet(note.userInfo, note.name);
}
"""
        with tempfile.TemporaryDirectory() as cache:
            subprocess.run(["clang", "-target", "arm64-apple-macosx15.0", "-ffreestanding",
                            "-x", "objective-c", "-fsyntax-only", "-fblocks", "-fobjc-arc",
                            "-fmodules", "-fmodules-cache-path=" + cache,
                            *[f"-I{path}" for path in paths], "-"], input=source, text=True, check=True)
    print(f"PASS {len(cases)} fresh caches including both import orders with {list(shared)}")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    for name in ("url", "string", "errors", "headers"):
        parser.add_argument("--" + name, required=True, type=Path)
    parser.add_argument("--bridges", type=Path)
    parser.add_argument("--notifications", type=Path)
    check(**vars(parser.parse_args()))
