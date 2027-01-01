#!/usr/bin/env bash
# Plants one bug at a time in src/lib.rs (11 B07, 7 F08-4); each must make `cargo test` fail.
set -uo pipefail
cd "$(dirname "$0")/.."
cp src/lib.rs target/lib.rs.orig
trap 'cp target/lib.rs.orig src/lib.rs' EXIT
fail=0
while IFS= read -r m; do
  cp target/lib.rs.orig src/lib.rs; sed -i "$m" src/lib.rs
  if cmp -s target/lib.rs.orig src/lib.rs; then echo "NOOP $m"; fail=1; continue; fi
  if cargo test -q >/dev/null 2>&1; then echo "SURVIVED $m"; fail=1; else echo "CAUGHT $m"; fi
done <<'M'
s/if pid <= 0 {/if pid < 0 {/
s/if frame.spsr_el1 != USER_SPSR {/if frame.spsr_el1 \& 0xf != USER_SPSR {/
s/if pc % 4 != 0 {/if pc % 2 != 0 {/
s/Access::Exec), Probe::Mapped/Access::Read), Probe::Mapped/
s/if sp % 16 != 0 {/if sp % 8 != 0 {/
s/Access::Write), Probe::Mapped/Access::Read), Probe::Mapped/
s/let below = sp.checked_sub(16)/let below = sp.checked_sub(0)/
s/match be.destroy(space) {/match Ok::<(), tirol_memory::Error>(core::mem::drop(space)) {/
s/if space.mapped_pages() == 0 {/if false {/
s/let (closed, closed_count) = self.handles.close_all();/let (closed, closed_count) = ([0; tirol_tasks::HANDLES], 0);/
s/let frames_released = self.space.mapped_pages();/let frames_released = 0;/
s/let ok = tsd_va != 0/let ok = true/
s/\&\& tsd_va % page == 0/\&\& tsd_va % 8 == 0/
s/== Probe::Unmapped;/!= Probe::Guard;/
s/map_zeroed(\&mut space, tsd_va, page, Perm::RW,/map_zeroed(\&mut space, tsd_va, page, Perm::R,/
s/\&tsd_va.to_le_bytes()/\&0u64.to_le_bytes()/
s/tpidrro_el0: self.tsd,/tpidrro_el0: 0,/
s/cntkctl_el1: CNTKCTL_EL0VCTEN,/cntkctl_el1: 0,/
M
exit $fail
