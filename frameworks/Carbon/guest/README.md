# Carbon guest input sources

This U18 prerequisite builds an ARM64 Mach-O dylib for the seven Carbon
imports in the Ghostty 1.4.0 main executable. Its install name is
`/System/Library/Frameworks/Carbon.framework/Versions/A/Carbon`.
It is independent of the host event and hot-key prototype in PR 294.

```sh
frameworks/Carbon/guest/build.sh /tmp/tirol-carbon
frameworks/Carbon/guest/check.sh
```

Use clang, ld64.lld, llvm-nm and Python 3. The check also needs the C05
Rust toolchain, aarch64-unknown-none-softfloat and qemu-system-aarch64.
The output file is Carbon. The local text-based linker declaration names
five public CoreFoundation imports. A real CoreFoundation image must be
supplied at runtime. No code from tests is linked into Carbon.

## Behaviour and limits

Both Copy calls return retained references to one opaque, process-lifetime
source. TISGetInputSourceProperty returns borrowed CFString and CFData
values for the source ID and keyboard layout. Unknown keys, foreign sources
and unavailable objects return null. Initializer failure releases partially
created objects. The fixed US ANSI mapping covers printable keys and common
controls with Shift and Caps Lock. Other modifier bits are ignored.
Unassigned keys have no output. There are no dead keys, input methods or
live layout changes. Secure input cannot be enforced by this framework.
Enable and Disable both return unimpErr (-4).

The check compares the exports with the E04 demand matrix. It boots a signed
test client and the generated Carbon library on Tirol at two slide sets.
The test-only CF library counts references and copies bytes. Exit 37 checks
identity, ownership, equivalent keys, invalid inputs, layout table reads and
secure input refusal. With CFData allocation failure, exit 41 checks cleanup.
No native Mac comparison, real CoreFoundation guest execution, X04 event
delivery, global hot keys or U18 acceptance is implied.

## Ghostty preflight

For a local dependency check, supply the built file to both tools as
`--image /System/Library/Frameworks/Carbon.framework/Versions/A/Carbon=/tmp/tirol-carbon/Carbon`
alongside the ARM64 main, bundled Sparkle and local libc++.
With a generated libc++ control the first missing direct dependency changes
from Carbon to Foundation. This lookup happens before transitive dependency
resolution and symbol binding. It does not demonstrate app execution.
