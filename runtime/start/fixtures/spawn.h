// Mirror posix_spawn(pid, path, NULL, NULL, argv, environ) at the SVC boundary.
static long spawn_call(u64 out, const char *path, u64 descriptor, const char **args) {
  const char *env[] = {"MARK=live", 0};
  register long x0 __asm__("x0") = out, nr __asm__("x16") = 244;
  register u64 x1 __asm__("x1") = (u64)path, x2 __asm__("x2") = descriptor;
  register u64 x3 __asm__("x3") = (u64)args, x4 __asm__("x4") = (u64)env;
  __asm__ volatile("svc #0x80\n\tcneg x0, x0, cs" : "+r"(x0), "+r"(x1)
                   : "r"(nr), "r"(x2), "r"(x3), "r"(x4) : "cc", "memory");
  return x0;
}

static int serve_pipe(char **argv) {
  if (file_call(6, 5, 0, 0, 0) != -9 || argv[3] || !argv[4] || argv[4][5] != 'l' || argv[5] || argv[2][1]) return 201;
  long fd = argv[2][0] - '0';
  int err = worker_round(0);
  if (err) return err;
  if (file_call(4, fd, (u64)"live", 4, 0) != 4 ||
      file_call(6, fd, 0, 0, 0)) return 202;
  unsigned hello[] = {19, 24, bootstrap(), 0, 0, 901};
  if (worker_round(1) || transfer(hello, 0x11, sizeof hello, 0, 0)) return 203;
  if (!argv[1][7]) {
    unsigned msg[32];
    timed_transfer(msg, 0x106, 0, sizeof msg, inbox, 1000);
    return 212;
  }
  return 29;
}

// Combined C05_PARENT_EXEC profile: park the service in bank 1, replace
// bank 0, then spawn the same catalog image into bank 2.
static int launch_parent(const char *path) {
  long parent = current_pid(), listener = file_call(2, 0, 0, 0, 0);
  const char *av[] = {path, "+", 0};
  if (current_pid() != parent) {
    const char *job[] = {"/bin/writer", "Z", 0};
    file_call(59, (u64)job[0], (u64)job, (u64)(job+2), 0);
    return 215;
  }
  if (listener <= 0 || file_call(7, listener, 0, 1, 0) ||
      file_call(59, (u64)path, 1, (u64)(av+2), 0) != -14 ||
      register_worker() != -78 || audit_version() != 1) return 216;
  file_call(59, (u64)path, (u64)av, (u64)(av+2), 0);
  return 217;
}

static int spawn_probe(const char *path, int execed) {
  long initial = current_pid();
  if (execed && (audit_version() != 4 || worker_round(0))) return 218;
  const char *args[] = {path, "--serve", "4", 0};
  // Bank zero can only be replaced once. A rejected second exec must
  // leave the registration and the parked worker available for reuse.
  if (execed && (file_call(59, (u64)path, (u64)args, (u64)(args+3), 0) != -78 ||
                 current_pid() != initial || audit_version() != 4 ||
                 register_worker() != -22 || worker_round(1))) return 221;
  unsigned id = 0, status = 0;
  u64 out = (u64)&id;
  long bad = spawn_call(out, "/missing", 0, args);
  if (bad == -78) return 78;
  if (bad != -2 || spawn_call(1, path, 0, args) != -14 ||
      spawn_call(out, path, 1, args) != -78 ||
      spawn_call(out, path, 0, (void *)1) != -14 || id ||
      file_call(7, -1, 0, 1, 0) != (execed ? 0 : -10)) return 204;
  unsigned service = publish_port();
  if (!service) return 213;
  long listener = execed ? initial + 1 : launch_stage("Z");
  if (listener <= 0 || file_call(7, listener, 0, 1, 0)) return 205;
  if (execed && worker_round(2)) return 219;
  for (unsigned round = 0; round < 3; ++round) {
    // Normal return first, then both SIGTERM cleanup paths with the
    // exact --serve argv and the same path pointer in x1 and argv[0].
    args[1] = round ? "--serve" : "--servex";
    register long r __asm__("x0"), w __asm__("x1"), nr __asm__("x16") = 42;
    __asm__ volatile("svc #0x80" : "=r"(r), "=r"(w) : "r"(nr) : "memory", "cc");
    long reader = r, writer = w;
    // An extra CLOEXEC duplicate must survive only in the parent.
    if (reader != 3 || writer != 4 || file_call(90, writer, 5, 0, 0) != 5 ||
        file_call(92, 5, 2, 1, 0) || spawn_call(out, path, 0, args) ||
        id <= listener || spawn_call(0, path, 0, args) != -35 ||
        file_call(7, id, 0, 1, 0) || file_call(6, 5, 0, 0, 0) ||
        file_call(6, writer, 0, 0, 0)) return 206;
    char bytes[8];
    if (file_call(3, reader, (u64)bytes, 8, 0) != 4 ||
        bytes[0] != 'l' || bytes[1] != 'i' || bytes[2] != 'v' || bytes[3] != 'e' ||
        file_call(396, reader, (u64)bytes, 8, 0) ||
        file_call(6, reader, 0, 0, 0)) return 207;
    unsigned msg[32];
    if (timed_transfer(msg, 0x03000106, 0, sizeof msg, service, 500) ||
        msg[5] != 901 || msg[16] != id) return 214;
    if (round && (file_call(37, listener, 15, 1, 0) != -3 ||
                  file_call(37, id, 9, 1, 0) != -78 ||
                  file_call(37, id, 15, 1, 0) ||
                  file_call(37, id, 15, 1, 0) != -3)) return 208;
    status = 0;
    if (file_call(round ? 7 : 400, id, round == 2 ? 0 : (u64)&status, 0, 0) != id ||
        status != (round == 2 ? 0 : round ? 15 : 29*256) ||
        file_call(7, id, 0, 0, 0) != -10) return 209;
    if (current_pid() != initial || (execed && (audit_version() != 4 || worker_round(round+3))))
      return 220;
  }
  return file_call(7, listener, (u64)&status, 0, 0) == listener && status == 37*256 ? 37 : 210;
}
