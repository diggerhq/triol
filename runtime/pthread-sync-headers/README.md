# I03-1-1-1 pthread sync compile profile

From the repository root run `runtime/pthread-sync-headers/check.sh` on Linux
with Bash, Git, Python 3.12+, clang-19 (including resource headers) and
access to codeload.github.com. In a shallow clone first run

```sh
git fetch origin $(sed -nE 's/^[a-z0-9]+=([0-9a-f]{40})$/\1/p' runtime/pthread-sync-headers/check.sh)
```

The script uses scratch copies of four pinned inputs. It runs the I03-1-1
baseline, including I01 filtering, then reuses its 13 units, SDK and flags
with `-I runtime/pthread-headers -I runtime/pthread-sync-headers -include sync.h`.
The forced include gives the earlier placeholders temporary names before
declaring the six sync types. No predecessor edits are needed. Use this
only with the filtered release include paths from the replay.

The JSON result requires the original eight objects plus cond, mutex and
rwlock. The L06 size probe runs again and a separate translation unit checks
L06's private slots. Moving c_seq from byte 8 to 12 must fail by name.
The two remaining failures are Mach sync IPC and spawn attributes.

This checks object compilation only. The release uses packed mutex options
at L06's type offset and tracks recursion in those options, leaving L06's
count slot unused. The first condition sequence word shares L06's offset.
L06 leaves rwlock internals opaque. Do not exchange live records. Local
choices, unresolved constants and disabled tracing are in PROVENANCE.json.
