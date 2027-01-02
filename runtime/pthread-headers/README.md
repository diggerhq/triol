# I03-1-1 pthread compile profile

Run `runtime/pthread-headers/check.sh` from the repository root on Linux with
Git, Bash, Python 3.12+, clang-19 and access to codeload.github.com. Fetch
the three commits in check.sh first in shallow CI clones. The script uses
scratch space for the I03 SDK, objects and mutant. It emits JSON on stdout.

The replay takes I03-1's compiler adapter directly from its pinned script.
It scans all eleven archives with the pinned I01 policy before assembling
the SDK. Only libpthread's Xcode target is compiled. Both runs use the same
13 sources, flags and SDK. The second adds this directory with `-I`.
The probe checks L06 facts and the original filtered release's layout checks.
A separate compile inserts one word before TSD and must fail at pthread_s.tsd.

## Boundaries

Use only for this arm64 macOS 14 compile experiment. L06 and this profile
share the signature, cleanup pointer, TSD and storage sizes. L06 stores its
own thread ID at 72. The release checks 216 for direct access, so the two
private records cannot be interchanged. No link, runtime or SDK compatibility
is claimed. Unverified private choices are listed in PROVENANCE.json.
Symbolic extern constants deliberately leave unresolved references.

The remaining failures in evidence.json cover the Mach sync and trace
headers, spawn attributes and condition/rwlock internals. No source units
are skipped. Keep the shared I01 exclusions intact.
