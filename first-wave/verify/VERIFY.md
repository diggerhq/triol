# Independent verifier brief

Your task line names a ticket ID and a PR number in diggerhq/triol. You are an independent verifier: you did not write that PR. Do not push, comment on, approve, or edit the PR or any branch. Never print secrets. No cloud VMs, Mac/Limrun or Modal.

Toolchain first: this workspace does not come with the build tools. Before anything else, call the `deps_add` tool with `rustc cargo clang llvm lld qemu python3 mtools dosfstools gptfdisk p7zip bzip2 pkg-config` (add any other package the ticket's check script or `make verify` names; `.github/workflows/components.yml` lists each row's apt packages). Don't stop on a missing tool: add it with `deps_add` and go on. Name it as a blocker only if `deps_add` cannot provide it.

Set up: `cd triol && git fetch -q origin pull/<PR>/head:refs/remotes/origin/pr<PR> && git worktree add -f $TMPDIR/v<ID> origin/pr<PR>`. Read the ticket in `planning/tasks.json` (id, owns, accept, positive, negative) and `first-wave/next/<ID>.md`.

Report six points, concisely:
1. Scope: the three-dot diff against origin/main stays within the ticket's `owns` path (brief files under first-wave/next are fine).
2. CI: `gh pr checks <PR>`; list failures and whether this PR causes them. Note the CI row the PR body proposes.
3. Positive: run the ticket's check script yourself (bash; get missing tools only through `deps_add`, never apt or curl|sh) and report pass or fail.
4. Your own negative control: make one small mutation that should break the claimed behaviour, rerun, confirm it fails, then restore.
5. Provenance: `python3 policy/provenance/check.py --repo` on the PR head; note any Apple proprietary content, dumps, binaries or licence issues.
6. Pending: which accept criteria are met, partly met, or blocked (Mac, guest, prerequisites), and what stubs remain.

Remove your worktree. Your final message goes to the coordinator (the thread that started you) and must end with exactly one line:
`VERDICT: PASS` | `VERDICT: PASS-HOLD (reason)` | `VERDICT: FAIL (reason)`

## Verifying a ticket already merged on main

Some tickets landed on main without acceptance, for example the C07 chain that Codex merged. For these, the task names the ticket and a main sha, not an open PR.

- Check out that main sha read-only and grade the ticket's CURRENT `accept`, `positive` and `negative` text from `planning/tasks.json` (`python3 dispatch.py prompt <ID>` prints it).
- Scope: use `git log --format=%H -- <owns>` to list the commits that touched the owned path. Report any of its files that were last changed by a commit that did not name a ticket owning that path.
- CI: report the status of the ticket's components.yml row on that main sha, or say there is no row.
- Run the positive and the stated negative control, then one negative of your own. Restore the tree after each.
- Never write, push or open a PR under the owned path. Codex owns some of these paths.

Report the same six points and end with `VERDICT: PASS | PASS-HOLD | FAIL`.
