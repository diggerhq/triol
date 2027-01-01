# Decision log (coordinator)

| Date | Decision | By | Effect |
|---|---|---|---|
| 2027-01-01 | A11 question 2: implementation workers may read APSL XNU and dyld sources directly for interface facts. No clean-room split. Copying code or text stays forbidden. | Mohamed Habib | `xnu-source`, `dyld-source` approved in policy/provenance/inventory.json; A02 sheet kept as is; A05, A12, C03 may cite these sources. |
| 2027-01-01 | No billed macOS VM; Mac-dependent work (A09 native, C01, G2) stays pending. | builder thread, under the no-paid-capacity rule (not yet confirmed by Mohamed) | C01 not dispatched. |
| 2027-01-01 | A11 questions 1, 3, 4, 5 open. Until 3 is settled no third-party source enters the repository. | — | POLICY_UNSETTLED enforced by `make verify`. |
