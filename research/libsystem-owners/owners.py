"""Render v0 ownership from E04 routing, Darwin family overrides and measured exports."""
import csv
import hashlib
import json
from pathlib import Path
import subprocess
import sys

# E04 ownership is a starting point. In particular L05 is its catch-all.
providers = {
    "libdyld": "L02", "libsystem_kernel": "L04", "libsystem_c": "L05",
    "libsystem_pthread": "L06", "libsystem_platform": "L06-1",
    "libsystem_malloc": "L07", "libcompiler_rt": "L08", "libunwind": "L08",
    "libsystem_blocks": "L09", "libsystem_trace": "L10", "libsystem_info": "L11",
    "libsystem_m": "L12", "libcopyfile": "L13", "libxpc": "L14",
    "libdispatch": "R02", "libcommonCrypto": "S01", "libsystem_notify": "L11",
    "libsystem_asl": "L10",
}
default = {ticket: lib for lib, ticket in reversed(list(providers.items()))}
default["L01"] = "libdyld"
providers["libmacho"] = "L02"
images = {
    "libSystem.B": ".", "libsystem_kernel": "kernel", "libsystem_m": "math",
    "libsystem_pthread": "l06", "libcompiler_rt": "l08/lib", "libunwind": "l08/lib",
    "libc++.1": "l08/lib", "libc++abi": "l08/lib", "libobjc.A": "r01",
}


def classify(name, ticket, found):
    if name.startswith(("___darling_", "___linux_", "_kqueue_atfork", "_kqueue_close",
                        "_sys_thread_get_tsd_base")):
        return "unknown", "Darling bridge, no confirmed Darwin equivalent"
    if name.startswith(("_os_unfair_", "_OSAtomic", "_OSSpin", "_OSMemoryBarrier")) or name in (
        "_bzero _memchr _memcmp _memcpy _memmove _memset _memset_pattern16 _memset_pattern4 "
        "_strchr _strcmp _strcpy _strstr _strlcat _strlcpy _strlen _strncmp _strncpy "
        "_strnlen _getcontext _makecontext _setcontext _setjmp __setjmp _longjmp __longjmp _sigsetjmp _siglongjmp"
    ).split():
        return "libsystem_platform", "platform primitives"
    if name.startswith(("_bootstrap_look", "_bootstrap_parent", "_launch_", "_responsibility_")):
        return "libxpc", "bootstrap/launch"
    if name.startswith(("_voucher_", "_OBJC_CLASS_$_OS_dispatch", "_os_release", "__os_alloc_once")):
        return "libdispatch", "dispatch objects"
    if name == "_OBJC_CLASS_$_OS_os_log":
        return "libsystem_trace", "logging"
    if name == "_os_system_version_get_current_version":
        return "unknown", "version SPI, provider unconfirmed"
    if name.startswith(("_notify_", "_asl_", "_syslog", "_openlog", "_closelog", "_setlogmask", "_vsyslog")):
        return ("libsystem_notify" if name.startswith("_notify_") else "libsystem_asl"), "notify/log"
    if name.startswith(("_getsect", "_NXGet", "_macho_")):
        return "libmacho", "Mach-O introspection"
    if name.startswith(("__dyld_", "__availability_")):
        return "libdyld", "loader API"
    if name.startswith(("_endpwent", "_setpwent", "_h_errno")):
        return "libsystem_info", "lookup"
    if name == "_fcopyfile":
        return "libcopyfile", "file copy"
    if name.startswith(("_pthread_", "_qos_class_")):
        return "libsystem_pthread", "pthread API"
    if name.startswith(("__Unwind_", "___register_frame", "___deregister_frame")):
        return "libunwind", "unwind API"
    if name.endswith("chkstk_darwin") or name == "___clear_cache":
        return "libcompiler_rt", "compiler helper"
    if name in ("__NSGetArgc", "__NSGetArgv", "__NSGetEnviron", "__NSGetMachExecuteHeader"):
        return "libsystem_c", "crt_externs"
    if name in ("_execv", "_fork", "_posix_spawnp", "_wait", "_waitpid", "_gettimeofday",
                "_sysctl", "_sysctlbyname", "_sysctlnametomib"):
        return "libsystem_c", "libc wrapper"
    for lib in ("libsystem_m", "libsystem_kernel", "libcompiler_rt", "libunwind"):
        if lib in found:
            return lib, "pinned provider"
    if name.startswith(("_thread_", "_exception_", "_exc_server", "_pid_for_task", "_clock_alarm",
                        "___ulock_", "_NDR_record", "_close$", "_select$", "_sigsuspend")):
        return "libsystem_kernel", "Mach/BSD"
    if ticket is None:
        if name in ("_getline", "___progname", "_strtold_l"):
            return "libsystem_c", "C runtime"
        if name.startswith(("__os_", "___syscall_logger", "__get_cpu", "__thread_set")):
            return "unknown", "private SPI, ownership unconfirmed"
        return "libsystem_kernel", "I02-1 kernel gap"
    return default[ticket], "E04 family"


def inventory(root):
    tbd = root / "runtime/tbd"
    swift = set(json.loads((tbd / "vectors.json").read_text())["missing_in_replay"])
    gaps = json.loads((root / "research/darling-l04/gaps.json").read_text())
    missing = {s["symbol"] for r in gaps["rows"] for s in r["missing"]}
    matrix = root / "research/v2-demand/matrix.tsv"
    if hashlib.sha256(matrix.read_bytes()).hexdigest() != gaps["e04_sha256"]:
        sys.exit("E04 matrix hash mismatch")
    with matrix.open() as stream:
        apps = {r["symbol"]: r["owner"] for r in csv.DictReader(stream, delimiter="\t")
                if r["lib"] == "/usr/lib/libSystem.B.dylib"}
    paths = {r["id"]: r["owns"] for r in json.loads((root / "planning/tasks.json").read_text())}
    exports = {}
    for lib, directory in images.items():
        image = root / "build" / directory / (lib + ".dylib")
        subprocess.run(["llvm-readtapi", "--compare", tbd / (lib + ".tbd"), image], check=True)
        names = subprocess.check_output(["llvm-nm", "-gjU", image], text=True)
        for name in names.splitlines():
            exports.setdefault(name, []).append(lib)
    require_inputs = (len(apps), len(missing), len(swift), len(swift | missing | apps.keys()))
    if require_inputs != (990, 123, 94, 1080):
        sys.exit(f"input count drift: {require_inputs}")
    yield "symbol\tinputs\tdarwin\tticket\tpath\texported_by\tbasis"
    for name in sorted(swift | missing | apps.keys()):
        found = exports.get(name, [])
        lib, basis = classify(name, apps.get(name), found)
        ticket = "L01" if apps.get(name) == "L01" else providers.get(lib, "-")
        source = ",".join(k for k, rows in (("E04", apps), ("I02-1", missing),
                                             ("L15-4", swift)) if name in rows)
        yield "\t".join([name, source, lib, ticket, paths.get(ticket, "-"),
                         ",".join(found) or "-", basis])


if __name__ == "__main__":
    print(*inventory(Path(sys.argv[1])), sep="\n")
