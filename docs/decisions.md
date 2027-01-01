# Decision log (coordinator)

| Date | Decision | By | Effect |
|---|---|---|---|
| 2027-01-01 | A11 question 2: implementation workers may read APSL XNU and dyld sources directly for interface facts. No clean-room split. Copying code or text stays forbidden. | Mohamed Habib | `xnu-source`, `dyld-source` approved in policy/provenance/inventory.json; A02 sheet kept as is; A05, A12, C03 may cite these sources. |
| 2027-01-01 | No billed macOS VM; Mac-dependent work (A09 native, C01, G2) stays pending. | builder thread, under the no-paid-capacity rule (not yet confirmed by Mohamed) | C01 not dispatched. |
| 2027-01-01 | A11 question 1: outbound licence for original Tirol code is Apache-2.0 (not dual-licensed). | Mohamed Habib | Root `LICENSE`; `project_license` and every original record switched from `LicenseRef-Tirol-Unselected` to `Apache-2.0`. |
| 2027-01-01 | A11 question 3: permissive allowlist approved as proposed: MIT, Apache-2.0, Apache-2.0 WITH LLVM-exception, BSD-2-Clause, BSD-3-Clause, ISC, Zlib, 0BSD, Unicode-3.0. | Mohamed Habib | `third_party_licenses.status` approved; POLICY_UNSETTLED no longer fires. Third-party source under the allowlist may enter with a pinned revision and a `PROVENANCE.json` record approved by the owner. |
| 2027-01-01 | A11 question 4: model-generated code (Claude via OpenComputer) may enter every lane and counts as original work under Apache-2.0. | Mohamed Habib | `opencomputer-claude` record approved. |
| 2027-01-01 | A11 question 5: PureDarwin and other APSL userspace stay comparator-only (A10), never packaged in a guest for now. | Mohamed Habib | `puredarwin` record stays pending for packaging; comparator use only. |
| 2027-01-01 | Unknown BSD call: ENOSYS, C=1, `T0 UNSUPPORTED … bsd_<x16>`, no SIGSYS in v0 (`syn.unknown_call`) | coordinator with B02 (PR #13) | Signals do not exist in v0; diverges from macOS deliberately |
| 2027-01-01 | x16 decoded strictly as 64-bit, no 16-bit truncation (`syn.nr_width`) | coordinator with B02 (PR #13) | A stray high bit stays visible as unsupported; diverges from macOS |
