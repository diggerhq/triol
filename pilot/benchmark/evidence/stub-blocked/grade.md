# P03 grade: p01-zlib-1.3.1-static

Acceptance: **not met** (in both cold and warm: the good build and at least one intentional failure graded pass against the Mac reference, from the Tirol guest, with no skips).

| | pass | fail | unsupported | blocked | flaky |
|---|---|---|---|---|---|
| cases | 0 | 0 | 0 | 6 | 0 |
| steps | 0 | 0 | 0 | 20 | 0 |

| Case | Executor | Status | First problem |
|---|---|---|---|
| cold/pass | stub:blocked | blocked | blocked before completion |
| cold/fail-test | stub:blocked | blocked | blocked before completion |
| cold/fail-compile | stub:blocked | blocked | blocked before completion |
| warm/pass | stub:blocked | blocked | blocked before completion |
| warm/fail-test | stub:blocked | blocked | blocked before completion |
| warm/fail-compile | stub:blocked | blocked | blocked before completion |

Missing runtime features by blocked steps:

| Owner | Blocked steps | Capabilities |
|---|---|---|
| C06 | 20 | dynamic_exec (20) |
| F06 | 20 | spawn_wait (20) |
| I02 | 20 | shell_userland (20), make (10) |
| P02 | 20 | job_api (20) |
| F01 | 16 | files (16) |
| F09 | 16 | job_storage (16) |
| F08 | 12 | toolchain (12) |
| K02 | 12 | vm_interface (12) |
| K05 | 12 | fs_semantics (12) |
| K01 | 6 | threads (6) |
| K03 | 6 | signals (6) |
| G3 | 4 | public_cli (4) |
