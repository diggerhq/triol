# A11 permitted inputs and provenance

Ticket A11 owns `policy/provenance/`. It records where every input comes from, which lane may use it and what it obliges, and it checks that nothing of unknown provenance enters the repository. This is an engineering control. It is **not legal advice or clearance**, it selects no outbound licence and it distributes nothing. Items marked *proposed* or *pending* wait for Mohamed Habib.

## Files

| File | What it is |
|---|---|
| `policy.json` | Vocabulary, lanes, the approved third-party licence allowlist (names and prefixes) and escalation list, forbidden classes and forbidden content markers (hex-encoded). |
| `inventory.json` | Inventory of the current repository and every external input: origin, revision, licence, redistribution, service use, notices, object-only, SDK access, approval and unknowns. |
| `check.py` | The metadata check. Standard-library Python 3.10+, no network. |
| `vectors/allowed.json`, `vectors/forbidden.json` | Machine-readable test vectors. Each forbidden record and file names the error code it must produce (`expect`). |
| `test_check.py` | Unit tests, including the CI gate for unknown provenance. |

## Commands

```sh
python3 policy/provenance/test_check.py -v              # 11 tests
python3 policy/provenance/check.py --repo               # every tracked file; exit 1 on any error
python3 policy/provenance/check.py --added origin/main  # only files added or changed on this branch
python3 policy/provenance/check.py --manifest policy/provenance/vectors/allowed.json    # PASS
python3 policy/provenance/check.py --manifest policy/provenance/vectors/forbidden.json  # FAIL, exit 1
```

Add `--json` for a machine-readable result (`{"v":0,"ok":…,"errors":[{"code","where","msg"}],…}`).

## Proposed lanes

| Lane | What belongs there | May enter the repository |
|---|---|---|
| `original-kernel` | Tirol kernel code written for the project from public interface facts, architecture manuals and original examples. | Original code only. No third-party source at all, whatever its licence. |
| `original-support` | Project tests, runners, tools, docs, planning and synthetic fixtures. | Original code and original synthetic fixtures with a recorded sha256. |
| `external-oss` | Third-party open-source userspace that a guest image may one day package (candidate CLIs such as jq, a C library). | Metadata and acquisition recipes now. Source only after the owner approves the allowlist and the record itself. Third-party binaries never. |
| `authorized-reference` | Sources read for facts (XNU, dyld, Apple docs, LLVM headers) and reference hosts (a licensed Mac, Xcode). | Observation data and docs only. No copied text, code, SDK material or Apple binaries. |
| `host-tool` | Tools and services used on build hosts (Rust, QEMU, Python, Make, GitHub Actions, Modal, Claude via OpenComputer). | Never committed. Records note what leaves the project (source uploaded to a service) and notices owed if outputs ship. |

## What the check enforces

Every tracked file must match a record, in `inventory.json` or in a `PROVENANCE.json` sidecar. A sidecar covers only paths below its own directory, so each ticket owner records its own additions without touching this subtree. Records must carry all fields. Repository records fail on:

- unknown licence or author, generated content without `generated_by`, or an unconfirmed generation status with no recorded unknown (`UNKNOWN_PROVENANCE`);
- an outbound licence chosen for original work instead of `Apache-2.0` (`LICENSE_SELECTED`);
- forbidden classes: Apple SDK, proprietary frameworks, the shared cache, leaked or internal source, App Store apps, DarwinTest material, verbatim ports, customer secrets, and SDK material limited to authorized hosts (`FORBIDDEN_CLASS`);
- third-party object code or binaries, and Mach-O, fat or shared-cache bytes without an original fixture record (`THIRD_PARTY_BINARY`);
- third-party code in the kernel lane, code in the reference lane, committed host tools (`LANE_MISMATCH`);
- third-party material with a branch or tag instead of a commit hash or sha256 (`MUTABLE_REVISION`), without licence evidence, or without a named approver (`UNAPPROVED_THIRD_PARTY`);
- APSL, GPL, LGPL, MPL, EPL, CDDL, PSF or any `LicenseRef-` in the repository (`LICENSE_ESCALATE`), unlisted licences (`LICENSE_NOT_ALLOWED`), and any third-party source at all while the allowlist is only proposed (`POLICY_UNSETTLED`);
- APSL or GPL header and licence text, or the shared-cache name, inside files recorded as original (`FORBIDDEN_MARKER`);
- a fixture whose bytes no longer match its recorded sha256 (`DIGEST_MISMATCH`).

External records may describe forbidden or unsettled inputs (that is the inventory), but a record with unknowns must stay `pending`. Pending items and mutable host-tool revisions print as warnings.

## Inventory findings (2027-01-01, base 1b20479)

- The tree has no third-party code, no external crates (both Cargo.lock files list only local packages), no binaries and none of the forbidden markers. All 58 tracked files are covered.
- Unknown: whether the starter upload (5013c74) was hand-written or generated. `kernel/image` constants were cross-read against APSL XNU headers and LLVM `MachO.h`; their independence as interface facts has not been reviewed.
- Obligation: a built kernel ELF contains Rust `core` and `compiler_builtins` object code (MIT OR Apache-2.0). Any future distribution of a kernel binary needs their notices.
- Service use: source goes to GitHub, to Modal sandboxes for builds and QEMU runs, and to Claude via OpenComputer, which writes most code.
- Host tools are unpinned (Ubuntu apt QEMU and Make, Python, `actions/checkout@v4` as a tag). Pinning is the coordinator's call for CI.
- No reference Mac, Xcode or Apple developer account exists. A09 native capture, C01 and G2 stay blocked.

## Owner decisions

All five were decided by Mohamed Habib on 2027-01-01; see docs/decisions.md. 1: Apache-2.0 (not dual). 3: allowlist approved as proposed. 4: model-generated code allowed in every lane, counts as original. 5: PureDarwin and other APSL userspace stay comparator-only. The original questions:

1. Outbound licence for original Tirol code. Until chosen, original records use `Apache-2.0`.
2. **Decided 2027-01-01 by Mohamed Habib: yes, direct reading allowed** (see docs/decisions.md). May implementation workers read APSL sources (XNU `syscalls.master`, `thread_status.h`, dyld) directly, or only a curated facts list prepared by someone else (a clean-room split)? This affects A02, A05, A12 and C03.
3. Approve, change or reject the proposed permissive allowlist (MIT, Apache-2.0, BSD-2/3-Clause, ISC, Zlib, 0BSD, Unicode-3.0, Apache-2.0 WITH LLVM-exception) for the external-oss lane. Until then no third-party source enters the repository.
4. Confirm that model-generated code (Claude via OpenComputer) may enter every lane and counts as original work for the outbound licence.
5. Whether PureDarwin or other APSL userspace may ever be packaged in a guest, or stays a comparator (A10).

## Rollout (coordinator)

Wiring this into `make verify` and CI is the coordinator's job (root files). Proposed lines: `python3 policy/provenance/test_check.py` and `python3 policy/provenance/check.py --repo`. Open branches that add new top-level directories (for example `spec/arm64/`, `research/targets/`) fail `--repo` until their owner adds a `PROVENANCE.json` sidecar; paths under `kernel/` are already covered as original kernel work.
