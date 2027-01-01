L10-1 claimed by cs_hmj2325e4f0xn7qn on worker/L10-1 at e2be3e69 for Mohamed Habib.

# L10-1 · os_log format buffers

Run `runtime/oslog/format/check.sh` on little-endian LP64 Linux with Clang.
The Objective-C frontend supplies the type for %@. No SDK or Objective-C
runtime is needed. The encoder is the same pair of Clang builtins used by
[L10](../probe.c). The test compares the complete stdout stream against
`expected.tsv` (format, decimal size, packed hex). To inspect a fresh run
without updating the reference, from this directory run

```sh
clang -O2 vectors.m ../decode.c ../runtime.c -o /tmp/l10-vectors
/tmp/l10-vectors
```

## Observations

From original Linux x86-64 probes with Clang 21.1.8, the first two bytes
are summary and count. Summary bits 0 and 1 indicate private and non-scalar
arguments respectively. Each argument has a descriptor, byte length and
little-endian payload. Public and private strings use 22 and 21 hex.
Objects use 40 hex and carry a pointer. Both floating conversions carry
eight-byte doubles. The bool and errno annotations leave d as a four-byte
scalar. Dynamic numeric width and precision precede the value as separate
scalars. Fixed numeric fields add no arguments. String precision adds a
count descriptor, 10 hex for dynamic precision and 11 for the fixed private
case observed here.

The CLI uses L10's real stderr sink with the same string in both privacy
classes. Only the public instance appears. A second build clears the
private bit on the leading string descriptor after packing. Its output
must differ from the reference by precisely that bit.

These checks cover encoding. L10's decoder still excludes floating point,
objects, bool/errno annotations, width and precision. No native or guest
rendering claim. Original generated tests and local observations under
the repository Apache-2.0 license. No external source or binaries included.
