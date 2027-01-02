# Foundation link surfaces (N01-3-2)

[Ticket](../../first-wave/next/N01-3-2.md) claimed on worker/N01-3-2.
The arm64 macOS test stubs reduce the pinned strict link from **58 to 35**
undefined names. [link.json](link.json) lists both the 23 resolved names
and the 35 still missing. The consumer uses no XPC symbols. A separate
pointer relocation test checks every ICU and XPC binding. Neither test
executes code or establishes runtime support.

## Reproduce from this directory

```sh
./check.sh
./reproduce.sh "$(mktemp -d)"
```

Use Linux, git, curl, tar, CA certificates and Python 3.10+. The second
command also needs Debian trixie clang-19, llvm-19 and lld-19 and fetches
the N01 source tree (~1.7 GB). Use a fresh absolute directory for a clean
build. An existing build.json reuses those objects. Both commands need
network access. Only scratch receives upstream source and build products.

* check.sh verifies E04's SHA-256 and reruns N01-3 closure.py at #320
  (pins.sh). It checks the ICU release digest and both Darling gitlinks,
  scans the selected libxpc inputs with I01, derives both tables and TBDs,
  compares every byte and requires an invented symbol to fail citation lookup.
* reproduce.sh follows #320's compile recipe at #231, using the same
  Objective-C consumer, libobjc and sibling fixtures. relink.py imports
  unmodified link.py, verifies its strict baseline, then appends two paths
  to the in-memory fixture list. Strict uses no deferrals. Removing
  _uregex_open adds exactly that symbol to the failure set. Deferring the
  unchanged 35 with -U isolates that single error. _ubrk_open belongs
  to CoreFoundation and is absent from this consumer. llvm-nm checks all
  291 bindings in the additional link.

## Reading the tables

Each row gives the Mach-O spelling, declaration tier, distinct E04 app
count, importing N01-3 parts (empty for E04-only) and source path:line.
The scope is the four parts of the measured darling-foundation pool.
Failed translation units and other N01 stacks have no import evidence here.

* [libicucore.tsv](libicucore.tsv) has 215 names. N01-3's 204 ICU hints
  include three false positives from its prefix rule (_uuid_generate_random,
  _uuid_generate_time, _uuid_is_null). The other 201 plus 14 E04 names
  include six regex imports already classified by E04 in the closure.
  The strict consumer requires 17 hint-only names plus those six.
* [libxpc.tsv](libxpc.tsv) has 75 closure names and one E04-only import
  through libSystem. Darling defines xpc_date_create_from_current only in
  src/date.m. Its implementation-only tier makes no public header claim.
  Public data rows retain the extra Mach-O underscore.

Citation roots in check.sh are pinned as follows.

* icu/ is Unicode ICU4C 78.3 (R04 #244 daa04e36, Unicode-3.0).
  Use the original C declaration spelling as with U_DISABLE_RENAMING.
  Only a trailing _78 is normalized. Internal annotations and deprecated
  declarations are separate from public API.
* darling-icu/ is darlinghq/darling-icu at 89b3618a, under icu/icu4c/
  (Unicode license, Apple additions). The eight extension rows are absent
  from upstream. Those and deprecated ubrk_safeClone are absent from
  R04's pinned exports.json. Including them measures demand only.
* libxpc/ is darlinghq/darling-libxpc at 12de628b. The three public
  headers and date.m carry GPL-3.0-or-later notices. Both Darling pins
  come from [I02](../darling-userland/submodules.lock).

Only interface facts and original test files are committed. For the
Foundation build inputs and mixed licenses see #320's PROVENANCE.json
and #231's NOTICE. No SDK or provider is distributed.
