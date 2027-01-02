// Signed LS wire control. A worker waiting for readiness, an AX server
// waiting on a guarded port set and their launcher must all make progress.
static int handle_event(unsigned service);

static int finish_handler(unsigned service) {
  int status = handle_event(service);
  if (status != 37) return status;
  struct event_qos trigger = {.ident = 1, .filter = -10, .fflags = 0x01000000};
  if (changes(3, &trigger, 1, 0, 0, 0)) return 218;
  file_call(368, 4, 0, 0, 0);
  return 219;
}

static int drain_listener(unsigned service) {
  struct event_qos add = {.ident = service, .filter = -8, .flags = 0x385, .tag = 0x120109ec0UL},
                   out[16];
  unsigned data[4096];
  u64 avail = sizeof data;
  if (changes(3, &add, 1, out, 16, 3))
    return 183;
  queue_work = 2;
  if (qos_call(3, 0, 0, out, 16, (u64)data, (u64)&avail, 0) != 1 || out[0].ident != service ||
      out[0].data != service || avail != sizeof data)
    return 184;
  if (out[0].filter != -8 || out[0].flags != 0x180 || out[0].tag != add.tag ||
      out[0].fflags || out[0].ext[1]) return 214;
  if (readiness_only == 2) {
    struct event_qos done = {.ident = 1, .filter = -10, .flags = 0x21, .tag = (u64)-8};
    if (changes(3, &done, 1, 0, 0, 0)) return 220;
    handle_service = service;
    if (file_call(368, 0x20, 0, 1, 0x840008ff)) return 215;
    // No rearm or inline drain. A second worker must run the handler.
    static const char marker[] = "manager accepted request\n";
    if (file_call(4, 2, (u64)marker, sizeof marker - 1, 0) != sizeof marker - 1) return 221;
    if (qos_call(3, 0, 0, out, 16, (u64)data, (u64)&avail, 0) != 1 ||
        out[0].filter != -10 || out[0].ident != done.ident || out[0].tag != done.tag ||
        avail != sizeof data) return 216;
    u64 tsd;
    __asm__ volatile("mrs %0, tpidrro_el0" : "=r"(tsd));
    if (tsd != saved_self + 224 || file_call(372, 0, 0, 0, 0) != worker_tid ||
        mach(-27, 0, 0) != saved_port || changes(3, 0, 0, out, 16, 1)) return 222;
    return 37;
  }
  return handle_event(service);
}

static int handle_event(unsigned service) {
  unsigned data[4096];
  u64 avail = sizeof data;
  struct event_qos add = {.ident = service, .filter = -8, .tag = 0x120109ec0UL}, out[16];
  if (transfer(data, 0x03000106, 0, sizeof data, service) || data[1] != 112 ||
      data[5] != 0x4c534400 || data[9] != 17u << 16 || !data[7] || data[29] != 52 ||
      data[38] == file_call(39, 0, 0, 0, 0) || !data[40])
    return 185;
  unsigned port = data[7], version = data[40], server = data[38];
  // One readiness notification may cover both requests. Re-enable only
  // when the first drain reached an empty service port.
  unsigned r = transfer(data, 0x03000106, 0, sizeof data, service);
  if (r == 0x10004003) {
    add.flags = 0x104;
    if (qos_call(3, &add, 1, out, 16, (u64)data, (u64)&avail, 0) != 1 || out[0].ident != service ||
        out[0].data != service)
      return 188;
    r = transfer(data, 0x03000106, 0, sizeof data, service);
  }
  if (r || data[1] != 124 || data[5] != 0x4c534400 || data[9] != 17u << 16 || data[7] ||
      data[32] != 52 || !data[2] || data[33] != 1 || data[41] != file_call(39, 0, 0, 0, 0))
    return 186;
  unsigned char *payload = (unsigned char *)(data + 11);
  if (payload[39] * 256u + payload[40] != server || data[10] != sizeof lookup)
    return 189;
  unsigned result[29] = {0x80000012, 116, data[2], 0, 0, 0x4c534464, 1, port, 0, 19u << 16, 70};
  for (unsigned i = 0; i < sizeof answer; i++)
    ((unsigned char *)(result + 11))[i] = answer[i];
  ((unsigned char *)(result + 11))[32] = version;
  if (transfer(data, 0x03000106, 0, sizeof data, service) != 0x10004003 ||
      transfer(result, 0x11, sizeof result, 0, 0))
    return 187;
  return 37;
}

static int drain_server(int spawned_case) {
  unsigned service = 0, reply = mach(-26, 0, 0), set = 0, port = 0;
  struct {
    unsigned flags, limit;
    u64 reserved[2];
  } opts = {0x31, 0, {0, 0}};
  unsigned scratch[32];
  if (port_call(-16, 3, (u64)&set, 0) ||
      port4(-24, mach(-28, 0, 0), (u64)&opts, 0x12010e420ul, (u64)&port) ||
      queue_member_rpc(3226, reply, port, set))
    return 209;
  if (service_call(bootstrap(), reply, 404, service_name, 108, &service))
    return 195;
  unsigned msg[28] = {0x80000013, 112, service, 0, 0, 0x4c534400, 1, port, 0, 20u << 16, 68};
  for (unsigned i = 0; i < 68; ++i)
    ((unsigned char *)(msg + 11))[i] = ax_plist[i];
  // Only bootstrap check-in moves the receive right. AX uses MAKE_SEND.
  msg[9] = 16u << 16;
  if (transfer(msg, 0x11, sizeof msg, 0, 0) != 0x10000010)
    return 196;
  msg[9] = 20u << 16;
  if (transfer(msg, 0x11, sizeof msg, 0, 0))
    return 197;
  // Publish completion only after successful registration, then signal EOF.
  if (file_call(6, 3, 0, 0, 0) || file_call(4, 4, (u64)"R", 1, 0) != 1 ||
      file_call(6, 4, 0, 0, 0))
    return 210;
  unsigned timer = mach(-91, 0, 0);
  u64 hz;
  __asm__ volatile("mrs %0, cntfrq_el0" : "=r"(hz));
  // Bound the post-close work before the first run-loop wait. It lasts
  // longer than the lookup budget, so a listener skipped at EOF loses.
  if (spawned_case) {
    u64 ready = queue_ticks() + hz / 5;
    while (queue_ticks() < ready) __asm__ volatile("yield");
  }
  if (queue_member_rpc(3226, reply, timer, set) || mach(-93, timer, queue_ticks() + hz / 2))
    return 200;
  if (transfer(scratch, 0x07000806, 0, sizeof scratch, set) || scratch[3] != port ||
      scratch[5] != 905)
    return 201;
  return 37;
}

// Optional #831 overlay. Exercise Darwin 244 with no attributes or actions.
static long drain_spawn(unsigned *out, const char **args) {
  register long x0 __asm__("x0") = (long)out, nr __asm__("x16") = 244;
  register u64 x1 __asm__("x1") = (u64)args[0], x2 __asm__("x2") = 0;
  register u64 x3 __asm__("x3") = (u64)args, x4 __asm__("x4") = (u64)(args + 2);
  __asm__ volatile("svc #0x80\n\tcneg x0, x0, cs" : "+r"(x0), "+r"(x1)
                   : "r"(nr), "r"(x2), "r"(x3), "r"(x4) : "cc", "memory");
  return x0;
}

static int drain_client(int spawn, int separate) {
  unsigned status = 0, reply = mach(-26, 0, 0), service = 0;
  long child = launch_stage(separate ? "=H" : "=");
  if (child <= 0 || file_call(7, child, (u64)&status, 1, 0))
    return status ? status >> 8 : 194;
  register long reader __asm__("x0"), writer __asm__("x1"), nr __asm__("x16") = 42;
  unsigned failed;
  __asm__ volatile("svc #0x80\n\tcset %w2, cs" : "=r"(reader), "=r"(writer), "=r"(failed)
                   : "r"(nr) : "memory", "cc");
  if (failed || reader != 3 || writer != 4) return 211;
  long peer;
  if (spawn) {
    const char *args[] = {"/bin/c05prog", "+G", 0};
    unsigned id = 0;
    const char *missing[] = {"/missing", "+G", 0};
    if (drain_spawn(&id, missing) != -2 || id || drain_spawn(&id, args)) return 213;
    peer = id;
  } else {
    peer = launch_stage("+");
  }
  if (peer <= 0 || file_call(7, peer, (u64)&status, 1, 0))
    return status ? status >> 8 : 202;
  char marker;
  if (file_call(6, 4, 0, 0, 0) || file_call(3, 3, (u64)&marker, 1, 0) != 1 || marker != 'R' ||
      file_call(3, 3, (u64)&marker, 1, 0) || file_call(6, 3, 0, 0, 0))
    return 212;
  if (service_call(bootstrap(), reply, 404, service_name, 108, &service))
    return 203;
  unsigned rx = mach(-26, 0, 0), m[1024];
  unsigned request[31] = {0x80001513, 124, service, rx, 0, 0x4c534400, 1, 0, 0, 19u << 16, 78};
  unsigned char *data = (unsigned char *)(request + 11);
  for (unsigned i = 0; i < sizeof lookup; i++)
    data[i] = lookup[i];
  data[39] = peer >> 8;
  data[40] = peer;
  if (transfer(request, 0x11, sizeof request, 0, 0))
    return 204;
  unsigned received = timed_transfer(m, 0x106, 0, sizeof m, rx, spawn ? 100 : 1000);
  if (received) {
    if (received != 0x10004003 || file_call(7, child, (u64)&status, 1, 0)) return 223;
    return 205;
  }
  if (m[1] != 116 || m[5] != 0x4c534464 || !m[7] || m[9] != 17u << 16)
    return 206;
  // Exercise the returned right across tasks, without a synthetic AX response.
  unsigned note[] = {19, 24, m[7], 0, 0, 905};
  if (transfer(note, 0x11, sizeof note, 0, 0))
    return 207;
  if (file_call(7, child, (u64)&status, 0, 0) != child || status != 37 * 256)
    return status ? status >> 8 : 208;
  if (file_call(7, peer, (u64)&status, 0, 0) != peer || status != 37 * 256)
    return status ? status >> 8 : 209;
  return 37;
}
