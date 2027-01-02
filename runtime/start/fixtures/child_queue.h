/* Signed raw BSD calls. Queues share the file table with console and pipe
 * descriptors and the worker in this process, never with the fork child. */
static long new_queue(void) {
  return file_call(362,0,0,0,0);
}

struct event_qos {
  u64 ident;
  short filter;
  unsigned short flags;
  unsigned qos;
  u64 tag;
  unsigned fflags, xflags;
  u64 data, ext[4];
};
static long qos_call(long fd, void *in, u64 count, void *out, u64 capacity, u64 data, u64 avail, u64 flags) {
  register long x0 __asm__("x0") = fd;
  register u64 x1 __asm__("x1") = (u64)in;
  register u64 x2 __asm__("x2") = count;
  register u64 x3 __asm__("x3") = (u64)out;
  register u64 x4 __asm__("x4") = capacity;
  register u64 x5 __asm__("x5") = data;
  register u64 x6 __asm__("x6") = avail;
  register u64 x7 __asm__("x7") = flags;
  register long x16 __asm__("x16") = 374;
  __asm__ volatile("svc #0x80\n\tcneg x0, x0, cs" : "+r"(x0), "+r"(x1)
                   : "r"(x2), "r"(x3), "r"(x4), "r"(x5), "r"(x6), "r"(x7), "r"(x16) : "cc", "memory");
  return x0;
}

static long changes(long fd, void *in, u64 count, void *out, u64 capacity, u64 flags) {
  return qos_call(fd,in,count,out,capacity,0,0,flags);
}

static int events_probe(void) {
  struct event_qos add = {.ident=1, .filter=-10, .flags=0x21, .tag=(u64)-8};
  struct event_qos trigger = {.ident=1, .filter=-10, .fflags=0x01000000};
  struct event_qos bad = {.filter=-14, .flags=0x185, .qos=0x02000000, .tag=0x120109310UL, .fflags=0xf0000037};
  struct event_qos out[16];
  // Signed listener traps 142 and 156. USER remains armed across the
  // error-only MEMORYSTATUS request, whose udata must return intact.
  if (changes(3,&add,1,0,0,0) || changes(3,&bad,1,out,16,3) != 1 ||
      out[0].filter != -14 || out[0].ident || out[0].tag != bad.tag ||
      out[0].flags != 0x4000 || out[0].data != 45) return 162;
  u64 avail = sizeof out;
  if (qos_call(3,0,0,0,0,(u64)out,1,0) != -14 ||
      qos_call(3,0,0,0,0,(u64)out,(u64)&avail,0) || avail != sizeof out) return 161;
  if (changes(4,&trigger,1,out,16,3)) return 148;
  if (changes(3,0,0,out,16,1) != 1 || out[0].ident != 1 ||
      out[0].tag != add.tag || out[0].filter != -10 ||
      changes(4,0,0,out,16,1)) return 149;
  if (changes(3,&bad,1,out,16,3) != 1 || out[0].flags != 0x4000 ||
      out[0].tag != bad.tag || out[0].data != 45 || changes(3,&bad,1,0,0,0) != -45) return 150;
  if (changes(-1,0,0,0,0,0) != -9 || changes(1,0,0,0,0,0) != -9 ||
      changes(3,(void*)1,1,0,0,0) != -14 || changes(3,&bad,1,(void*)1,1,3) != -14 ||
      changes(3,0,0,out,65,1) != -22 || changes(3,0,0,out,1,0) != -35) return 151;
  struct event_qos batch[] = {bad, {.ident=2, .filter=-10, .flags=0x11,
                                    .tag=456, .fflags=0x01000000}};
  if (changes(3,batch,2,out,16,3) != 1 || out[0].data != 45 ||
      changes(3,0,0,out,16,1) != 1 || out[0].tag != 456 ||
      changes(3,0,0,out,16,1)) return 157;
  if (changes(3,0,0,out,1,0x20) != -45) return 158;
  return changes(4,&trigger,1,0,0,0) ? 152 : 0;
}

static int kqueue_probe(void) {
  long first = new_queue();
  if (first == -78) return changes(3,0,0,0,0,0) == -78 ? 78 : 153;
  if (first != 3 || file_call(92,3,1,0,0) != 1 || file_call(92,3,3,0,0) != 2) return 136;
  if (file_call(41,3,0,0,0) != 4 || file_call(92,4,1,0,0)) return 137;
  int err = events_probe();
  if (err) return err;
  long pid = current_pid(), child = file_call(2,0,0,0,0);
  if (pid != current_pid()) {
    if (file_call(6,3,0,0,0) != -9 || file_call(92,4,1,0,0) != -9 ||
        new_queue() != 3 || new_queue() != 4 || file_call(92,3,2,0,0)) return 138;
    struct event_qos out;
    if (changes(3,0,0,&out,1,1) || changes(4,0,0,&out,1,1)) return 154;
    const char *args[] = {"/bin/c05prog","U",0};
    file_call(59,(u64)args[0],(u64)args,(u64)(args+2),0);
    return 139;
  }
  unsigned status = 0;
  if (child <= 0 || file_call(7,child,(u64)&status,0,0) != child) return 140;
  if (status != 37*256) return status ? status>>8 : 141;
  if (file_call(92,3,1,0,0) != 1 || file_call(6,3,0,0,0) ||
      file_call(6,3,0,0,0) != -9 || new_queue() != 3) return 142;
  struct event_qos out;
  if (changes(3,0,0,&out,1,1) || changes(4,0,0,&out,1,1) != 1 ||
      out.tag != (u64)-8) return 155;
  for (int i=5; i<=10; ++i) if (new_queue() != i) return 143;
  if (new_queue() != -24 || file_call(90,1,4,0,0) != 4 ||
      new_queue() != 11 || new_queue() != -24) return 144;
  if (file_call(399,11,0,0,0) || new_queue() != 11) return 145;
  struct event_qos add = {.ident=1, .filter=-10, .flags=1, .fflags=0x01000000};
  if (changes(3,&add,1,0,0,0) || file_call(6,3,0,0,0) ||
      changes(3,0,0,&out,1,1) != -9 || new_queue() != 3 || changes(3,0,0,&out,1,1)) return 156;
  return 37;
}

static int queue_exec_probe(void) {
  if (file_call(92,3,1,0,0) != -9 || file_call(92,4,1,0,0) != -9 || new_queue() != 3) return 146;
  struct event_qos out, add = {.ident=1, .filter=-10, .flags=0x21, .fflags=0x01000000};
  if (changes(3,&add,1,0,0,0)) return 159;
  int err = worker_round(0);
  if (err) return err;
  if (changes(3,0,0,&out,1,1) != 1 || out.ident != 1) return 160;
  if (new_queue() != 4 || file_call(3,4,0,0,0) != -22) return 147;
  return 37;
}
