"""Run host-only controls using locally supplied hash-checked sources."""
from pathlib import Path
import resource
import subprocess
import sys
import tempfile

from fix import PIN, generate, pinned

HERE = Path(__file__).resolve().parent
MAC = "3967780ca9f98683f3ca80cca934ba0e5c3bfe228114451e46fbd2fbbd7040c4"
AUX = "01f277f30dafad2aeb0dd1676a90f736035c224626620a3c1465af723979c4be"


def check(out, provider, mac, aux):
    src = pinned(provider, PIN)
    caller = pinned(mac, MAC)
    startup = pinned(aux, AUX)
    # Execute the original failure predicates, with dependencies supplied by
    # slow-test.cpp. Keep external inputs and generated fragments in scratch.
    for name, lines in (("slow", caller[542:559]), ("fallback", caller[609:611]),
                        ("guard", caller[746:750]), ("startup", startup[99:101])):
        (out / f"{name}.inc").write_text("".join(lines))
    for stock, text in [(True, "".join(src)), (False, generate(src))]:
        start = text.index("void sandbox_free_error(")
        end = text.index("int sandbox_init_with_extensions(", start)
        (out / "provider.inc").write_text(text[start:end])
        flags = ["-DSTOCK"] if stock else []
        subprocess.run(["clang++", "-std=c++17", "-Wall", "-Werror", "-O2", *flags,
                        "-I", out, HERE / "slow-test.cpp", "-o", out / "test"], check=True)
        subprocess.run([out / "test"], check=True)
    print("PASS stock returns success, fixed initializer rejects, caller stops before IPC")


if __name__ == "__main__":
    resource.setrlimit(resource.RLIMIT_CORE, (0, 0))
    with tempfile.TemporaryDirectory() as tmp:
        check(Path(tmp), *sys.argv[1:])
