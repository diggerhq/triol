#!/bin/sh
# Host checks (the build machine's cc, getentropy, getpid and fork), then the host
# negative controls: each mutated provider must fail the named check.
set -eu
out=$1
mkdir -p "$out"
cc=${CC:-cc}
build() { # name sed-expression
  sed "$2" arc4random.c > "$out/$1.c"
  cmp -s arc4random.c "$out/$1.c" && [ "$1" != good ] && { echo "mutant $1 did not apply"; exit 1; }
  $cc -O2 -Wall -Wextra -Werror -I. -o "$out/$1" "$out/$1.c" host.c
}
build good 's/^//'
"$out/good" chi
"$out/good" fork
$cc -O2 -Wall -Wextra -Werror -DFIXED_ENTROPY -o "$out/vector" arc4random.c host.c
"$out/vector" vector
expect_fail() { # name check
  if "$out/$1" "$2"; then echo "FAIL mutant $1 passed $2"; exit 1; fi
  echo "ok mutant $1 fails $2"
}
build modulo 's/if (r >= min) return r % n;/return (void)min, r % n;/'
expect_fail modulo chi
build no-fork 's/if (!rs.seeded || pid != rs.pid) stir(pid);/if (!rs.seeded) stir(pid);/'
expect_fail no-fork fork
echo "PASS K10-1 host checks"
