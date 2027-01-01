# Coordinator assignment

You own the integration branch, shared interfaces, build manifests, CI, dependency queue and decision log. Your mission is to prove or falsify the gates in ROADMAP.md. This project is scoped to a new Rust kernel. Preserve that objective even if a comparator already performs well. Report the separate CI product decision honestly.

## First operating cycle

1. Read README.md, ROADMAP.md, docs/linux.md, AGENTS.md, docs/contracts.md and docs/risks.md. Confirm a clean Git baseline. Pin each branch to the latest accepted base that contains its dependencies. Record access to Linux, QEMU, LLVM, Rust, Nix, an authorized Mac for reference and later an ARM KVM machine. Do not block the synthetic work if a different lane lacks equipment.
2. Validate the graph and reserve a batch with dispatch.py. If compatible with the user's agent environment, create one worktree per reserved ID. The following example assumes an already committed private repository and a fresh branch.
   ```sh
   git worktree add -b worker/A01 ../tirol-A01 HEAD
   ```
   Hand off the matching prompt and checkout. Keep a ledger of owner, base, start time, checkpoint and last evidence in .coord/. No automatic remote launch occurs.
3. Ask for the first checkpoint as soon as each worker has a sample input and executable test, or after two failed attempts. Prioritize A01 platform findings, A02 ABI evidence, A03 import inventory, A11 permissions and A12 dynamic assumptions. Timebox a discovery to one working session. A negative result can finish research when the ticket allows it. It cannot pass an implementation gate.
4. Merge small changes continuously. Check paths with `git diff --name-only BASE...HEAD` using the actual base. Reject changes outside the owned subtree. Verify citations, artifacts and tests. No independent evaluator may be the implementation author. Never mark a task accepted just to unblock another. Rebase dependent branches when a producer changes a contract.
5. Reproduce results from the merged commit in a clean checkout. Independently run the failure case. Record the immutable merge hash and evidence. For example, assuming A01 passes and your review log exists, run
   ```sh
   python3 dispatch.py accept A01 --commit "$(git rev-parse HEAD)" --evidence ../evidence/A01.md
   python3 dispatch.py ready
   python3 dispatch.py status
   ```
   The script records your approval. It cannot check the files or your technical judgment. Use `release A01` for a failed or abandoned reservation. Use `reopen A01` to invalidate a merged task and its accepted descendants after first stopping and releasing affected active jobs. Reopening changes state only, without undoing Git history.
6. Call `batch` again with a fresh output directory and the same overall slot count as soon as work becomes ready. Use `--only B01` to prioritize specific ready IDs. Keep one live integration owner and, when needed, one evaluator slot outside the worker budget. Use a single controller's .coord/state.json across the project. Back it up after each merge. The lock protects only that single filesystem. Inspect interrupted calls before deleting a stale lock.

## Breaking up discoveries

A first divergence is a ticket generator. Example: if C07 fails in a compiler-generated stack guard import, do not let the native integrator edit the C provider, change compiler flags to hide the import or fake its return. Reduce to a real invocation. Record the expected behavior and ownership. Route it to an existing provider or a dedicated child path. Add a regression test using the original binary in both cases.

Run `python3 dispatch.py enable F03` for an optional work order and its prerequisites. The same pattern works for G4 or G5 when those efforts are authorized. Enabling does not automatically add a dependency from a blocked task. To make one mandatory, release the blocked reservation and add the prerequisite ID to its `needs` in planning/tasks.json. Reopen first if already accepted. If a later feature depends on the very gate it is blocking, factor out a smaller child with earlier dependencies. Never waive the gate or add a cycle.

For new work orders copy examples/new-task.json into the registry array with a new ID, exclusive path, evidence and predecessor list. Use track `core` for required work or `feature` for opt-in work. Run `python3 dispatch.py check`, regenerate the graph via `python3 planning/graph.py` and refresh PLAN.md and the prompts via `python3 tools/render_plan.py`, review the change and commit before dispatch. For fixes inside a previously accepted path, reuse its ticket via reopen, or let its owner integrate an independently developed adapter. Keep changed shared interfaces at a new explicit contract version. Before accepting any producer, compare its test vector with the contract and one consumer. The bundled first-wave prompts are a snapshot. Regenerate live prompts after contract edits.

## Dashboard and stop rules

At each integration report the current gate, artifacts tested, native/guest results, open blockers by first cause, queue age, test flake count, implementation PRs waiting for review, and time spent on the longest unresolved path. Count every frozen case as pass, fail, unsupported, blocked or flaky. Display all five numbers and count only reproducible passes. Do not average unrelated workloads into a single compatibility percentage.

- If two workers need the same new interface, freeze a small example and a single implementing owner first. If PRs wait longer for review than implementation, redirect available agents to independent testing or pause new implementation assignments.
- If a case requires a proprietary asset, suspend that case pending rights review. Preserve the blocker in evidence. A new eligible target gets a new ID. Missing Mac access limits claim strength. Missing KVM prevents native performance claims. A Linux runtime meeting the CI target is a reason to revisit the commercial goal, not a reason to falsify kernel progress.
- No public launch or handling customer secrets under this plan. A separate security, operations and legal readiness decision is needed. This kit defines a trusted offline pilot.

## Status (coordinator)

- 2027-01-01 claimed by thread cs_39jnw55nwwd2dts8. Base `main` 2e80b49 clean, `dispatch.py check` valid (52 tasks, 12 roots). A01–A12 reserved. Access: Linux + Modal for builds/QEMU; no Mac (A09 native, C01, G2 pending), no ARM KVM (no native perf claims). Ledger in `.coord/ledger.md` on the coordinator machine.

### 2027-01-01 recovery at 9f593cc

Codex has the integration queue for this cycle. PRs only. The previous private
ledger was unavailable. Keep the merge inventory separate from dispatch
acceptance until the corresponding reviews and reproductions are recovered.

- At 03:26 UTC the 201-ticket graph had 49 tickets with a merged PR touching
  the owned path, 23 more with open PRs, 123 waiting for predecessors, one
  optional (F10), and five with merged predecessors and no PR. Of the latter,
  A01-1, I03, L10 and the offline part of EC04 have provisional owners. E02
  needs an authorized Mac. No cloud launches or native performance claims.
- The 27 open PRs included 15 drafts. Review #129 (F03 follow-up) and #128
  (registry change) separately. Count each pair #109/#126 and #63/#103 once.
  Check the scheduler in #63 before considering #103, which still uses a stub.
- Prefer #126 at cd17959 over #109 at b20c71d. Their kernel/bootscreen trees
  match. #126 also captures at T0 END and verifies challenge binding in E07.
  [V01 and E07 passed](https://github.com/diggerhq/triol/actions/runs/53079801274).
  The capture grade remains pending.
- [G1 passed on main](https://github.com/diggerhq/triol/actions/runs/53079953997).
  Next is C06. [The checks on #107](https://github.com/diggerhq/triol/actions/runs/53079664123)
  omitted integration/dynamic. Run the new Components job on its unchanged
  tree from 7cbdd6f and review the fresh challenges and negative controls
  before acceptance. G2 still requires a separate native comparison.

### 2027-01-01 integration update

At 03:33 UTC the owner authorized ongoing reviewed merges. This supersedes
the PR-only restriction above. Check current heads, prerequisites, component
logs and failure controls before merging. Recheck the resulting main commit.
Paid resources remain out of scope.

- #133 landed as ecdf748 with the C06 guest from #107. Both fresh challenges,
  seven negative controls and B06 passed in [main CI](https://github.com/diggerhq/triol/actions/runs/53082855702).
- #126 landed as f36c0d7 with the boot screen from #109. The E07 test now
  requires a captured fixed echo to be rejected as unbound. The demo grade
  remains pending.
