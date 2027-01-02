# ApplicationServices accessibility checks

This single-task guest has no accessibility grants or prompt service.
Both AX trust queries therefore return false. Passing a dictionary with
the prompt key cannot grant access. There is no host settings lookup.
This implements only the no-grants case of U21. A future settings service
must supply the caller’s trust decision before grants can be supported.

Run `./build.sh OUT [COREFOUNDATION]` with ARM64-capable Clang and
ld64.lld. The default linker declaration references the guest
CoreFoundation constant string class. No CoreFoundation implementation
is bundled. The output covers three AX imports from Ghostty. Its three
CoreDock imports remain missing.

After `runtime/start/check.sh`, run
`python3 -I check.py ../../../runtime/start/target/c05-run` here.
This checks the provider exports against the demand matrix and runs
the trust object on both signed C05 layouts. It does not boot the dylib.

For the full probe link `OUT/probe.o` with `OUT/ApplicationServices`,
the actual guest CoreFoundation and libSystem. Use the signed AppKit
dependency set with this client in place of the view client. Exit 37
requires CF equality and inequality checks on the exported key, successful
dictionary creation with both Boolean values, and denied trust before and
after each request. Exit 41–46 indicates failure. This probe does not
test prompt display, cross-process accessibility or Ghostty execution.
