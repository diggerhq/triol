# N01-3-1 · Darling Foundation on arm64

Claimed on worker/N01-3-1 against a099336f under the [ticket](../../first-wave/next/N01-3-1.md).
The N01 pool grows from **457 to 510 thin arm64 MH_OBJECTs out of 517**.
The fixed N01-3 closure loses 172 unresolved names and gains 170, moving
from 626 to **624**. Among the 4,073 additional external definitions are
`_CFGetTypeID` and `_OBJC_CLASS_$_NSInvocation`. This includes compiler
symbols and C++ instantiations. Two new unresolved Objective-C imports
are `__class_isFutureClass` and `_objc_isAuto`. No link or execution claim.

| Part | Recovered | Still failing |
|---|---:|---:|
| CFNetwork | 18 | 5 |
| CoreAutoLayout | 3 | 0 |
| CoreFoundation | 10 | 2 |
| Foundation | 22 | 0 |

## Replay

From this directory on Debian trixie with Python 3, git, ca-certificates,
clang-19 and llvm-19, run these commands.

```sh
./check.sh
./check.sh --full
```

The first checks the [60 rows](results/units.tsv) against the pinned
first-error digest, required definitions, delta accounting and an edited
count. The second needs network and disposable disk under TMPDIR. It
archives N01 (#231 afc9315a) and N01-3 (#320 7c17daec) outside the tree,
runs N01's fetch and compiler, and compares both baseline TSVs byte for
byte before changing anything. JOBS defaults to 6. The compiler checks
the little-endian magic, CPU, subtype and file type and runs llvm-nm.
Only the 60 failures enter triage. The original 457 objects remain intact.

[Profiles](profile.py) are per file. [Controls](results/controls.tsv)
record the first error without each option, including each line deletion
in multi-line shims. The unmodified compile supplies the single-option
negative and both pre-patch errors. A second pass runs the pinned extractor
and closure with the same E04 matrix, objc4-951.7 surface and libobjc.tbd.
[Summary](results/summary.json) retains the closure input hashes and counts.
[Names](results/symbols.tsv) compares sets of global definitions and
unresolved names across the entire pool. All four files must match exactly.

## Profile boundaries

* DARLING exposes the CFInternal object check and Objective-C mode parses
  CFRuntime's selectors. DARLING also selects upstream alternatives, e.g.
  CFHTTPAuthentication skips the non-Darling ticket path. CFUtilities
  selects the upstream stderr fallback without dispatch or ASL. These
  profiles measure translation units independently.
* The frame typedef follows Darling objc4 runtime/message.h. The cookie
  declaration follows Cookies/CFHTTPCookie.c. The category describes
  NSConstantNumbers.m's reverse comparison. The checked addition models
  CFRunLoop's single unsigned overflow check. The signed 32-bit Kerberos
  error type serves only spnegoBlob's declaration, per MIT krb5.
* N01's candidates.json, NOTICE and gitlinks govern the scratch Darling
  tree and public objc4 sources. Other header roots come from its libc++,
  libxml2, Security, cctools and XNU trees. Only arch.h is mapped from
  cctools to avoid shadowing dyld.h. Additional public headers come from
  curl 8.14.1 and mDNSResponder (pins and licences in PROVENANCE.json).
  No Apple SDK or proprietary header is supplied.
* Of the seven failures, JavaScriptGlue and SecureTransportPriv require
  private interfaces. Two legacy NetServices units need the old
  DNSServiceDiscovery API, absent from the modern DNS-SD header.
  spnegoKrb needs full Kerberos and GSS interfaces. GSFFIInvocation
  collides with the invocation frame and needs GNUstep cifframe support.
  CFBasicHashFindBucket is an include template requiring caller macros.
  It remains in the denominator. No first error required a Linux-only API.
  The table distinguishes language mode and API signature mismatches
  from missing headers.

## Fork notices

Original tooling and shims are Apache-2.0. The two zero-context diffs
apply only to scratch sources, retaining their existing notices.

* runtime.patch modifies GSObjCRuntime.m, copyright (C) 1995–2010 Free
  Software Foundation, Inc., LGPL-2.0-or-later. Specify UTF-8 for selector
  and ivar names passed to CFStringCreateWithCString.
* size.patch modifies ntlmBlobPriv.cpp, copyright (c) 2005 Apple Computer,
  Inc. All rights reserved. APSL-2.0, see upstream src/APPLE_LICENSE.
  Match the CSSM_SIZE output parameter on LP64.

Changes dated 2027-01-01 for N01-3-1. No upstream binaries are included.
