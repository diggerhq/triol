# K08-1 guest verification experiment

Run `bash integration/signature-lab/check.sh` in a full checkout with the
C06 toolchain, QEMU and the objects for #233, #78 and #246. For a checkout
missing the drafts, fetch `pull/78/head` and `pull/246/head` from origin.
The script exports the exact revisions listed in check.sh into a temporary
directory, applies the proposed diff there and deletes the directory on exit.
It runs the linker tests and builds only the public diagnostic guest.
No changes to the production launcher take effect from this directory.

## Interface under review

C05 passes the unchanged plan to `load_c05_enforced`. Only the private
`Verified` constructor invokes the concrete K08 Enforce process and binds
the immutable main slice to the report. The report is output only. All
file-backed slots up to the signature must match. Main segments with any
execute permission must be fully file-backed RX with the same maximum,
inside that coverage. The remaining segments cannot acquire execute later.
Signed dylibs and interpreters remain unsupported. Default loading still
refuses the signature command.

The loader copies from the same slices it validated. It stages program
text read-only, applies data fixups and reads back every main text byte
before enabling execution. The diagnostic sink checks B01 page tables
for writable aliases at each executable map or protection change. For
the signed main the grader requires all 32 or 64 reads, instruction sync,
RX protection, VA invalidation and barrier in order. On refusal C06
destroys the unpublished address space and reports remaining frames and tables separately. Its T0 START record also appears
for refused attempts, so the grader checks for actual task launch and SVCs.

## Report lifetime and rollback

Both public enforced entry points clear the report before validation.
The same report is reused for a successful launch and a missing-library
planning failure. The latter must report zero counts and flags. A host
test also checks direct loader refusal when the main is absent.
Preflight flags describe verification only. A staged mismatch can retain
these flags while the launch returns an error.

The second fixture uses extra linker header padding to span two 16 KiB
text pages. Both must be compared before the first RX transition.
The late fault corrupts the final staged byte on page two. It must
produce no protection changes or executable maps. The grader compares
every protection event with the expected sequence and tests injected
events with each possible permission value.

## Limits

The two C06 layouts exercise valid signed and unsigned startup, missing
verification, changed code, three invalid commands or ranges, a signed
dependency, a re-signed zero-fill tail, a latent execute permission and
a last-byte staging fault. Launches three and four check recovery with
fresh signed tasks. Each successful launch must echo the challenge and
exit 37. Removing required diagnostic records must fail grading.

The scope is ad hoc integrity without entitlements or identity claims.
A failed page check returns a preflight denial before task creation.
The verifier's kill reason does not establish a running task was killed.
Reference comparisons, runtime enforcement after launch and C07 acceptance
remain outstanding. This experiment does not run reference probes.
