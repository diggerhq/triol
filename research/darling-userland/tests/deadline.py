"""Check preprocessed native deadlines with dispatch enabled on pinned source."""
from pathlib import Path
import runpy
import subprocess
import sys
import tempfile

tool = runpy.run_path(str(Path(__file__).resolve().parents[1] / "runloop_timeout.py"))


def preprocess(data, dispatch_timers):
    # The pinned timeout context and __CFRunLoopRun have no header dependencies
    # for preprocessing. Exclude the rest of the file and the SDK headers.
    body = b"".join(data.splitlines(keepends=True)[2362:2765])
    return subprocess.check_output([
        "cc", "-E", "-P", "-x", "c", "-DDEPLOYMENT_TARGET_MACOSX=1",
        f"-DUSE_DISPATCH_SOURCE_FOR_TIMERS={dispatch_timers}",
        "-DUSE_MK_TIMER_TOO=1", "-DDARLING_NO_LIBDISPATCH=0", "-",
    ], input=body).decode()


with tempfile.TemporaryDirectory() as tmp:
    source = Path(tmp) / "CFRunLoop.c"
    original = Path(sys.argv[1]).read_bytes()
    source.write_bytes(original)
    tool["apply"](source)
    changed = source.read_bytes()
    for mode in (0, 1):
        before = preprocess(original, mode)
        after = preprocess(changed, mode)
        assert "dispatch_source_set_timer(" in before and "timeoutPort" not in before
        assert "dispatch_source_set_timer(" not in after
        for token in ("_dispatch_get_main_queue_port_4CF(", "livePort == dispatchPort",
                      "__CFRunLoopDoTimers(", "mach_absolute_time()"):
            assert before.count(token) == after.count(token) > 0, token
        for token in ("mk_timer_create()", "mk_timer_arm(timeoutPort,",
                      "__CFPortSetInsert(timeoutPort,", "__CFPortSetRemove(timeoutPort,",
                      "livePort == timeoutPort", "mk_timer_destroy(timeoutPort)"):
            assert after.count(token) == 1, token
    for invalid in (changed, original + b"\n"):
        source.write_bytes(invalid)
        try:
            tool["apply"](source)
        except ValueError:
            assert source.read_bytes() == invalid
        else:
            raise RuntimeError("accepted non-pristine source")
print("PASS Mach deadline selection and source drift controls")
