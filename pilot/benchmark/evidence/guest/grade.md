# P03 grade: p01-zlib-1.3.1-static

Acceptance: **not met** (in both cold and warm: the good build and at least one intentional failure graded pass against the Mac reference, from the Tirol guest, with no skips).

| | pass | fail | unsupported | blocked | flaky |
|---|---|---|---|---|---|
| cases | 0 | 0 | 0 | 6 | 0 |
| steps | 0 | 0 | 0 | 20 | 0 |

| Case | Executor | Status | First problem |
|---|---|---|---|
| cold/pass | tirol-guest | blocked | blocked before completion |
| cold/fail-test | tirol-guest | blocked | blocked before completion |
| cold/fail-compile | tirol-guest | blocked | blocked before completion |
| warm/pass | tirol-guest | blocked | blocked before completion |
| warm/fail-test | tirol-guest | blocked | blocked before completion |
| warm/fail-compile | tirol-guest | blocked | blocked before completion |

Missing runtime features by blocked steps:

| Owner | Blocked steps | Capabilities |
|---|---|---|
| C06 | 20 | dynamic_exec (20) |
| F09 | 20 | job_storage (20) |
