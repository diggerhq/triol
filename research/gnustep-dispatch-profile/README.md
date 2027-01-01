# N01-1-1-2-2 · GNUstep dispatch on objc4

Compile-only arm64 Darwin profile for GSFFIInvocation.m, NSKVOSwizzling.m
and NSKeyValueCoding+Caching.m. The speculative inputs are isolated in
scratch. A successful compile does not establish forwarding or KVO behavior.

Run `research/gnustep-dispatch-profile/check.sh` from the repo root on Linux
with Python 3, git, tar, clang, LLVM tools, lld, libc++ headers (tested with
19.1.7) and network access. It prints the retained scratch directory.
To repeat just the probes, run `python3 -IB research/gnustep-dispatch-profile/check.py SCRATCH`.
The script archives the four exact Git inputs, generates N01-1 headers,
builds R01 using objc4's hash-checked LLVM headers and applies patches to
scratch copies with N01-1-1's strict patch reader.

## Reading decisions.tsv

F, K and C denote invocation, KVO and cached KVC respectively. Combined
letters mean all listed consumers. Names omit the Mach-O leading underscore.
A dash means no R01 dependency for that route. The direct rows include
compiler-generated imports. The check compares the declared dependencies
with external definitions from `llvm-nm -gUj` and each object's undefined
symbols from `llvm-nm -uj`. See results.txt for source SHA-256s and evidence.
The three encoding functions belong to #383. The two GS selector helpers
remain libs-base dependencies. Neither group is supplied by R01.

- Invocation uses the upstream NeXTRUNTIME branch (no typed selector).
  With that flag alone GSFFIInvocation.m:275 still assigns an undeclared
  __objc_msg_forward2. The patch excludes GNU hook installation. R01's
  objc_setForwardHandler takes message entry points, so passing a GNU
  callback that returns an IMP would use the wrong ABI. Normal lookup
  uses #336. Super lookup starts one level above the receiver's actual
  class, including the metaclass for a class message.
- NSKVO_FORCE_PORTABLE selects the existing notifying subclass with saved
  IMPs and associated state. Include common.h before objc/encoding.h for
  the GNU qualifier masks. There is no libobjc2 tagged-pointer test in this
  path. Do not infer that changing a tagged receiver's class is safe.
- The shim returns an opaque Method for the immediate cast back in KVC.
  No structure is dereferenced as a GNU slot. TIROL_UNCACHED_KVC bypasses
  both caches, so version zero never authorizes reuse. Dynamic resolution,
  concurrent swizzles, forwarding and performance remain untested.

## Sources

Original Apache-2.0 harness and shim. Patches to GNUstep libs-base
15dd3752e86c84bbc10665d64a8b3a8fb0367cf1 are LGPL-2.0-or-later with
upstream attribution and modification notices. See that release's
COPYING.LIB. External sources stay in scratch under their existing licenses.
The generator's pins.json and R01's PROVENANCE.json identify those inputs.
No SDK, generated headers or binaries are included.
