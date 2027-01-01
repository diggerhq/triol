# N01-1-1-1 · Typed IMP calls in GNUstep libs-base

Clang 21.1.8 targeting `arm64-apple-macosx11` compiled **239 of 280** units.
The header-only baseline reproduced 215. Its 24 G3 diagnostics include
NSObject, NSArray and NSDictionary, already patched by [#336](https://github.com/diggerhq/triol/pull/336).
Those three bring the count to 218. This directory supplies the other 21
patches (121 casts). The 41 other failures remain. No linking or execution.

## Reproduce from the repository root

```sh
research/gnustep-imp-casts/check.sh
GSC_SCRATCH=/tmp/gsc research/gnustep-imp-casts/check.sh --full
```

The offline check needs Python 3.10+. It compares every added cast with
the recorded declarations, runs three mutations and checks the result counts.
The full check also needs Git, network, tar and Clang. Use an empty scratch
directory or an unmodified N01-1 fetch cache. The script prints a fresh run
directory with compiler logs and objects under `objects/{baseline,fixed,revert}`.
Set `JOBS` to change concurrency (default 8).

1. Archive the pinned #315 configuration and #336 layer into scratch.
   Regenerate the configuration and run #336's own audit (66 header checks
   and four dynamic rules). The Protocol shim must precede objc4 in the
   include search order.
2. Apply patches strictly at the recorded lines on libs-base
   `15dd3752e86c84bbc10665d64a8b3a8fb0367cf1`. The diffs use zero lines
   of context. For manual application use `git apply --unidiff-zero` in
   that checkout. Keep the LGPL notices and COPYING.LIB with the patches.
3. Resolve each selector and inspect Clang JSON ObjCMethodDecl nodes in
   Foundation and GNUstepBase headers or the defining implementation for
   private methods. Compare the fresh signatures and sites with [audit.json](audit.json).
   Site fields are source line, IMP expression, selector expression and
   declarations checked. Object pointers use the id ABI. C pointers, BOOL,
   integer widths and NSRange values stay distinct. A variadic prototype
   would put arguments on the stack where fixed Darwin arm64 calls expect
   registers. Negative cases replace an object result with void, use
   ellipsis and narrow NSUInteger to unsigned.
4. Compile all 280 baseline inputs, then rebuild the 24 changed files and
   reuse the unchanged results. Count only successful thin arm64 MH_OBJECT
   headers. Remove one cast per fixed unit and require the first diagnostic
   to be the zero-parameter IMP error at the line in [results.tsv](results.tsv).
   G3@N identifies the diagnostic line, including macro expansion sites.
   A dash means no patch. The entire table must reproduce.

## Limits

NSProxy's three performSelector calls use their enclosing declarations
with the selector parameter removed. Its forwarding helper must match all
three callers. The exit callback uses the default +atExit declaration.
Clang cannot prove that arbitrary selectors supplied by callers at runtime
respect those contracts. Header stand-ins and upstream pins are listed in
[PROVENANCE.json](PROVENANCE.json). The licence text is byte-identical to
upstream, including its whitespace.
