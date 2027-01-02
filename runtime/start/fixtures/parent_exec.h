/* A signed launcher parks the writer, then becomes the peer. Keep a
 * bootstrap receive right and pipe reader across the image switch. */
static int parent_launch(void) {
  unsigned service = publish_port();
  long parent = current_pid();
  register long r __asm__("x0"), w __asm__("x1"), nr __asm__("x16") = 42;
  __asm__ volatile("svc #0x80" : "=r"(r), "=r"(w) : "r"(nr) : "memory", "cc");
  if (!service || r != 3 || w != 4 || file_call(92,4,2,1,0)) return 110;
  long writer = file_call(2,0,0,0,0);
  const char *path = "/bin/writer";
  const char *av[] = {path,"w",0};
  if (current_pid() != parent) {
    if (file_call(6,3,0,0,0) || file_call(90,4,1,0,0) != 1) return 111;
    file_call(59,(u64)path,(u64)av,(u64)(av+2),0);
    return 112;
  }
  const char *peer = "/bin/c05prog";
  if (writer <= 0 || file_call(7,writer,0,1,0) ||
      file_call(59,(u64)path,(u64)av,(u64)(av+2),0) != -8) return 113;
  long failed = file_call(59,(u64)peer,1,(u64)(av+2),0);
  if (file_call(92,4,1,0,0) != 1 || audit_version() != 1 || current_pid() != parent ||
      file_call(7,writer,0,1,0)) return 114;
  if (failed == -8) return 115; /* descriptor rejected before reading argv */
  if (failed != -14) return 122;
  unsigned state[] = {parent,writer,service};
  char arg[26] = "J";
  for (unsigned i=0; i<24; i++)
    arg[i+1] = 'a' + ((state[i/8] >> (4*(i%8))) & 15);
  const char *args[] = {peer,arg,0};
  private_word = 99;
  file_call(59,(u64)peer,(u64)args,(u64)(args+2),0);
  return 123;
}

static int parent_peer(const char *arg) {
  unsigned state[3] = {0};
  for (unsigned i=0; i<24; i++)
    state[i/8] |= (unsigned)(arg[i+1]-'a') << (4*(i%8));
  unsigned parent = state[0], writer = state[1], service = state[2], status = 0;
  if (current_pid() != parent || audit_version() != 4 || file_call(6,4,0,0,0) != -9 ||
      file_call(7,writer,0,1,0)) return 116;
  unsigned peer = take_right(service,101,0,writer,3);
  if (!peer || peer == ~0u || send_right(peer,102,service,19)) return 117;
  private_word = 61;
  long reader = file_call(2,0,0,0,0);
  if (current_pid() != parent) {
    private_word = 62;
    const char *args[] = {"/bin/c05prog","q",0};
    if (file_call(90,3,0,0,0) || file_call(6,3,0,0,0)) return 118;
    file_call(59,(u64)args[0],(u64)args,(u64)(args+2),0);
    return 119;
  }
  if (reader <= writer || file_call(7,reader,(u64)&status,0,0) != reader ||
      status != 24*256 || private_word != 61 || audit_version() != 4) return 120;
  if (file_call(7,writer,(u64)&status,0,0) != writer || status != 23*256 ||
      take_right(service,103,1,writer,3) != ~0u) return 121;
  return 37;
}
