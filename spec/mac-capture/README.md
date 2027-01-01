# I06 • Mac reference capture

Expected behavior from the positive cases in planning/tasks.json. These are
probe requirements, not observations. Each failed invariant exits nonzero.

| Root | What the Mac program must observe |
| --- | --- |
| L01 | Four simultaneous threads start with the TLS initializer and retain distinct writes. |
| L06 | For seeds 0–99 the static mutex protects the total, once runs once and workers read back requested QoS. |
| K03 | A bad access reaches the Mach handler before SIGSEGV, both identify the fault page. SIGALRM follows. Preserve numeric codes. |
| K11 | A shell-free self-spawn redirects a pipe, reports the correct process identities via proc_pidinfo and exits with the expected status. |
| K14 | A scripted terminal sends a key and literal ^C in raw mode, then ^C signals the foreground reader after restore. |
| R01 | Category dispatch, protocol conformance and dynamic resolution work. A weak reference clears on pool drain. |
| K06 | Loopback TCP, UDP and Unix peers exchange payloads. The Unix receiver can use a passed fd. |
| K04 | dispatch_after and a dispatch_source timer both fire. This covers I06’s timer subset only. |
