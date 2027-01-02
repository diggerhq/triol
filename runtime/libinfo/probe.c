// L11 probe: the same source for the reference Mac capture and Tirol.
// Mac: clang -arch arm64 -DTIROL_PROBE_SDK probe.c -o l11-probe
#ifdef TIROL_PROBE_SDK
#include <errno.h>
#include <grp.h>
#include <netdb.h>
#include <netinet/in.h>
#include <notify.h>
#include <pwd.h>
#include <sys/socket.h>
#include <unistd.h>
#define ERRNO errno
#else
#include "libinfo.h"
long write(int, const void *, size_t);
int *__error(void);
#define ERRNO (*__error())
#endif

static char out[256];
static unsigned used;
static void s(const char *t) {
  while (*t && used < sizeof out - 1)
    out[used++] = *t++;
}
static void u(unsigned long v) {
  char b[24];
  int n = 0;
  do
    b[n++] = (char)('0' + v % 10);
  while (v /= 10);
  while (n)
    out[used < sizeof out - 1 ? used++ : used] = b[--n];
}
static void end(void) {
  out[used++] = '\n';
  write(1, out, used);
  used = 0;
}
static void hexbyte(unsigned v, int pad) {
  const char *d = "0123456789abcdef";
  if (pad || v >= 16)
    out[used++] = d[v >> 4];
  out[used++] = d[v & 15];
}
static void addr(const struct sockaddr *sa) {
  const unsigned char *b;
  if (sa->sa_family == AF_INET) {
    b = (const unsigned char *)&((const struct sockaddr_in *)sa)->sin_addr;
    for (int i = 0; i < 4; i++) {
      if (i)
        s(".");
      u(b[i]);
    }
    return;
  }
  // Full eight groups without compression keeps the printer trivial.
  b = ((const struct sockaddr_in6 *)sa)->sin6_addr.s6_addr;
  for (int i = 0; i < 16; i += 2) {
    if (i)
      s(":");
    if (b[i])
      hexbyte(b[i], 0), hexbyte(b[i + 1], 1);
    else
      hexbyte(b[i + 1], 0);
  }
}
static unsigned port(const struct sockaddr *sa) {
  const unsigned char *p =
      (const unsigned char *)&((const struct sockaddr_in *)sa)->sin_port;
  return (unsigned)p[0] << 8 | p[1];
}
static void errno_state(int seed) {
  s(ERRNO == seed ? " errno=unchanged" : " errno=changed");
}

static void pw(struct passwd *p) {
  if (!p) {
    s(" NULL");
    return;
  }
  s(" name="), s(p->pw_name), s(" uid="), u(p->pw_uid), s(" gid="), u(p->pw_gid);
  s(" dir="), s(p->pw_dir), s(" shell="), s(p->pw_shell);
  s(" gecos="), s(p->pw_gecos);
}
static void gr(struct group *g) {
  if (!g) {
    s(" NULL");
    return;
  }
  s(" name="), s(g->gr_name), s(" gid="), u(g->gr_gid), s(" mem=");
  for (char **m = g->gr_mem; *m; m++)
    s(m == g->gr_mem ? "" : ","), s(*m);
}
static void ai(const char *node, const char *service, int family, int flags) {
  struct addrinfo hints = {0}, *res = 0;
  hints.ai_family = family;
  hints.ai_flags = flags;
  int rc = getaddrinfo(node, service, &hints, &res);
  s("ai "), s(node ? node : "NULL"), s(" "), s(service ? service : "NULL");
  s(" family="), u((unsigned)family), s(" rc="), u((unsigned)rc);
  if (rc)
    s(" "), s(gai_strerror(rc));
  end();
  for (struct addrinfo *a = res; a; a = a->ai_next) {
    s("  family="), u((unsigned)a->ai_family), s(" socktype="),
        u((unsigned)a->ai_socktype), s(" proto="), u((unsigned)a->ai_protocol);
    s(" len="), u(a->ai_addrlen), s(" addr="), addr(a->ai_addr), s(" port="),
        u(port(a->ai_addr));
    if (a->ai_canonname)
      s(" canon="), s(a->ai_canonname);
    end();
  }
  if (res)
    freeaddrinfo(res);
}

int main(void) {
  const int seed = 77;
  ERRNO = seed;
  s("pw root"), pw(getpwnam("root")), errno_state(seed), end();
  s("pw uid 1"), pw(getpwuid(1)), errno_state(seed), end();
  s("pw nobody"), pw(getpwnam("nobody")), errno_state(seed), end();
  s("pw tirol-l11-absent"), pw(getpwnam("tirol-l11-absent")),
      errno_state(seed), end();
  s("pw uid 4242"), pw(getpwuid(4242)), errno_state(seed), end();
  s("gr wheel"), gr(getgrnam("wheel")), errno_state(seed), end();
  s("gr gid 20"), gr(getgrgid(20)), errno_state(seed), end();
  s("gr tirol-l11-absent"), gr(getgrnam("tirol-l11-absent")),
      errno_state(seed), end();

  struct hostent *h = gethostbyname("localhost");
  s("host localhost");
  if (h) {
    s(" name="), s(h->h_name), s(" type="), u((unsigned)h->h_addrtype);
    s(" len="), u((unsigned)h->h_length), s(" addr=");
    for (int i = 0; i < 4; i++)
      s(i ? "." : ""), u((unsigned char)h->h_addr_list[0][i]);
  } else {
    s(" NULL");
  }
  errno_state(seed), end();
  h = gethostbyname("tirol-l11-absent.invalid");
  s("host tirol-l11-absent.invalid"), s(h ? " found" : " NULL"),
      s(" h_errno="), u((unsigned)h_errno), errno_state(seed), end();

  ai("localhost", "80", AF_UNSPEC, 0);
  ai("localhost", "http", AF_INET, AI_CANONNAME);
  ai("127.0.0.1", NULL, AF_INET, AI_NUMERICHOST);
  ai("localhost", NULL, AF_INET, AI_NUMERICHOST);
  ai("tirol-l11-absent.invalid", "80", AF_UNSPEC, 0);
  ai("localhost", "tirol-l11-no-such-service", AF_UNSPEC, 0);
  s("ai"), errno_state(seed), end();

  int token = -1, check = -1;
  uint32_t st = notify_register_check("dev.tirol.l11.probe", &token);
  s("notify register "), u(st), s(" valid="), u(notify_is_valid_token(token)),
      end();
  st = notify_check(token, &check);
  s("notify check "), u(st), s(" "), u((unsigned)check), end();
  st = notify_check(token, &check);
  s("notify check "), u(st), s(" "), u((unsigned)check), end();
  st = notify_post("dev.tirol.l11.probe");
  s("notify post "), u(st), end();
  st = notify_check(token, &check);
  s("notify check "), u(st), s(" "), u((unsigned)check), end();
  st = notify_cancel(token);
  s("notify cancel "), u(st), s(" valid="), u(notify_is_valid_token(token)),
      end();
  st = notify_check(token, &check);
  s("notify check cancelled "), u(st), errno_state(seed), end();
  return 0;
}
