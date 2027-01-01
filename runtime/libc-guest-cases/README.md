# L05-6-2 · libc guest cases

Run from the repository root on x86-64 Linux with Git, Python 3.10+, Bash,
Podman and network access to the pinned repositories and build dependencies.
The guest steps use Rust 1.90.0 with aarch64-unknown-none-softfloat and
QEMU virt-8.2 TCG. Omit GUEST_CONTAINER if those tools are installed locally.

```sh
D=runtime/libc-guest-cases
"$D/check.sh" --test
podman build -t l052run "$D"
GUEST_CONTAINER=l052run "$D/check.sh" --smoke
WORK=$(mktemp -d)
WORK="$WORK" JOBS=6 GUEST_CONTAINER=l052run "$D/check.sh"
```

Each invocation prints its empty scratch directory. The host tests check all
20 native references and the grader, including synthetic failures. Smoke also
boots three raw EL0 cases to check fd 0, data.bin and ENOENT independently.
Only the full command builds L05 through I01, links L05-6's five images and
grades libc. No diagnostic startup can earn credit.

## What runs

The C06-1 archive supplies the kernel and K01 route. C01, L06-1 and L05-6
come from pins.json. The remaining runtime trees come from L05-6's own pins.
prepare.py derives two scripts in scratch from the archived harness. It links
the L06-1 sources in place of the platform stand-in and renames L06's overlapping
memset and three os_unfair_lock functions to avoid duplicate definitions.
L05 owns memmem and bcopy in this profile, so the platform copies also
get private names. The launch adapter uses the
same two-byte index as argv to select C01 stdin and seed the F01-1 VFS before
entry. Every boot has a fresh VFS. File access is read-only and all pinned
native outcomes require no file changes.

The vector runners still own the expectations. Their host statuses are
context only. C01 compares exact fd 1 and fd 2 bytes after the startup
marker, plus exit or signal. This is a source rebuild under static test
startup, not execution of the captured Mac artifact. Each started case runs
twice with independent challenges. Different observations are flaky. An
unsupported trap takes precedence over output. A pre-main stop ends the run
and leaves unattempted rows blocked. Malformed serial or unclean teardown
aborts the harness. Full success requires all rows and both controls.

Inspect images/report.json for counts and row results, images/*.log for
serial, images/*.json for trap maps and images/*.negative for link checks.
The mutant must report 3:123 against 5:123 with exit 1. The missing-file
control runs the same probe and argv without seeding data.bin and requires
the ENOENT diagnostic and exit 2. Neither control adds a positive row.

## First divergence

[Recorded run](evidence.txt) stopped before the main marker at BSD 197
(mmap in L04 facts), then BREAKPOINT. The earlier thread traps and missing
allocation table no longer appear. The caller of mmap is unconfirmed.
No libc result or mutant pass can be claimed. Only pf.trunc was attempted.

For the C06 owner, the full command above stops on the first row. With
the built scratch tree, the minimal replay is:

```sh
cd "$WORK"
podman run --rm -v "$PWD:/w" -w /w l052run python3 -c '
import run
run.launch("stdio")
print(run.grade.boot("stdio", 0))'
```

Proposed L05-6-2-1 for integration/dynamic: route anonymous mmap through
F02 with real task mappings and teardown. Then repin C06 and rerun all
rows and both controls. Later startup dependencies remain unknown.
