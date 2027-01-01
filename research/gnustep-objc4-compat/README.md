# N01-1-1: objc4 compatibility layer for GNUstep libs-base on arm64

GNUstep libs-base `Source/NSObject.m`, `NSArray.m` and `NSDictionary.m`
(base-1_32_0, `15dd3752`) compile to thin arm64 Mach-O objects
(`arm64-apple-macosx11`) against the objc4 runtime headers, using N01-1's
configuration (`research/gnustep-config`, #315 at `c7637b5`) plus this layer:

- `include/objc/Protocol.h`: a header shim (G1).
- `include/GSObjC4Compat.h`: a prefix header (G2, G4).
- `patches/libs-base/*.patch`: casts at the IMP call sites (G3). These patches
  stay under libs-base's LGPL.

The layer adds these flags after N01-1's:
`-I research/gnustep-objc4-compat/include -include GSObjC4Compat.h`.

## Gaps

| id | TUs | symptom without the fix | cause | fix |
|---|---|---|---|---|
| G1 | NSObject | `duplicate interface definition for class 'NSObject'` | objc4 `objc/Protocol.h` includes `objc/NSObject.h`, which declares the runtime's own root class | shim `Protocol.h` (same guard) that only includes `<objc/runtime.h>` |
| G2 | NSObject | `call to undeclared function 'objc_msg_lookup'` | GNU runtime lookup; objc4 has none | `objc_msg_lookup(r,s)` → `class_getMethodImplementation(object_getClass(r), s)`, NULL for nil |
| G3 | all three | `too many arguments to function call, expected 0` (4 / 29 / 34 errors) | objc4 `objc-api.h:122` forces `OBJC_OLD_DISPATCH_PROTOTYPES 0` on arm64, so `IMP` is `void (*)(void)` | 70 casts to the exact method prototype (LGPL patches) |
| G4 | NSObject | `incompatible pointer to integer conversion assigning to 'NSUInteger' from 'id'` | the SDK's `AvailabilityMacros.h` sets `MAC_OS_X_VERSION_MAX_ALLOWED` before `GSVersionMacros.h`, which then sets `GS_OPENSTEP_V` and hides GNUstep-only API | read `GSVersionMacros.h` first in internal builds |

`gaps.json` is the machine-readable form, including each negative control.

Why G3 uses casts and not the old variadic IMP: on Darwin arm64, variadic
arguments go on the stack while the called method reads them from registers.
Switching `OBJC_OLD_DISPATCH_PROTOTYPES` back on would compile, but every call
would pass its arguments in the wrong place. `tools/layer.py audit` checks all
70 casts against clang's AST of the selector declarations: 66 are checked
against a header declaration and 4 by an explicit rule (dynamic selectors in
`-performSelector:` and the `.cxx_destruct` destructor).

## Results (`results/controls.json`, clang 21.1.8)

| control | NSObject.m | NSArray.m | NSDictionary.m |
|---|---|---|---|
| positive | ok | ok | ok |
| drop-G1 (no Protocol.h shim) | fail | ok | ok |
| drop-G2 (no objc_msg_lookup mapping) | fail | ok | ok |
| drop-G3 (patches unapplied) | fail | fail | fail |
| drop-G4 (no GSVersionMacros first) | fail | ok | ok |

Each failing control must fail on its expected first error (`gaps.json`).
Every positive object is checked for the thin arm64 `MH_OBJECT` header.

## Commands

```sh
research/gnustep-objc4-compat/check.sh          # offline: python3 only
research/gnustep-objc4-compat/check.sh --full   # CI: also compiles (git, python3, clang, network)
GSC_SCRATCH=/tmp/gsc research/gnustep-objc4-compat/check.sh --full   # reuse fetched inputs
```

`--full` runs `reproduce.sh`, which does the following:

1. Fetches N01-1's pinned inputs (about 1.4 GB, into scratch).
2. Generates N01-1's headers.
3. Runs the positive build and the four drop controls.
4. Runs the cast audit.
5. Requires the committed `results/controls.json`: byte for byte under clang
   21.1.8, the same ok/fail for every control and TU under another clang
   (CI's Debian clang 19.1.7 passes).
6. Runs the compile tests. These remove the Protocol.h shim, delete the
   `objc_msg_lookup` define, revert one NSArray cast, and feed the audit a
   wrong parameter type, a `void *` return and a wrong selector table. The
   audit also fails if any cast in a patch cannot be parsed or the count
   differs from `layer.json`.

Until #315 merges, N01-1's tree is read from its pinned commit through
`git archive`, read-only.

## Limits

- Only these three TUs are covered. With the headers alone (no patches),
  libs-base goes from 214/280 to 215/280 TUs compiling under N01-1's
  configuration. The remaining failures are:
  - 24 TUs with uncast IMP calls (G3 in other files);
  - 12 TUs that include GNU `objc/encoding.h`;
  - optional libraries and Windows-only files.
- `ObjectiveC2/blocks_runtime.m` is GNU-runtime-only. The prefix header makes
  it fail, so a real build should leave it out or scope the header.
- G4 also applies to TUs that N01-1 reports as ok: without it, hidden
  GNUstep API is called with implicit `id` returns.
- Compile only. Nothing is linked or run, and the `objc_msg_lookup`
  forwarding semantics for unknown selectors are unverified.
