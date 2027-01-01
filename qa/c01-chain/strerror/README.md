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
