# I04-1 takeover: finish the per-file licence scan of the userland forks

You take over I04-1. Read `first-wave/next/I04-1.md` (the ticket brief); every rule there applies. Work on the existing branch `worker/I04-1` (head fa9f43d5 has the first commit). Open or reuse the draft PR "I04-1: …", "Requested by Mohamed Habib".

The previous worker died twice, silently, while scanning all 27 Darling forks in one go. Avoid that:
- Scan **one fork at a time**. After each fork, write its result to its own file (e.g. `research/userland-choice/forks/<fork>.json`), commit, and `git push` before starting the next.
- Keep every command short (well under 10 minutes). Avoid running a single process over all forks.
- If a fork still kills the run, record it as `blocked` with the last command and output, push, and go on to the next.
- At the end, report the forks you finished, any blocked ones, and the last fork done, in the PR body and in a reply.
