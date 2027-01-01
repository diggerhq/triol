# SPDX-License-Identifier: Apache-2.0
"""Compare the actual provider with independent Darwin and public C01 bytes."""
import argparse
import json
import subprocess
import tempfile
from pathlib import Path

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[2]
SOURCE = ROOT / "runtime/c-strings/strings.c"
PUBLIC = ROOT / "fixtures/native/expected"
CASES = {
    "fail-open-missing": ("ENOENT", "open missing.txt"),
    "fail-read-directory": ("EISDIR", "read ."),
}


def public_lines(errors):
    for case, (name, prefix) in CASES.items():
        record = json.loads((PUBLIC / f"{case}.json").read_text())
        actual = bytes.fromhex(record["outcome"]["stderr_hex"])
        number, message = errors[name]
        expected = f"{prefix}: errno {number}: {message}\n".encode("ascii")
        if actual != expected:
            raise SystemExit(f"FAIL {case} {name}: {actual!r} != {expected!r}")
        print(f"PASS {case} {name}")


def replace_once(source, old, new):
    if source.count(old) != 1:
        raise SystemExit(f"expected exactly one provider fragment: {old!r}")
    return source.replace(old, new)


def build(tmp, source):
    # Only the guest trap needs adapting. Discard uncalled conversion code
    # and its __error dependency, and keep host libc symbols separate.
    trap = r'__asm__ volatile("svc #0x1051\n brk #0x4c05" ::: "x16", "memory");'
    adapted = replace_once(source, trap, "_Exit(77);")
    copy = tmp / "strings.c"
    copy.write_text("extern _Noreturn void _Exit(int);\n" + adapted)
    binary = tmp / "probe"
    names = ("strcmp", "strlen", "strtol", "strtoul", "strerror")
    subprocess.run(["clang", "-std=c11", "-fno-builtin", "-ffunction-sections",
                    *(f"-D{s}=tirol_{s}" for s in names), "-c", copy,
                    "-o", tmp / "strings.o"], check=True)
    subprocess.run(["clang", HERE / "probe.c", tmp / "strings.o",
                    "-Wl,--gc-sections", "-o", binary], check=True)
    return binary


def compare(binary, name, row):
    number, message = row
    result = subprocess.run([binary, str(number)], capture_output=True, timeout=5)
    if result.returncode == 77:
        return "UNSUPPORTED", f"{name}({number})"
    result.check_returncode()
    expected = message.encode("ascii")
    if result.stdout != expected:
        return "FAIL", f"{name}({number}): {result.stdout!r} != {expected!r}"
    return "PASS", f"{name}({number})"


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--allow-unsupported", action="store_true",
                        help="allow traps outside the two public C01 rows")
    args = parser.parse_args()
    table = json.loads((HERE / "vectors.json").read_text())
    errors = table["errors"]
    public_lines(errors)
    rows = list(errors.items())
    rows.extend(("UNKNOWN", (n, table["unknown_format"] % n))
                for n in table["unknown_inputs"])
    source = SOURCE.read_text()
    failed = False
    with tempfile.TemporaryDirectory() as directory:
        tmp = Path(directory)
        binary = build(tmp, source)
        for name, row in rows:
            status, detail = compare(binary, name, row)
            print(status, detail)
            required = not args.allow_unsupported or name in {"ENOENT", "EISDIR"}
            failed |= status == "FAIL" or (
                required and status == "UNSUPPORTED")

        mutant = replace_once(source, '"No such file or directory"',
                              '"No such file or directory."')
        status, detail = compare(build(tmp, mutant), "ENOENT", errors["ENOENT"])
        if status != "FAIL":
            raise SystemExit(f"mutation missed: {status} {detail}")
        print(f"EXPECTED {status} {detail}")
    return int(failed)


if __name__ == "__main__":
    raise SystemExit(main())
