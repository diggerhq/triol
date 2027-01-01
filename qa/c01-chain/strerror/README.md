# L05-1-2 · Darwin C-locale strerror

Claimed on `worker/L05-1-2` for [the brief](../../../first-wave/next/L05-1-2.md).
The worker return lives in the PR so the coordinator owns the shared brief.

`vectors.json` records Darwin numbers and exact ASCII text before the terminating
NUL. Unknown numbers use signed decimal. These are public interface facts,
transcribed independently. No upstream implementation or private input is included.

* FreeBSD [errlst.c](https://github.com/freebsd/freebsd-src/blob/dc36d6f9bb1753f3808552f3afd30eda9a7b206a/lib/libc/gen/errlst.c)
  gives the six messages and unknown prefix. [strerror.c](https://github.com/freebsd/freebsd-src/blob/dc36d6f9bb1753f3808552f3afd30eda9a7b206a/lib/libc/string/strerror.c)
  supplies the colon, space and signed digits. Both files carry BSD-3-Clause
  at this revision. The brief says BSD-2-Clause.
* Darwin Libc [errlst.c](https://github.com/apple-oss-distributions/Libc/blob/71bbe350ab79eef58113991d817ccc6165061a64/gen/errlst.c#L62-L96)
  confirms the numbers and text. Its [formatter](https://github.com/apple-oss-distributions/Libc/blob/71bbe350ab79eef58113991d817ccc6165061a64/string/FreeBSD/strerror.c#L46-L78)
  and [tests](https://github.com/apple-oss-distributions/Libc/blob/71bbe350ab79eef58113991d817ccc6165061a64/tests/strerror.c)
  confirm the unknown format.

## Host reproduction

From the repo root on Linux with Clang and Python 3, run
`python3 qa/c01-chain/strerror/check.py`. This requires all rows. At main
`72d960ac5f18e33cf14e68ac25441d49e59da6ee` the first divergence is EBADF(9).
The provider reaches its unsupported trap instead of returning
`Bad file descriptor`. EFAULT, EINVAL, ERANGE and both unknown inputs
also trap. The complete check exits 1.

For the current L05-1 scope, append `--allow-unsupported`. This permits
only explicit traps outside ENOENT and EISDIR. Any returned wrong text
still fails. Both modes compare the complete two public strerror lines
(including LF) in fixtures/native/expected. The badfd case has empty stderr.
Both modes require a second build with an extra period to fail ENOENT.

The checker reads the checkout's strings.c into a temporary directory,
renames its symbols to avoid host libc collisions and substitutes exit
77 for the AArch64 unsupported instruction sequence. Each invocation
runs in a separate process. The switch and returned bytes are unchanged
in the positive build. This checks host text only, without guest ABI,
private capture or gate claims.
