# I03-1-1-2 pthread SPI compile profile

Layer this directory after I03-1-1 with
`-I runtime/pthread-headers -I runtime/pthread-spi-headers`.
Scope is the filtered libpthread-539.100.4 arm64 macOS 14 compilation.
No implementation, linking or runtime compatibility is implied.

Run `runtime/pthread-spi-headers/check.sh` from the repo root with Bash, Git,
Python 3.12+, clang-19 and GitHub access. Set `LLVM_SUFFIX=''` for unversioned
clang. The script fetches any missing pinned git objects, uses #374's replay
(including the I01 scan and original layout checks), and writes JSON to stdout.
Run `python3 runtime/pthread-spi-headers/provenance.py` offline to check the
identifier inventory. Citations are manually reviewed, not fetched at test time.

## Interpreting evidence.json

* Baseline and direct each build 8/13. Direct adds the SPI path after #374.
  pthread.c advances from line 61 to the missing mach/thread_switch.h at 62.
  qos.c advances from pthread/spawn.h:64 to a missing QoS class at qos.c:72.
* Extended builds 9/13, including qos.c. It prepends two scratch headers
  composed from the pinned Tirol definitions before the same two paths.
  Neither the predecessor nor the filtered source files are patched.
  This additional step is necessary because C cannot extend a completed
  record. For example, after including internal.h in the direct profile,
  `int probe(pthread_attr_t *a) { return a->schedset; }` fails at the field
  access required by qos.c:125. The predecessor provides opaque bytes there.
* The scratch profile uses reserved space for attribute and thread fields
  and appends three arrays to the globals. Field placement is local to this
  experiment. The L06 sizes and tested offsets are rechecked. Unresolved
  constants in qos_profile.h need real providers before linking.
* A separate Mach probe checks the reply-port declaration. Omitting the
  single-typedef spawn.h must reproduce the original line 64 error. Adding
  an uncited declaration must fail the inventory check.

The recorded hashes describe temporary objects. The check discards all build
outputs. The two original I01 exclusions remain in effect throughout.
