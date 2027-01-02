# tirol-iokit-serialize (K07-1)

IOKit property serialization for K07 and IOKitLib: the binary OSSerialize stream and the
kernel's XML text for OSDictionary, OSArray, OSSet, OSString, OSSymbol, OSData, OSNumber and
OSBoolean. `no_std`, `forbid(unsafe_code)`, no allocation, no external crates.

```sh
kernel/iokit-serialize/check.sh   # fmt, clippy -D warnings, tests, vector file, mutants, aarch64 build
cargo run --example roundtrip -- capture.bin   # check a captured blob: typed dump + byte-exact re-encode
```

## Use

```rust
let mut nodes = [Node::EMPTY; 256];
let mut heap = [0u8; 4096];
let mut doc = Doc::new(&mut nodes, &mut heap);
let root = binary::decode(blob, &Limits::DEFAULT, &mut doc)?;   // or xml::decode(text_with_nul, …)
let model = doc.get(root, b"model").and_then(|v| doc.bytes(v));
let n = binary::encode(&doc, &mut out)?;                          // or xml::encode
```

Trees are built in document order with `Builder` (`begin`/`end`, key then value in a
dictionary); `Builder::kernel_like()` shares symbols and booleans as the kernel does, so the
binary output carries the same references a kernel blob would. `typed(&doc, …)` renders a tree
as one line (`{"a"=true,"b"=[n32:0x2a]}`) for comparing values across formats.

Errors map to IOReturn: `BadArgument` → `kIOReturnBadArgument` (malformed, truncated,
non-canonical, over a limit), `NoMemory` (arena full), `NoSpace` (output full),
`Unsupported`. A failed decode always leaves the `Doc` empty: nothing is partially decoded.

`Limits::DEFAULT`: 1 MiB input, depth 63 (the kernel binary reader's stack), 65 535 objects,
65 535 references. Depth is capped at 64 whatever the caller asks. Both decoders are
iterative; only encoding recurses, bounded by that depth.

## Formats

Binary: `d3 00 00 00`, then objects, each a little-endian key `END | type | len` and a payload
zero-padded to 4 bytes. Types: dictionary 1 (len = pairs), array 2, set 3, number 4 (len = bits,
8-byte payload), symbol 8 (len includes NUL), string 9, data 10, boolean 11 (len 1 = true, no
payload), object reference 12 (len = index of an earlier non-reference object). `END` marks the
last member of each collection and the top-level object.

XML: `<dict ID="0"><key>a</key><true/>…</dict>` plus a NUL; `ID`s count tagged objects (not
keys, booleans or references) in order; `<reference IDREF="n"/>`; integers
`<integer size="32" ID="n">0x2a</integer>`; data base64 with padding; only `&lt; &gt; &amp;`.

## Where this is stricter than the kernel readers

The binary decoder accepts exactly what the kernel writer emits, so every accepted stream
re-encodes byte for byte (the mutation sweep checks that property). It refuses, where xnu's
reader may accept: bytes after the top-level object; nonzero padding; a length that is not a
multiple of four; a collection whose `END` comes before or after its declared count; `END` on a
dictionary key; duplicate dictionary keys (xnu replaces); a reference to an open ancestor (xnu
skips it); a boolean with len > 1; a number wider than its size (xnu masks); NUL inside a
string or symbol.

The XML decoder takes what `OSUnserializeXML` takes (CF-style headers, comments, `<plist>`,
whitespace, decimal and negative integers masked to size, `format="hex"` data, lenient base64)
except: content after the top-level object, a NUL anywhere but the last byte, and `IDREF` to an
`ID` not yet closed. Only kernel-style XML re-encodes byte for byte; CF-style input re-encodes to
the kernel's form.

## Stubs

- Mac-capture vectors are **PENDING** (`vectors/v0.json` → `pending`): no Mac lane. All vectors
  are hand-written from the documented format. `examples/roundtrip.rs` is the check to run on a
  capture.
- Indexed binary (`d4` signature) and floating-point numbers (len 31/63) return `Unsupported`.
- The XML writer returns `Unsupported("xml_reference_to_key")` for a value that is a reference
  to a dictionary key: the kernel never gives keys an `ID`.
- K07 (`kernel/iokit`) does not use this crate yet.
