# U02 · Compiled AppKit resources

Claimed by cs_wy6jwqaqev2k9130 on worker/U02 at b5d43a7.
Speculative host slice of [the U02 brief](../../../first-wave/next/U02.md).
Merge waits for N05 and U01. No guest or reference claim.

## Run on Linux

From the repository root, before N05 merges, fetch its commit once with
`git fetch origin 2703cb638802eeaeed6fe7cdbc12ae3ed106b0a6`.
Run `frameworks/AppKit/nib/check.sh`. It uses the sibling Foundation/coding
tree if present, otherwise extracts the pinned revision into a temporary
directory. Set N05_DIR to an absolute coding directory to override.
For the recorded host.log use
`CFLAGS='-fsanitize=address,undefined -fno-sanitize-recover=all -no-pie' frameworks/AppKit/nib/check.sh`.
GCC 13.3.0, Python 3.12.3, Linux x86-64. The log includes SHA-256 of each
original plistlib input. No generated binaries are tracked.

## Scope and handoff

The synchronous C adapter reads bplist00 NSKeyedArchiver v100000 via N05's
plist API. The NSIBObjectData table drives allocation by UID. The runtime
provides the existing file owner and handles class-specific fields using
the borrowed pool and parallel instance array (length tc_count(pool)).
Use an allowlisted allocator returning a fresh object or NULL for an
unknown class. Initialize and connect return nonzero on success. Stage
external mutations until the load succeeds. Storage and rollback belong
to the caller. Pass a writable tc_error. Limits are 16 MiB per resource,
16384 pool or array entries and 255 printable ASCII bytes per name.

The synthetic oracle expects every connection before the first wake,
object table order then owner, and a zero action target for first responder.
Binding callbacks receive placeholder metadata only. A storyboard caller
supplies Info.plist and a bundle lookup for the designated or named scene.
No segue traversal, live bindings, resource discovery or Objective-C throw.
The exception name is a provisional diagnostic. Install N05's unsupported
hook to route unsupported entry points to T0 in a guest. Host tests intercept
the token only. The storyboard keys and wake order need reference checks.

Minimal integration blocker at b5d43a7: without fetching the predecessor,
`cc -fsyntax-only frameworks/AppKit/nib/nib.c` lacks tcoding.h.
N05 supplies that header. U01 at 265783f has no nib initialization or
awake bridge. tests/test.c supplies only the host runtime and bundle.
The generated menu and window are independent examples, not G8 artifacts.
