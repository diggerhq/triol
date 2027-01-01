/* CLI transport for L06-1's _simple_asl_* entry points. Apache-2.0. */
enum { ASL_LEVEL_NOTICE = 5 };

static int enabled(int level) {
  return level >= 0 && level <= ASL_LEVEL_NOTICE;
}

EXPORT void _simple_asl_log_prog(int level, const char *facility, const char *message,
                                 const char *progname) {
  (void)facility; /* no routing on the CLI */
  if (!enabled(level) || !message) return;
  size_t n = slen(message);
  const char *name = progname ? progname : "";
  _simple_dprintf(2, "%s%s%s%s", name, *name ? ": " : "", message,
                  n && message[n - 1] == '\n' ? "" : "\n");
}

EXPORT void _simple_asl_log(int level, const char *facility, const char *message) {
  _simple_asl_log_prog(level, facility, message, 0);
}

EXPORT _SIMPLE_STRING _simple_asl_msg_new(void) {
  struct sbuf *b = _simple_salloc();
  if (b) b->asl_level = ASL_LEVEL_NOTICE;
  return b;
}

EXPORT void _simple_asl_msg_set(_SIMPLE_STRING b, const char *key, const char *val) {
  if (!b || !key) return;
  if (key[0] == 'L' && key[1] == 'e' && key[2] == 'v' &&
      key[3] == 'e' && key[4] == 'l' && !key[5]) {
    b->asl_level = val && val[0] >= '0' && val[0] <= '7' && !val[1] ? val[0] - '0' : -1;
  }
  _simple_sprintf(b, " [%s %s]", key, val ? val : "");
}

EXPORT void _simple_asl_send(_SIMPLE_STRING b) {
  if (!b) return;
  if (*b->buf && enabled(b->asl_level)) _simple_dprintf(2, "%s\n", b->buf);
  _simple_sfree(b);
}
