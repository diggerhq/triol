/* Darwin 244, no attributes or file actions. The child is already in
 * its own exec bank before it can run. Never checkpoint bank zero. */
static u32 spawn_child(u64 *f) {
  if (f[2]) return 78;
  if (f[0] && !user_writable(f[0], 4)) return 14;
  if (suspended.parent_pid || spawned || second.id || (parked.id && parked.bank != 1) ||
      nexited + !!parked.id >= MAX_EXITED || !pid || pid >= 0x7ffffffful ||
      suspended.next_pid >= 0x7ffffffful || last_version == ~0u) return 35;

  u64 child[34] = {f[1], f[3], f[4]};
  struct context parent;
  capture(&parent, f);
  u32 err = c05_suspend(&C05_FILES, &C05_PORTS);
  if (err) return err;
  suspended.parent_pid = parent.id;
  err = replace_child(child);
  if (err) {
    suspended.parent_pid = 0;
    c05_resume(&C05_FILES, &C05_PORTS);
    return err;
  }
  if (!suspended.next_pid) suspended.next_pid = pid;
  spawned = pid = ++suspended.next_pid;
  suspended.parent_pid = suspended.child_group = parent.id;
  receive_deadline = stream_ino = 0;
  if (parked.id) rotate_parked();
  capture(&parked, child);
  c05_park(&C05_FILES, &C05_PORTS);
  restore_space();
  pid = parent.id;
  pidversion = parent.version;
  receive_deadline = parent.deadline;
  suspended.parent_pid = parent.parent;
  suspended.child_group = parent.group;
  SYSREG_W(TPIDR_EL0, parent.tid);
  on_alt_stack = parent.alt;
  copy_words(&task_fp, &parent.fp, sizeof task_fp);
  u32 child_pid = spawned;
  if (f[0] && c05_copyout(f[0], (const u8 *)&child_pid, 4)) return 14;
  f[0] = 0;
  return 0;
}

/* Only a direct live spawn child with default SIGTERM disposition.
 * Enter its context to run normal exit cleanup, including Mach death. */
static u32 signal_spawned(u64 *f) {
  if (!spawned || suspended.parent_pid || (int)f[0] != (int)spawned) return 3;
  if ((int)f[1] != 15) return 78;
  if (second.id == spawned) rotate_parked();
  if (parked.id != spawned) return 3;
  f[0] = 0;
  exchange(f, 0);
  finish_child(f, 15);
  return 0;
}
