# SPDX-License-Identifier: Apache-2.0
"""Inventory owned checks without a Components invocation. Never run repository code."""
import argparse
import json
from pathlib import Path
import re
import shlex
import subprocess

import yaml

ROOT = Path(__file__).resolve().parents[2]
WORKFLOW = ROOT / ".github/workflows/components.yml"
CHECK = re.compile(r"check(?:[-_].+)?\.(?:sh|bash|py)")
# These helpers need a mode switch on the parent check, even when the parent
# itself is already in CI. Keep exceptions here, separate from row matching.
MODES = {
    "kernel/boot/check_uefi.py": "--uefi",
    **{f"{directory}/check.py": "--qemu" for directory in (
        "desktop/compositor", "drivers/virtio", "drivers/virtio-gpu",
        "kernel/acpi", "kernel/boot", "kernel/bootscreen", "kernel/mmu",
        "kernel/spcr", "kernel/vfs-darwin",
    )},
    "kernel/vfs-darwin/check_share.py": "--qemu",
}
PACKAGES = {
    r"clang(?:\+\+)?": "clang", "qemu-aarch64": "qemu-user",
    r"aarch64-(?:unknown-)?linux-gnu-\w+": "binutils-aarch64-linux-gnu",
    "mcopy|mformat|mmd": "mtools", "mkfs[.]fat|mkfs[.]vfat": "dosfstools",
    "sgdisk": "gdisk", "qemu-img": "qemu-utils", "virtiofsd": "virtiofsd",
    "AAVMF|QEMU_EFI": "qemu-efi-aarch64", "pkg-config": "pkg-config",
    "import yaml": "python3-yaml", "-m venv": "python3-venv",
}


def commands(text):
    """Extract command positions in the matrix's simple shell lists."""
    lexer = shlex.shlex(text, posix=True, punctuation_chars=";&|")
    lexer.whitespace_split = True
    words = []
    for word in [*lexer, ";"]:
        if word.strip(";&|"):
            words.append(word)
            continue
        while words and (re.match(r"\w+=", words[0]) or words[0] in
                         ("env", "exec", "sh", "bash", "python", "python3")):
            words.pop(0)
            while words and words[0].startswith("-"):
                words.pop(0)
        if words:
            yield words[0].removeprefix("./"), words[1:]
        words = []


def calls(script):
    # Wrappers often cd to their own directory or use "$here"/"$D".
    # Keep only invocations, excluding comments, test names and diagnostics.
    source = script.read_text().replace("\\\n", " ")
    for line in source.splitlines():
        line = line.strip().removeprefix("if ").removeprefix("! ")
        if not line or line.startswith("#"):
            continue
        try:
            yield from commands(line)
        except ValueError:  # incomplete quote in a multi-line shell construct
            continue


def covered(root, rows, checks):
    result = set()
    for row in rows:
        for entry, args in commands(row["run"].replace("\n", " ; ")):
            if entry in checks:
                result.add(entry)
            wrapper = root / entry
            if (not entry.endswith((".sh", ".bash")) or
                    not wrapper.resolve().is_relative_to(root) or not wrapper.is_file()):
                continue
            for command, _ in calls(wrapper):
                relative = re.sub(r"^\$(?:here|D|tmp|\{here\})/", "", command)
                for target in (relative, str(Path(entry).parent / relative)):
                    if target not in checks:
                        continue
                    mode = MODES.get(target)
                    if target.endswith("/check-qemu.sh"):
                        mode = "--qemu"
                    if not mode or mode in args:
                        result.add(target)
    return result


def propose(root, path, owners):
    script = root / path
    source = script.read_text()
    run = shlex.quote(path)
    if path == "integration/signatures/check.py":
        # The checker consumes freshly built Mach-O fixtures. The builder
        # invokes it and delegates compilation to the C06 builder.
        run = 'sh integration/signatures/build.sh "$(mktemp -d)"'
        source += (root / "integration/dynamic/fixtures/build.sh").read_text()
    elif path.endswith(".py"):
        run = "python3 " + run
    elif not script.stat().st_mode & 0o111:
        run = ("bash " if "bash" in source.partition("\n")[0] else "sh ") + run
    packages = {pkg for pattern, pkg in PACKAGES.items()
                if re.search(rf"(?<![\w-])(?:{pattern})(?!\w)", source)}
    return {"name": f"{','.join(owners)} {path}", "run": run,
            "apt": " ".join(sorted(packages))}


def audit(root, workflow):
    tasks = json.loads((root / "planning/tasks.json").read_text())
    rows = yaml.safe_load(workflow.read_text())["jobs"]["check"]["strategy"]["matrix"]["include"]
    files = subprocess.check_output(["git", "ls-files", "-z"], cwd=root, text=True)
    checks = {}
    for path in files.split("\0"):
        script = root / path
        if not CHECK.fullmatch(script.name) or script.is_symlink() or not script.is_file():
            continue
        owners = [task["id"] for task in tasks if Path(path).is_relative_to(task["owns"])]
        if owners:
            checks[path] = owners
    missing = sorted(checks.keys() - covered(root, rows, checks))
    return {"v": 0, "tasks": len(tasks), "rows": len(rows), "checks": len(checks),
            "uncovered": [{"script": p, "row": propose(root, p, checks[p])} for p in missing]}


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--workflow", type=Path, default=WORKFLOW)
    print(json.dumps(audit(ROOT, parser.parse_args().workflow), indent=2))
