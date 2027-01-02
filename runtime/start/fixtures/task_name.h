/* Signed C05 task-name checks. Names are local send rights, never PIDs. */
static u64 name_for_pid(unsigned caller, int pid, unsigned *out) {
  register u64 a __asm__("x0") = caller, b __asm__("x1") = (unsigned)pid;
  register u64 c __asm__("x2") = (u64)out;
  register long nr __asm__("x16") = -44;
  __asm__ volatile("svc #0x80" : "+r"(a), "+r"(b) : "r"(c), "r"(nr) : "memory", "cc");
  return a;
}

static int name_matches(unsigned name, unsigned reply, unsigned pid, unsigned version) {
  unsigned m[20] = {0x1513,40,name,reply,0,3405,0,1,15,8};
  return !task_rpc(m,40,reply,80) && m[5] == 3505 && m[1] == 72 && !m[8] &&
         m[9] == 8 && m[15] == pid && m[17] == version;
}

static unsigned check_live_name(unsigned pid, unsigned version) {
  unsigned task = mach(-28,0,0), reply = mach(-26,0,0), name = 0, again = 0;
  if (name_for_pid(task,pid,(unsigned *)1) != 1 ||
      name_for_pid(task,pid,&name) || !name || name == task ||
      name_for_pid(task,pid,&again) || again != name || mach(-18,task,again) ||
      !name_matches(name,reply,pid,version)) return 0;
  unsigned dyld[20] = {0x1513,40,name,reply,0,3405,0,1,17,5};
  unsigned alloc[13] = {0x1513,52,name,reply,0,4800,0,1,0,0,0x4000,0,1};
  unsigned short_count[20] = {0x1513,40,name,reply,0,3405,0,1,15,7};
  if (task_rpc(dyld,40,reply,80) != 0x10000003 ||
      task_rpc(alloc,52,reply,52) != 0x10000003 ||
      task_rpc(short_count,40,reply,80) || short_count[8] != 4 ||
      name_for_pid(name,pid,&again) != 5 || again ||
      send_right(name,110,reply,20) != 0x10000003) return 0;
  return name;
}

static int gone(unsigned name, unsigned pid) {
  unsigned task = mach(-28,0,0), reply = mach(-26,0,0), out = 1;
  unsigned m[20] = {0x1513,40,name,reply,0,3405,0,1,15,8};
  return task_rpc(m,40,reply,80) == 0x10000003 &&
         name_for_pid(task,pid,&out) == 5 && !out;
}
