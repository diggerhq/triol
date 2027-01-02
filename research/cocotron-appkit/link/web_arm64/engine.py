# SPDX-License-Identifier: Apache-2.0
"""Configure a host-only Darwin WebKit slice after the isolated transform replay."""

import argparse
import json
import os
import shutil
import subprocess as sp
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
from transform import DARLING, HERE, LIB, XSLT_PIN, draw, extract, require


def run(*args, **kwargs):
    sp.run(args, check=True, **kwargs)


def link_root(a, wk):
    pins, files = draw.inputs(a)
    provider = a.out / Path(LIB).name
    require("LibXslt", draw.digest(provider), XSLT_PIN)
    listing = a.out / "providers"
    listing.write_text("".join(files[n] + "\n" for n in pins) + str(provider) + "\n")
    root = a.out / "libs"
    root.mkdir()
    run(sys.executable, "-IB", wk / "darling/scripts/link-root.py", root, listing)
    # A nested image can take its parent's unversioned name in link-root.py.
    paths = json.loads(a.paths.read_text())
    wanted = {"Carbon", "CoreServices", "ApplicationServices", "Metal"}
    for key, sha, *_ in json.loads(
        (HERE.parent / "cf_overlay/closure.json").read_text()
    ):
        name = Path(key).name
        if name not in wanted:
            continue
        image = Path(paths[key]).resolve()
        require(key, draw.digest(image), sha)
        require(name, draw.probe.macho.read(image.read_bytes())["id"], key)
        dest = root / key[1:]
        dest.parent.mkdir(parents=True, exist_ok=True)
        top = dest.parents[2] / name
        if top.is_symlink():
            top.unlink()
        dest.symlink_to(image)
        top.symlink_to(image)
        wanted.remove(name)
    require("frameworks missing", wanted, set())
    return root


def toolchain(a, wk, sdk, root):
    template = (wk / "darling/toolchain.cmake.in").read_text()
    for path, tool in {
        "ar/arm64-ar": "ar",
        "ar/arm64-ranlib": "ranlib",
        "misc/arm64-install_name_tool": "install-name-tool",
        "misc/lipo": "lipo",
    }.items():
        dest = a.out / "tools" / path
        dest.parent.mkdir(parents=True, exist_ok=True)
        dest.symlink_to(shutil.which("llvm-" + tool))
    src = a.darling / "src/external"
    values = {
        "arch": "arm64",
        "DARLING_SDK": sdk,
        "DARLING_WEBKIT_DARWIN_VERSION": "25.4.0",
        "DARLING_WEBKIT_DEPLOYMENT_TARGET": "14.0",
        "CMAKE_C_COMPILER": shutil.which("clang"),
        "CMAKE_CXX_COMPILER": shutil.which("clang++"),
        "DARLING_CCTOOLS": a.out / "tools",
        "APPLE_TARGET_TRIPLET_PRIMARY": "arm64",
        "DARLING_LIBCXX_INCLUDE": src / "libcxx/include",
        "DARLING_LIBCXXABI_INCLUDE": src / "libcxxabi/include",
        "DARLING_WEBKIT_ARCH_FLAGS": "-DHAVE_FAST_TLS=0 -DHAVE_PTHREAD_MACHDEP_H=0 -DPAS_HAVE_PTHREAD_MACHDEP_H=0",
        "DARLING_LD64": shutil.which("ld64.lld"),
        "DARLING_LINK_ROOT": root,
        "DARLING_WEBKIT_VERSION_FLAGS": "-Wl,-compatibility_version,1",
    }
    for k, v in values.items():
        template = template.replace("@" + k + "@", str(v))
    template = template.replace(
        "-nostdlib++", "-Wl,-platform_version,macos,14.0,27.0 -nostdlib++"
    )
    template = template.replace(
        'CMAKE_EXE_LINKER_FLAGS_INIT "${_darling_link}"',
        'CMAKE_EXE_LINKER_FLAGS_INIT "${_darling_link} -Wl,-dead_strip"',
    )
    file = a.out / "arm64.cmake"
    file.write_text(template)
    return file


def main():
    p = argparse.ArgumentParser(description=__doc__)
    for arg in ("darling", "runtime", "layout", "out", "paths", "bootstrap", "webkit"):
        p.add_argument(arg, type=lambda s: Path(s).resolve())
    a = p.parse_args()
    require(
        "Darling",
        sp.check_output(
            ["git", "-C", a.darling, "rev-parse", "HEAD"], text=True
        ).strip(),
        DARLING,
    )
    sdk = a.darling / "Developer/Platforms/MacOSX.platform/Developer/SDKs/MacOSX.sdk"
    bootstrap = extract(a, "bootstrap_cmds", a.bootstrap)
    mig = a.out / "host"
    env = os.environ.copy()
    env["CC_FOR_BUILD"] += f" -I{a.darling}/basic-headers -I{a.darling}/src/include"
    run(
        "cmake",
        "-G",
        "Ninja",
        "-S",
        bootstrap,
        "-B",
        mig,
        "-DCMAKE_C_COMPILER=clang",
        "-DCMAKE_CXX_COMPILER=clang++",
        "-DCMAKE_POLICY_VERSION_MINIMUM=3.5",
        "-DDARLING_CROSS_BUILD=ON",
        env=env,
    )
    run("cmake", "--build", mig, "--target", "migexe")
    wk = extract(a, "WebKit", a.webkit)
    root = link_root(a, wk)
    x = a.out / "src/external/libxslt"
    (x / "libxslt/libxslt/xsltconfig.h").symlink_to(
        x / "Pregenerated Files/include/libxslt/xsltconfig.h"
    )
    lib = root / "usr/lib"
    build = a.out / "arm64"
    wrapper = a.darling / "src/external/xnu/libsyscall/wrappers/getiopolicy_np.c"
    require(
        "XNU wrapper",
        draw.digest(wrapper),
        "6bac425308dab2b19ccff475f62899ec9c88237d4efb74c7d5fe93cf918df7c4",
    )
    build.mkdir()
    run(
        "clang",
        "-target",
        "arm64-apple-macos14.0",
        "-isysroot",
        sdk,
        "-DPRIVATE",
        "-O2",
        "-fvisibility=hidden",
        "-c",
        wrapper,
        "-o",
        build / "policy.o",
    )
    # Keep the SDK C headers behind the libc++ wrappers.
    zlib = a.out / "zlib"
    zlib.mkdir()
    for header in ("zlib.h", "zconf.h"):
        (zlib / header).symlink_to(sdk / "usr/include" / header)
    flags = {
        "CMAKE_PROJECT_WebKit_INCLUDE": HERE / "policy.cmake",
        "CMAKE_TOOLCHAIN_FILE": toolchain(a, wk, sdk, root),
        "PORT": "Mac",
        "CMAKE_OSX_ARCHITECTURES": "arm64",
        "DARLING": "ON",
        "CMAKE_BUILD_TYPE": "Release",
        "CMAKE_INSTALL_NAME_DIR": "/System/Library/Frameworks",
        "CMAKE_BUILD_WITH_INSTALL_NAME_DIR": "ON",
        "ENABLE_WEBCORE": "ON",
        "ENABLE_WEBINSPECTORUI": "OFF",
        "ENABLE_TOOLS": "OFF",
        "ENABLE_API_TESTS": "OFF",
        "USE_SYSTEM_UNIFDEF": "ON",
        "CMAKE_SYSTEM_LIBRARY_PATH": "/usr/lib",
        "CMAKE_SYSTEM_FRAMEWORK_PATH": "/System/Library/Frameworks",
        "ICU_INCLUDE_DIR": wk / "Source/WTF/icu",
        "LIBXML2_LIBRARY": lib / "libxml2.dylib",
        "LIBXSLT_LIBRARIES": lib / "libxslt.dylib",
        "LIBXSLT_INCLUDE_DIR": x / "libxslt",
        "SQLite3_LIBRARY": lib / "libsqlite3.dylib",
        "ZLIB_LIBRARY": lib / "libz.dylib",
        "ZLIB_INCLUDE_DIR": zlib,
        "MIG_EXECUTABLE": mig / "build-mig",
        "MIG_FLAGS": f"-arch arm64 -target arm64-apple-macos14.0 -isysroot {sdk}",
    }
    for key in ("UC", "I18N", "DATA"):
        flags[f"ICU_{key}_LIBRARY"] = lib / "libicucore.dylib"
    run(
        "cmake",
        "-G",
        "Ninja",
        "-S",
        wk,
        "-B",
        build,
        *(f"-D{k}={v}" for k, v in flags.items()),
    )
    run("ninja", "-j12", "-C", build, "WTF/DerivedSources/MachExceptionsServer.h")
    for name, sha in {
        "MachExceptionsServer.h": "ffa0d5fba3b0b367b2957e74178381c5ccff98c39127a9dd25fc60bc9ca0ec43",
        "mach_exc.h": "6cd7b7adbe79223d864312952d485025cba4db6adf3b13f49b836d0da6fa7b3f",
        "mach_excServer.c": "b712569a78fab8605b7fb1b3cb034748cf02e07f77c9a89dec32092e94c33322",
        "mach_excUser.c": "013f8fe614ca429c36525a000025fce293282bc5793cb392d72253e0fe16e4c2",
    }.items():
        require(name, draw.digest(build / "WTF/DerivedSources" / name), sha)


if __name__ == "__main__":
    main()
